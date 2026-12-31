//! Pruebas de la capa interna de protección de mutaciones (T0.I3.2-A).
//!
//! Convenciones (heredadas de `authority/tests.rs` e `ipc_tests.rs`):
//!
//! - **SQLite real**: todas las pruebas usan bases temporales aisladas,
//!   jamás la base de la aplicación ni simulacros del store.
//! - **Deterministas**: la concurrencia se coordina con `Barrier` y
//!   canales (`mpsc`), nunca con sleeps ni relojes. Las esperas usan
//!   `recv_timeout` como límite de seguridad, no como mecanismo de
//!   sincronización.
//! - **Fail-closed observable**: cada rechazo se comprueba por su variante
//!   estable, su código camelCase y la ausencia de efectos sobre la base
//!   (instantáneas completas antes/después).
//! - Ejecutar con `--test-threads=1` (convención del proyecto).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use crate::authority::{AuthorityError, SessionAuthority, SessionId};

use super::guarded::{GuardedMutationError, GuardedMutations};
use super::ipc::{
    MessageFinishInputDto, MessageProgressInputDto, NewConversationInputDto, NewMessageInputDto,
    StorageCommandError,
};
use super::{
    ConversationSummary, ConversationWithMessages, MessageRecord, MessageRole, MessageStatus,
    StorageState,
};

/// Límite de seguridad para las esperas por canal en las pruebas
/// concurrentes (mismo contrato que en `authority/tests.rs`): en el
/// funcionamiento normal nunca se dispara; solo se alcanza ante una
/// regresión, con lo que la prueba falla de forma llamativa en lugar de
/// bloquearse indefinidamente.
const SAFETY_TIMEOUT: Duration = Duration::from_secs(5);

static DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Directorio temporal con limpieza robusta en Windows (mismo patrón que
/// `ipc_tests.rs`: los ficheros `-wal`/`-shm` pueden seguir retenidos al
/// cerrar).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = loop {
            let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = std::env::temp_dir()
                .join("lawa-storage-guarded-tests")
                .join(format!(
                    "lawa-storage-guarded-{}-{}-{}",
                    tag,
                    std::process::id(),
                    n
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
        self.path.join(super::DB_FILE_NAME)
    }

    fn open_state(&self) -> StorageState {
        StorageState::open(&self.db_path())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..12 {
            if std::fs::remove_dir_all(&self.path).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

// ----------------------------------------------------------------------
// Constructores de conveniencia (mismo lenguaje del DTO que `ipc_tests.rs`)
// ----------------------------------------------------------------------

fn conv(id: &str, title: &str, updated_at_ms: i64) -> NewConversationInputDto {
    NewConversationInputDto {
        id: id.to_string(),
        title: title.to_string(),
        system_prompt: None,
        profile_id: None,
        model_id: None,
        created_at_ms: updated_at_ms,
        updated_at_ms,
    }
}

fn user_msg(id: &str, content: &str, created_at_ms: i64) -> NewMessageInputDto {
    NewMessageInputDto {
        id: id.to_string(),
        role: MessageRole::User,
        content: content.to_string(),
        reasoning_content: None,
        status: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms,
        ..Default::default()
    }
}

fn assistant_msg(id: &str, content: &str, created_at_ms: i64) -> NewMessageInputDto {
    NewMessageInputDto {
        id: id.to_string(),
        role: MessageRole::Assistant,
        content: content.to_string(),
        reasoning_content: None,
        status: Some(MessageStatus::Streaming),
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms,
        ..Default::default()
    }
}

fn progreso_vacio() -> MessageProgressInputDto {
    MessageProgressInputDto {
        content: None,
        reasoning_content: None,
        status: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        usage: None,
        timings: None,
    }
}

fn cierre(status: MessageStatus, content: &str) -> MessageFinishInputDto {
    MessageFinishInputDto {
        status,
        content: content.to_string(),
        reasoning_content: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        finish_reason: None,
        error: None,
        usage: None,
        timings: None,
    }
}

/// Identificador con formato canónico que **no** fue emitido por una
/// adquisición (solo pruebas): emula una sesión ajena. Mismo valor que el
/// helper homólogo de `authority/tests.rs`, pero construido por la ruta
/// estricta pública (`FromStr`), único camino disponible fuera del módulo
/// `authority`.
fn foreign_session_id() -> SessionId {
    "0123456789abcdef"
        .repeat(5)
        .parse()
        .expect("identificador de prueba con formato canónico")
}

// ----------------------------------------------------------------------
// Arnés: base temporal real + autoridad compartida + guard
// ----------------------------------------------------------------------

/// Base temporal real + una autoridad compartida + el guard sobre el
/// mismo estado. El `TempDir` se declara al final: se elimina después de
/// soltar el estado y el guard (los handles de SQLite deben estar ya
/// cerrados).
struct Fixture {
    state: Arc<StorageState>,
    authority: Arc<SessionAuthority>,
    guard: Arc<GuardedMutations>,
    /// Se declara al final para que su `Drop` ejecute después de soltar
    /// `state`, `authority` y `guard`: los handles de SQLite quedan ya
    /// cerrados antes de borrar el directorio. Nunca se lee.
    #[allow(dead_code)]
    dir: TempDir,
}

impl Fixture {
    fn nueva(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        let state = Arc::new(dir.open_state());
        let status = state.status();
        assert!(
            status.available,
            "la base de pruebas debía estar operativa: {:?}",
            status.error
        );
        let authority = Arc::new(SessionAuthority::new());
        let guard = Arc::new(GuardedMutations::new(
            Arc::clone(&authority),
            Arc::clone(&state),
        ));
        Self {
            state,
            authority,
            guard,
            dir,
        }
    }

    /// Propietario vigente (la primera adquisición debe conceder).
    fn propietario(&self) -> SessionId {
        self.authority
            .acquire()
            .expect("la primera adquisición debe conceder")
    }

    /// Siembra `c1` con un turno en curso: `m1` (usuario) y `m2`
    /// (asistente, streaming) — materia prima para todas las mutaciones.
    /// La siembra usa las lecturas/escrituras directas del estado: es
    /// preparación de la prueba, no el comportamiento bajo prueba.
    fn sembrar(&self) {
        self.state
            .conversation_create(conv("c1", "Turno en curso", 1000))
            .expect("siembra");
        self.state
            .message_append("c1", user_msg("m1", "Pregunta", 2000))
            .expect("siembra");
        self.state
            .message_append("c1", assistant_msg("m2", "Parcial", 3000))
            .expect("siembra");
    }

    /// Instantánea completo de la base (lecturas sin guarda) para
    /// comprobar «cero efectos» de todo rechazo: listado + conversación
    /// completa por cada fila.
    fn instantanea(
        &self,
    ) -> (
        Vec<ConversationSummary>,
        Vec<Option<ConversationWithMessages>>,
    ) {
        let list = self.state.conversations_list().expect("listado");
        let completos = list
            .iter()
            .map(|s| self.state.conversation_get(&s.id).expect("lectura"))
            .collect();
        (list, completos)
    }
}

/// Ejecuta todas las mutaciones con `session` sobre la fixture sembrada y
/// normaliza cada resultado a `Result<(), GuardedMutationError>` para
/// compararlas en bloque. Los ids apuntan a filas reales (`c1`/`m2`): un
/// rechazo por credencial no debe poder confundirse con un «no existe».
fn todas(guard: &GuardedMutations, session: &SessionId) -> [Result<(), GuardedMutationError>; 8] {
    [
        guard
            .conversation_create(session, conv("c-nueva", "Nueva", 9000))
            .map(|_| ()),
        guard
            .conversation_rename(session, "c1", "Renombrada")
            .map(|_| ()),
        guard
            .conversation_set_instructions(session, "c1", Some("Sé breve."))
            .map(|_| ()),
        guard
            .conversation_show_version(session, "c1", "m1")
            .map(|_| ()),
        guard.conversation_delete(session, "c1").map(|_| ()),
        guard
            .message_append(session, "c1", user_msg("m-nuevo", "Nuevo", 9000))
            .map(|_| ()),
        guard
            .message_progress(session, "m2", progreso_vacio())
            .map(|_| ()),
        guard
            .message_finish(session, "m2", cierre(MessageStatus::Completed, "Cierre"))
            .map(|_| ()),
    ]
}

// ----------------------------------------------------------------------
// Credencial legítima: todas las mutaciones persisten de verdad
// ----------------------------------------------------------------------

#[test]
fn las_mutaciones_con_credencial_legitima_persisten() {
    let f = Fixture::nueva("legitima");
    let owner = f.propietario();

    // 1. Creación.
    let creada = f
        .guard
        .conversation_create(&owner, conv("c1", "Título inicial", 1000))
        .expect("creación con credencial legítima");
    assert_eq!(creada.id, "c1");
    assert_eq!(creada.title, "Título inicial");

    // 2. Renombrado.
    assert!(
        f.guard
            .conversation_rename(&owner, "c1", "Nuevo título")
            .expect("renombrado con credencial legítima"),
        "renombrar una conversación existente es un cambio"
    );
    f.guard
        .conversation_set_instructions(&owner, "c1", Some("Sé breve."))
        .expect("instrucciones con credencial legítima");
    assert_eq!(
        f.state
            .conversation_get("c1")
            .unwrap()
            .unwrap()
            .conversation
            .system_prompt
            .as_deref(),
        Some("Sé breve.")
    );

    // 3. Inserción de mensaje de usuario (sin turno de inferencia).
    let m1 = f
        .guard
        .message_append(&owner, "c1", user_msg("m1", "Pregunta", 2000))
        .expect("append de usuario con credencial legítima");
    assert_eq!(m1.seq, 1);
    assert_eq!(m1.status, None);

    // 4. Inserción de mensaje asistente en streaming.
    let m2 = f
        .guard
        .message_append(&owner, "c1", assistant_msg("m2", "Parcial", 3000))
        .expect("append de asistente con credencial legítima");
    assert_eq!(m2.seq, 2);
    assert_eq!(m2.status, Some(MessageStatus::Streaming));

    // 5. Progreso parcial del turno en curso.
    let mut progreso = progreso_vacio();
    progreso.content = Some("Parcial más largo".to_string());
    let m2p = f
        .guard
        .message_progress(&owner, "m2", progreso)
        .expect("progreso con credencial legítima");
    assert_eq!(m2p.content, "Parcial más largo");
    assert_eq!(m2p.status, Some(MessageStatus::Streaming));

    // 6. Cierre terminal del turno.
    let m2f = f
        .guard
        .message_finish(
            &owner,
            "m2",
            cierre(MessageStatus::Completed, "Texto final"),
        )
        .expect("cierre con credencial legítima");
    assert_eq!(m2f.status, Some(MessageStatus::Completed));
    assert_eq!(m2f.content, "Texto final");

    // Verificación por lecturas sin guarda: todo se persistió de verdad
    // en la base temporal real.
    let list = f.state.conversations_list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].message_count, 2);
    let full = f.state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.conversation.title, "Nuevo título");
    assert_eq!(full.messages.len(), 2);
    assert_eq!(full.messages[1].status, Some(MessageStatus::Completed));
}

// ----------------------------------------------------------------------
// Rechazos por credencial: cero efectos sobre SQLite
// ----------------------------------------------------------------------

#[test]
fn cada_operacion_rechaza_una_credencial_ajena_sin_tocar_sqlite() {
    let f = Fixture::nueva("ajena");
    let _propietario = f.propietario(); // autoridad Active con propietario vigente
    f.sembrar();
    let antes = f.instantanea();
    let ajena = foreign_session_id();

    for resultado in todas(&f.guard, &ajena) {
        assert_eq!(
            resultado,
            Err(GuardedMutationError::Authority(AuthorityError::NotOwner)),
            "la autoridad vigente debe rechazar toda credencial ajena"
        );
        assert_eq!(resultado.unwrap_err().code(), "notOwner");
    }

    // Cero efectos: la base quedó exactamente como estaba.
    assert_eq!(f.instantanea(), antes);
}

#[test]
fn sin_autoridad_concedida_toda_mutacion_se_rechaza_sin_tocar_sqlite() {
    // Autoridad `Unowned`: ninguna sesión ha sido concedida todavía.
    let f = Fixture::nueva("sin-conceder");
    f.sembrar();
    let antes = f.instantanea();

    // Credencial con formato canónico que la autoridad nunca emitió.
    for resultado in todas(&f.guard, &foreign_session_id()) {
        assert_eq!(
            resultado,
            Err(GuardedMutationError::Authority(AuthorityError::NotOwner)),
            "sin propietario vigente, toda operación protegida se rechaza"
        );
    }

    assert_eq!(f.instantanea(), antes);
}

#[test]
fn tras_revocar_las_mutaciones_se_rechazan_sin_tocar_sqlite() {
    let f = Fixture::nueva("revocada");
    let owner = f.propietario();
    f.sembrar();
    let antes = f.instantanea();

    f.authority
        .revoke(&owner)
        .expect("revocación del propietario");

    // Estado terminal `Revoked`: la sesión retenida murió con la
    // revocación y no hay propietario vigente; `with_authority` rechaza
    // cualquier sesión presentada con `NotOwner` (la autoridad revocada
    // no se reabre: política de adquisición única).
    for resultado in todas(&f.guard, &owner) {
        assert_eq!(
            resultado,
            Err(GuardedMutationError::Authority(AuthorityError::NotOwner)),
            "tras revocar, la credencial ya no es vigente"
        );
        assert_eq!(resultado.unwrap_err().code(), "notOwner");
    }

    assert_eq!(f.instantanea(), antes);
}

#[test]
fn tras_invalidar_las_mutaciones_se_rechazan_sin_tocar_sqlite() {
    let f = Fixture::nueva("invalidada");
    let owner = f.propietario();
    f.sembrar();
    let antes = f.instantanea();

    f.authority.invalidate().expect("invalidación externa");

    // La invalidación es terminal y **precede** a la comprobación de
    // propietario: se rechaza con `AuthorityInvalidated` AUNQUE la
    // sesión presentada fuera la vigente antes de invalidar (la
    // credencial murió con la autoridad).
    for resultado in todas(&f.guard, &owner) {
        assert_eq!(
            resultado,
            Err(GuardedMutationError::Authority(
                AuthorityError::AuthorityInvalidated
            )),
            "la autoridad invalidada rechaza cualquier operación"
        );
        assert_eq!(resultado.unwrap_err().code(), "authorityInvalidated");
    }

    // Con cualquier otra sesión presentada el rechazo es el mismo: la
    // condición terminal precede a la comprobación de propietario.
    for resultado in todas(&f.guard, &foreign_session_id()) {
        assert_eq!(
            resultado,
            Err(GuardedMutationError::Authority(
                AuthorityError::AuthorityInvalidated
            ))
        );
    }

    assert_eq!(f.instantanea(), antes);
}

// ----------------------------------------------------------------------
// Errores originales del almacenamiento: se propagan intactos
// ----------------------------------------------------------------------

#[test]
fn los_errores_originales_del_almacen_se_propagan_intactos() {
    let f = Fixture::nueva("errores");
    let owner = f.propietario();
    f.sembrar();
    let antes = f.instantanea();

    // Renombrar una conversación que no existe: el error original del
    // store viaja sin transformar (mismo código estable y mensaje).
    match f
        .guard
        .conversation_rename(&owner, "fantasma", "Título")
        .unwrap_err()
    {
        GuardedMutationError::Storage(original) => {
            assert_eq!(original.code, "conversationNotFound");
            assert!(original.message.contains("fantasma"));
        }
        otro => panic!("el fallo del store debe viajar intacto, no como {otro:?}"),
    }

    // Insertar en una conversación que no existe.
    match f
        .guard
        .message_append(&owner, "fantasma", user_msg("m1", "Hola", 2000))
        .unwrap_err()
    {
        GuardedMutationError::Storage(original) => {
            assert_eq!(original.code, "conversationNotFound");
        }
        otro => panic!("el fallo del store debe viajar intacto, no como {otro:?}"),
    }

    // Creación duplicada: conflicto declarado, no actualización.
    match f
        .guard
        .conversation_create(&owner, conv("c1", "Segunda", 9000))
        .unwrap_err()
    {
        GuardedMutationError::Storage(original) => {
            assert_eq!(original.code, "conversationIdAlreadyExists");
        }
        otro => panic!("el fallo del store debe viajar intacto, no como {otro:?}"),
    }

    // Progreso sobre un mensaje que no existe.
    match f
        .guard
        .message_progress(&owner, "m-fantasma", progreso_vacio())
        .unwrap_err()
    {
        GuardedMutationError::Storage(original) => {
            assert_eq!(original.code, "messageNotFound");
        }
        otro => panic!("el fallo del store debe viajar intacto, no como {otro:?}"),
    }

    // Cierre terminal y segundo cierre con OTRO estado terminal:
    // conflicto terminal, con el estado anterior intacto.
    f.guard
        .message_finish(&owner, "m2", cierre(MessageStatus::Completed, "Cierre"))
        .expect("primer cierre con credencial legítima");
    match f
        .guard
        .message_finish(&owner, "m2", cierre(MessageStatus::Cancelled, "Otro"))
        .unwrap_err()
    {
        GuardedMutationError::Storage(original) => {
            assert_eq!(original.code, "terminalConflict");
            assert!(original.message.contains("m2"));
        }
        otro => panic!("el fallo del store debe viajar intacto, no como {otro:?}"),
    }

    // Ninguna operación fallida modificó la base más allá del cierre
    // legítimo ejecutado arriba (m2 quedó `completed` con «Cierre»).
    let full = f.state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.conversation.title, "Turno en curso");
    assert_eq!(full.messages.len(), 2);
    assert_eq!(full.messages[1].status, Some(MessageStatus::Completed));
    assert_eq!(full.messages[1].content, "Cierre");
    // El resto de la base es idéntica a la instantánea inicial salvo
    // exactamente el cierre legítimo: el listado conserva sus filas.
    let (list, _) = f.instantanea();
    let (lista_antes, _) = antes;
    assert_eq!(list.len(), lista_antes.len());
}

