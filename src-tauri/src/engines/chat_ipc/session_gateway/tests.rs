//! Pruebas de la capa de coordinación integrada (T0.I3.2-C).
//!
//! Convenciones (heredadas de `chat_ipc/tests.rs`, `reconciliation/tests.rs`,
//! `authority/tests.rs` y `storage/guarded_tests.rs`):
//!
//! - **Deterministas**: la concurrencia se coordina con `Barrier` y canales
//!   (`mpsc`), nunca con sleeps ni relojes. Las esperas usan `recv_timeout`
//!   como límite de seguridad, no como mecanismo de sincronización.
//! - **Sin motores reales**: los servidores HTTP son los efímeros de
//!   `http::test_server`. Los estados de inferencia que conviene fijar sin
//!   carreras se siembran como entradas sintéticas **en las estructuras
//!   reales** del manager (mismo patrón que `reconciliation/tests.rs`).
//! - **SQLite real**: todas las pruebas usan bases temporales aisladas
//!   (jamás la de la aplicación) y comprueban los efectos con instantáneas
//!   completas.
//! - **Fail-closed observable**: cada rechazo se comprueba por su variante y
//!   su código estable, y por la ausencia de efectos sobre la base y sobre la
//!   admisión donde el flujo lo declara.
//! - Ejecutar con `--test-threads=1` (convención del proyecto).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::authority::{AuthorityError, SessionAuthority, SessionId};
use crate::engines::chat::{ChatHttpClient, ChatMessage, ChatRequest, ChatRole};
use crate::engines::http::test_server::{chunked_response, spawn_chunked};
use crate::storage::guarded::GuardedMutationError;
use crate::storage::ipc::{
    FollowsDto, MessageFinishInputDto, NewConversationInputDto, NewMessageInputDto,
};
use crate::storage::{
    ConversationSummary, ConversationWithMessages, DB_FILE_NAME, MessageRecord, MessageRole,
    MessageStatus, StorageState, StoredError,
};

use super::super::{
    ActiveEntry, ChatCancelOutcome, ChatEventSink, ChatIpcError, ChatSendAck, FinishedEntry,
    InferenceEventDto, InferenceManager, RequestEmitter, SinkClosed, TerminalOutcome,
};
use super::{
    BeginTurnInput, ReconcileInput, RecoveredFinish, SessionGatewayError, SessionMutationGateway,
    TrackedTurn,
};

/// Límite de seguridad para las esperas por canal (mismo contrato que en
/// `reconciliation/tests.rs`): en el funcionamiento normal nunca se dispara;
/// solo se alcanza ante una regresión, con lo que la prueba falla de forma
/// llamativa en lugar de bloquearse indefinidamente.
const SAFETY_TIMEOUT: Duration = Duration::from_secs(8);

// ---------------------------------------------------------------------------
// Ayudantes de inferencia (mismo patrón que `reconciliation/tests.rs`)
// ---------------------------------------------------------------------------

/// Sink de prueba sobre canal. El receptor se dropea junto a la prueba: un
/// envío posterior falla y el emisor deja de emitir (sin pánico).
struct ChannelSink {
    tx: mpsc::Sender<InferenceEventDto>,
}

impl ChannelSink {
    fn paired() -> (Arc<Self>, mpsc::Receiver<InferenceEventDto>) {
        let (tx, rx) = mpsc::channel();
        (Arc::new(Self { tx }), rx)
    }
}

impl ChatEventSink for ChannelSink {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        self.tx.send(event.clone()).map_err(|_| SinkClosed)
    }
}

/// Cliente con tiempos cortos y lecturas generosas (idéntico al de
/// `reconciliation/tests.rs`).
fn stream_client() -> ChatHttpClient {
    ChatHttpClient::with_stream_timeouts(Duration::from_millis(400), Duration::from_secs(30))
}

fn manager() -> Arc<InferenceManager> {
    Arc::new(InferenceManager::with_client(stream_client()))
}

const TEST_MODEL: &str = "Qwen3.8-Flash-Next UD-IQ2_XS";

fn request(prompt: &str) -> ChatRequest {
    ChatRequest {
        model: TEST_MODEL.to_string(),
        messages: vec![ChatMessage::new(ChatRole::User, prompt.to_string())],
        temperature: None,
        max_tokens: None,
        thinking: None,
    }
}

/// Un evento SSE (`data: <json>\n\n`) como fragmento de red.
fn sse(data: &str) -> Vec<u8> {
    format!("data: {data}\n\n").into_bytes()
}

fn delta_chunk(text: &str) -> String {
    format!(
        r#"{{"id":"chat-1","model":"m-test","choices":[{{"index":0,"delta":{{"content":"{text}"}}}}]}}"#
    )
}

/// Servidor que emite un primer delta y luego deja la lectura bloqueada
/// `bloqueo`: el slot activo queda ocupado de forma determinista (el cliente
/// está a mitad de generación y no puede terminar solo).
fn spawn_stalled_sse(bloqueo: Duration) -> u16 {
    spawn_chunked(
        chunked_response("200 OK", "text/event-stream"),
        vec![sse(&delta_chunk("Primera")), sse(&delta_chunk("Segunda"))],
        vec![Duration::ZERO, bloqueo],
        true,
    )
}

/// Recibe el próximo evento con tiempo límite; falla si no llega.
fn recv(rx: &mpsc::Receiver<InferenceEventDto>) -> InferenceEventDto {
    rx.recv_timeout(SAFETY_TIMEOUT)
        .expect("debería llegar un evento")
}

/// Siembra una entrada activa sintética **en el estado real** del manager
/// (la misma estructura que usa producción): la prueba controla exactamente
/// qué estado lee la coordinación sin carreras de HTTP.
fn sembrar_activa(manager: &Arc<InferenceManager>, request_id: &str) -> Arc<RequestEmitter> {
    let (sink, _rx) = ChannelSink::paired();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let emitter = Arc::new(RequestEmitter::new(request_id.to_string(), dyn_sink));
    let entry = ActiveEntry {
        generation: 1,
        cancel: Arc::new(AtomicBool::new(false)),
        task: Mutex::new(None),
        consumed: AtomicBool::new(false),
        emitter: Arc::clone(&emitter),
    };
    let mut guard = manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.active = Some(entry);
    drop(guard);
    emitter
}

/// Retira la entrada activa sembrada (limpieza determinista entre pasos de
/// una misma prueba: nada de esperar a que una inferencia sintética muera).
fn limpiar_activa(manager: &Arc<InferenceManager>) {
    manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .active = None;
}

/// Siembra una petición ya terminada en la ventana de finalizados: es la
/// huella que deja un cierre legítimo (`finish()` del guard del worker) una
/// vez que la inferencia ha salido de la lista activa.
fn sembrar_terminada(manager: &Arc<InferenceManager>, request_id: &str) {
    manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .finished
        .push_back((
            request_id.to_string(),
            FinishedEntry {
                finished_at: Instant::now(),
            },
        ));
}

/// Siembra una escritura terminal SIN confirmar de un turno persistido en la
/// lista real del manager (T0.I3.2-C): es la huella que deja la admisión de
/// un turno del gateway desde que se reserva hasta que la confirmación
/// verificada la olvida. Ni el tiempo ni un cancel tardío la retiran.
fn sembrar_unconfirmed(manager: &Arc<InferenceManager>, request_id: &str) {
    manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .unconfirmed
        .push_back(request_id.to_string());
}

// ---------------------------------------------------------------------------
// Ayudantes de SQLite (base temporal aislada; patrón de `guarded_tests.rs`)
// ---------------------------------------------------------------------------

static DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Directorio temporal con limpieza robusta en Windows (mismo patrón que
/// `reconciliation/tests.rs`: los ficheros `-wal`/`-shm` pueden seguir
/// retenidos al cerrar).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = loop {
            let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = std::env::temp_dir()
                .join("lawa-session-gateway-tests")
                .join(format!(
                    "lawa-session-gateway-{tag}-{}-{n}",
                    std::process::id()
                ));
            // `create_dir` falla si ya existe: Windows reutiliza los números de
            // proceso y una carpeta que dejó otra ejecución traería sus datos.
            let parent = candidate.parent().expect("tiene carpeta padre");
            std::fs::create_dir_all(parent).expect("crear la carpeta padre");
            if std::fs::create_dir(&candidate).is_ok() {
                break candidate;
            }
        };
        Self { path }
    }

    fn db_path(&self) -> PathBuf {
        self.path.join(DB_FILE_NAME)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..12 {
            if std::fs::remove_dir_all(&self.path).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
}

/// Instantánea completa de la base (lecturas directas, sin guarda) para
/// comprobar «cero efectos» de todo rechazo de coordinación.
fn instantanea(
    state: &StorageState,
) -> (
    Vec<ConversationSummary>,
    Vec<Option<ConversationWithMessages>>,
) {
    let list = state.conversations_list().expect("listado");
    let completos = list
        .iter()
        .map(|s| state.conversation_get(&s.id).expect("lectura"))
        .collect();
    (list, completos)
}

/// Fixture completa: base temporal, autoridad adquirida, manager de
/// inferencias y gateway construido con los tres componentes compartidos.
struct Fixture {
    #[allow(dead_code)]
    dir: TempDir,
    #[allow(dead_code)]
    authority: Arc<SessionAuthority>,
    session: SessionId,
    manager: Arc<InferenceManager>,
    storage: Arc<StorageState>,
    gateway: Arc<SessionMutationGateway>,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        let authority = Arc::new(SessionAuthority::new());
        let session = authority
            .acquire()
            .expect("la autoridad recién creada debe conceder la sesión");
        let manager = manager();
        let storage = Arc::new(StorageState::open(&dir.db_path()));
        let gateway = Arc::new(SessionMutationGateway::new(
            Arc::clone(&authority),
            Arc::clone(&manager),
            Arc::clone(&storage),
        ));
        Self {
            dir,
            authority,
            session,
            manager,
            storage,
            gateway,
        }
    }

    fn seed_conversacion(&self, id: &str) {
        self.storage
            .conversation_create(NewConversationInputDto {
                id: id.to_string(),
                title: "Conversación de prueba".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: 1000,
                updated_at_ms: 1000,
            })
            .expect("siembra de conversación");
    }

    fn seed_mensaje(
        &self,
        conversation_id: &str,
        id: &str,
        role: MessageRole,
        status: Option<MessageStatus>,
        request_id: Option<&str>,
    ) {
        self.storage
            .message_append(
                conversation_id,
                NewMessageInputDto {
                    id: id.to_string(),
                    role,
                    content: "contenido sembrado".to_string(),
                    reasoning_content: None,
                    status,
                    request_id: request_id.map(|r| r.to_string()),
                    profile_id: None,
                    model_id: None,
                    created_at_ms: 1001,
                    ..Default::default()
                },
            )
            .expect("siembra de mensaje");
    }

    /// Mensajes de la conversación en orden (`seq` ascendente).
    fn mensajes(&self, conversation_id: &str) -> Vec<MessageRecord> {
        self.storage
            .conversation_get(conversation_id)
            .expect("lectura")
            .expect("la conversación sembrada existe")
            .messages
    }
}

