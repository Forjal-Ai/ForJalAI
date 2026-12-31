//! Pruebas de la ruta protegida oficial (T0.I6).
//!
//! Convenciones (heredadas de la pista T0):
//!
//! - **Deterministas**: las esperas usan canales con límite de seguridad,
//!   nunca sleeps como mecanismo de sincronización.
//! - **Sin motores reales ni bases reales**: el destino es el motor de
//!   pruebas compartido (`crate::turns::engine`, loopback efímero) y las
//!   bases son temporales aisladas por prueba (jamás
//!   `<app-data>/conversations.sqlite3` ni la base experimental).
//! - **Fail-closed observable**: cada rechazo se comprueba por su código
//!   estable y por la ausencia de efectos.
//! - Ejecutar con `--test-threads=1` (convención del proyecto).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::authority::SessionId;
use crate::engines::chat::{ChatMessage, ChatRequest, ChatRole};
use crate::engines::chat_ipc::session_gateway::BeginTurnInput;
use crate::engines::chat_ipc::{
    ChatCancelOutcome, ChatEventSink, InferenceEventDto, InferenceManager, SinkClosed,
};
use crate::engines::config::{EngineProfile, ExpertCache, GpuMode, GpuSelection, KvCache};
use crate::engines::store::ProfileStore;
use crate::processes::{Supervisor, SupervisorConfig};
use crate::storage::ipc::{MessageFinishInputDto, NewConversationInputDto, NewMessageInputDto};
use crate::storage::types::{
    MessageProgress, NewConversation, NewMessage, StoredTimings, StoredUsage,
};
use crate::storage::{ConversationStore, MessageRecord, MessageRole, MessageStatus, StorageState};
use crate::turns::engine::{EXPERIMENTAL_MODEL_ID, EngineScenario, ExperimentalEngine};
use crate::turns::progress::TurnProgressPersister;

use super::ipc::require_production_window_label;
use super::{
    PRODUCTION_WINDOW_LABEL, PROTECTED_ROUTE_ID, PROTECTED_STORAGE_MODE, ProtectedDocumentWatcher,
    ProtectedWorkspace, protected_mode_active, protected_mode_from_env, set_protected_mode,
};

/// Límite de seguridad de las esperas del flujo vertical (mismo contrato que
/// la suite experimental): en el funcionamiento normal nunca se alcanza.
const SAFETY_TIMEOUT: Duration = Duration::from_secs(15);

/// Perfil gestionado de prueba del destino (el perfil que el supervisor
/// verificaría contra su vinculación viva en producción; aquí el turno se
/// admite directamente contra el motor de pruebas compartido con ese perfil).
const TEST_PROFILE_ID: &str = "perfil-basalt-prueba";

// ---------------------------------------------------------------------------
// Ayudantes
// ---------------------------------------------------------------------------

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("reloj del sistema")
        .as_millis() as i64
}

/// Directorio temporal aislado por prueba (nunca la base real, la de otra
/// prueba ni la experimental): `<temp>/lawa-protected-tests/<name>/conversations.sqlite3`.
fn test_db_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("lawa-protected-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir.join("conversations.sqlite3")
}

/// Sink de prueba sobre canal (mismo patrón que las suites de la pista T0).
struct CollectingSink {
    tx: mpsc::Sender<InferenceEventDto>,
}

impl ChatEventSink for CollectingSink {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        self.tx.send(event.clone()).map_err(|_| SinkClosed)
    }
}

fn collecting_sink() -> (Arc<CollectingSink>, mpsc::Receiver<InferenceEventDto>) {
    let (tx, rx) = mpsc::channel();
    (Arc::new(CollectingSink { tx }), rx)
}

/// Espera un evento que cumple el predicado (límite de seguridad).
fn await_event(
    rx: &mpsc::Receiver<InferenceEventDto>,
    predicate: impl Fn(&InferenceEventDto) -> bool,
) -> InferenceEventDto {
    let deadline = std::time::Instant::now() + SAFETY_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "no llegó el evento esperado dentro del límite de seguridad"
        );
        match rx.recv_timeout(remaining) {
            Ok(event) if predicate(&event) => return event,
            Ok(_) => continue,
            Err(_) => panic!("el canal de eventos se cerró antes del evento esperado"),
        }
    }
}

fn is_terminal(event: &InferenceEventDto) -> bool {
    matches!(
        event,
        InferenceEventDto::Completed { .. }
            | InferenceEventDto::Cancelled { .. }
            | InferenceEventDto::Failed { .. }
            | InferenceEventDto::Disconnected { .. }
    )
}

/// Runtime de prueba de la ruta protegida: base temporal aislada + manager
/// propio de la prueba + motor de pruebas compartido del escenario indicado.
/// El runtime se construye con el modo ACTIVO (autoridad adquirida y
/// recuperación disparada: la prueba observa ese estado o lo asienta antes
/// de operar).
fn protected_runtime(
    name: &str,
    scenario: EngineScenario,
) -> (
    Arc<ProtectedWorkspace>,
    Arc<InferenceManager>,
    ExperimentalEngine,
) {
    let db = test_db_path(name);
    let manager = Arc::new(InferenceManager::new());
    let storage = Arc::new(StorageState::open(&db));
    let engine = ExperimentalEngine::spawn(scenario);
    let runtime = Arc::new(ProtectedWorkspace::new(
        true,
        Arc::clone(&manager),
        Arc::clone(&storage),
        db,
    ));
    (runtime, manager, engine)
}

/// Crea una conversación de prueba bajo la autoridad vigente.
fn create_test_conversation(runtime: &ProtectedWorkspace, session: &SessionId, id: &str) {
    runtime
        .guarded()
        .conversation_create(
            session,
            NewConversationInputDto {
                id: id.to_string(),
                title: "Prueba protegida".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                updated_at_ms: now_ms(),
            },
        )
        .expect("creación bajo autoridad vigente");
}

/// Admite un turno por el gateway REAL con el sink indicado (mismo circuito
/// que `protected_turn_begin` salvo la resolución de destino: aquí el destino
/// es el motor de pruebas compartido con su puerto efímero). Devuelve el
/// `requestId` rastreado.
fn begin_turn(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    conversation_id: &str,
    user_message_id: &str,
    assistant_message_id: &str,
    port: u16,
    request: ChatRequest,
    sink: Arc<dyn ChatEventSink>,
) -> String {
    let ack = runtime
        .gateway()
        .begin_turn(
            session,
            BeginTurnInput {
                conversation_id,
                user_message: NewMessageInputDto {
                    id: user_message_id.to_string(),
                    role: MessageRole::User,
                    content: "mensaje de prueba".to_string(),
                    reasoning_content: None,
                    status: None,
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: now_ms(),
                    ..Default::default()
                },
                assistant_message: NewMessageInputDto {
                    id: assistant_message_id.to_string(),
                    role: MessageRole::Assistant,
                    content: String::new(),
                    reasoning_content: None,
                    status: Some(MessageStatus::Streaming),
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: now_ms(),
                    ..Default::default()
                },
                port,
                generation: 0,
                profile_id: TEST_PROFILE_ID,
                request,
                stream: true,
                sink,
            },
        )
        .expect("turno admitido bajo autoridad vigente");
    ack.request_id
}

/// Petición de prueba del modelo del motor compartido.
fn test_request(messages: Vec<ChatMessage>) -> ChatRequest {
    ChatRequest {
        model: EXPERIMENTAL_MODEL_ID.to_string(),
        messages,
        temperature: None,
        max_tokens: None,
        thinking: None,
    }
}

/// Lectura directa del mensaje asistente persistido (la base es la verdad).
fn stored_message(
    runtime: &ProtectedWorkspace,
    conversation_id: &str,
    message_id: &str,
) -> MessageRecord {
    runtime
        .storage()
        .conversation_get(conversation_id)
        .expect("lectura")
        .expect("la conversación existe")
        .messages
        .into_iter()
        .find(|message| message.id == message_id)
        .expect("el mensaje asistente está persistido")
}