// ----------------------------------------------------------------------
// Concurrencia: invalidación en vuelo + operaciones retrasadas
// ----------------------------------------------------------------------

#[test]
fn invalidacion_concurrente_con_escritura_y_retrasos_no_dejan_estados_rotos() {
    let f = Fixture::nueva("concurrencia");
    let owner = f.propietario();
    f.sembrar();

    // Escritura real en vuelo contra la autoridad compartida. El orden
    // que gana la carrera no lo fija el test (la ventana de una
    // escritura SQLite es mínima y no tiene costura observable desde
    // fuera); lo que se comprueba es el **invariante**, que debe valer
    // en CUALQUIER orden: la invalidación no puede intercalarse en
    // mitad de la escritura. La exclusión en mitad de la operación ya
    // está demostrada de forma determinista en `authority/tests.rs`
    // (la revocación/invalidación concurrente espera a la operación
    // protegida).
    let barrier = Arc::new(Barrier::new(2));
    let (resultado_tx, resultado_rx) =
        mpsc::channel::<Result<MessageRecord, GuardedMutationError>>();

    let writer = {
        let guard = Arc::clone(&f.guard);
        let owner = owner.clone();
        let barrier = Arc::clone(&barrier);
        let resultado_tx = resultado_tx.clone();
        thread::spawn(move || {
            barrier.wait();
            let resultado = guard.message_finish(
                &owner,
                "m2",
                cierre(MessageStatus::Completed, "Texto final"),
            );
            // Si el receptor ya no existe (regresión), el hilo termina
            // igual: el join captura cualquier otro fallo.
            let _ = resultado_tx.send(resultado);
        })
    };

    let invalidator = {
        let authority = Arc::clone(&f.authority);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            authority.invalidate()
        })
    };

    // La invalidación siempre es exitosa: es terminal e idempotente, y
    // espera el mutex si la escritura está en vuelo.
    let inval = invalidator
        .join()
        .expect("la invalidación no debe paniquear");
    assert_eq!(inval, Ok(()));

    // La escritura responde con éxito o con el rechazo terminal; nunca
    // con un error intermedio (la clausura o completa o no llega a
    // ejecutarse).
    writer.join().expect("la escritura no debe paniquear");
    let escritura = resultado_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la escritura debe responder dentro del límite de seguridad");

    let completo = match escritura {
        Ok(m2) => {
            assert_eq!(m2.status, Some(MessageStatus::Completed));
            true
        }
        Err(GuardedMutationError::Authority(AuthorityError::AuthorityInvalidated)) => false,
        Err(otro) => panic!("la carrera solo admite éxito o invalidación: {otro:?}"),
    };

    // Invariante sin costura: la base refleja exactamente el resultado
    // de la escritura en vuelo — o cerró antes de que la invalidación
    // surtiera efecto, o quedó intacta. Nunca se mezcla.
    let full = f.state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(
        full.messages[1].status == Some(MessageStatus::Completed),
        completo,
        "la base debe reflejar exactamente el resultado de la escritura en vuelo"
    );

    // Operaciones RETRASADAS (las que llegan después de la carrera):
    // todas rechazadas con la autoridad invalidada y cero efectos sobre
    // la base.
    let despues = f.instantanea();
    for resultado in todas(&f.guard, &owner) {
        assert_eq!(
            resultado,
            Err(GuardedMutationError::Authority(
                AuthorityError::AuthorityInvalidated
            )),
            "toda operación retrasada debe rechazar con la autoridad invalidada"
        );
    }
    assert_eq!(f.instantanea(), despues);
}