// ---------------------------------------------------------------------------
// Constructores de entradas del gateway
// ---------------------------------------------------------------------------

fn user_msg(id: &str, content: &str, ts: i64) -> NewMessageInputDto {
    NewMessageInputDto {
        id: id.to_string(),
        role: MessageRole::User,
        content: content.to_string(),
        reasoning_content: None,
        // Contrato del store: el usuario ausenta `status`.
        status: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms: ts,
        ..Default::default()
    }
}

fn assistant_msg(id: &str, ts: i64) -> NewMessageInputDto {
    NewMessageInputDto {
        id: id.to_string(),
        role: MessageRole::Assistant,
        content: "generando".to_string(),
        reasoning_content: None,
        // Contrato del store: el asistente nace con estado NO terminal.
        status: Some(MessageStatus::Streaming),
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms: ts,
        ..Default::default()
    }
}

fn finish_dto(
    status: MessageStatus,
    content: &str,
    request_id: Option<&str>,
) -> MessageFinishInputDto {
    MessageFinishInputDto {
        status,
        content: content.to_string(),
        reasoning_content: None,
        request_id: request_id.map(|r| r.to_string()),
        profile_id: None,
        model_id: None,
        finish_reason: None,
        error: None,
        usage: None,
        timings: None,
    }
}

/// Cierre terminal con error declarado (el terminal honesto de una
/// reconciliación o de una compensación llevan su código de cierre).
fn finish_dto_con_error(
    status: MessageStatus,
    content: &str,
    error_code: &str,
) -> MessageFinishInputDto {
    MessageFinishInputDto {
        status,
        content: content.to_string(),
        reasoning_content: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        finish_reason: None,
        error: Some(StoredError {
            code: error_code.to_string(),
            message: format!("cierre de prueba: {error_code}"),
        }),
        usage: None,
        timings: None,
    }
}

fn turn_input<'a>(
    conversation_id: &'a str,
    user: NewMessageInputDto,
    assistant: NewMessageInputDto,
    port: u16,
    prompt: &str,
    sink: Arc<dyn ChatEventSink>,
) -> BeginTurnInput<'a> {
    BeginTurnInput {
        conversation_id,
        user_message: user,
        assistant_message: assistant,
        port,
        generation: 1,
        profile_id: "perfil-1",
        request: request(prompt),
        stream: true,
        sink,
    }
}

fn reconcile_input<'a>(
    conversation_id: &'a str,
    message_id: &'a str,
    interrupted_request_id: Option<&'a str>,
    finish: RecoveredFinish,
) -> ReconcileInput<'a> {
    ReconcileInput {
        conversation_id,
        message_id,
        interrupted_request_id,
        finish,
    }
}

/// Cierre de recuperación honesto (espejo del `recoveredFinish` del
/// frontend: sólo el desenlace declarado —estado, motivo de fin y error—;
/// el contenido, el razonamiento y las métricas se preservan del registro
/// almacenado, defecto 5 de I3.2-C).
fn recovered_finish(status: MessageStatus) -> RecoveredFinish {
    RecoveredFinish {
        status,
        finish_reason: None,
        error: None,
    }
}

/// Siembra un par rastreado por el backend: la huella que `begin_turn`
/// registra al confirmar la admisión (defecto 4 de I3.2-C). Sólo el par
/// rastreado puede confirmar su escritura terminal.
fn sembrar_rastreo(
    gateway: &SessionMutationGateway,
    request_id: &str,
    conversation_id: &str,
    message_id: &str,
) {
    gateway
        .tracked
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(
            request_id.to_string(),
            TrackedTurn {
                conversation_id: conversation_id.to_string(),
                assistant_message_id: message_id.to_string(),
                busy: false,
            },
        );
}

/// Siembra la evidencia positiva del terminal REAL de una petición
/// rastreada (T0.I3.2-E): en producción la consolida el desmontaje del
/// worker (`finish()`) o el reemplazo por cambio de generación; aquí se
/// siembra directamente en la estructura real del manager (mismo convenio
/// de siembra sintética que `sembrar_activa`/`sembrar_terminada`) para que
/// la prueba controle exactamente qué evidencia lee la coordinación sin
/// carreras de HTTP.
fn sembrar_evidencia(manager: &Arc<InferenceManager>, request_id: &str, outcome: TerminalOutcome) {
    manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .terminal_outcomes
        .insert(request_id.to_string(), outcome);
}

// ---------------------------------------------------------------------------
// begin_turn: reservar antes de persistir y admitir bajo la misma autoridad
// ---------------------------------------------------------------------------

#[test]
fn begin_turn_persiste_el_turno_y_admite_la_inferencia() {
    let fx = Fixture::new("feliz");
    fx.seed_conversacion("conv-1");
    let port = spawn_stalled_sse(Duration::from_secs(6));

    // 1) Turno admitido: reserva + persistición + confirmación como un solo
    // circuito bajo la autoridad.
    let (sink, rx) = ChannelSink::paired();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let ack = fx
        .gateway
        .begin_turn(
            &fx.session,
            turn_input(
                "conv-1",
                user_msg("msg-u1", "hola", 1),
                assistant_msg("msg-a1", 2),
                port,
                "hola",
                dyn_sink,
            ),
        )
        .expect("el turno persistido se admite");
    assert_eq!(ack.request_id, "inf-1");

    // El `started` se emite al confirmar la admisión: para entonces el turno
    // ya existe en SQLite y la autoridad sigue vigente (el frontend nunca ve
    // un turno no persistido).
    assert!(matches!(recv(&rx), InferenceEventDto::Started { .. }));

    let mensajes = fx.mensajes("conv-1");
    assert_eq!(mensajes.len(), 2);
    assert_eq!(mensajes[0].role, MessageRole::User);
    assert_eq!(mensajes[0].status, None);
    assert_eq!(mensajes[1].role, MessageRole::Assistant);
    assert_eq!(mensajes[1].status, Some(MessageStatus::Streaming));

    // 2) Segunda admisión en la misma generación: la RESERVA rechaza
    // (`inferenceActive`) ANTES de escribir nada (defecto 2 de I3.2-C: la
    // reserva es previa, así que cero filas que compensar).
    let (sink2, _rx2) = ChannelSink::paired();
    let dyn_sink2: Arc<dyn ChatEventSink> = sink2;
    let error = fx
        .gateway
        .begin_turn(
            &fx.session,
            turn_input(
                "conv-1",
                user_msg("msg-u2", "otra", 3),
                assistant_msg("msg-a2", 4),
                port,
                "otra",
                dyn_sink2,
            ),
        )
        .expect_err("la inferencia activa bloquea la segunda admisión");
    match &error {
        SessionGatewayError::AdmissionRejected { admission } => {
            assert_eq!(admission.code, "inferenceActive");
        }
        other => panic!("se esperaba rechazo previo a la escritura: {other:?}"),
    }
    assert_eq!(error.code(), "inferenceActive");

    // El turno rechazado NO dejó filas (la reserva previa lo impidió) y el
    // turno admitido primero no se toca.
    let mensajes = fx.mensajes("conv-1");
    assert_eq!(mensajes.len(), 2);
    assert_eq!(mensajes[1].status, Some(MessageStatus::Streaming));

    fx.manager.cancel(&ack.request_id).expect("limpieza");
}

#[test]
fn rechazo_de_autoridad_cero_efectos_sobre_base_y_admision() {
    // Un servidor real de sobra: si el rechazo de autoridad no corta el
    // circuito, la admisión llegaría a él y la prueba fallaría de forma
    // llamativa.
    let port = spawn_stalled_sse(Duration::from_secs(6));

    // A) Sesión de OTRA autoridad: la del gateway no la reconoce.
    let fx = Fixture::new("autoridad-ajena");
    fx.seed_conversacion("conv-1");
    let otra = SessionAuthority::new();
    let ajena = otra.acquire().expect("adquisición ajena");
    let antes = instantanea(&fx.storage);
    let (sink, rx) = ChannelSink::paired();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let error = fx
        .gateway
        .begin_turn(
            &ajena,
            turn_input(
                "conv-1",
                user_msg("msg-u1", "hola", 1),
                assistant_msg("msg-a1", 2),
                port,
                "hola",
                dyn_sink,
            ),
        )
        .expect_err("una sesión ajena no admite nada");
    assert!(matches!(
        &error,
        SessionGatewayError::Authority(AuthorityError::NotOwner)
    ));
    assert_eq!(error.code(), "notOwner");
    // Cero efectos sobre la base y sobre la admisión.
    assert_eq!(instantanea(&fx.storage), antes);
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "un rechazo de autoridad no emite nada"
    );
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("cero efectos sobre la admisión");
    drop(reserva);

    // B) Autoridad propia revocada: estado terminal, también cero efectos.
    let fx2 = Fixture::new("autoridad-revocada");
    fx2.seed_conversacion("conv-1");
    fx2.authority
        .revoke(&fx2.session)
        .expect("revocación del propietario");
    let antes2 = instantanea(&fx2.storage);
    let (sink2, _rx2) = ChannelSink::paired();
    let dyn_sink2: Arc<dyn ChatEventSink> = sink2;
    let error2 = fx2
        .gateway
        .begin_turn(
            &fx2.session,
            turn_input(
                "conv-1",
                user_msg("msg-u1", "hola", 1),
                assistant_msg("msg-a1", 2),
                port,
                "hola",
                dyn_sink2,
            ),
        )
        .expect_err("una autoridad revocada no admite nada");
    assert!(matches!(
        &error2,
        SessionGatewayError::Authority(AuthorityError::NotOwner)
    ));
    assert_eq!(instantanea(&fx2.storage), antes2);

    // C) Autoridad invalidada: la condición terminal precede a la
    // comprobación de propietario (aunque la sesión fuera la vigente).
    // Defecto 1 de I3.2-C (espejo observable): el circuito completo
    // (reserva → persistir → confirmar) corre bajo UNA sola toma de
    // bloqueo de la autoridad, así que una autoridad invalidada no deja
    // NI UNA huella sobre la admisión: ni reserva pendiente, ni escritura
    // terminal esperada, ni inferencia activa.
    let fx3 = Fixture::new("autoridad-invalidada");
    fx3.seed_conversacion("conv-1");
    fx3.authority.invalidate().expect("invalidación");
    let antes3 = instantanea(&fx3.storage);
    let (sink3, _rx3) = ChannelSink::paired();
    let dyn_sink3: Arc<dyn ChatEventSink> = sink3;
    let error3 = fx3
        .gateway
        .begin_turn(
            &fx3.session,
            turn_input(
                "conv-1",
                user_msg("msg-u1", "hola", 1),
                assistant_msg("msg-a1", 2),
                port,
                "hola",
                dyn_sink3,
            ),
        )
        .expect_err("una autoridad invalidada no admite nada");
    assert!(matches!(
        &error3,
        SessionGatewayError::Authority(AuthorityError::AuthorityInvalidated)
    ));
    assert_eq!(error3.code(), "authorityInvalidated");
    assert_eq!(instantanea(&fx3.storage), antes3);
    // Cero huellas sobre la admisión: el circuito ni siquiera se ejecutó.
    let estado3 = fx3
        .manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(estado3.active.is_none(), "sin inferencia admitida");
    assert!(
        estado3.pending_admission.is_none(),
        "sin reserva de admisión pendiente"
    );
    assert!(
        estado3.unconfirmed.is_empty(),
        "sin escrituras terminales esperadas"
    );
    drop(estado3);
}