/// Espera (con límite de seguridad) a que la base refleje la condición
/// indicada en el mensaje (mismo contrato de observación que la suite
/// experimental: la escritura del persister es asíncrona y se detecta
/// observando el estado declarado).
fn await_stored_message(
    runtime: &ProtectedWorkspace,
    conversation_id: &str,
    message_id: &str,
    description: &str,
    condition: impl Fn(&MessageRecord) -> bool,
) -> MessageRecord {
    let deadline = std::time::Instant::now() + SAFETY_TIMEOUT;
    loop {
        let record = stored_message(runtime, conversation_id, message_id);
        if condition(&record) {
            return record;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "la base no alcanzó «{description}» dentro del límite de seguridad: {record:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Espera (con límite de seguridad) a que la recuperación de arranque se
/// asiente (desenlace publicado: `done`/`failed`) y devuelve su instantánea.
/// La recuperación corre en el pool de bloqueo; la espera es la linearización
/// real (`wait_if_settled`) más la observación del desenlace.
fn await_startup_recovery(
    runtime: &ProtectedWorkspace,
    description: &str,
) -> crate::turns::recovery::StartupRecoverySnapshot {
    runtime
        .startup_recovery()
        .wait_if_settled()
        .expect("la recuperación se asentó dentro del límite de seguridad");
    let deadline = std::time::Instant::now() + SAFETY_TIMEOUT;
    loop {
        let snapshot = runtime.startup_recovery().snapshot();
        use crate::turns::recovery::RecoveryPhase;
        if !matches!(
            snapshot.phase,
            RecoveryPhase::Pending | RecoveryPhase::Running
        ) {
            return snapshot;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "la recuperación de arranque no se asentó («{description}»)"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Espera los dos fragmentos que el motor de pruebas emite antes de quedarse
/// bloqueado (escenario `stall`) y agrega el contenido y el razonamiento
/// recibidos: el parcial determinista de las pruebas de progreso/cancelación.
fn await_partial_deltas(rx: &mpsc::Receiver<InferenceEventDto>) -> (String, String) {
    let mut content = String::new();
    let mut reasoning = String::new();
    for _ in 0..2 {
        match await_event(rx, |event| matches!(event, InferenceEventDto::Delta { .. })) {
            InferenceEventDto::Delta {
                text,
                reasoning_content,
                ..
            } => {
                content.push_str(&text.unwrap_or_default());
                reasoning.push_str(&reasoning_content.unwrap_or_default());
            }
            other => panic!("se esperaba un fragmento delta: {other:?}"),
        }
    }
    (content, reasoning)
}

// ---------------------------------------------------------------------------
// Activación predeterminada y reversión temporal explícita (T0.I6-C)
// ---------------------------------------------------------------------------

/// Fija temporalmente `LAWA_PROTECTED_WORKSPACE` (`None` = variable
/// ausente), ejecuta `body` y restaura el valor anterior. La suite se
/// ejecuta con `--test-threads=1` (convención del proyecto): modificar la
/// variable de entorno global del proceso dentro de la prueba y restaurarla
/// es seguro.
fn with_mode_env<R>(value: Option<&str>, body: impl FnOnce() -> R) -> R {
    let save = std::env::var(super::PROTECTED_MODE_ENV).ok();
    match value {
        Some(valor) => unsafe {
            std::env::set_var(super::PROTECTED_MODE_ENV, valor);
        },
        None => unsafe {
            std::env::remove_var(super::PROTECTED_MODE_ENV);
        },
    }
    let result = body();
    match save.as_deref() {
        Some(previous) => unsafe {
            std::env::set_var(super::PROTECTED_MODE_ENV, previous);
        },
        None => unsafe {
            std::env::remove_var(super::PROTECTED_MODE_ENV);
        },
    }
    result
}

#[test]
fn el_arranque_sin_variable_de_entorno_selecciona_y_activa_la_ruta_protegida() {
    // T0.I6-C: la ruta protegida es el comportamiento PREDDETERMINADO. Un
    // arranque normal (SIN variable de entorno, SIN features
    // experimentales) selecciona el modo ACTIVO: el runtime adquiere la
    // autoridad una sola vez, dispara la recuperación de arranque y las
    // operaciones protegidas operan.
    with_mode_env(None, || {
        // La MISMA resolución que `run()` hace en el arranque: ausente →
        // modo activo (predeterminado oficial).
        let enabled =
            protected_mode_from_env().expect("ausente: la selección predeterminada es activa");
        assert!(enabled, "la selección sin variable es la ruta protegida");

        // Runtime construido con esa selección: autoridad vigente,
        // recuperación disparada (base vacía: desenlace `done`, recuento 0)
        // y mutación protegida operativa.
        let db = test_db_path("predeterminado-activo");
        let storage = Arc::new(StorageState::open(&db));
        let runtime = ProtectedWorkspace::new(
            enabled,
            Arc::new(InferenceManager::new()),
            Arc::clone(&storage),
            db,
        );
        let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
        use crate::turns::recovery::RecoveryPhase;
        assert_eq!(snapshot.phase, RecoveryPhase::Done);
        assert_eq!(snapshot.reconciled_count, 0);
        let status = runtime.status();
        assert!(status.active, "el modo predeterminado se declara activo");
        assert_eq!(status.document, "active");
        let session = runtime
            .session()
            .expect("autoridad adquirida con la configuración predeterminada");
        create_test_conversation(&runtime, &session, "conv-predeterminada");
        assert!(
            runtime
                .storage()
                .conversation_get("conv-predeterminada")
                .expect("lectura")
                .is_some()
        );
    });
}

#[test]
fn la_activacion_explicita_de_la_ruta_protegida_continua_siendo_valida() {
    // T0.I6-C: `1`/`true` (trim + case-insensitive) continúan siendo
    // valores VÁLIDOS de activación explícita (la ruta ya es el
    // comportamiento predeterminado; la variable se reconoce y declara el
    // mismo modo activo).
    for value in ["1", "true", " TRUE ", " 1 "] {
        with_mode_env(Some(value), || {
            assert!(
                protected_mode_from_env().expect("activación explícita: valor válido"),
                "valor «{value}»"
            );
        });
    }
}

#[test]
fn la_reversion_explicita_desactiva_la_ruta_y_conserva_el_modo_de_compatibilidad() {
    // T0.I6-C: `0`/`false` (trim + case-insensitive) son la REVERSIÓN
    // TEMPORAL EXPLÍCITA al comportamiento anterior: la ruta queda
    // INACTIVA (sin autoridad, sin recuperación, comandos protegidos
    // rechazados con `protectedModeInactive`) y el comportamiento heredado
    // queda íntegro (modo de compatibilidad y diagnóstico). La arquitectura
    // antigua NO se elimina: sigue disponible por esta vía.
    for value in ["0", "false", " FALSE ", " 0 "] {
        with_mode_env(Some(value), || {
            assert!(
                !protected_mode_from_env().expect("reversión explícita: valor válido"),
                "valor «{value}»"
            );
        });
    }

    // Runtime desde la selección de reversión: la ruta es inerte.
    let db = test_db_path("reversion-explicita");
    let storage = Arc::new(StorageState::open(&db));
    let runtime = ProtectedWorkspace::new(
        false,
        Arc::new(InferenceManager::new()),
        Arc::clone(&storage),
        db,
    );
    let status = runtime.status();
    assert!(!status.active, "la reversión se declara inactiva");
    assert_eq!(status.document, "inactive");
    assert_eq!(status.startup_recovery.state, "pending");
    assert_eq!(
        runtime.require_enabled().unwrap_err().code,
        "protectedModeInactive"
    );
    // La reversión NO elude la exclusividad del almacenamiento: la base de
    // producción sigue con su exclusividad declarada (la ruta inerte no
    // abre una segunda base ni genera escrituras incompatibles).
    assert!(status.storage_available);

    // Comandos heredados íntegros en la reversión (el modo de
    // compatibilidad queda INTACTO): el guardia no bloquea nada.
    set_protected_mode(false);
    super::ensure_legacy_chat("basalt_chat_send").expect("reversión: heredado intacto");
    super::ensure_legacy_chat("basalt_chat_cancel").expect("reversión: heredado intacto");
    super::ensure_legacy_storage("storage_conversation_create")
        .expect("reversión: heredado intacto");
}

#[test]
fn los_valores_invalidos_de_configuracion_producen_un_error_explicito_sin_degradacion() {
    // T0.I6-C: cualquier valor que no sea `1`/`true`/`0`/`false` (tras
    // trim + case-insensitive) —incluida la cadena vacía— es configuración
    // INVÁLIDA: error EXPLÍCITO con código estable
    // (`protectedModeInvalid`) que declara la variable y los valores
    // aceptados. NO hay degradación automática a la arquitectura antigua:
    // el error es DISTINGUIBLE de la reversión explícita (`Ok(false)`) y
    // el arranque aborta con él (ningún modo se selecciona en silencio).
    for value in [
        "yes", "", "   ", "2", "-1", "on", "off", "01", "1x", "activado",
    ] {
        with_mode_env(Some(value), || {
            let error = protected_mode_from_env().unwrap_err();
            assert_eq!(error.code, "protectedModeInvalid", "valor «{value}»");
            // El error es explícito y seguro: declara la variable de
            // configuración y los valores aceptados.
            assert!(error.message.contains(super::PROTECTED_MODE_ENV));
            assert!(
                error.message.contains('1'),
                "declara los valores de activación"
            );
            assert!(
                error.message.contains('0'),
                "declara los valores de reversión"
            );
        });
    }
    // Ausencia de fallback silencioso: el valor inválido NO produce un
    // `Result::Ok` (ni modo activo ni reversión): el desenlace es el error.
    with_mode_env(Some("yes"), || {
        assert!(
            protected_mode_from_env().is_err(),
            "el valor inválido es un error declarado, no un modo"
        );
    });
}

/// Valor de entorno NO Unicode (regresión de T0.I6-C): en Windows un
/// sustituto alto solitario (UTF-16 inválido) y en Unix un byte inválido.
/// `std::env::var` lo reporta como `VarError::NotUnicode`.
#[cfg(windows)]
fn non_unicode_env_value() -> std::ffi::OsString {
    use std::os::windows::ffi::OsStringExt;
    OsStringExt::from_wide(&[0xD800])
}

#[cfg(unix)]
fn non_unicode_env_value() -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    OsStringExt::from_bytes(b"\xff")
}

#[test]
fn una_variable_no_unicode_es_configuracion_invalida_explicita() {
    // Regresión (T0.I6-C): SOLO `VarError::NotPresent` (variable AUSENTE)
    // activa el comportamiento predeterminado. Una variable con texto NO
    // Unicode (`VarError::NotUnicode`) es configuración INVÁLIDA
    // explícita (`protectedModeInvalid`): no se confunde con ausencia
    // (que seleccionaría en silencio la ruta protegida) ni se degrada a
    // ningún modo. El match de la selección es exhaustivo sobre las dos
    // variantes de `VarError`: un `Err(_) => Ok(true)` futuro haría
    // FALLAR esta prueba. La suite se ejecuta con `--test-threads=1`
    // (convención del proyecto): modificar la variable de entorno global
    // del proceso dentro de la prueba y restaurarla es seguro.
    let save = std::env::var_os(super::PROTECTED_MODE_ENV);
    unsafe {
        std::env::set_var(super::PROTECTED_MODE_ENV, non_unicode_env_value());
    }
    let error = protected_mode_from_env().unwrap_err();
    assert_eq!(error.code, "protectedModeInvalid");
    // El error es explícito y seguro: declara la variable de configuración
    // y los valores aceptados.
    assert!(error.message.contains(super::PROTECTED_MODE_ENV));
    assert!(
        error.message.contains('1'),
        "declara los valores de activación"
    );
    assert!(
        error.message.contains('0'),
        "declara los valores de reversión"
    );
    // Ausencia de fallback silencioso: el desenlace es un error declarado,
    // no un modo (ni activo ni reversión).
    assert!(
        protected_mode_from_env().is_err(),
        "valor no Unicode: error declarado, no un modo"
    );
    // Restaura el valor original (presente o ausente).
    match save {
        Some(previous) => unsafe {
            std::env::set_var(super::PROTECTED_MODE_ENV, previous);
        },
        None => unsafe {
            std::env::remove_var(super::PROTECTED_MODE_ENV);
        },
    }
}

#[test]
fn la_ruta_protegida_predeterminada_excluye_los_comandos_heredados_incompatibles() {
    // Exclusividad de las rutas bajo la configuración predeterminada
    // (T0.I6-C): la selección arranca sin variable (ACTIVA), el guardia
    // global del proceso se fija con ella y los comandos heredados que
    // eludirían las garantías (escrituras `storage_*` sin autoridad y
    // admisión cruda `basalt_chat_send`/`basalt_chat_cancel`) se bloquean
    // con rechazo declarado: una sola arquitectura opera a la vez sobre los
    // mismos recursos.
    with_mode_env(None, || {
        let enabled = protected_mode_from_env().expect("la selección predeterminada es activa");
        set_protected_mode(enabled);
        assert!(protected_mode_active());
        for command in ["basalt_chat_send", "basalt_chat_cancel"] {
            assert_eq!(
                super::ensure_legacy_chat(command).unwrap_err().code,
                "protectedModeActive",
                "comando {command}"
            );
        }
        for command in ["storage_conversation_create", "storage_message_append"] {
            assert_eq!(
                super::ensure_legacy_storage(command).unwrap_err().code,
                "protectedModeActive",
                "comando {command}"
            );
        }
    });
    // Restaura el guardia para el resto de la suite (ejecución secuencial:
    // `--test-threads=1`).
    set_protected_mode(false);
}

#[test]
fn la_invalidacion_por_recarga_rige_con_la_configuracion_predeterminada() {
    // T0.I6-C: con la configuración predeterminada (ruta activa SIN
    // variable de entorno) el ciclo de vida del documento rige igual que
    // con la activación explícita: la carga inicial legítima es inerte y
    // toda carga posterior (recarga) invalida la autoridad
    // terminalmente; las operaciones tardías se rechazan y no hay
    // re-adquisición.
    with_mode_env(None, || {
        let enabled = protected_mode_from_env().expect("la selección predeterminada es activa");
        let db = test_db_path("predeterminado-recarga");
        let storage = Arc::new(StorageState::open(&db));
        let runtime = Arc::new(ProtectedWorkspace::new(
            enabled,
            Arc::new(InferenceManager::new()),
            Arc::clone(&storage),
            db,
        ));
        let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
        use crate::turns::recovery::RecoveryPhase;
        assert_eq!(snapshot.phase, RecoveryPhase::Done);

        let watcher = wired_watcher(&runtime);
        let url = legitimate_test_url();
        watcher.on_page_load(&url, false);
        watcher.on_page_load(&url, true);
        assert_eq!(runtime.status().document, "active");
        // RECARGA (la política de T0.I6-B rige con la configuración
        // predeterminada de T0.I6-C): invalidación terminal + rechazo de
        // operaciones tardías.
        watcher.on_page_load(&url, false);
        assert_eq!(runtime.status().document, "invalidated");
        assert!(runtime.status().reload_invalidates_authority);
        assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
    });
}

#[test]
fn el_arranque_inactivo_deja_la_ruta_sin_autoridad_y_sin_efectos() {
    // Modo INACTIVO (reversión temporal explícita, T0.I6-C:
    // `LAWA_PROTECTED_WORKSPACE=0`): la ruta no opera. No se adquiere
    // autoridad, no se dispara recuperación y todos sus comandos se rechazan
    // con `protectedModeInactive` (cero efectos: la aplicación conserva su
    // comportamiento anterior de compatibilidad y diagnóstico íntegro).
    let db = test_db_path("modo-inactivo");
    let storage = Arc::new(StorageState::open(&db));
    let runtime = ProtectedWorkspace::new(
        false,
        Arc::new(InferenceManager::new()),
        Arc::clone(&storage),
        db,
    );

    // El estado lo DECLARA: modo inactivo, documento inactivo, recuperación
    // sin empezar (no se disparó: no hay autoridad que la sostenga).
    let status = runtime.status();
    assert_eq!(status.route, PROTECTED_ROUTE_ID);
    assert!(!status.active, "el modo se declara inactivo");
    assert_eq!(status.document, "inactive");
    assert_eq!(status.startup_recovery.state, "pending");
    assert_eq!(status.startup_recovery.reconciled_count, 0);
    assert!(status.startup_recovery.error.is_none());
    // La base de producción sigue declarada (el estado nunca miente sobre el
    // almacenamiento: está disponible; lo que no hay es ruta que lo use).
    assert!(status.storage_available);
    assert_eq!(status.storage_mode, PROTECTED_STORAGE_MODE);

    // Todo comando de la ruta se rechaza con su código estable.
    assert!(!runtime.require_enabled().is_ok());
    let rejection = runtime.require_enabled().unwrap_err();
    assert_eq!(rejection.code, "protectedModeInactive");
    let session_rejection = runtime.session().unwrap_err();
    assert_eq!(session_rejection.code, "protectedModeInactive");
    let cancel_rejection = runtime.cancel("req-cualquiera").unwrap_err();
    assert_eq!(cancel_rejection.code, "protectedModeInactive");

    // La destrucción de ventana en modo inactivo no tiene efecto alguno
    // (no hay autoridad que morir): el documento queda inactivo.
    runtime.on_window_destroyed();
    assert_eq!(runtime.status().document, "inactive");
    assert!(!protected_mode_active());
}

#[test]
fn el_arranque_activo_adquiere_autoridad_y_declara_su_estado() {
    // Modo ACTIVO (T0.I6): la autoridad se adquiere UNA sola vez al construir
    // el runtime (la ventana legítima de la configuración existe) y la
    // recuperación de arranque se dispara sobre una base vacía (cero
    // registros: desenlace `done` con recuento 0).
    let (runtime, _manager, _engine) = protected_runtime("modo-activo", EngineScenario::Stream);

    // La recuperación sobre base vacía se asienta sin registros.
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    use crate::turns::recovery::RecoveryPhase;
    assert_eq!(snapshot.phase, RecoveryPhase::Done);
    assert_eq!(snapshot.reconciled_count, 0);

    let status = runtime.status();
    assert_eq!(status.route, PROTECTED_ROUTE_ID);
    assert!(status.active, "el modo activo se declara");
    assert_eq!(status.window_label, PRODUCTION_WINDOW_LABEL);
    assert_eq!(status.event_delivery, "ipc-channel");
    assert_eq!(status.document, "active");
    assert!(status.webview_destroyed_invalidates);
    // T0.I6-B: la ruta DECLARA que una recarga del documento SÍ invalida la
    // autoridad: el hook global `tauri::Builder::on_page_load` (alcance de
    // app, aplicado a la ventana de configuración en su creación) observa
    // las cargas de página (canales `ContentLoading`/`NavigationCompleted`
    // de WebView2, verificado en la pila instalada) y el vigilante
    // invalida terminalmente ante toda carga posterior a la generación
    // inicial legítima (sin re-adquisición: exige reiniciar la aplicación).
    assert!(status.reload_invalidates_authority);
    assert!(status.storage_available);
    assert_eq!(
        status.storage_schema_version,
        Some(crate::storage::CURRENT_SCHEMA_VERSION)
    );
    assert_eq!(status.storage_mode, PROTECTED_STORAGE_MODE);
    // La base la fija el backend: el camino declarado es la base temporal
    // aislada de la prueba (jamás la real del usuario).
    assert!(status.db_path.contains("lawa-protected-tests"));
    assert_eq!(status.startup_recovery.state, "done");
    assert_eq!(status.startup_recovery.reconciled_count, 0);

    // La autoridad está vigente: la credencial interna se obtiene y las
    // mutaciones protegidas operan.
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-activo");
    let conversation = runtime
        .storage()
        .conversation_get("conv-activo")
        .expect("lectura")
        .expect("la conversación existe");
    assert_eq!(conversation.conversation.id, "conv-activo");
    // El runtime ACTIVO opera (autoridad vigente + mutación protegida). El
    // guardia GLOBAL del modo (`protected_mode_active`) lo fija el cableado de
    // arranque (`set_protected_mode`), no el constructor del runtime: se
    // prueba por separado en la exclusión de comandos heredados.
}

// ---------------------------------------------------------------------------
// Ciclo de vida del documento de la ventana de producción
// ---------------------------------------------------------------------------

#[test]
fn la_destruccion_de_la_ventana_invalida_terminalmente_la_autoridad() {
    // Invalidación terminal (destrucción de la ventana de producción, T0.I6):
    // con autoridad vigente previa y una conversación ya creada, toda
    // operación posterior se rechaza con código estable antes de tocar
    // destino, red o base. Tras la invalidación solo cabe reiniciar
    // completamente la aplicación (política conservadora).
    let (runtime, _manager, _engine) =
        protected_runtime("invalidacion-ventana", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-inval");

    // Destrucción de la ventana: invalidación terminal.
    runtime.on_window_destroyed();

    // El estado lo DECLARA: documento invalidado (terminal).
    let status = runtime.status();
    assert_eq!(status.document, "invalidated");
    assert!(status.webview_destroyed_invalidates);

    // La credencial ya no se entrega: los comandos de mutación se rechazan.
    let session_rejection = runtime.session().unwrap_err();
    assert_eq!(session_rejection.code, "authorityInvalidated");
    let cancel_rejection = runtime.cancel("req-cualquiera").unwrap_err();
    assert_eq!(cancel_rejection.code, "authorityInvalidated");

    // Las mutaciones protegidas (guardia de autoridad) también se rechazan:
    // cero efectos sobre la base.
    let mutation = runtime
        .guarded()
        .conversation_create(
            &session,
            NewConversationInputDto {
                id: "conv-post-inval".to_string(),
                title: "No debe crearse".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                updated_at_ms: now_ms(),
            },
        )
        .unwrap_err();
    assert_eq!(mutation.code(), "authorityInvalidated");
    // La conversación previa sigue existente (la invalidación no borra nada).
    assert!(
        runtime
            .storage()
            .conversation_get("conv-inval")
            .expect("lectura")
            .is_some()
    );
    // La recuperación de arranque (ya asentada) no se relanza ni se reescribe.
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    use crate::turns::recovery::RecoveryPhase;
    assert_eq!(snapshot.phase, RecoveryPhase::Done);
}

// ---------------------------------------------------------------------------
// Sustitución del documento: recarga/navegación (T0.I6-B)
// ---------------------------------------------------------------------------

/// URL legítima de prueba del vigilante (las pruebas la aportan de forma
/// explícita vía `configure`: el cableado de producción la deriva de la
/// configuración de la app —[`legitimate_document_url`], hecho de plataforma
/// declarado en el runbook).
fn legitimate_test_url() -> tauri::Url {
    tauri::Url::parse("http://tauri.localhost").expect("URL legítima de prueba")
}

/// Cableado de prueba del vigilante (configure + link) sobre un runtime ya
/// asentado: replica el orden verificado del arranque real (el cableado
/// precede a todo evento de carga de página).
fn wired_watcher(runtime: &Arc<ProtectedWorkspace>) -> Arc<ProtectedDocumentWatcher> {
    let watcher = Arc::new(ProtectedDocumentWatcher::new());
    watcher.configure(legitimate_test_url());
    watcher.link(runtime);
    watcher
}

#[test]
fn la_carga_inicial_legitima_registra_la_generacion_sin_invalidar() {
    // T0.I6-B: el primer par de eventos de carga con la URL legítima
    // (`ContentLoading`/`NavigationCompleted` de WebView2 sobre la
    // generación inicial) registra la secuencia SIN invalidar: la autoridad
    // sigue vigente y las operaciones protegidas siguen operando.
    let (runtime, _manager, _engine) = protected_runtime("carga-inicial", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = wired_watcher(&runtime);
    let url = legitimate_test_url();

    watcher.on_page_load(&url, false); // Started (ContentLoading)
    watcher.on_page_load(&url, true); // Finished (NavigationCompleted)

    assert_eq!(runtime.status().document, "active");
    let session = runtime
        .session()
        .expect("autoridad vigente tras la carga inicial");
    create_test_conversation(&runtime, &session, "conv-carga-inicial");
    assert!(
        runtime
            .storage()
            .conversation_get("conv-carga-inicial")
            .expect("lectura")
            .is_some()
    );
}

#[test]
fn la_recarga_invalida_terminalmente_la_autoridad_y_rechaza_las_operaciones_tardias() {
    // Invalidación por recarga (T0.I6-B): una carga de página posterior a la
    // generación inicial (F5/`location.reload()`: nuevo `ContentLoading`,
    // con la MISMA URL legítima —la secuencia es lo que identifica la
    // generación, no la etiqueta ni la URL) invalida la autoridad
    // terminalmente; toda operación posterior —incluidas las tardías de la
    // generación anterior— se rechaza con código estable y cero efectos;
    // solo cabe reiniciar completamente la aplicación.
    let (runtime, _manager, _engine) = protected_runtime("recarga", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = wired_watcher(&runtime);
    let url = legitimate_test_url();
    watcher.on_page_load(&url, false);
    watcher.on_page_load(&url, true);
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-pre-recarga");

    // RECARGA: la nueva generación del documento comienza a cargar.
    watcher.on_page_load(&url, false);

    // El estado lo DECLARA: documento invalidado (terminal).
    let status = runtime.status();
    assert_eq!(status.document, "invalidated");
    assert!(status.reload_invalidates_authority);

    // Rechazo de operaciones tardías (generación anterior y nueva):
    // credencial, cancelación y mutaciones protegidas.
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
    assert_eq!(
        runtime.cancel("req-cualquiera").unwrap_err().code,
        "authorityInvalidated"
    );
    let mutation = runtime
        .guarded()
        .conversation_create(
            &session,
            NewConversationInputDto {
                id: "conv-post-recarga".to_string(),
                title: "No debe crearse".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                updated_at_ms: now_ms(),
            },
        )
        .unwrap_err();
    assert_eq!(mutation.code(), "authorityInvalidated");

    // Cero efectos: la conversación previa sigue existente y la nueva NO se
    // creó (la invalidación no borra nada; el rechazo no escribe nada).
    assert!(
        runtime
            .storage()
            .conversation_get("conv-pre-recarga")
            .expect("lectura")
            .is_some()
    );
    assert!(
        runtime
            .storage()
            .conversation_get("conv-post-recarga")
            .expect("lectura")
            .is_none()
    );
}

#[test]
fn la_navegacion_a_un_documento_ajeno_invalida_la_autoridad() {
    // Sustitución por URL ajena (T0.I6-B): cualquier carga con una URL que
    // no sea la legítima invalida terminalmente (falla en cerrado: no se
    // autoriza documento alguno distinto del inicial legítimo). Se verifica
    // tanto antes como después de la generación inicial.
    let ajena = tauri::Url::parse("http://ajeno.invalid/pagina").expect("URL de prueba");

    // Fase A: URL ajena ANTES de la generación inicial.
    let (runtime, _manager, _engine) = protected_runtime("url-ajena-antes", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = wired_watcher(&runtime);
    watcher.on_page_load(&ajena, false);
    assert_eq!(runtime.status().document, "invalidated");
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");

    // Fase B: URL ajena DESPUÉS de la generación inicial.
    let (runtime, _manager, _engine) =
        protected_runtime("url-ajena-despues", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = wired_watcher(&runtime);
    let url = legitimate_test_url();
    watcher.on_page_load(&url, false);
    watcher.on_page_load(&url, true);
    watcher.on_page_load(&ajena, true);
    assert_eq!(runtime.status().document, "invalidated");
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
}

#[test]
fn los_eventes_antes_del_cableado_fallan_cerrado_al_enlazar() {
    // Fail-closed (T0.I6-B): un evento de carga observado antes del
    // cableado no autoriza nada; al enlazar el runtime, la invalidación
    // observada se le aplica (no debería darse por el orden verificado de
    // tauri 2.12.7: la ventana de configuración y el `setup` corren en el
    // hilo del event loop ANTES de despachar eventos de WebView2).
    let (runtime, _manager, _engine) = protected_runtime("pre-cableado", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = Arc::new(ProtectedDocumentWatcher::new());
    // Sin configure ni link: cualquier evento es no autorizable.
    watcher.on_page_load(&legitimate_test_url(), false);
    // El runtime aún no tiene vigilante enlazado: sigue activo (nada que
    // invalidar todavía)…
    assert_eq!(runtime.status().document, "active");
    // …pero la invalidación observada se aplica AL ENLAZAR (fail-closed).
    watcher.link(&runtime);
    assert_eq!(runtime.status().document, "invalidated");
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
}

#[test]
fn sin_url_legitima_configurada_cualquier_carga_invalida() {
    // Fail-closed (T0.I6-B): sin URL legítima configurada el vigilante no
    // puede autorizar ningún documento: cualquier carga observada invalida
    // de inmediato el runtime enlazado.
    let (runtime, _manager, _engine) =
        protected_runtime("sin-url-legitima", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = Arc::new(ProtectedDocumentWatcher::new());
    watcher.link(&runtime);
    watcher.on_page_load(&legitimate_test_url(), false);
    assert_eq!(runtime.status().document, "invalidated");
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
}

#[test]
fn el_enlace_por_carga_sola_es_canal_secundario_y_la_siguiente_invalida() {
    // Variante declarada (mismo criterio que la ruta experimental): si el
    // evento de inicio no llegara y la generación inicial solo reportara su
    // `Finished`, ese evento la registra (canal secundario) y la autoridad
    // sigue vigente; la carga posterior SÍ invalida.
    let (runtime, _manager, _engine) = protected_runtime("carga-sola", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = wired_watcher(&runtime);
    let url = legitimate_test_url();
    watcher.on_page_load(&url, true); // solo Finished de la generación inicial
    assert_eq!(runtime.status().document, "active");
    watcher.on_page_load(&url, false); // recarga posterior
    assert_eq!(runtime.status().document, "invalidated");
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
}

#[test]
fn la_invalidacion_es_terminal_y_no_hay_nueva_adquisicion_de_autoridad() {
    // Terminalidad (T0.I6-B): tras la invalidación por sustitución, los
    // eventos de carga posteriores (la nueva generación sigue cargando) no
    // reabren nada (idempotencia), las invalidaciones repetidas son
    // inercia y toda operación sigue rechazada: la autoridad NO se
    // readquiere automáticamente (la adquisición es única y terminal; la
    // recuperación exige reiniciar completamente la aplicación).
    let (runtime, _manager, _engine) = protected_runtime("terminalidad", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = wired_watcher(&runtime);
    let url = legitimate_test_url();
    watcher.on_page_load(&url, false);
    watcher.on_page_load(&url, true);
    watcher.on_page_load(&url, false); // recarga → invalidación terminal

    // Eventos de la nueva generación (y invalidaciones repetidas): nada
    // reabre el estado.
    watcher.on_page_load(&url, true);
    watcher.on_page_load(&url, false);
    watcher.on_page_load(&ajeno_despues_de_invalidar(), false);
    runtime.on_window_destroyed();
    runtime.on_document_replaced();

    assert_eq!(runtime.status().document, "invalidated");
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
    assert_eq!(
        runtime.cancel("req-cualquiera").unwrap_err().code,
        "authorityInvalidated"
    );
}

fn ajeno_despues_de_invalidar() -> tauri::Url {
    tauri::Url::parse("http://ajeno.invalid/otra").expect("URL de prueba")
}

#[test]
fn la_invalidacion_por_sustitucion_es_atómica_frente_a_operaciones_concurrentes() {
    // Concurrencia (T0.I6-B): lecturas de autoridad y la invalidación por
    // sustitución compiten sobre el ciclo de vida del documento (orden de
    // bloqueos: `watcher` → `document` del runtime): ningún lector ve un
    // estado rasgado (todo rechazo es el código estable esperado), no hay
    // deadlock ni pánico, y tras la invalidación toda operación posterior
    // se rechaza. El orden efectivo entre eventos de WebView2 y el
    // despacho IPC NO es demostrable desde la app (límite declarado): la
    // contención la aporta el mutex, no el orden de los eventos.
    let (runtime, _manager, _engine) =
        protected_runtime("concurrencia-sustitucion", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let watcher = wired_watcher(&runtime);
    let url = legitimate_test_url();
    watcher.on_page_load(&url, false);
    watcher.on_page_load(&url, true);

    let runtime_for_readers = Arc::clone(&runtime);
    let mut readers = Vec::new();
    for _ in 0..4 {
        let rt = Arc::clone(&runtime_for_readers);
        readers.push(std::thread::spawn(move || {
            // Iteraciones acotadas (sin sleeps como sincronización): cada
            // lectura valida la autoridad bajo la toma del documento.
            let mut accepted = 0usize;
            for _ in 0..2000 {
                match rt.session() {
                    Ok(_) => accepted += 1,
                    Err(err) => {
                        assert_eq!(
                            err.code, "authorityInvalidated",
                            "lectura concurrente: rechazo inesperado"
                        );
                        break;
                    }
                }
            }
            accepted
        }));
    }
    // Invalidación por recarga mientras los lectores compiten.
    watcher.on_page_load(&url, false);
    for reader in readers {
        // join: el lector no paniquea, no deadlockea y no ve un estado
        // intermedio (los `accepted` observados son lícitos hasta la
        // invalidación; lo prohibido es cualquier otro desenlace).
        let _accepted = reader.join().expect("lector sano");
    }

    // Terminal: toda operación posterior se rechaza con código estable.
    assert_eq!(runtime.status().document, "invalidated");
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
}

// ---------------------------------------------------------------------------
// Exclusión de los comandos heredados incompatibles
// ---------------------------------------------------------------------------

#[test]
fn los_comandos_heredados_incompatibles_se_bloquean_en_modo_protegido() {
    // T0.I6: con el modo protegido ACTIVO (el comportamiento predeterminado
    // de T0.I6-C), los comandos IPC antiguos que eludirían las garantías (escrituras
    // `storage_*` sin autoridad y admisión cruda
    // `basalt_chat_send`/`basalt_chat_cancel`) se BLOQUEAN con rechazo
    // declarado (`protectedModeActive`, cero efectos). Con el modo
    // INACTIVO (reversión explícita, T0.I6-C) conservan su comportamiento
    // íntegro.
    //
    // El guardia global es un único `AtomicBool` por proceso y el modo no
    // cambia en caliente (cambiarlo exige reiniciar): la prueba lo activa,
    // verifica el bloqueo y lo RESTAURA al valor por defecto.
    let chat_rejection = super::legacy_chat_rejection("basalt_chat_send");
    assert_eq!(chat_rejection.code, "protectedModeActive");
    let storage_rejection = super::legacy_storage_rejection("storage_conversation_create");
    assert_eq!(storage_rejection.code, "protectedModeActive");

    // Modo ACTIVO: todo comando heredado incompatible se rechaza.
    set_protected_mode(true);
    assert!(protected_mode_active());
    for command in ["basalt_chat_send", "basalt_chat_cancel"] {
        let error = super::ensure_legacy_chat(command).unwrap_err();
        assert_eq!(error.code, "protectedModeActive", "comando {command}");
        assert!(
            error.message.contains(command),
            "el rechazo declara el comando retirado"
        );
    }
    for command in [
        "storage_status",
        "storage_conversations_list",
        "storage_conversation_get",
        "storage_conversation_create",
        "storage_conversation_rename",
        "storage_conversation_delete",
        "storage_message_append",
        "storage_message_progress",
        "storage_message_finish",
    ] {
        let error = super::ensure_legacy_storage(command).unwrap_err();
        assert_eq!(error.code, "protectedModeActive", "comando {command}");
    }

    // Modo INACTIVO (reversión explícita restaurada): los comandos
    // heredados conservan su comportamiento íntegro (el modo de
    // compatibilidad y diagnóstico queda INTACTO).
    set_protected_mode(false);
    assert!(!protected_mode_active());
    super::ensure_legacy_chat("basalt_chat_send").expect("modo inactivo: intacto");
    super::ensure_legacy_chat("basalt_chat_cancel").expect("modo inactivo: intacto");
    super::ensure_legacy_storage("storage_conversation_create").expect("modo inactivo: intacto");
}

// ---------------------------------------------------------------------------
// Procedencia de ventana y resolución del destino
// ---------------------------------------------------------------------------

#[test]
fn la_procedencia_de_ventana_rechaza_las_ajenas() {
    // Los comandos de la ruta solo se admiten desde la ventana de producción
    // (etiqueta resuelta por Tauri desde el webview EMISOR del mensaje IPC,
    // no desde el payload del frontend): cualquier otra ventana se rechaza
    // con `forbiddenWindow` y cero efectos.
    require_production_window_label(PRODUCTION_WINDOW_LABEL).expect("la de producción");
    for label in ["experimental", "otra-ventana", "", "MAIN", "main "] {
        let error = require_production_window_label(label).unwrap_err();
        assert_eq!(error.code, "forbiddenWindow", "etiqueta «{label}»");
    }
}

/// Store temporal con un perfil guardado (mismo patrón que los tests de
/// `chat_ipc`; ningún archivo real del usuario se toca).
fn temp_store(tag: &str) -> (ProfileStore, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lwb-protected-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("crear directorio temporal");
    (ProfileStore::new(dir.clone()), dir)
}

fn draft_profile(id: &str, port: u16) -> EngineProfile {
    EngineProfile {
        id: id.to_string(),
        name: format!("Perfil {id}"),
        exe_path: "C:\\Basalt\\bin\\basalt.exe".into(),
        python_path: Some("C:\\Basalt\\.venv\\Scripts\\python.exe".into()),
        model_path: "D:\\modelos\\qwen.basalt".into(),
        port,
        max_context: 131_072,
        gpu: GpuSelection::Cards { cards: vec![0, 1] },
        gpu_mode: Some(GpuMode::Split),
        gpu_share: vec![],
        peer_reserve_mib: 600,
        kv: KvCache::Int8,
        kv_resident: 32_768,
        expert_cache: ExpertCache::Auto,
        vram_reserve_mib: 700,
        ram_reserve_mib: 8192,
        resident_experts: true,
        parallel: 1,
        slot_full_context: false,
        ple_io: None,
        tuning: Default::default(),
    }
}

#[test]
fn el_destino_se_resuelve_desde_el_backend_fallando_cerrado() {
    // T0.I6: el destino lo resuelve Rust contra el supervisor verificado y el
    // almacén de perfiles COMPARTIDOS (mismo contrato que `basalt_chat_send`:
    // perfil pedido ↔ perfil del store ↔ vinculación viva del supervisor). El
    // frontend jamás aporta puerto, PID ni URL. Sin servicio gestionado vivo
    // no hay destino posible: la resolución FALLA CERRADO con código estable
    // (el triángulo completo ya está probado en `chat_ipc`; aquí se verifica
    // que la ruta protegida delega en esa MISMA resolución). Desde T1.7B-2 la
    // costura acepta los dos motores gestionados (Basalt primero; Strata si el
    // perfil no está en el almacén de Basalt pero sí en el de Strata).
    let (runtime, _manager, _engine) =
        protected_runtime("resolucion-destino", EngineScenario::Stream);
    let (store, dir) = temp_store("resolucion-destino");
    store
        .create(&draft_profile(TEST_PROFILE_ID, 8123))
        .expect("guardar perfil");
    let strata_dir = std::env::temp_dir().join(format!(
        "lwb-protected-strata-resolucion-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&strata_dir);
    let strata = crate::engines::strata_service::StrataProfileStore::new(strata_dir.clone());
    let llama = crate::engines::llama::LlamaProfileStore::new(strata_dir.join("llama"));
    let supervisor = Supervisor::new(SupervisorConfig::default());

    // Perfil inexistente: `invalidProfile` antes que cualquier otro efecto.
    let error = runtime
        .resolve_destination(&supervisor, &store, &strata, &llama, "perfil-fantasma")
        .unwrap_err();
    assert_eq!(error.code, "invalidProfile");

    // Perfil guardado pero SIN servicio gestionado vivo: no hay destino.
    let error = runtime
        .resolve_destination(&supervisor, &store, &strata, &llama, TEST_PROFILE_ID)
        .unwrap_err();
    assert_eq!(error.code, "noManagedService");

    // El frontend no puede aportar un destino arbitrario: la firma del
    // método solo recibe el perfil pedido (el resto lo verifica el backend).
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(strata_dir);
}

// ---------------------------------------------------------------------------
// Exclusividad del almacenamiento de producción
// ---------------------------------------------------------------------------

#[test]
fn la_exclusividad_del_almacen_de_produccion_impide_una_segunda_apertura() {
    // La base de producción la abre la ruta con su exclusividad REAL entre
    // procesos (bloqueo del sistema operativo tomado ANTES de abrir la base,
    // `storage::lock`): una segunda apertura (otra instancia de la
    // aplicación, o este mismo proceso por otra vía) se DECLARA ocupada y la
    // ruta sin base declara `storageAvailable: false` en su estado —sin
    // degradación silenciosa a un modo sin persistencia—.
    let db = test_db_path("exclusividad-produccion");
    let first = StorageState::open(&db);
    assert!(first.status().available, "la primera apertura dueña");

    let second = StorageState::open(&db);
    let status = second.status();
    assert!(!status.available, "la segunda apertura está ocupada");
    let error = status.error.expect("el rechazo se declara");
    assert_eq!(error.code, "storageOccupied");

    // Un runtime sobre la base ocupada lo DECLARA en su estado (la autoridad
    // se adquiere igual: el fallo de base no es de autoridad).
    let runtime = ProtectedWorkspace::new(
        true,
        Arc::new(InferenceManager::new()),
        Arc::new(second),
        db,
    );
    let runtime_status = runtime.status();
    assert!(!runtime_status.storage_available);
    assert_eq!(
        runtime_status
            .storage_error
            .as_ref()
            .map(|error| error.code.as_str()),
        Some("storageOccupied")
    );
    // La recuperación de arranque sobre la base ilegible FALLA con el código
    // del almacén íntegro (no se reintenta a ciegas).
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    use crate::turns::recovery::RecoveryPhase;
    assert_eq!(snapshot.phase, RecoveryPhase::Failed);
    assert_eq!(
        snapshot.error.map(|(code, _)| code),
        Some("storageOccupied".to_string())
    );
}

// ---------------------------------------------------------------------------
// Flujo vertical de un turno protegido (admisión → persistencia → terminal)
// ---------------------------------------------------------------------------

#[test]
fn el_flujo_vertical_protegido_admite_persiste_confirma_y_lista() {
    // T0.I6 — El circuito oficial completo sobre los componentes COMPARTIDOS:
    // conversación creada bajo autoridad → turno admitido por el gateway REAL
    // (par rastreado + persistencia inicial + reserva de reconciliación) →
    // eventos reales del motor de pruebas compartido (socket loopback) →
    // terminal `completed` → confirmación terminal vinculada al desenlace REAL
    // → la base de producción dice la verdad (registro terminal sellado con el
    // `requestId` rastreado) → el listado almacenado refleja la conversación.
    let (runtime, _manager, engine) = protected_runtime("flujo-vertical", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-vertical");

    let (sink, rx) = collecting_sink();
    let request = test_request(vec![ChatMessage::new(
        ChatRole::User,
        "mensaje de prueba".to_string(),
    )]);
    let request_id = begin_turn(
        &runtime,
        &session,
        "conv-vertical",
        "msg-vertical-u",
        "msg-vertical-a",
        engine.port(),
        request,
        sink,
    );

    // El `started` se emite dentro de la propia admisión (antes del ack).
    let started = await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Started { .. })
    });
    match started {
        InferenceEventDto::Started {
            request_id: started_id,
            ..
        } => {
            assert_eq!(started_id, request_id);
        }
        other => panic!("se esperaba el evento started: {other:?}"),
    }

    // El worker emite su terminal REAL (evidencia positiva).
    let terminal = await_event(&rx, is_terminal);
    assert!(
        matches!(terminal, InferenceEventDto::Completed { .. }),
        "el escenario stream termina en completed: {terminal:?}"
    );

    // Confirmación terminal vinculada al desenlace REAL: par rastreado +
    // cierre coherente + verificación de la escritura.
    let record = runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-vertical",
            &request_id,
            "msg-vertical-a",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "contenido agregado por el consumidor".to_string(),
                reasoning_content: Some("razonamiento agregado".to_string()),
                request_id: None, // el gateway sella con el id rastreado
                profile_id: None,
                model_id: None,
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación con desenlace coherente");
    assert_eq!(record.request_id.as_deref(), Some(request_id.as_str()));
    assert_eq!(record.status, Some(MessageStatus::Completed));

    // La base dice la verdad: el registro persistido es terminal y lleva el
    // id sellado (perfil y modelo del destino verificado).
    let conversation = runtime
        .storage()
        .conversation_get("conv-vertical")
        .expect("lectura")
        .expect("la conversación existe");
    let assistant = conversation
        .messages
        .iter()
        .find(|message| message.id == "msg-vertical-a")
        .expect("el mensaje asistente está persistido");
    assert_eq!(assistant.status, Some(MessageStatus::Completed));
    assert_eq!(assistant.request_id.as_deref(), Some(request_id.as_str()));

    // El motor de pruebas compartido recibió la petición real (el cliente de
    // inferencia de producción habló por sockets reales con él).
    let recorded = engine
        .last_chat_request()
        .expect("la petición de chat queda registrada");
    assert_eq!(recorded["model"], serde_json::json!(EXPERIMENTAL_MODEL_ID));

    // El listado almacenado (hidratación del frontend) refleja la
    // conversación con su título y sus mensajes.
    let listed = runtime.storage().conversations_list().expect("listado");
    assert!(
        listed.iter().any(|summary| summary.id == "conv-vertical"),
        "el listado refleja la conversación: {listed:?}"
    );

    // Un cierre que contradiga el desenlace REAL se rechaza sin escribir
    // (vínculo E2 del gateway): el par ya se consumió.
    let rejected = runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-vertical",
            &request_id,
            "msg-vertical-a",
            MessageFinishInputDto {
                status: MessageStatus::Failed,
                content: String::new(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: Some(crate::storage::StoredError {
                    code: "x".to_string(),
                    message: "x".to_string(),
                }),
                usage: None,
                timings: None,
            },
        )
        .unwrap_err();
    assert_eq!(rejected.code(), "untrackedTurn");
}

#[test]
fn el_historial_conversacional_llega_al_motor_en_el_turno_siguiente() {
    // Continuación de historial (T0.I6): el turno siguiente de una
    // conversación persistida reenvía AL MOTOR el historial completo en orden
    // cronológico (usuario → asistente → usuario) que la base declara. El
    // motor de pruebas compartido REGISTRA la última petición: el historial
    // que llega es el que la conversación almacenada construyó (las
    // respuestas del motor siguen guionizadas por el escenario: el registro
    // NO cambia la respuesta).
    let (runtime, _manager, engine) =
        protected_runtime("historial-continuo", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-historial");

    // Turno 1: primera pregunta (respuesta completada y confirmada).
    let (sink1, rx1) = collecting_sink();
    let request1 = test_request(vec![ChatMessage::new(
        ChatRole::User,
        "primera pregunta".to_string(),
    )]);
    let request_id_1 = begin_turn(
        &runtime,
        &session,
        "conv-historial",
        "msg-h1-u",
        "msg-h1-a",
        engine.port(),
        request1,
        sink1,
    );
    await_event(&rx1, is_terminal);
    runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-historial",
            &request_id_1,
            "msg-h1-a",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "primera respuesta".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación del turno 1");

    // Turno 2: el historial almacenado (usuario, asistente, usuario) se
    // reenvía completo al motor.
    let (sink2, rx2) = collecting_sink();
    let request2 = test_request(vec![
        ChatMessage::new(ChatRole::User, "primera pregunta".to_string()),
        ChatMessage::new(ChatRole::Assistant, "primera respuesta".to_string()),
        ChatMessage::new(ChatRole::User, "segunda pregunta".to_string()),
    ]);
    let request_id_2 = begin_turn(
        &runtime,
        &session,
        "conv-historial",
        "msg-h2-u",
        "msg-h2-a",
        engine.port(),
        request2,
        sink2,
    );
    await_event(&rx2, is_terminal);

    // El motor recibió el historial completo en orden cronológico.
    let recorded = engine
        .last_chat_request()
        .expect("la petición de chat queda registrada");
    let messages = recorded["messages"].as_array().expect("historial");
    assert_eq!(messages.len(), 3, "historial completo: {messages:?}");
    assert_eq!(messages[0]["role"], serde_json::json!("user"));
    assert_eq!(
        messages[0]["content"],
        serde_json::json!("primera pregunta")
    );
    assert_eq!(messages[1]["role"], serde_json::json!("assistant"));
    assert_eq!(
        messages[1]["content"],
        serde_json::json!("primera respuesta")
    );
    assert_eq!(messages[2]["role"], serde_json::json!("user"));
    assert_eq!(
        messages[2]["content"],
        serde_json::json!("segunda pregunta")
    );

    // Higiene: el turno 2 se cierra también (ningún rastro de exclusión).
    runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-historial",
            &request_id_2,
            "msg-h2-a",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "segunda respuesta".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación del turno 2");
}

/// Variante completa del ayudante [`begin_turn`]: cada turno aporta su par de
/// mensajes (con el perfil con el que nace), su perfil de destino y su
/// petición (modelo + historial). Lo consume la prueba de integridad
/// multimodelo (T0.I6-A).
#[allow(clippy::too_many_arguments)]
fn begin_turn_with(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    conversation_id: &str,
    user_message_id: &str,
    user_content: &str,
    assistant_message_id: &str,
    assistant_profile_id: &str,
    destination_profile_id: &str,
    port: u16,
    request: ChatRequest,
    sink: Arc<dyn ChatEventSink>,
) -> String {
    let ack = runtime
        .gateway()
        .begin_turn(
            session,
            BeginTurnInput {
                conversation_id,
                user_message: NewMessageInputDto {
                    id: user_message_id.to_string(),
                    role: MessageRole::User,
                    content: user_content.to_string(),
                    reasoning_content: None,
                    status: None,
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: now_ms(),
                    ..Default::default()
                },
                assistant_message: NewMessageInputDto {
                    id: assistant_message_id.to_string(),
                    role: MessageRole::Assistant,
                    content: String::new(),
                    reasoning_content: None,
                    status: Some(MessageStatus::Streaming),
                    request_id: None,
                    profile_id: Some(assistant_profile_id.to_string()),
                    model_id: None,
                    created_at_ms: now_ms(),
                    ..Default::default()
                },
                port,
                generation: 0,
                profile_id: destination_profile_id,
                request,
                stream: true,
                sink,
            },
        )
        .expect("turno admitido bajo autoridad vigente");
    ack.request_id
}

#[test]
fn la_continuacion_multimodelo_conserva_identidad_metricas_e_historial() {
    // T0.I6-A — Integridad multimodelo (continuación tras cambiar de motor o
    // modelo dentro de una MISMA conversación): el turno nuevo se admite con
    // otro perfil de destino y otro modelo, y la base conserva la identidad
    // histórica de las respuestas anteriores SIN modificarlas. Verifica:
    // historial completo reenviado al nuevo modelo; identidad histórica de
    // las respuestas; perfil asociado a cada turno; métricas independientes
    // por turno; y ausencia de contaminación entre conversaciones.
    let (runtime, _manager, engine) = protected_runtime("multimodelo", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-mm");
    create_test_conversation(&runtime, &session, "conv-otra");

    // ── Turno 1 (conv-mm): perfil/modelo ANTIGUOS, métricas A. ──
    let (sink1, rx1) = collecting_sink();
    let request1 = test_request(vec![ChatMessage::new(
        ChatRole::User,
        "pregunta antigua".to_string(),
    )]);
    let request_id_1 = begin_turn_with(
        &runtime,
        &session,
        "conv-mm",
        "msg-mm1-u",
        "pregunta antigua",
        "msg-mm1-a",
        "perfil-antiguo",
        "perfil-antiguo",
        engine.port(),
        request1,
        sink1,
    );
    await_event(&rx1, is_terminal);
    runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-mm",
            &request_id_1,
            "msg-mm1-a",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "respuesta antigua".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None, // el COALESCE conserva el del nacimiento
                model_id: Some("modelo-antiguo".to_string()),
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: Some(StoredUsage {
                    prompt_tokens: 10,
                    completion_tokens: 20,
                    total_tokens: 30,
                }),
                timings: Some(StoredTimings {
                    prompt_ms: Some(1.0),
                    prompt_per_second: Some(2.0),
                    prompt_per_token_ms: Some(3.0),
                    predicted_ms: Some(4.0),
                    predicted_per_second: Some(5.0),
                    predicted_per_token_ms: Some(6.0),
                }),
            },
        )
        .expect("confirmación del turno 1");

    // Snapshot de la identidad histórica del turno 1 (la base es la verdad).
    let turn1_before = stored_message(&runtime, "conv-mm", "msg-mm1-a");

    // ── Turno en OTRA conversación (control de contaminación). ──
    let (sink_otra, rx_otra) = collecting_sink();
    let request_otra = test_request(vec![ChatMessage::new(
        ChatRole::User,
        "pregunta ajena".to_string(),
    )]);
    let request_id_otra = begin_turn_with(
        &runtime,
        &session,
        "conv-otra",
        "msg-otra-u",
        "pregunta ajena",
        "msg-otra-a",
        "perfil-ajeno",
        "perfil-ajeno",
        engine.port(),
        request_otra,
        sink_otra,
    );
    await_event(&rx_otra, is_terminal);
    runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-otra",
            &request_id_otra,
            "msg-otra-a",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "respuesta ajena".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: Some("modelo-ajeno".to_string()),
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación del turno ajeno");
    let otra_before = stored_message(&runtime, "conv-otra", "msg-otra-a");

    // ── Turno 2 (conv-mm): cambio de motor/modelo. El historial almacenado
    // (usuario, asistente, usuario) se reenvía COMPLETO al nuevo destino. ──
    let (sink2, rx2) = collecting_sink();
    let request2 = ChatRequest {
        model: "modelo-nuevo".to_string(),
        messages: vec![
            ChatMessage::new(ChatRole::User, "pregunta antigua".to_string()),
            ChatMessage::new(ChatRole::Assistant, "respuesta antigua".to_string()),
            ChatMessage::new(ChatRole::User, "pregunta nueva".to_string()),
        ],
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    let request_id_2 = begin_turn_with(
        &runtime,
        &session,
        "conv-mm",
        "msg-mm2-u",
        "pregunta nueva",
        "msg-mm2-a",
        "perfil-nuevo",
        "perfil-nuevo",
        engine.port(),
        request2,
        sink2,
    );
    await_event(&rx2, is_terminal);
    runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-mm",
            &request_id_2,
            "msg-mm2-a",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "respuesta nueva".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: Some("modelo-nuevo".to_string()),
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: Some(StoredUsage {
                    prompt_tokens: 30,
                    completion_tokens: 40,
                    total_tokens: 70,
                }),
                timings: Some(StoredTimings {
                    prompt_ms: Some(7.0),
                    prompt_per_second: Some(8.0),
                    prompt_per_token_ms: Some(9.0),
                    predicted_ms: Some(10.0),
                    predicted_per_second: Some(11.0),
                    predicted_per_token_ms: Some(12.0),
                }),
            },
        )
        .expect("confirmación del turno 2");

    // ── Verificaciones ──
    // (1) El motor recibió del NUEVO destino el historial completo en orden.
    let recorded = engine
        .last_chat_request()
        .expect("la petición de chat queda registrada");
    assert_eq!(recorded["model"], serde_json::json!("modelo-nuevo"));
    let messages = recorded["messages"].as_array().expect("historial");
    assert_eq!(messages.len(), 3, "historial completo: {messages:?}");
    assert_eq!(
        messages[0]["content"],
        serde_json::json!("pregunta antigua")
    );
    assert_eq!(
        messages[1]["content"],
        serde_json::json!("respuesta antigua")
    );
    assert_eq!(messages[2]["content"], serde_json::json!("pregunta nueva"));

    // (2) Identidad histórica INTACTA: el turno 1 no se modificó al cambiar
    // el motor/modelo activo (perfil, modelo, métricas, contenido y fecha).
    let turn1_after = stored_message(&runtime, "conv-mm", "msg-mm1-a");
    assert_eq!(turn1_before, turn1_after, "la respuesta antigua no se toca");
    assert_eq!(turn1_after.profile_id.as_deref(), Some("perfil-antiguo"));
    assert_eq!(turn1_after.model_id.as_deref(), Some("modelo-antiguo"));
    assert_eq!(
        turn1_after.usage,
        Some(StoredUsage {
            prompt_tokens: 10,
            completion_tokens: 20,
            total_tokens: 30,
        }),
        "métricas independientes del turno 1"
    );

    // (3) El turno 2 lleva SU perfil, SU modelo y SUS métricas (independientes
    // de las del turno 1) y su propio requestId rastreado.
    let turn2 = stored_message(&runtime, "conv-mm", "msg-mm2-a");
    assert_eq!(turn2.profile_id.as_deref(), Some("perfil-nuevo"));
    assert_eq!(turn2.model_id.as_deref(), Some("modelo-nuevo"));
    assert_eq!(
        turn2.usage,
        Some(StoredUsage {
            prompt_tokens: 30,
            completion_tokens: 40,
            total_tokens: 70,
        }),
        "métricas independientes del turno 2"
    );
    assert_ne!(request_id_1, request_id_2, "requestId por turno");
    assert_eq!(turn2.request_id.as_deref(), Some(request_id_2.as_str()));
    assert_eq!(
        turn1_after.request_id.as_deref(),
        Some(request_id_1.as_str())
    );

    // (4) Ausencia de contaminación: la otra conversación quedó INTACTA.
    let otra_after = stored_message(&runtime, "conv-otra", "msg-otra-a");
    assert_eq!(otra_before, otra_after, "conv-otra no se contamina");
    assert_eq!(otra_after.model_id.as_deref(), Some("modelo-ajeno"));
}

// ---------------------------------------------------------------------------
// Progreso incremental, cancelación y muerte del consumidor
// ---------------------------------------------------------------------------

#[test]
fn el_progreso_incremental_se_persista_antes_del_terminal() {
    // T0.I3.3-D sobre la ruta protegida (T0.I6): el progreso de un turno lo
    // persiste EXCLUSIVAMENTE el persister del backend bajo la autoridad
    // interna (ningún comando de progreso existe en esta superficie). Con el
    // escenario `stall` el motor emite dos fragmentos (contenido y
    // razonamiento separados) y se queda bloqueado: el progreso acumulado
    // queda REALMENTE almacenado ANTES del terminal, con el `requestId` que
    // el backend emitió al admitir. Tras cancelar y confirmar, el parcial se
    // conserva (la reconciliación no puede recuperar lo que nunca se
    // almacenó).
    let (runtime, _manager, engine) =
        protected_runtime("progreso-protegido", EngineScenario::Stall);
    await_startup_recovery(&runtime, "recuperación asentada");
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-progreso");

    let (sink, rx) = collecting_sink();
    let persister = TurnProgressPersister::new(
        sink,
        session.clone(),
        runtime.guarded().clone(),
        "msg-progreso-a".to_string(),
    );
    let wrapped: Arc<dyn ChatEventSink> = persister.clone();
    let request = test_request(vec![ChatMessage::new(
        ChatRole::User,
        "mensaje de prueba".to_string(),
    )]);
    let request_id = begin_turn(
        &runtime,
        &session,
        "conv-progreso",
        "msg-progreso-u",
        "msg-progreso-a",
        engine.port(),
        request,
        wrapped,
    );

    // (1) El motor emite dos fragmentos (contenido y razonamiento separados)
    //     y se queda bloqueado: el worker sigue vivo, AÚN no hay terminal.
    let (content, reasoning) = await_partial_deltas(&rx);
    assert_eq!(content, "Hola mundo");
    assert_eq!(reasoning, "esto es un  razonamiento ");

    // (2) Ambos están REALMENTE almacenados antes del terminal: el registro
    //     no terminal lleva el progreso acumulado y el `requestId` asociado
    //     por el backend.
    let record = await_stored_message(
        &runtime,
        "conv-progreso",
        "msg-progreso-a",
        "contenido y razonamiento parciales almacenados con el requestId",
        |record| {
            record.content == content
                && record.reasoning_content.as_deref() == Some(reasoning.as_str())
                && record.request_id.as_deref().is_some()
        },
    );
    assert!(record.request_id.as_deref() == Some(request_id.as_str()));

    // (3) CANCELACIÓN local (límite del contrato heredado, declarado): el
    //     terminal `cancelled` llega al consumidor.
    let cancel = runtime.cancel(&request_id).expect("cancelación");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    let terminal = await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Cancelled { .. })
    });
    assert!(
        matches!(
            terminal,
            InferenceEventDto::Cancelled { request_id: ref id, .. } if id == &request_id
        ),
        "el terminal del worker cancelado es `cancelled`: {terminal:?}"
    );

    // (4) CONFIRMACIÓN del terminal: el parcial conservado queda como el
    //     registro definitivo (el motor no confirmó la cancelación: el
    //     desenlace lo fija el backend en el momento de cancelar).
    let record = runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-progreso",
            &request_id,
            "msg-progreso-a",
            MessageFinishInputDto {
                status: MessageStatus::Cancelled,
                content: content.clone(),
                reasoning_content: Some(reasoning.clone()),
                request_id: None, // el gateway sella con el id rastreado
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación con el parcial conservado");
    assert_eq!(record.status, Some(MessageStatus::Cancelled));
    assert_eq!(record.content, content);
    assert_eq!(
        record.reasoning_content.as_deref(),
        Some(reasoning.as_str())
    );
    assert_eq!(record.request_id.as_deref(), Some(request_id.as_str()));
    // El persister no declaró ningún fallo de escritura (el progreso llegó a
    // la base sin rechazos).
    let stats = persister.stats();
    assert_eq!(stats.failures, 0, "sin fallos de escritura: {stats:?}");
    assert!(stats.writes >= 1, "el progreso se escribió: {stats:?}");
}

#[test]
fn la_muerte_del_consumidor_a_mitad_del_flujo_no_deja_el_worker_vivo() {
    // Desconexión del consumidor (T0.I6): si el frontend deja de escuchar a
    // mitad de la inferencia (el `Channel` por petición muere con su
    // contexto), el worker se desmonta solo y el manager compartido libera su
    // slot: sin procesos ni tareas huérfanas (la exclusión de admisión
    // refleja la verdad). El turno queda rastreado sin confirmar: la
    // recuperación de una ejecución posterior lo reconcilia (preservando lo
    // almacenado).
    let (runtime, manager, engine) = protected_runtime("consumidor-muerto", EngineScenario::Stream);
    await_startup_recovery(&runtime, "recuperación asentada");
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-descon");

    let (sink, rx) = collecting_sink();
    let request = test_request(vec![ChatMessage::new(
        ChatRole::User,
        "mensaje de prueba".to_string(),
    )]);
    let request_id = begin_turn(
        &runtime,
        &session,
        "conv-descon",
        "msg-descon-u",
        "msg-descon-a",
        engine.port(),
        request,
        sink,
    );
    // El worker ya está activo en el manager COMPARTIDO (evidencia de que la
    // admisión del gateway pasa por el único controlador de inferencias).
    assert_eq!(
        manager.state_snapshot().active_request_id.as_deref(),
        Some(request_id.as_str())
    );
    // El consumidor MUERE a mitad del flujo (el receptor se dropea): los
    // eventos siguientes se suprime (canal cerrado) y el worker termina su
    // desmontaje.
    drop(rx);

    // El desmontaje es observable: el slot activo del manager compartido se
    // libera (límite de seguridad: en el funcionamiento normal converge en
    // milisegundos —el escenario `stream` completa la respuesta—).
    let deadline = std::time::Instant::now() + SAFETY_TIMEOUT;
    while manager.state_snapshot().active_request_id.is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "el worker con receptor muerto no se desmontó"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // La evidencia del terminal real quedó registrada (desenlace del
    // escenario: el flujo completó; la entrega al consumidor murió).
    let snapshot = manager.state_snapshot();
    assert!(
        snapshot
            .terminal_outcomes
            .iter()
            .any(|record| record.request_id == request_id),
        "la evidencia del terminal quedó registrada: {snapshot:?}"
    );
}

#[test]
fn la_ruta_protegida_comparte_el_manager_de_inferencias() {
    // T0.I6 — Reutilización, no duplicación: la ruta protegida NO crea un
    // segundo gestor de inferencias. La admisión del gateway ocupa el ÚNICO
    // slot del manager COMPARTIDO de producción (una segunda admisión cruda
    // se rechaza con `inferenceActive`) y la cancelación protegida opera
    // sobre ESE mismo manager (el turno en vuelo se cancela a través de la
    // autoridad interna de la ruta).
    let (runtime, manager, engine) = protected_runtime("manager-compartido", EngineScenario::Stall);
    await_startup_recovery(&runtime, "recuperación asentada");
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-compartido");

    let (sink, rx) = collecting_sink();
    let request = test_request(vec![ChatMessage::new(
        ChatRole::User,
        "mensaje de prueba".to_string(),
    )]);
    let request_id = begin_turn(
        &runtime,
        &session,
        "conv-compartido",
        "msg-compartido-u",
        "msg-compartido-a",
        engine.port(),
        request,
        sink,
    );
    // Espera los fragmentos parciales (el worker queda realmente bloqueado en
    // la lectura del motor de pruebas: escenario `stall`).
    let (_content, _reasoning) = await_partial_deltas(&rx);

    // El slot activo del manager COMPARTIDO es el de la admisión del gateway:
    // un segundo controlador (admisión cruda, misma generación) se rechaza.
    assert_eq!(
        manager.state_snapshot().active_request_id.as_deref(),
        Some(request_id.as_str())
    );
    let raw = manager.start(
        engine.port(),
        0,
        TEST_PROFILE_ID,
        test_request(vec![ChatMessage::new(
            ChatRole::User,
            "admisión cruda".to_string(),
        )]),
        true,
        collecting_sink().0,
    );
    let raw_error = raw.unwrap_err();
    assert_eq!(raw_error.code, "inferenceActive");

    // La cancelación protegida (autoridad interna) cancela la admisión del
    // gateway a través del manager compartido.
    let cancel = runtime.cancel(&request_id).expect("cancelación");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    let terminal = await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Cancelled { .. })
    });
    assert!(matches!(terminal, InferenceEventDto::Cancelled { .. }));

    // Higiene: el turno se cierra (ningún rastro de exclusión al terminar).
    runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-compartido",
            &request_id,
            "msg-compartido-a",
            MessageFinishInputDto {
                status: MessageStatus::Cancelled,
                content: String::new(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación del turno cancelado");
}

// ---------------------------------------------------------------------------
// Recuperación de arranque de turnos interrumpidos (T0.I5 → T0.I6)
// ---------------------------------------------------------------------------

/// Fecha sembrada de los turnos de prueba de recuperación (entero fijo: las
/// pruebas verifican conservación EXACTA de fechas, no cercanía al reloj).
const RECUPERACION_FECHA_MS: i64 = 1_700_000_000_000;

/// Siembra una conversación con un turno NO terminal (lo que deja una
/// ejecución muerta a mitad de un turno): usuario + asistente `streaming` con
/// contenido, razonamiento, `requestId`, perfil, modelo, métricas parciales y
/// fecha fija. La base se abre/cierra directamente vía el store (la
/// exclusividad la libera al caer el store), de modo que el runtime bajo
/// prueba la abre como primer dueño. Devuelve la ruta de la base.
fn seed_non_terminal_turn(name: &str, conversation_id: &str) -> PathBuf {
    let db = test_db_path(name);
    let store = ConversationStore::open(&db).expect("la siembra abre la base");
    store
        .create_conversation(NewConversation {
            id: conversation_id.to_string(),
            title: "Turno interrumpido".to_string(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: RECUPERACION_FECHA_MS,
            updated_at_ms: RECUPERACION_FECHA_MS,
        })
        .expect("la siembra crea la conversación");
    store
        .append_message(
            conversation_id,
            NewMessage {
                id: format!("{conversation_id}-user"),
                role: MessageRole::User,
                content: "mensaje interrumpido".to_string(),
                reasoning_content: None,
                status: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                created_at_ms: RECUPERACION_FECHA_MS,
                ..Default::default()
            },
        )
        .expect("la siembra appendea el usuario");
    store
        .append_message(
            conversation_id,
            NewMessage {
                id: format!("{conversation_id}-assistant"),
                role: MessageRole::Assistant,
                content: "parcial persistido".to_string(),
                reasoning_content: Some("razón también persistida".to_string()),
                status: Some(MessageStatus::Streaming),
                request_id: Some("req-interrumpida".to_string()),
                profile_id: Some(TEST_PROFILE_ID.to_string()),
                model_id: Some("modelo-interrumpido".to_string()),
                created_at_ms: RECUPERACION_FECHA_MS + 1,
                ..Default::default()
            },
        )
        .expect("la siembra appendea el asistente no terminal");
    store
        .save_message_progress(
            &format!("{conversation_id}-assistant"),
            MessageProgress {
                content: None,
                reasoning_content: None,
                status: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                usage: Some(StoredUsage {
                    prompt_tokens: 7,
                    completion_tokens: 11,
                    total_tokens: 18,
                }),
                timings: None,
            },
        )
        .expect("la siembra guarda métricas parciales");
    db
}

#[test]
fn la_recuperacion_de_arranque_cierra_turnos_interrumpidos_preservando_los_datos() {
    // T0.I5/T0.I6 — La recuperación automática de arranque sobre la base de
    // PRODUCCIÓN: una ejecución nueva (runtime protegido sobre la base
    // sembrada) detecta al adquirir la autoridad los turnos NO terminales de
    // ejecuciones anteriores y los reconcilia AUTOMÁTICAMENTE con el desenlace
    // DECLARADO de ESTA ruta (`failed` + `interrupted` + el error que declara
    // la causa REAL). La interrupción es demostrable (exclusividad del
    // almacenamiento + ciclo de vida del backend aún virgen): no se mira el
    // `requestId` ni se infiere nada.
    //
    // La siembra deja: (1) un turno NO terminal con contenido, razonamiento,
    // `requestId`, perfil, modelo, métricas parciales y fecha fija; (2) un
    // mensaje asistente TERMINAL anterior en la MISMA conversación (no debe
    // tocarse); (3) una segunda conversación con su propio turno no terminal.
    let db = seed_non_terminal_turn("recuperacion-protegida", "conv-rec");
    {
        let store = ConversationStore::open(&db).expect("re-abre para el terminal");
        store
            .append_message(
                "conv-rec",
                NewMessage {
                    id: "conv-rec-terminal".to_string(),
                    role: MessageRole::Assistant,
                    content: "respuesta anterior completa".to_string(),
                    reasoning_content: None,
                    status: Some(MessageStatus::Streaming),
                    request_id: Some("req-anterior".to_string()),
                    profile_id: None,
                    model_id: None,
                    created_at_ms: RECUPERACION_FECHA_MS - 10,
                    ..Default::default()
                },
            )
            .expect("appendea el asistente terminal");
        store
            .finish_message(
                "conv-rec-terminal",
                crate::storage::types::MessageFinish {
                    status: MessageStatus::Completed,
                    content: "respuesta anterior completa".to_string(),
                    reasoning_content: None,
                    request_id: Some("req-anterior".to_string()),
                    profile_id: None,
                    model_id: None,
                    finish_reason: Some("stop".to_string()),
                    error: None,
                    usage: None,
                    timings: None,
                },
            )
            .expect("cierra el turno anterior como completed");
        store
            .create_conversation(NewConversation {
                id: "conv-rec-2".to_string(),
                title: "Segunda conversación".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: RECUPERACION_FECHA_MS + 50,
                updated_at_ms: RECUPERACION_FECHA_MS + 50,
            })
            .expect("crea la segunda conversación");
        store
            .append_message(
                "conv-rec-2",
                NewMessage {
                    id: "conv-rec-2-assistant".to_string(),
                    role: MessageRole::Assistant,
                    content: String::new(),
                    reasoning_content: None,
                    status: Some(MessageStatus::Submitting),
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: RECUPERACION_FECHA_MS + 51,
                    ..Default::default()
                },
            )
            .expect("appendea el no terminal de la segunda");
    }

    // Ejecución nueva: el runtime protegido abre la base (primera dueña: la
    // exclusividad la tomó al abrir) y adquiere la autoridad → la recuperación
    // se dispara.
    let manager = Arc::new(InferenceManager::new());
    let storage = Arc::new(StorageState::open(&db));
    let runtime =
        ProtectedWorkspace::new(true, Arc::clone(&manager), Arc::clone(&storage), db.clone());
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    use crate::turns::recovery::RecoveryPhase;
    assert_eq!(snapshot.phase, RecoveryPhase::Done);
    // Los dos turnos no terminales (uno por conversación) fueron procesados.
    assert_eq!(snapshot.reconciled_count, 2);
    assert!(snapshot.error.is_none());
    // El estado declarado de la ruta lo publica tal cual.
    let status = runtime.status();
    assert_eq!(status.startup_recovery.state, "done");
    assert_eq!(status.startup_recovery.reconciled_count, 2);

    // El turno interrumpido quedó cerrado con el desenlace DECLARADO de ESTA
    // ruta…
    let recovered = stored_message(&runtime, "conv-rec", "conv-rec-assistant");
    assert_eq!(recovered.status, Some(MessageStatus::Failed));
    assert_eq!(
        recovered.finish_reason.as_deref(),
        Some(super::RECOVERY_FINISH_REASON)
    );
    let error = recovered.error.expect("el error declarado");
    assert_eq!(error.code, super::RECOVERY_ERROR_CODE);
    assert_eq!(error.message, super::RECOVERY_ERROR_MESSAGE);
    // …y conserva EXACTAMENTE identificadores, contenido, razonamiento,
    // `requestId`, modelo, perfil, métricas y fecha original.
    assert_eq!(recovered.id, "conv-rec-assistant");
    assert_eq!(recovered.conversation_id, "conv-rec");
    assert_eq!(recovered.content, "parcial persistido");
    assert_eq!(
        recovered.reasoning_content.as_deref(),
        Some("razón también persistida")
    );
    assert_eq!(recovered.request_id.as_deref(), Some("req-interrumpida"));
    assert_eq!(recovered.profile_id.as_deref(), Some(TEST_PROFILE_ID));
    assert_eq!(recovered.model_id.as_deref(), Some("modelo-interrumpido"));
    let usage = recovered
        .usage
        .expect("las métricas parciales se conservan");
    assert_eq!(
        (
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.total_tokens
        ),
        (7, 11, 18)
    );
    assert_eq!(recovered.created_at_ms, RECUPERACION_FECHA_MS + 1);

    // Secuencia de mensajes preservada SIN duplicación: usuario(1), asistente
    // interrumpido(2), asistente terminal(3).
    let conversation = runtime
        .storage()
        .conversation_get("conv-rec")
        .expect("lectura")
        .expect("la conversación existe");
    let seqs: Vec<i64> = conversation.messages.iter().map(|m| m.seq).collect();
    assert_eq!(seqs, vec![1, 2, 3], "sin duplicación ni reordenación");

    // El mensaje asistente TERMINAL anterior NO se tocó (ni estado, ni
    // contenido, ni error).
    let terminal = conversation
        .messages
        .iter()
        .find(|m| m.id == "conv-rec-terminal")
        .expect("el terminal sigue existe");
    assert_eq!(terminal.status, Some(MessageStatus::Completed));
    assert_eq!(terminal.content, "respuesta anterior completa");
    assert!(terminal.error.is_none());

    // La segunda conversación también fue recuperada (su turno no terminal).
    let recovered2 = stored_message(&runtime, "conv-rec-2", "conv-rec-2-assistant");
    assert_eq!(recovered2.status, Some(MessageStatus::Failed));
    assert_eq!(
        recovered2.finish_reason.as_deref(),
        Some(super::RECOVERY_FINISH_REASON)
    );
}

#[test]
fn la_linealizacion_rechaza_mientras_la_recuperacion_no_se_ha_asentado() {
    // T0.I5-A/T0.I6: el punto de linearización (`wait_if_settled`) espera el
    // desenlace publicado de la recuperación de arranque. Mientras la
    // recuperación siga `pending` (aún no disparada) o `running` (en curso)
    // una operación que la usa se bloquea; con un límite EXPLÍCITO corto
    // sobre esos estados, el vencimiento se RECHAZA con el código estable
    // `recoveryPending` (la operación NO se ejecuta: nunca se permite una
    // operación incompatible sobre una base no reconciliada). Las fases se
    // fijan con el sello exclusivo de pruebas (`set_phase_for_test`): la
    // recuperación real avanza sola y estas fases son sosteneduras
    // deterministas.
    use crate::turns::recovery::{RECOVERY_WAIT_REJECTION_CODE, RecoveryPhase};
    // Runtime INACTIVO: la recuperación no se dispara (no hay autoridad), así
    // que la fase la fija la prueba de forma determinista.
    let db = test_db_path("linealizacion");
    let runtime = ProtectedWorkspace::new(
        false,
        Arc::new(InferenceManager::new()),
        Arc::new(StorageState::open(&db)),
        db,
    );
    let recovery = runtime.startup_recovery();

    // Fase `pending` (no disparada): con límite corto, el vencimiento rechaza.
    recovery.set_phase_for_test(RecoveryPhase::Pending);
    let error = recovery.wait_within(Duration::from_millis(10)).unwrap_err();
    assert_eq!(error.code, RECOVERY_WAIT_REJECTION_CODE);

    // Fase `running` (en curso): tampoco está asentada; el vencimiento
    // rechaza igual.
    recovery.set_phase_for_test(RecoveryPhase::Running);
    let error = recovery.wait_within(Duration::from_millis(10)).unwrap_err();
    assert_eq!(error.code, RECOVERY_WAIT_REJECTION_CODE);

    // Desenlace publicado (`done`): asentada, la espera NO rechaza (la
    // operación puede continuar).
    recovery.set_phase_for_test(RecoveryPhase::Done);
    recovery
        .wait_within(Duration::from_millis(10))
        .expect("desenlace publicado: asentada");
    // Desenlace publicado (`failed`): también asentada (el rechazo de la
    // recuperación se declara en el estado; la operación puede continuar).
    recovery.set_phase_for_test(RecoveryPhase::Failed);
    recovery
        .wait_within(Duration::from_millis(10))
        .expect("desenlace publicado: asentada");
}

/// Lo que se guarda con cada respuesta: cuántos mensajes de su rama ya no leyó
/// el modelo, según lo que se envió de verdad (T8, fase 1c).
#[test]
fn cuantos_mensajes_no_leyo_sale_de_lo_que_se_envio() {
    use crate::engines::context_window::ContextReport;
    let storage = StorageState::open(&test_db_path("no-leidos"));
    let create = serde_json::json!({
        "id": "c", "title": "T", "createdAtMs": 1, "updatedAtMs": 1
    });
    storage
        .conversation_create(serde_json::from_value(create).unwrap())
        .unwrap();
    for id in ["p1", "p2", "p3"] {
        let message = serde_json::json!({
            "id": id, "role": "user", "content": "x", "createdAtMs": 1
        });
        storage
            .message_append("c", serde_json::from_value(message).unwrap())
            .unwrap();
    }
    let report = |omitted: usize, first: Option<&str>| ContextReport {
        omitted,
        first_read_id: first.map(str::to_string),
        input_tokens: 1,
        context_tokens: 2,
        exact: true,
    };
    let unread = |context: &ContextReport| super::ipc::unread_messages(&storage, context);
    assert_eq!(unread(&report(0, None)), Some(0));
    assert_eq!(unread(&report(2, Some("p3"))), Some(2));
    // Si no se puede saber, no se inventa.
    assert_eq!(unread(&report(2, None)), None);
    assert_eq!(unread(&report(2, Some("no-existe"))), None);
}

/// Lo que ForJalAI le explica al modelo va en español. Si no le explica nada, no se toca el turno:
/// ni con instrucciones que ha escrito el usuario (decisión 201).
#[test]
fn el_idioma_se_nombra_solo_si_forjalai_ha_explicado_algo() {
    use crate::engines::chat::ChatRole;
    use crate::engines::chat_ipc::ChatMessageInputDto;
    let turn = |system: &str, question: &str, own: Option<&str>| {
        let message = |role, content: &str| ChatMessageInputDto {
            id: None,
            role,
            content: content.to_string(),
            attached: String::new(),
            pictures: Vec::new(),
        };
        let mut messages = vec![
            message(ChatRole::System, system),
            message(ChatRole::User, question),
        ];
        super::ipc::with_language(&mut messages, own);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].content, question, "la pregunta no se toca");
        messages.swap_remove(0).content
    };
    let (asked, preguntado) = ("Who pays for the electricity?", "¿Quién paga la luz?");
    let explained = turn("Lees archivos.", asked, None);
    assert!(explained.starts_with("Lees archivos.\n\nThe question is in English"));
    let with_own = turn("Lees archivos.\n\nSé breve.", asked, Some("Sé breve."));
    assert!(with_own.starts_with("Lees archivos.\n\nSé breve.\n\nThe question is in English"));
    assert_eq!(turn("Sé breve.", asked, Some("Sé breve.")), "Sé breve.");
    assert_eq!(turn("Lees archivos.", preguntado, None), "Lees archivos.");
}