// ----------------------------------------------------------------------
// Concurrencia determinista: la invalidación espera a la escritura en vuelo
// ----------------------------------------------------------------------

#[test]
fn la_invalidacion_determinista_espera_a_la_escritura_en_vuelo_y_rechaza_despues() {
    let f = Fixture::nueva("determinista");
    let owner = f.propietario();
    f.sembrar();

    // (1) La operación en vuelo se conduce por el núcleo real de
    // protección (`SessionAuthority::with_authority`), el mismo que invoca
    // `GuardedMutations::guarded`: la clausura se ejecuta CON el mutex de
    // la autoridad tomado, avisa de su entrada y espera una señal de
    // liberación; a continuación realiza la escritura SQLite real vía
    // `StorageState::message_finish` (el delegado del guard). Los métodos
    // del guard no tienen costura para pausar dentro de la clausura y
    // añadir una sería un mecanismo de prueba en un módulo de producción;
    // el guard en sí se ejercita en la fase posterior a la invalidación
    // (ruta real de rechazo).
    let (inside_tx, inside_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (op_tx, op_rx) =
        mpsc::channel::<Result<Result<MessageRecord, StorageCommandError>, AuthorityError>>();
    let writer = {
        let authority = Arc::clone(&f.authority);
        let state = Arc::clone(&f.state);
        let owner = owner.clone();
        thread::spawn(move || {
            let resultado = authority.with_authority(&owner, || {
                // Aquí ya se sostiene el mutex de la autoridad: aviso de
                // entrada (la sincronización la hace la señal, no el tiempo).
                inside_tx.send(()).expect("aviso de entrada");
                // Espera acotada de la liberación (límite de seguridad, no
                // mecanismo de sincronización).
                release_rx
                    .recv_timeout(SAFETY_TIMEOUT)
                    .expect("señal de liberación (límite de seguridad)");
                // (3) Escritura SQLite real: el delegado del guard.
                state.message_finish("m2", cierre(MessageStatus::Completed, "Texto final"))
            });
            // Si el receptor ya no existe (regresión), el hilo termina
            // igual: el join captura cualquier otro fallo.
            let _ = op_tx.send(resultado);
        })
    };

    // La operación entra y sostiene el mutex (espera acotada).
    inside_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la operación debe entrar (límite de seguridad)");

    // (2) La invalidación se intenta con la operación aún en vuelo: el
    // intento se anuncia por canal y su resultado viaja por otro. Con el
    // mutex tomado por la operación, la invalidación NO puede completar.
    let (intento_tx, intento_rx) = mpsc::channel::<()>();
    let (inval_tx, inval_rx) = mpsc::channel::<Result<(), AuthorityError>>();
    let invalidator = {
        let authority = Arc::clone(&f.authority);
        thread::spawn(move || {
            intento_tx.send(()).expect("aviso de intento");
            let _ = inval_tx.send(authority.invalidate());
        })
    };
    intento_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la invalidación debe intentarse (límite de seguridad)");
    assert!(
        matches!(inval_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
        "la invalidación no puede completar mientras la operación en vuelo sostiene el mutex"
    );

    // (3) Se libera la operación: la escritura real completa bajo el
    // mutex, la operación termina y lo suelta.
    release_tx.send(()).expect("señal de liberación");
    drop(release_tx);
    let op_resultado = op_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la operación en vuelo debe responder (límite de seguridad)");
    writer
        .join()
        .expect("la operación en vuelo no debe paniquear");

    // La operación en vuelo completó ENTERA: la autoridad la aceptó
    // (Ok exterior) y la escritura real persistió (Ok interior).
    let m2 = match op_resultado {
        Ok(Ok(m2)) => m2,
        otro => panic!("la operación en vuelo debe completar entera: {otro:?}"),
    };
    assert_eq!(m2.status, Some(MessageStatus::Completed));
    assert_eq!(m2.content, "Texto final");

    // (4) La invalidación completa: esperaba el mutex; al soltarlo la
    // operación, termina con éxito (terminal e idempotente).
    let inval = inval_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la invalidación debe completar (límite de seguridad)");
    invalidator
        .join()
        .expect("la invalidación no debe paniquear");
    assert_eq!(inval, Ok(()));

    // Contenido persistido: la escritura en vuelo quedó reflejada en la
    // base real (lecturas sin guarda).
    let full = f.state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.conversation.title, "Turno en curso");
    assert_eq!(full.messages.len(), 2);
    assert_eq!(full.messages[1].status, Some(MessageStatus::Completed));
    assert_eq!(full.messages[1].content, "Texto final");

    // (5) Operaciones posteriores: todas rechazadas por la autoridad
    // invalidada (ruta real del guard) y CERO efectos sobre la base
    // (instantánea completa antes/después).
    let despues = f.instantanea();
    for resultado in todas(&f.guard, &owner) {
        assert_eq!(
            resultado,
            Err(GuardedMutationError::Authority(
                AuthorityError::AuthorityInvalidated
            )),
            "toda operación posterior debe rechazar con la autoridad invalidada"
        );
        assert_eq!(resultado.unwrap_err().code(), "authorityInvalidated");
    }
    assert_eq!(f.instantanea(), despues);
}