#[test]
fn reserva_vigente_rechaza_el_turno_sin_escribir_nada() {
    let fx = Fixture::new("reserva");
    fx.seed_conversacion("conv-1");
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("estado claro: la reserva debe concederse");

    // La admisión rechaza durante la reserva ANTES de escribir nada
    // (defecto 2 de I3.2-C, resuelto): la reserva de admisión es previa y
    // atómica, así que un rechazo no deja ni una fila que compensar.
    let (sink, rx) = ChannelSink::paired();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let error = fx
        .gateway
        .begin_turn(
            &fx.session,
            turn_input(
                "conv-1",
                user_msg("msg-u1", "hola", 1),
                assistant_msg("msg-a1", 2),
                port,
                "hola",
                dyn_sink,
            ),
        )
        .expect_err("una reserva vigente bloquea la admisión");
    match &error {
        SessionGatewayError::AdmissionRejected { admission } => {
            assert_eq!(admission.code, "reconciliationPending");
        }
        other => panic!("se esperaba rechazo previo a la escritura: {other:?}"),
    }
    // Una petición rechazada no emite ningún evento.
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "una admisión rechazada no emite nada"
    );
    // Cero filas: la conversación sigue como estaba.
    assert_eq!(fx.mensajes("conv-1").len(), 0);

    // Tras liberar la reserva, la admisión vuelve (nuevos ids de mensaje).
    drop(reserva);
    let (sink2, _rx2) = ChannelSink::paired();
    let dyn_sink2: Arc<dyn ChatEventSink> = sink2;
    let ack = fx
        .gateway
        .begin_turn(
            &fx.session,
            turn_input(
                "conv-1",
                user_msg("msg-u2", "otra", 3),
                assistant_msg("msg-a2", 4),
                port,
                "otra",
                dyn_sink2,
            ),
        )
        .expect("tras liberar la admisión vuelve");
    let mensajes = fx.mensajes("conv-1");
    assert_eq!(mensajes.len(), 2);
    assert_eq!(mensajes[1].status, Some(MessageStatus::Streaming));

    fx.manager.cancel(&ack.request_id).expect("limpieza");
}

// ---------------------------------------------------------------------------
// Compensación: tolerancia de conflicto terminal y declaración honesta
// ---------------------------------------------------------------------------

#[test]
fn compensacion_tolera_el_conflicto_terminal_de_otro_escritor_autorizado() {
    // Carrera declarada en la cabecera: entre la persistición y la
    // compensación de `begin_turn` (circuito síncrono), otro escritor
    // autorizado —una reconciliación bajo reserva— cierra el mensaje. La
    // compensación encuentra `terminalConflict` y NO debe declarar un
    // estado no compensado falso: el objetivo (ningún placeholder
    // colgando) se cumplió. El paso compensatorio se invoca directamente
    // porque la carrera ocurre dentro de un circuito sin puntos de injerto.
    let fx = Fixture::new("compensacion-conflicto");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje("conv-1", "msg-u1", MessageRole::User, None, None);
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    // El mensaje asistente tal como lo dejó la persistición del circuito de
    // `begin_turn`.
    let mensajes = fx.mensajes("conv-1");
    let persisted = mensajes[1].clone();

    // Otro escritor autorizado cierra el mensaje con su terminal honesto.
    fx.storage
        .message_finish(
            "msg-a1",
            finish_dto_con_error(
                MessageStatus::Disconnected,
                "turno interrumpido",
                "disconnected",
            ),
        )
        .expect("cierre del escritor honesto");

    // La compensación choca con el terminal ajeno: conflicto tolerado.
    let admission = ChatIpcError::new("inferenceActive", "Ya hay una inferencia en curso");
    let error = fx
        .gateway
        .compensate_rejected_turn(&fx.session, "conv-1", persisted, admission);
    match &error {
        SessionGatewayError::AdmissionClosed {
            admission,
            closed_message_id,
        } => {
            assert_eq!(admission.code, "inferenceActive");
            assert_eq!(closed_message_id, "msg-a1");
        }
        other => {
            panic!("el conflicto terminal tolerado debe seguir siendo AdmissionClosed: {other:?}")
        }
    }
    assert_eq!(error.code(), "inferenceActive");

    // El mensaje conserva el terminal del escritor honesto: la
    // compensación no lo pisa (el conflicto lo prueba).
    let mensajes = fx.mensajes("conv-1");
    assert_eq!(mensajes[1].status, Some(MessageStatus::Disconnected));
    let error_ajeno = mensajes[1]
        .error
        .as_ref()
        .expect("terminal del escritor honesto");
    assert_eq!(error_ajeno.code, "disconnected");
}

#[test]
fn compensacion_sin_autoridad_declara_el_turno_no_compensado() {
    // La autoridad se revoca entre la persistición y la compensación
    // (carrera determinista vía el paso extraído): la escritura protegida
    // falla y el estado NO terminal se declara honestamente. Ésta es la
    // forma alcanzable de `AdmissionUncompensated` sin inyectar fallos:
    // toda escritura pasa por la autoridad o por el store.
    let fx = Fixture::new("compensacion-sin-autoridad");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje("conv-1", "msg-u1", MessageRole::User, None, None);
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    let mensajes = fx.mensajes("conv-1");
    let persisted = mensajes[1].clone();

    fx.authority
        .revoke(&fx.session)
        .expect("revocación del propietario");
    let admission = ChatIpcError::new("inferenceActive", "Ya hay una inferencia en curso");
    let error = fx
        .gateway
        .compensate_rejected_turn(&fx.session, "conv-1", persisted, admission);
    match &error {
        SessionGatewayError::AdmissionUncompensated {
            admission,
            compensation,
        } => {
            assert_eq!(admission.code, "inferenceActive");
            assert!(matches!(
                compensation,
                GuardedMutationError::Authority(AuthorityError::NotOwner)
            ));
        }
        other => panic!("sin autoridad la compensación debe fallar: {other:?}"),
    }
    assert_eq!(error.code(), "inferenceActive");

    // La declaración es honesta: el mensaje queda NO terminal y la
    // recuperación debe tratarlo.
    let mensajes = fx.mensajes("conv-1");
    assert_eq!(mensajes[1].status, Some(MessageStatus::Streaming));
}

#[test]
fn begin_turn_en_conversacion_inexistente_rechaza_sin_admitir() {
    // La conversación inexistente la declara el store en la persistición
    // (paso 1): cero efectos sobre la base y la admisión nunca se intenta.
    let fx = Fixture::new("conv-inexistente");
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let antes = instantanea(&fx.storage);
    let (sink, rx) = ChannelSink::paired();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let error = fx
        .gateway
        .begin_turn(
            &fx.session,
            turn_input(
                "conv-999",
                user_msg("msg-u1", "hola", 1),
                assistant_msg("msg-a1", 2),
                port,
                "hola",
                dyn_sink,
            ),
        )
        .expect_err("la conversación inexistente rechaza la persistición");
    match &error {
        SessionGatewayError::Mutation(GuardedMutationError::Storage(err)) => {
            assert_eq!(err.code, "conversationNotFound");
        }
        other => panic!("se esperaba el rechazo del store: {other:?}"),
    }
    assert_eq!(error.code(), "conversationNotFound");
    assert_eq!(instantanea(&fx.storage), antes);
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "una persistición rechazada no emite nada"
    );
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("cero efectos sobre la admisión");
    drop(reserva);
}

// ---------------------------------------------------------------------------
// confirm_terminal_write: la única confirmación temprana de escritura
// ---------------------------------------------------------------------------

#[test]
fn confirm_terminal_write_confirma_la_escritura_y_olvida_la_ventana() {
    let fx = Fixture::new("confirmar");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-1"),
    );
    // Turno del gateway rastreado por el backend + sus huellas de exclusión
    // (ventana de clasificación y escritura sin confirmar) + la evidencia
    // positiva del terminal REAL emitido por su worker (T0.I3.2-E: la
    // ventana de clasificación NO es evidencia de cierre).
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_terminada(&fx.manager, "inf-1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    sembrar_evidencia(&fx.manager, "inf-1", TerminalOutcome::Completed);

    // Antes de confirmar: la escritura terminal pendiente bloquea la
    // reserva (ni el tiempo ni un cancel tardío la levantan).
    let error = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("la escritura terminal pendiente bloquea la reserva");
    assert_eq!(error.code(), "terminalWritePending");

    // Escritura terminal protegida con el par rastreado: se persiste Y se
    // olvidan las dos huellas de exclusión.
    let record = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "respuesta final", None),
        )
        .expect("escritura terminal protegida");
    assert_eq!(record.status, Some(MessageStatus::Completed));
    // Sellado: el registro persistido lleva el requestId rastreado.
    assert_eq!(record.request_id.as_deref(), Some("inf-1"));

    // Confirmada la escritura, la reserva se concede de inmediato: la
    // exclusión ya no espera los 60 s conservadores.
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("la confirmación olvida las huellas de exclusión");
    drop(reserva);

    // El rastreo se consume con la confirmación verificada: una
    // re-confirmación del mismo par es par no rastreado.
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "respuesta final", None),
        )
        .expect_err("el rastreo se consume con la confirmación");
    assert_eq!(error.code(), "untrackedTurn");
}

#[test]
fn confirmacion_con_mensaje_ajeno_al_par_rastreado_no_escribe() {
    // Defecto 4 de I3.2-C: sólo el par que el backend rastrió al admitir el
    // turno puede confirmar. Un `messageId` ajeno al par rastreado se
    // rechaza SIN escribir (el mensaje ajeno no se modifica) y sin levantar
    // exclusión alguna.
    let fx = Fixture::new("confirmar-mensaje-ajeno");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-1"),
    );
    fx.seed_mensaje(
        "conv-1",
        "msg-a2",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_terminada(&fx.manager, "inf-1");
    let antes = instantanea(&fx.storage);

    // El par (inf-1, msg-a2) no es el rastreado (inf-1, msg-a1): rechazo.
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a2",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect_err("un mensaje ajeno al par rastreado no confirma");
    assert_eq!(error.code(), "untrackedTurn");
    // Cero efectos: la base quedó byte a byte como estaba.
    assert_eq!(instantanea(&fx.storage), antes);

    // La exclusión del par rastreado sigue intacta.
    let bloquea = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("sin confirmación del par rastreado la exclusión sigue");
    assert_eq!(bloquea.code(), "terminalWritePending");
}

#[test]
fn confirmacion_con_recursos_ajenos_o_inexistentes_declara_sin_escribir() {
    // Dos rechazos estables de la lectura previa del par rastreado:
    // conversación ajena a la rastreada y mensaje inexistente.
    let fx = Fixture::new("confirmar-recursos");
    fx.seed_conversacion("conv-1");
    fx.seed_conversacion("conv-2");
    fx.seed_mensaje(
        "conv-2",
        "msg-a9",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-9"),
    );
    sembrar_rastreo(&fx.gateway, "inf-9", "conv-2", "msg-a9");
    let antes = instantanea(&fx.storage);

    // A) La conversación declarada contradice la rastreada (msg-a9 vive en
    // conv-2): par no rastreado, cero efectos.
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-9",
            "msg-a9",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect_err("una conversación ajena al par rastreado no confirma");
    assert_eq!(error.code(), "untrackedTurn");
    assert_eq!(instantanea(&fx.storage), antes);

    // B) Par rastreado pero el mensaje ya no existe en la conversación
    // (borrado entre la admisión y la confirmación): la lectura lo declara.
    // La evidencia positiva del worker (T0.I3.2-E) se siembra: sin ella el
    // cierre sería prematuro antes de llegar a la lectura.
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_evidencia(&fx.manager, "inf-1", TerminalOutcome::Completed);
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect_err("el mensaje inexistente se declara");
    assert_eq!(error.code(), "messageNotFound");
    assert_eq!(instantanea(&fx.storage), antes);
    // Reintento del mismo par: llega al MISMO diagnóstico (no a
    // `turnOperationPending`): el rechazo liberó la reclamación del par
    // (linearización por par, I3.2-E) y el par sigue rastreado.
    let reintento = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect_err("el mensaje sigue inexistente");
    assert_eq!(reintento.code(), "messageNotFound");
}

#[test]
fn un_cancel_tardiao_tras_confirmar_clasifica_request_unknown() {
    // Consecuencia declarada de olvidar las huellas con la confirmación: la
    // memoria de clasificación de la petición expiró de forma consciente y
    // un cancel tardío ya no la conoce. (La exclusión de reconciliación ya
    // se levantó con la confirmación, no con el cancel.)
    let fx = Fixture::new("confirmar-tardio");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-1"),
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_terminada(&fx.manager, "inf-1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    sembrar_evidencia(&fx.manager, "inf-1", TerminalOutcome::Completed);
    fx.gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "respuesta final", None),
        )
        .expect("escritura terminal protegida");

    let error = fx
        .manager
        .cancel("inf-1")
        .expect_err("la ventana se olvidó con la confirmación");
    assert_eq!(error.code, "requestUnknown");
}

// ---------------------------------------------------------------------------
// Decisión I3.2-C: un cancel tardío NO confirma la escritura terminal
// ---------------------------------------------------------------------------

#[test]
fn cancel_tardiao_no_confirma_y_la_recuperacion_escribe_el_terminal_honesto() {
    let fx = Fixture::new("cancel-tardio");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    sembrar_terminada(&fx.manager, "inf-1");

    // Un cancel tardío retira su entrada de la ventana (conocimiento del
    // evento terminal), pero NO prueba que SQLite recibiera el terminal: el
    // backend no puede observar ese acto.
    let resultado = fx.manager.cancel("inf-1").expect("cancel clasificado");
    assert_eq!(resultado.outcome, ChatCancelOutcome::AlreadyCompleted);

    // La recuperación no confía en la clasificación del cancel: con el
    // estado de inferencias claro, escribe ella misma el terminal honesto.
    let reconciled = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-a1",
                Some("inf-1"),
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect("la recuperación escribe el terminal honesto");
    assert!(reconciled.written);
    assert_eq!(reconciled.record.status, Some(MessageStatus::Disconnected));
}

// ---------------------------------------------------------------------------
// reconcile_interrupted_turn: exclusión, cierre honesto e idempotencia
// ---------------------------------------------------------------------------

#[test]
fn reconciliacion_bajo_reserva_cierre_honesto_e_idempotente() {
    let fx = Fixture::new("reconciliar");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje("conv-1", "msg-u1", MessageRole::User, None, None);
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-vieja"),
    );

    // 1) Inferencia activa: la reserva rechaza y la base no se toca.
    let _emisor = sembrar_activa(&fx.manager, "inf-viva");
    let antes = instantanea(&fx.storage);
    let error = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-a1",
                Some("inf-vieja"),
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect_err("una inferencia activa bloquea la reconciliación");
    match &error {
        SessionGatewayError::Reconciliation(err) => {
            assert_eq!(err.code(), "inferenceActive");
        }
        other => panic!("se esperaba el rechazo de reserva: {other:?}"),
    }
    assert_eq!(instantanea(&fx.storage), antes);
    limpiar_activa(&fx.manager);

    // 2) Estado claro: cierre terminal honesto bajo reserva vigente.
    let reconciled = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-a1",
                Some("inf-vieja"),
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect("cierre honesto bajo reserva");
    assert!(reconciled.written);
    assert_eq!(reconciled.record.status, Some(MessageStatus::Disconnected));
    // Preservación (defecto 5): el cierre conserva el contenido sembrado.
    assert_eq!(reconciled.record.content, "contenido sembrado");

    // La reserva se liberó con el cierre: una nueva se concede.
    let nueva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("la reserva se liberó con el cierre");
    drop(nueva);

    // 3) Idempotencia: el mensaje ya es terminal; éxito sin escribir (el
    // terminal distinto que se ofrezca NO pisa el ya persistido).
    let again = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-a1",
                None,
                recovered_finish(MessageStatus::Completed),
            ),
        )
        .expect("éxito idempotente sobre un mensaje ya terminal");
    assert!(!again.written);
    assert_eq!(again.record.status, Some(MessageStatus::Disconnected));

    // 4) Un mensaje de usuario no es un turno de inferencia: rechazo
    // estable y la base intacta.
    let error = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-u1",
                None,
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect_err("los mensajes de usuario no se reconcilian");
    assert_eq!(error.code(), "invalidInput");

    // 5) Recursos inexistentes: códigos estables del flujo de lectura.
    let error = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-999",
                None,
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect_err("el mensaje inexistente se declara");
    assert_eq!(error.code(), "messageNotFound");
    let error = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-999",
                "msg-a1",
                None,
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect_err("la conversación inexistente se declara");
    assert_eq!(error.code(), "conversationNotFound");
}

// ---------------------------------------------------------------------------
// Versiones de una pregunta (T8, fase 1c)
// ---------------------------------------------------------------------------

/// Una conversación con una pregunta contestada y otra a la que se le corta la
/// respuesta.
fn con_dos_preguntas(fx: &Fixture) {
    fx.seed_conversacion("conv-1");
    for (id, role, status) in [
        ("p1", MessageRole::User, None),
        ("r1", MessageRole::Assistant, Some(MessageStatus::Streaming)),
        ("p2", MessageRole::User, None),
        ("r2", MessageRole::Assistant, Some(MessageStatus::Streaming)),
    ] {
        fx.seed_mensaje("conv-1", id, role, status, None);
    }
}

fn otra_version(fx: &Fixture, after: Option<&str>) -> Result<ChatSendAck, SessionGatewayError> {
    let pregunta = NewMessageInputDto {
        follows: Some(FollowsDto {
            after: after.map(str::to_string),
        }),
        ..user_msg("p2b", "hola", 1)
    };
    let (sink, _rx) = ChannelSink::paired();
    let port = spawn_stalled_sse(Duration::from_secs(1));
    fx.gateway.begin_turn(
        &fx.session,
        turn_input(
            "conv-1",
            pregunta,
            assistant_msg("r2b", 2),
            port,
            "hola",
            sink,
        ),
    )
}

#[test]
fn otra_version_se_guarda_entera_y_la_respuesta_sigue_a_su_pregunta() {
    let fx = Fixture::new("version");
    con_dos_preguntas(&fx);
    otra_version(&fx, Some("r1")).expect("se admite");
    let vista = fx.storage.conversation_get("conv-1").unwrap().unwrap();
    let ids: Vec<&str> = vista.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["p1", "r1", "p2b", "r2b"]);
    assert_eq!(vista.messages[3].parent_id.as_deref(), Some("p2b"));
    assert_eq!(vista.versions["p2b"], ["p2", "p2b"]);
}

#[test]
fn una_version_que_sigue_a_un_mensaje_que_no_existe_no_escribe_nada() {
    let fx = Fixture::new("version-mala");
    con_dos_preguntas(&fx);
    let antes = fx.mensajes("conv-1");
    let error = otra_version(&fx, Some("no-existe")).expect_err("se rechaza");
    assert_eq!(error.code(), "messageNotFound");
    assert_eq!(fx.mensajes("conv-1"), antes);
    // Y se puede volver a intentar: la reserva se soltó.
    otra_version(&fx, None).expect("se admite");
    assert_eq!(fx.mensajes("conv-1").len(), 2);
}

#[test]
fn un_turno_interrumpido_se_cierra_aunque_su_version_no_este_a_la_vista() {
    let fx = Fixture::new("version-recuperar");
    con_dos_preguntas(&fx);
    fx.storage
        .message_append(
            "conv-1",
            NewMessageInputDto {
                follows: Some(FollowsDto { after: None }),
                ..user_msg("p1b", "otra", 1)
            },
        )
        .unwrap();
    assert_eq!(fx.mensajes("conv-1").len(), 1);
    let cerrado = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "r2",
                None,
                recovered_finish(MessageStatus::Failed),
            ),
        )
        .expect("se cierra igual");
    assert!(cerrado.written);
    assert_eq!(cerrado.record.status, Some(MessageStatus::Failed));
}

// ---------------------------------------------------------------------------
// Carrera: turno persistente contra reserva de reconciliación
// ---------------------------------------------------------------------------

#[test]
fn carrera_entre_turno_y_reserva_desempata_con_un_solo_ganador() {
    // Dos hilos sincronizados con barrera: uno lanza un turno completo por
    // el gateway (persistir + admitir) y otro intenta reservar la
    // reconciliación. Como la comprobación y la reserva/admisión ocurren en
    // la misma sección crítica, exactamente uno puede ganar.
    let fx = Fixture::new("carrera");
    fx.seed_conversacion("conv-1");
    let port = spawn_stalled_sse(Duration::from_secs(6));

    let barrier = Arc::new(Barrier::new(2));
    let (tx_turno, rx_turno) = mpsc::channel();
    let (tx_reserva, rx_reserva) = mpsc::channel();

    let gateway = Arc::clone(&fx.gateway);
    let session = fx.session.clone();
    let barrier_a = Arc::clone(&barrier);
    thread::spawn(move || {
        barrier_a.wait();
        let (sink, _rx) = ChannelSink::paired();
        let dyn_sink: Arc<dyn ChatEventSink> = sink;
        let resultado = gateway.begin_turn(
            &session,
            BeginTurnInput {
                conversation_id: "conv-1",
                user_message: user_msg("msg-u1", "hola", 1),
                assistant_message: assistant_msg("msg-a1", 2),
                port,
                generation: 1,
                profile_id: "perfil-1",
                request: request("hola"),
                stream: true,
                sink: dyn_sink,
            },
        );
        let _ = tx_turno.send(resultado);
    });

    let manager = Arc::clone(&fx.manager);
    let barrier_b = Arc::clone(&barrier);
    thread::spawn(move || {
        barrier_b.wait();
        let resultado = manager.reserve_reconciliation(None);
        let _ = tx_reserva.send(resultado);
    });

    let turno = rx_turno
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("el hilo del turno debe terminar");
    let reserva = rx_reserva
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("el hilo de reserva debe terminar");

    match (turno, reserva) {
        (Ok(ack), Err(error)) => {
            // Ganó el turno: su reserva y admisión precedieron al intento
            // de reserva. El rechazo refleja el estado real: la inferencia
            // activa (`inferenceActive`) o una admisión aún en preparación
            // (`admissionPending`: la reserva del turno no se ha confirmado).
            let code = error.code();
            assert!(
                code == "inferenceActive" || code == "admissionPending",
                "rechazo inesperado de la reserva: {code}"
            );
            // El turno quedó persistido y admitido.
            let mensajes = fx.mensajes("conv-1");
            assert_eq!(mensajes.len(), 2);
            assert_eq!(mensajes[0].role, MessageRole::User);
            assert_eq!(mensajes[1].role, MessageRole::Assistant);
            fx.manager.cancel(&ack.request_id).expect("limpieza");
        }
        (Err(SessionGatewayError::AdmissionRejected { admission }), Ok(reserva)) => {
            // Ganó la reserva: la admisión rechazó ANTES de escribir nada
            // (defecto 2 de I3.2-C: la reserva de admisión es previa), así
            // que cero filas que compensar.
            assert_eq!(admission.code, "reconciliationPending");
            assert_eq!(
                fx.mensajes("conv-1").len(),
                0,
                "un turno rechazado por la carrera no deja filas"
            );
            drop(reserva);
        }
        (turno, reserva) => {
            panic!("exactamente un ganador debe prevalecer: turno={turno:?}, reserva={reserva:?}")
        }
    }
}

// ---------------------------------------------------------------------------
// Defectos confirmados de I3.2-C: las aserciones fijan el comportamiento
// CORREGIDO. Cada una de estas pruebas reproduce su defecto contra la
// lógica anterior (la afirmación falla mientras el defecto exista) y pasa
// con el circuito corregido.
// ---------------------------------------------------------------------------

/// Defecto 2 (I3.2-C): las escrituras iniciales ocurrían ANTES de que la
/// admisión quedara reservada, de modo que un rechazo dejaba filas que
/// había que compensar. Corregido: la reserva es previa y atómica —un
/// rechazo de admisión no deja NI UNA fila que compensar.
#[test]
fn defecto2_admision_rechazada_no_deja_filas_que_compensar() {
    let fx = Fixture::new("defecto2");
    fx.seed_conversacion("conv-1");
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("estado claro: la reserva debe concederse");

    let (sink, rx) = ChannelSink::paired();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let error = fx
        .gateway
        .begin_turn(
            &fx.session,
            turn_input(
                "conv-1",
                user_msg("msg-u1", "hola", 1),
                assistant_msg("msg-a1", 2),
                port,
                "hola",
                dyn_sink,
            ),
        )
        .expect_err("una reserva vigente bloquea la admisión");
    assert_eq!(error.code(), "reconciliationPending");
    // Cero filas: la reserva previa significa que no hay nada que compensar.
    assert_eq!(
        fx.mensajes("conv-1").len(),
        0,
        "un turno rechazado por admisión no debe dejar filas"
    );
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "una admisión rechazada no emite nada"
    );
    drop(reserva);
}

/// Defecto 2 (I3.2-C), segunda escenario: inferencia activa de la misma
/// generación. El rechazo de admisión tampoco debe dejar filas.
#[test]
fn defecto2_segunda_admision_activa_no_deja_filas() {
    let fx = Fixture::new("defecto2b");
    fx.seed_conversacion("conv-1");
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let _emisor = sembrar_activa(&fx.manager, "inf-viva");

    let (sink, _rx) = ChannelSink::paired();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let error = fx
        .gateway
        .begin_turn(
            &fx.session,
            turn_input(
                "conv-1",
                user_msg("msg-u1", "hola", 1),
                assistant_msg("msg-a1", 2),
                port,
                "hola",
                dyn_sink,
            ),
        )
        .expect_err("la inferencia activa bloquea la segunda admisión");
    assert_eq!(error.code(), "inferenceActive");
    assert_eq!(
        fx.mensajes("conv-1").len(),
        0,
        "un turno rechazado por admisión no debe dejar filas"
    );
    limpiar_activa(&fx.manager);
}

/// Defecto 4 (I3.2-C): la correlación contradictoria permitía MODIFICAR el
/// mensaje. Un par `(requestId, messageId)` que el backend no rastreó al
/// admitir el turno no puede escribir nada: se rechaza sin efectos.
#[test]
fn defecto4_confirmacion_con_request_id_no_rastreado_no_escribe() {
    let fx = Fixture::new("defecto4a");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-1"),
    );
    sembrar_terminada(&fx.manager, "inf-1");

    // El backend NUNCA rastrió el par (inf-999, msg-a1): confirmar con un
    // par ajeno no debe modificar el mensaje.
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-999",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect_err("un par que el backend no rastrea no puede confirmar");
    assert_eq!(error.code(), "untrackedTurn");
    // Cero escritura: el mensaje conserva su estado previo.
    let mensajes = fx.mensajes("conv-1");
    assert_eq!(mensajes[0].status, Some(MessageStatus::Streaming));
    assert_eq!(mensajes[0].request_id.as_deref(), Some("inf-1"));
    // Y la exclusión sigue intacta (nada se confirmó).
    let bloquea = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("sin confirmación la exclusión sigue");
    assert_eq!(bloquea.code(), "terminalWritePending");
}

/// Defecto 4 (I3.2-C), segunda cara: la atribución ALMACENADA contradice el
/// `requestId` que se confirma (el mensaje pertenece a otra petición). La
/// correlación contradictoria no permite modificar el mensaje: se rechaza
/// sin escribir y sin re-atribuir.
#[test]
fn defecto4_confirmacion_con_atribucion_almacenada_contradictoria_no_escribe() {
    let fx = Fixture::new("defecto4b");
    fx.seed_conversacion("conv-1");
    // El mensaje ya está enlazado a inf-9: el consumidor lo ligó vía
    // progreso con una petición distinta. El par (inf-1, msg-a1) SÍ está
    // rastreado por el backend, pero la atribución almacenada contradice el
    // requestId confirmado.
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-9"),
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_terminada(&fx.manager, "inf-1");
    // Evidencia positiva del worker (T0.I3.2-E): el diagnóstico de
    // atribución contradictoria se alcanza con el cierre legítimo en cuanto
    // al desenlace (la atribución almacenada es el frente que choca).
    sembrar_evidencia(&fx.manager, "inf-1", TerminalOutcome::Completed);

    // Confirmar con (inf-1, msg-a1) contradice la atribución almacenada.
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", Some("inf-1")),
        )
        .expect_err("la correlación contradictoria no modifica el mensaje");
    assert_eq!(error.code(), "attributionConflict");
    // Cero escritura: ni el terminal ni la re-atribución se ejecutaron.
    let mensajes = fx.mensajes("conv-1");
    assert_eq!(mensajes[0].status, Some(MessageStatus::Streaming));
    assert_eq!(mensajes[0].request_id.as_deref(), Some("inf-9"));
}

/// Defecto 5 (I3.2-C): la reconciliación aceptaba el contenido del
/// consumidor sin garantizar la preservación de los datos almacenados: el
/// cierre podía DESTRUIR el parcial ya persistido. Corregido: el consumidor
/// sólo aporta el desenlace ([`RecoveredFinish`]); contenido, razonamiento y
/// atribución se preservan del registro almacenado —la preservación es
/// estructural: el tipo del desenlace ni siquiera transporta contenido—.
#[test]
fn defecto5_reconciliacion_preserva_el_parcial_almacenado() {
    let fx = Fixture::new("defecto5");
    fx.seed_conversacion("conv-1");
    // Parcial almacenado con contenido, razonamiento y atribución reales.
    fx.storage
        .message_append(
            "conv-1",
            NewMessageInputDto {
                id: "msg-a1".to_string(),
                role: MessageRole::Assistant,
                content: "parcial del motor".to_string(),
                reasoning_content: Some("razón del motor".to_string()),
                status: Some(MessageStatus::Streaming),
                request_id: Some("inf-vieja".to_string()),
                profile_id: Some("perfil-viejo".to_string()),
                model_id: Some("modelo-viejo".to_string()),
                created_at_ms: 1001,
                ..Default::default()
            },
        )
        .expect("siembra del parcial");

    // La recuperación aporta sólo el desenlace honesto (estado + motivo +
    // error local): ni el tipo ni el flujo permiten ofrecer contenido.
    let reconciled = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-a1",
                None,
                RecoveredFinish {
                    status: MessageStatus::Disconnected,
                    finish_reason: Some("disconnected".to_string()),
                    error: Some(StoredError {
                        code: "recovered".to_string(),
                        message: "cierre de recuperación".to_string(),
                    }),
                },
            ),
        )
        .expect("cierre honesto bajo reserva");
    assert!(reconciled.written);
    // El desenlace declarado se aplicó...
    assert_eq!(reconciled.record.status, Some(MessageStatus::Disconnected));
    assert_eq!(
        reconciled.record.finish_reason.as_deref(),
        Some("disconnected")
    );
    let error = reconciled.record.error.expect("error declarado");
    assert_eq!(error.code, "recovered");
    // ...y los datos almacenados se preservaron íntegros.
    assert_eq!(
        reconciled.record.content, "parcial del motor",
        "el parcial almacenado debe preservarse"
    );
    assert_eq!(
        reconciled.record.reasoning_content.as_deref(),
        Some("razón del motor"),
        "el razonamiento almacenado debe preservarse"
    );
    assert_eq!(
        reconciled.record.request_id.as_deref(),
        Some("inf-vieja"),
        "la atribución almacenada debe preservarse"
    );
    assert_eq!(
        reconciled.record.profile_id.as_deref(),
        Some("perfil-viejo")
    );
    assert_eq!(reconciled.record.model_id.as_deref(), Some("modelo-viejo"));
}

/// Defecto 3 (I3.2-C): un cancel tardío que clasifica `alreadyCompleted`
/// retiraba la entrada de la ventana de clasificación y LIBRABA la
/// exclusión —como si la escritura terminal hubiera quedado confirmada—.
/// Corregido: la clasificación de un cancel no es confirmación de la
/// escritura SQLite; la exclusión de un turno persistido sólo la levanta la
/// confirmación verificada.
#[test]
fn defecto3_cancel_tardiao_no_levanta_la_exclusion_de_un_turno_persistido() {
    let fx = Fixture::new("defecto3");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-1"),
    );
    // Turno del gateway: ventana de clasificación + escritura sin confirmar.
    sembrar_terminada(&fx.manager, "inf-1");
    sembrar_unconfirmed(&fx.manager, "inf-1");

    // Un cancel tardío clasifica `alreadyCompleted` y retira su entrada de
    // la ventana de CLASIFICACIÓN.
    let resultado = fx.manager.cancel("inf-1").expect("cancel clasificado");
    assert_eq!(resultado.outcome, ChatCancelOutcome::AlreadyCompleted);

    // Pero la escritura terminal sigue sin confirmar: la exclusión MANTIENE.
    let error = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("un cancel tardío no confirma la escritura terminal");
    assert_eq!(error.code(), "terminalWritePending");
}

// ---------------------------------------------------------------------------
// T0.I3.2-D — H1: el estado del worker permite el cierre solicitado
// ---------------------------------------------------------------------------

#[test]
fn confirmacion_prematura_rechazada_mientras_el_worker_genera() {
    // H1 de I3.2-D: una escritura terminal NO es legítima sólo porque el par
    // sea rastreado. Con el worker activo y su terminal SIN emitir, el cierre
    // se rechaza (`terminalWritePremature`) sin escribir y sin levantar
    // exclusión. En cuanto el emisor emite el terminal, la MISMA operación
    // sobre el MISMO par confirma.
    let fx = Fixture::new("prematura");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    let antes = instantanea(&fx.storage);
    let emitter = sembrar_activa(&fx.manager, "inf-1");
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");

    // Worker generando (terminal sin emitir): rechazo prematuro.
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect_err("un cierre durante la generación es prematuro");
    assert_eq!(error.code(), "terminalWritePremature");
    // Cero efectos: la base quedó como estaba y el estado del manager
    // sigue sosteniendo la exclusión (worker activo + escritura sin
    // confirmar): el rechazo prematuro no levantó nada.
    assert_eq!(instantanea(&fx.storage), antes);
    let estado = fx
        .manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(estado.unconfirmed.iter().any(|id| id == "inf-1"));
    assert!(estado.active.is_some());
    drop(estado);
    let bloquea = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("el rechazo prematuro no levanta exclusión");
    // El rechazo refleja el estado real: el worker sigue activo.
    assert_eq!(bloquea.code(), "inferenceActive");

    // El emisor emite su terminal (como haría el worker al acabar) y el
    // guard se desmonta por la vía REAL (`finish()`, como en todo camino de
    // salida): la evidencia positiva del terminal queda consolidada y la
    // MISMA operación sobre el MISMO par rastreado confirma ahora.
    emitter.terminal(InferenceEventDto::Completed {
        request_id: "inf-1".to_string(),
    });
    fx.manager.finish("inf-1");
    assert_eq!(
        fx.manager.recorded_terminal_outcome("inf-1"),
        Some(TerminalOutcome::Completed),
        "el desmontaje consolida la evidencia del terminal real"
    );
    let record = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect("con el terminal emitido el cierre es legítimo");
    assert_eq!(record.status, Some(MessageStatus::Completed));
    assert_eq!(record.request_id.as_deref(), Some("inf-1"));
    // La confirmación verificada olvida las huellas (ventana, lista de no
    // confirmadas y evidencia del terminal).
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("la confirmación verificada levanta la exclusión");
    drop(reserva);
}

#[test]
fn confirmacion_prematura_no_rechaza_a_la_peticion_de_otro_worker() {
    // H1 (revisado en I3.2-E): la comprobación es POR petición y se apoya en
    // la evidencia positiva. Si hay un worker activo de OTRA petición, la
    // nuestra sólo cierra si SU terminal real quedó registrado: aquí fue
    // reemplazada por un cambio de generación (su terminal `cancelled` se
    // emitió al reemplazarla), así que su evidencia existe y el cierre con
    // `cancelled` NO es prematuro.
    let fx = Fixture::new("prematura-otra");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    // Evidencia de la sustitución de generación (terminal `cancelled` real).
    sembrar_evidencia(&fx.manager, "inf-1", TerminalOutcome::Cancelled);
    // Worker activo de OTRA petición generando.
    let _otro = sembrar_activa(&fx.manager, "inf-2");

    let record = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Cancelled, "cancelado", None),
        )
        .expect("la petición confirmada tiene evidencia positiva: no es prematura");
    assert_eq!(record.status, Some(MessageStatus::Cancelled));
}

// ---------------------------------------------------------------------------
// T0.I3.2-D — H3: las escrituras fallidas permanecen recuperables
// ---------------------------------------------------------------------------

#[test]
fn abandon_sobre_escritura_fallida_libera_la_exclusion_y_deja_recuperar() {
    // H3 de I3.2-D: un rechazo de confirmación deja la exclusión colgada si
    // nadie la levanta. `abandon_terminal_write` la levanta de forma honesta:
    // el mensaje sigue NO terminal (la escritura falló de verdad) y la
    // reconciliación puede cerrarlo con el desenlace honesto.
    let fx = Fixture::new("abandon-fallida");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_terminada(&fx.manager, "inf-1");
    sembrar_unconfirmed(&fx.manager, "inf-1");

    // La exclusión sostiene la reconciliación antes del abandono.
    let bloquea = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("la escritura sin confirmar bloquea");
    assert_eq!(bloquea.code(), "terminalWritePending");

    let resultado = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect("el abandono del par rastreado resuelve");
    // La escritura falló de verdad: el mensaje sigue NO terminal y el
    // veredicto lo declara. Cero escrituras: el contenido sigue el sembrado.
    assert!(!resultado.confirmed);
    assert_eq!(resultado.record.status, Some(MessageStatus::Streaming));
    assert_eq!(resultado.record.content, "contenido sembrado");

    // La exclusión se levantó: la reserva se concede de inmediato.
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("el abandono libera las huellas de exclusión");
    drop(reserva);

    // Y el turno queda RECUPERABLE: la reconciliación lo cierra con el
    // desenlace honesto preservando el parcial almacenado.
    let reconciled = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-a1",
                Some("inf-1"),
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect("el turno abandonado es recuperable");
    assert!(reconciled.written);
    assert_eq!(reconciled.record.status, Some(MessageStatus::Disconnected));
    assert_eq!(reconciled.record.content, "contenido sembrado");
}

#[test]
fn abandon_sobre_escritura_efectuada_se_resuelve_confirmada() {
    // H3: si la re-lectura encuentra el mensaje terminal (la escritura
    // efectió pese al desenlace ambiguo, o un cierre equivalente ya está en
    // la base), el abandono resuelve como CONFIRMADA: las huellas se olvidan
    // y no se vuelve a escribir nada.
    let fx = Fixture::new("abandon-efectuada");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        Some("inf-1"),
    );
    // El mensaje se cierra terminal por una vía ajena al gateway (la
    // escritura de la confirmación efectó pese al desenlace ambiguo del
    // consumidor): el store exige nascer NO terminal, así que el cierre se
    // aplica con una mutación directa.
    fx.storage
        .message_finish(
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", Some("inf-1")),
        )
        .expect("cierre directo del mensaje");
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");

    let resultado = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect("el abandono resuelve");
    assert!(resultado.confirmed);
    assert_eq!(resultado.record.status, Some(MessageStatus::Completed));
    // Las huellas se olvidaron: la reserva se concede.
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("la resolución confirmada olvida las huellas");
    drop(reserva);
}

#[test]
fn abandon_con_par_no_rastreado_o_ajeno_no_toca_nada() {
    // El abandono exige la MISMA identificación que la confirmación: un par
    // no rastreado o que contradiga el par rastreado se rechaza sin tocar la
    // base ni las huellas.
    let fx = Fixture::new("abandon-ajeno");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    fx.seed_mensaje(
        "conv-1",
        "msg-a2",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    let antes = instantanea(&fx.storage);

    // Par no rastreado.
    let error = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-9", "conv-1", "msg-a1")
        .expect_err("un par no rastreado no se abandona");
    assert_eq!(error.code(), "untrackedTurn");
    // Mensaje ajeno al par rastreado.
    let error = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a2")
        .expect_err("un mensaje ajeno al par no se abandona");
    assert_eq!(error.code(), "untrackedTurn");
    assert_eq!(instantanea(&fx.storage), antes);
    // La exclusión del par rastreado sigue intacta.
    let bloquea = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("sin abandono del par rastreado la exclusión sigue");
    assert_eq!(bloquea.code(), "terminalWritePending");

    // El par rastreado sí abandona (y una segunda vez es par no rastreado:
    // idempotente por posesión).
    fx.gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect("el par rastreado abandona");
    let error = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect_err("el rastreo se consume con el abandono");
    assert_eq!(error.code(), "untrackedTurn");
}

#[test]
fn abandon_rechazado_por_autoridad_invalidada_cero_efectos() {
    // H3: el abandono es una operación de sesión del gateway: con la
    // autoridad invalidada se rechaza sin tocar la base ni las huellas
    // (la liberación de recursos de una sesión muerta corresponde al `Drop`
    // del gateway, probado abajo).
    let fx = Fixture::new("abandon-invalidada");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    let antes = instantanea(&fx.storage);

    fx.authority.invalidate().expect("invalidar");
    let error = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect_err("una autoridad invalidada no abandona");
    assert!(matches!(
        error,
        SessionGatewayError::Authority(AuthorityError::AuthorityInvalidated)
    ));
    assert_eq!(instantanea(&fx.storage), antes);
    let bloquea = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("el rechazo no levanta exclusión");
    assert_eq!(bloquea.code(), "terminalWritePending");
}

#[test]
fn drop_del_gateway_libera_sus_huellas_de_exclusion() {
    // H3 (liberación de recursos): los turnos rastreados de un gateway que
    // muere ya no pueden confirmar (su rastreo murió con él), así que su
    // `Drop` olvida sus huellas: la reconciliación GLOBAL no queda bloqueada
    // para siempre por turnos que nadie confirmará. Sólo las propias: una
    // huella ajena (otro par no rastreado por este gateway) no se toca.
    let fx = Fixture::new("drop-libera");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_terminada(&fx.manager, "inf-1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    // Huella AJENA a este gateway (otra admisión cruda recentente): su
    // ventana de clasificación no la olvida el Drop de este gateway… pero la
    // ventana de finalizados sí es global; la exclusión que el Drop levanta
    // es la de SUS pares. Se comprueba con la lista `unconfirmed`, que sólo
    // este gateway sostiene.
    let bloquea = fx
        .manager
        .reserve_reconciliation(None)
        .expect_err("antes del Drop la exclusión sostiene");
    assert_eq!(bloquea.code(), "terminalWritePending");

    // El gateway muere: sus huellas se olvidan.
    drop(fx.gateway);
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("el Drop del gateway libera sus huellas");
    drop(reserva);
    // La ventana de finalizados quedó vacía para el par propio.
    let estado = fx
        .manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(estado.unconfirmed.is_empty());
    assert!(estado.finished.iter().all(|(id, _)| id != "inf-1"));
}

// ---------------------------------------------------------------------------
// T0.I3.2-D — reintentos concurrentes sin duplicación ni corrupción
// ---------------------------------------------------------------------------

#[test]
fn dos_confirmaciones_concurrentes_del_mismo_par_no_duplican_ni_corrompen() {
    // Linearización por par (I3.2-E): la reclamación del par es el punto
    // único de entrada de cada confirmación. Dos confirmaciones
    // concurrentes del MISMO par ya no se entremezlan: una gana (escribe el
    // terminal exacto una sola vez y consume el rastreo) y la concurrente se
    // rechaza (`turnOperationPending` si la reclamación sigue tomada,
    // `untrackedTurn` si la ganadora ya consumió la entrada). El almacén
    // (decisión 43) queda como árbitro inferior para los escritores que no
    // pasan por el gateway; el gateway ni siquiera los entremezla.
    let fx = Fixture::new("confirmacion-concurrente");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_terminada(&fx.manager, "inf-1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    sembrar_evidencia(&fx.manager, "inf-1", TerminalOutcome::Completed);

    let barrier = Arc::new(Barrier::new(3));
    let (tx, rx) = mpsc::channel();
    let gateway = Arc::clone(&fx.gateway);
    let session = fx.session.clone();
    let mut handles = Vec::new();
    for _ in 0..2 {
        let gateway = Arc::clone(&gateway);
        let session = session.clone();
        let barrier = Arc::clone(&barrier);
        let tx = tx.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            let resultado = gateway.confirm_terminal_write(
                &session,
                "conv-1",
                "inf-1",
                "msg-a1",
                finish_dto(MessageStatus::Completed, "final", None),
            );
            let _ = tx.send(resultado);
        }));
    }
    drop(tx);
    barrier.wait();
    let resultados: Vec<_> = (0..2)
        .map(|_| {
            rx.recv_timeout(SAFETY_TIMEOUT)
                .expect("confirmación concurrente")
        })
        .collect();
    drop(handles);

    // Una ganadora (registro terminal exacto) y una rechazada por la
    // linearización por par. El multiset de desenlaces es determinista
    // (aunque no qué hilo gane la carrera).
    let ok: Vec<_> = resultados.iter().filter_map(|r| r.as_ref().ok()).collect();
    let rechazadas: Vec<_> = resultados.iter().filter(|r| r.is_err()).collect();
    assert_eq!(ok.len(), 1, "una sola confirmación escribe");
    assert_eq!(rechazadas.len(), 1, "la concurrente es rechazada");
    let record = ok[0];
    assert_eq!(record.status, Some(MessageStatus::Completed));
    assert_eq!(record.content, "final");
    assert_eq!(record.request_id.as_deref(), Some("inf-1"));
    let rechazo = rechazadas[0].as_ref().expect_err("rechazada");
    assert!(
        matches!(
            rechazo,
            SessionGatewayError::TurnOperationPending { .. }
                | SessionGatewayError::UntrackedTurn { .. }
        ),
        "desenlace esperado de la linearización por par: {rechazo:?}"
    );
    // La fila existe UNA sola vez con el terminal exacto.
    let mensajes = fx.mensajes("conv-1");
    let assistants: Vec<_> = mensajes
        .iter()
        .filter(|m| m.role == MessageRole::Assistant)
        .collect();
    assert_eq!(assistants.len(), 1);
    assert_eq!(assistants[0].status, Some(MessageStatus::Completed));
    // Las huellas de exclusión y el rastreo quedaron olvidados.
    let estado = fx
        .manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(estado.unconfirmed.is_empty());
    assert!(estado.terminal_outcomes.is_empty());
    drop(estado);
    assert!(
        fx.gateway
            .tracked
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_empty()
    );
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("la exclusión quedó levantada");
    drop(reserva);
}

// ---------------------------------------------------------------------------
// T0.I3.2-E — E1: la ausencia no es evidencia del ciclo de vida
// ---------------------------------------------------------------------------

#[test]
fn cierre_rechazado_cuando_el_worker_murio_sin_terminal() {
    // E1 de I3.2-E: la AUSENCIA de la petición del slot activo no demuestra
    // que su worker haya terminado. Un worker que murió sin emitir terminal
    // (pánico, camino defensivo) sale del slot por la vía real (`finish()`)
    // SIN dejar evidencia: el cierre se rechaza (`terminalWritePremature`,
    // fail-closed) en vez de concederse por ausencia (defecto del
    // `worker_allows_closure` original). La recuperación sí existe: el
    // abandono admite el par (el worker ya no genera) y la reconciliación
    // cierra el turno con el desenlace honesto —sin bloqueos permanentes—.
    let fx = Fixture::new("e1-muerto");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    let _emisor = sembrar_activa(&fx.manager, "inf-1");
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    let antes = instantanea(&fx.storage);

    // El worker «muere» sin emitir terminal: desmontaje REAL (`finish()`)
    // sin evidencia que consolidar.
    fx.manager.finish("inf-1");
    assert_eq!(
        fx.manager.recorded_terminal_outcome("inf-1"),
        None,
        "un worker muerto sin terminal no deja evidencia"
    );

    // El cierre se rechaza: sin evidencia no hay cierre (aunque la petición
    // ya no esté en el slot activo).
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect_err("sin evidencia positiva el cierre es prematuro");
    assert_eq!(error.code(), "terminalWritePremature");
    // Cero efectos: la base quedó como estaba y la exclusión mantiene.
    assert_eq!(instantanea(&fx.storage), antes);
    let estado = fx
        .manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(estado.unconfirmed.iter().any(|id| id == "inf-1"));
    drop(estado);

    // Recuperación sin bloqueo permanente: el abandono admite el par (el
    // worker ya no genera) y la reconciliación cierra honestamente.
    let abandonado = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect("el abandono de un worker muerto se admite");
    assert!(!abandonado.confirmed);
    let reconciled = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-a1",
                Some("inf-1"),
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect("el turno del worker muerto es recuperable");
    assert!(reconciled.written);
    assert_eq!(reconciled.record.status, Some(MessageStatus::Disconnected));
}

#[test]
fn la_evidencia_positive_surge_de_la_emision_y_se_consolida_al_desmontar() {
    // E1 de I3.2-E: el terminal puede emitirse ANTES de que la tarea
    // finalice. La evidencia existe desde el momento de la emisión (el
    // consumidor ya la recibió por el sink) y se consolida en el estado del
    // manager cuando la petición sale del slot activo (`finish()`): entre
    // ambos momentos la consulta responde con el mismo desenlace.
    let fx = Fixture::new("e1-cancelacion");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    let emitter = sembrar_activa(&fx.manager, "inf-1");
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");

    // El worker emite su terminal `cancelled` (cancelación: el flag se pidió
    // y el guard lo emite al desmontar —aquí se emite directamente—).
    emitter.terminal(InferenceEventDto::Cancelled {
        request_id: "inf-1".to_string(),
    });
    // Evidencia disponible INMEDIATAMENTE (emisor aún activo: la tarea no ha
    // finalizado).
    assert_eq!(
        fx.manager.recorded_terminal_outcome("inf-1"),
        Some(TerminalOutcome::Cancelled)
    );

    // Desmontaje real: la evidencia se consolida (mismo desenlace).
    fx.manager.finish("inf-1");
    assert_eq!(
        fx.manager.recorded_terminal_outcome("inf-1"),
        Some(TerminalOutcome::Cancelled)
    );

    // El cierre con el desenlace REAL es legítimo.
    let record = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Cancelled, "parcial", None),
        )
        .expect("con evidencia del terminal cancelado el cierre es legítimo");
    assert_eq!(record.status, Some(MessageStatus::Cancelled));
}

#[test]
fn la_sustitucion_de_generacion_deja_evidencia_positive_de_su_terminal() {
    // E1 de I3.2-E: la sustitución por cambio de generación emite el
    // terminal `cancelled` de la petición antigua ANTES de reservar la
    // nueva, y deja su evidencia positiva consolidada (la petición antigua
    // era rastreada). Su cierre posterior con `cancelled` es legítimo aunque
    // la petición ya no esté en el slot activo.
    let fx = Fixture::new("e1-sustitucion");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    // Turno rastreado de generación 1 (worker generando). El id sembrado no
    // choca con el contador del manager (la reserva nueva genera `inf-1`).
    let _emisor = sembrar_activa(&fx.manager, "inf-9");
    sembrar_rastreo(&fx.gateway, "inf-9", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-9");

    // Sustitución REAL por cambio de generación: la reserva cancela la
    // antigua, emite su terminal y reserva la nueva.
    let ticket = fx
        .manager
        .reserve_admission(2, true)
        .expect("la generación 2 sustituye a la 1");
    ticket.abort(); // limpieza: la nueva admisión no se confirma.

    // La sustitución dejó la evidencia positiva del terminal `cancelled`.
    assert_eq!(
        fx.manager.recorded_terminal_outcome("inf-9"),
        Some(TerminalOutcome::Cancelled)
    );

    // El cierre del turno sustituido con su desenlace REAL es legítimo.
    let record = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-9",
            "msg-a1",
            finish_dto(MessageStatus::Cancelled, "sustituido", None),
        )
        .expect("la sustitución deja evidencia: el cierre es legítimo");
    assert_eq!(record.status, Some(MessageStatus::Cancelled));
}

// ---------------------------------------------------------------------------
// T0.I3.2-E — E2: la confirmación se vincula al resultado real de la inferencia
// ---------------------------------------------------------------------------

#[test]
fn confirmacion_rechaza_el_desenlace_contradictorio_del_worker() {
    // E2 de I3.2-E: coincidir requestId/messageId/conversationId no
    // demuestra que el estado terminal aportado por el consumidor sea
    // legítimo. El desenlace REAL emitido por el worker se correlaciona UNO
    // A UNO con el estado declarado: un cierre terminal contradictorio se
    // rechaza (`terminalOutcomeMismatch`) sin escribir y sin levantar
    // exclusión —tanto con la evidencia en el emisor activo (terminal emitido
    // antes de finalizar la tarea) como consolidada.
    let fx = Fixture::new("e2-contradiccion");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    let emitter = sembrar_activa(&fx.manager, "inf-1");
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    let antes = instantanea(&fx.storage);

    // El worker completó de verdad (terminal emitido, tarea aún viva).
    emitter.terminal(InferenceEventDto::Completed {
        request_id: "inf-1".to_string(),
    });

    // Declarar `cancelled` contradice el desenlace real: rechazo SIN escribir.
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Cancelled, "final", None),
        )
        .expect_err("un cierre que contradice el desenlace real se rechaza");
    assert_eq!(error.code(), "terminalOutcomeMismatch");
    assert_eq!(instantanea(&fx.storage), antes, "cero efectos");

    // Desmontaje real: la evidencia se consolida; el cierre contradictorio
    // sigue rechazado y el legítimo confirma.
    fx.manager.finish("inf-1");
    let error = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Failed, "final", None),
        )
        .expect_err("seguir contradiciendo el desenlace real también se rechaza");
    assert_eq!(error.code(), "terminalOutcomeMismatch");
    assert_eq!(instantanea(&fx.storage), antes, "cero efectos");

    // El cierre con el desenlace REAL confirma (y levanta la exclusión).
    let record = fx
        .gateway
        .confirm_terminal_write(
            &fx.session,
            "conv-1",
            "inf-1",
            "msg-a1",
            finish_dto(MessageStatus::Completed, "final", None),
        )
        .expect("el cierre con el desenlace real es legítimo");
    assert_eq!(record.status, Some(MessageStatus::Completed));
    let reserva = fx
        .manager
        .reserve_reconciliation(None)
        .expect("la confirmación verificada levanta la exclusión");
    drop(reserva);
}

// ---------------------------------------------------------------------------
// T0.I3.2-E — E3: abandono sin liberación indebida + linearización por par
// ---------------------------------------------------------------------------

#[test]
fn abandon_rechazado_mientras_el_worker_genera_y_luego_recupera() {
    // E3 de I3.2-E: abandonar la escritura terminal mientras el worker SIGUE
    // generando liberaría la exclusión de forma indebida (la inferencia aún
    // produce y su terminal legítimo aún no se emite): se rechaza
    // (`workerStillGenerating`) sin tocar la base, las huellas ni el
    // rastreo. La reclamación se libera (el par sigue reintentable). Cuando
    // el worker emite su terminal y se desmonta, el abandono se admite y el
    // turno queda recuperable.
    let fx = Fixture::new("e3-generando");
    fx.seed_conversacion("conv-1");
    fx.seed_mensaje(
        "conv-1",
        "msg-a1",
        MessageRole::Assistant,
        Some(MessageStatus::Streaming),
        None,
    );
    let emitter = sembrar_activa(&fx.manager, "inf-1");
    sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
    sembrar_unconfirmed(&fx.manager, "inf-1");
    let antes = instantanea(&fx.storage);

    // Worker generando: el abandono se rechaza.
    let error = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect_err("abandonar con el worker generando es liberación indebida");
    assert_eq!(error.code(), "workerStillGenerating");
    assert_eq!(instantanea(&fx.storage), antes, "cero efectos");
    let estado = fx
        .manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(estado.unconfirmed.iter().any(|id| id == "inf-1"));
    drop(estado);

    // El rechazo liberó la reclamación: un segundo abandono llega al MISMO
    // diagnóstico (no a `turnOperationPending`).
    let error = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect_err("sigue generando: mismo diagnóstico");
    assert_eq!(error.code(), "workerStillGenerating");

    // El worker emite su terminal y se desmonta: el abandono se admite.
    emitter.terminal(InferenceEventDto::Cancelled {
        request_id: "inf-1".to_string(),
    });
    fx.manager.finish("inf-1");
    let abandonado = fx
        .gateway
        .abandon_terminal_write(&fx.session, "inf-1", "conv-1", "msg-a1")
        .expect("con el worker fuera del slot el abandono se admite");
    assert!(!abandonado.confirmed);
    assert_eq!(abandonado.record.status, Some(MessageStatus::Streaming));

    // Y el turno queda recuperable con el desenlace honesto.
    let reconciled = fx
        .gateway
        .reconcile_interrupted_turn(
            &fx.session,
            reconcile_input(
                "conv-1",
                "msg-a1",
                Some("inf-1"),
                recovered_finish(MessageStatus::Disconnected),
            ),
        )
        .expect("el turno abandonado es recuperable");
    assert!(reconciled.written);
    assert_eq!(reconciled.record.status, Some(MessageStatus::Disconnected));
}

#[test]
fn confirmacion_y_abandono_concurrentes_del_mismo_par_se_serializan() {
    // E3 de I3.2-E (linearización por par): una confirmación y un abandono
    // concurrentes del MISMO par no se entremezlan. El desenlace determinista
    // es el multiset: exactamente una operación surtió efecto (ganadora de
    // la reclamación) y la otra fue rechazada (`turnOperationPending` si la
    // reclamación seguía tomada, `untrackedTurn` si la ganadora ya consumió
    // la entrada). El estado final es coherente con la ganadora: si ganó la
    // confirmación, el mensaje quedó terminal exacto; si ganó el abandono, el
    // mensaje sigue NO terminal y las huellas quedaron liberadas. En ambos
    // casos la exclusión global queda levantada.
    for intento in 0..8 {
        let fx = Fixture::new(&format!("e3-serializacion-{intento}"));
        fx.seed_conversacion("conv-1");
        fx.seed_mensaje(
            "conv-1",
            "msg-a1",
            MessageRole::Assistant,
            Some(MessageStatus::Streaming),
            None,
        );
        sembrar_rastreo(&fx.gateway, "inf-1", "conv-1", "msg-a1");
        sembrar_unconfirmed(&fx.manager, "inf-1");
        sembrar_evidencia(&fx.manager, "inf-1", TerminalOutcome::Completed);

        let barrier = Arc::new(Barrier::new(3));
        let (tx_confirm, rx_confirm) = mpsc::channel();
        let (tx_abandon, rx_abandon) = mpsc::channel();

        let gateway = Arc::clone(&fx.gateway);
        let session = fx.session.clone();
        let barrier_confirm = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier_confirm.wait();
            let resultado = gateway.confirm_terminal_write(
                &session,
                "conv-1",
                "inf-1",
                "msg-a1",
                finish_dto(MessageStatus::Completed, "final", None),
            );
            let _ = tx_confirm.send(resultado);
        });
        let gateway = Arc::clone(&fx.gateway);
        let session_abandono = fx.session.clone();
        let barrier_abandon = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier_abandon.wait();
            let resultado =
                gateway.abandon_terminal_write(&session_abandono, "inf-1", "conv-1", "msg-a1");
            let _ = tx_abandon.send(resultado);
        });

        barrier.wait();
        let confirmacion = rx_confirm
            .recv_timeout(SAFETY_TIMEOUT)
            .expect("la confirmación se resuelve");
        let abandono = rx_abandon
            .recv_timeout(SAFETY_TIMEOUT)
            .expect("el abandono se resuelve");

        // Exactamente una operación surtió efecto; la otra fue rechazada por
        // la linearización por par.
        let confirmacion_gano = confirmacion.is_ok();
        let ok_count = usize::from(confirmacion_gano) + usize::from(abandono.is_ok());
        assert_eq!(
            ok_count, 1,
            "intento {intento}: {confirmacion:?} / {abandono:?}"
        );

        // El estado final es coherente con la ganadora; la perdedora viaja
        // con un desenlace de la serialización por par.
        let status = fx.mensajes("conv-1")[0].status;
        if confirmacion_gano {
            let record = confirmacion.expect("ganadora");
            let rechazado = abandono.expect_err("rechazado");
            assert_eq!(
                record.status,
                Some(MessageStatus::Completed),
                "intento {intento}"
            );
            assert_eq!(
                status,
                Some(MessageStatus::Completed),
                "intento {intento}: la confirmación ganó"
            );
            assert!(
                matches!(
                    rechazado,
                    SessionGatewayError::TurnOperationPending { .. }
                        | SessionGatewayError::UntrackedTurn { .. }
                ),
                "intento {intento}: desenlace esperado de la serialización: {rechazado:?}"
            );
        } else {
            let abandonado = abandono.expect("ganadora");
            let rechazada = confirmacion.expect_err("rechazada");
            assert!(
                !abandonado.confirmed,
                "intento {intento}: el mensaje no se escribió"
            );
            assert_eq!(
                status,
                Some(MessageStatus::Streaming),
                "intento {intento}: el abandono ganó"
            );
            assert!(
                matches!(
                    rechazada,
                    SessionGatewayError::TurnOperationPending { .. }
                        | SessionGatewayError::UntrackedTurn { .. }
                ),
                "intento {intento}: desenlace esperado de la serialización: {rechazada:?}"
            );
        }
        // En ambos desenlaces: huellas olvidadas, rastreo consumido y la
        // exclusión global levantada.
        let estado = fx
            .manager
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(estado.unconfirmed.is_empty(), "intento {intento}");
        drop(estado);
        assert!(
            fx.gateway
                .tracked
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .is_empty(),
            "intento {intento}"
        );
        let reserva = fx
            .manager
            .reserve_reconciliation(None)
            .expect("la exclusión quedó levantada");
        drop(reserva);
    }
}

// ---------------------------------------------------------------------------
// T0.I3.2-D — invalidación concurrente con la preparación del turno
// ---------------------------------------------------------------------------

#[test]
fn invalidacion_concurrente_con_begin_turn_desempata_de_forma_coherente() {
    // La preparación del turno (`begin_turn`) corre bajo una sola toma de
    // bloqueo de la autoridad: una invalidación concurrente NO puede
    // intercalarse dentro del circuito. Los dos desenlaces posibles son
    // limpios y coherentes:
    // - la invalidación gana: el circuito ni se ejecuta (cero filas,
    //   `authorityInvalidated`);
    // - el turno gana: se persiste y admite bajo autoridad vigente, y toda
    //   operación posterior queda rechazada por la autoridad invalidada.
    // En ningún caso hay filas sin admisión ni admisión sin filas.
    for intento in 0..8 {
        let fx = Fixture::new(&format!("invalidacion-concurrente-{intento}"));
        fx.seed_conversacion("conv-1");
        let barrier = Arc::new(Barrier::new(3));
        let (tx_turno, rx_turno) = mpsc::channel();
        let (tx_auth, rx_auth) = mpsc::channel();

        let gateway = Arc::clone(&fx.gateway);
        let session = fx.session.clone();
        let barrier_turn = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier_turn.wait();
            let sink: Arc<dyn ChatEventSink> = ChannelSink::paired().0;
            let resultado = gateway.begin_turn(
                &session,
                turn_input(
                    "conv-1",
                    user_msg("msg-u1", "hola", 1000),
                    assistant_msg("msg-a1", 1001),
                    // Puerto sin servidor: el worker fallará después (terminal
                    // `failed`), irrelevante para lo que esta prueba fija.
                    9,
                    "hola",
                    sink,
                ),
            );
            let _ = tx_turno.send(resultado);
        });
        let authority = Arc::clone(&fx.authority);
        let barrier_auth = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier_auth.wait();
            let _ = tx_auth.send(authority.invalidate());
        });

        // El hilo principal participa en la barrera: los dos hilos solo se
        // sueltan a la vez (la carrera es real, no secuenciada).
        barrier.wait();
        let invalidacion = rx_auth
            .recv_timeout(SAFETY_TIMEOUT)
            .expect("la invalidación debe resolverse");
        invalidacion.expect("invalidar la autoridad vigente");
        let resultado = rx_turno
            .recv_timeout(SAFETY_TIMEOUT)
            .expect("el turno debe resolverse");

        let mensajes = fx.mensajes("conv-1");
        let assistants: Vec<_> = mensajes
            .iter()
            .filter(|m| m.role == MessageRole::Assistant)
            .collect();
        match resultado {
            Ok(ack) => {
                // El turno ganó la carrera: persistido Y admitido (misma
                // autoridad), con su par rastreado.
                assert_eq!(assistants.len(), 1, "intento {intento}");
                assert!(
                    fx.gateway
                        .tracked
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .contains_key(&ack.request_id)
                );
                // La autoridad ya está invalidada: toda operación posterior
                // rechazada con cero efectos.
                let error = fx
                    .gateway
                    .confirm_terminal_write(
                        &fx.session,
                        "conv-1",
                        &ack.request_id,
                        "msg-a1",
                        finish_dto(MessageStatus::Completed, "final", None),
                    )
                    .expect_err("la autoridad invalidada rechaza la confirmación");
                assert!(matches!(
                    error,
                    SessionGatewayError::Authority(AuthorityError::AuthorityInvalidated)
                ));
            }
            Err(SessionGatewayError::Authority(AuthorityError::AuthorityInvalidated)) => {
                // La invalidación ganó: el circuito ni se ejecutó.
                assert!(assistants.is_empty(), "intento {intento}");
            }
            other => panic!("intento {intento}: desenlace inesperado: {other:?}"),
        }
    }
}
