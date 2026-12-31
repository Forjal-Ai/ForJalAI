//! Pruebas de la primitiva aislada de coordinación (T0.I3.2-B).
//!
//! Convenciones (heredadas de `chat_ipc/tests.rs`, `authority/tests.rs` y
//! `storage/guarded_tests.rs`):
//!
//! - **Deterministas**: la concurrencia se coordina con `Barrier` y canales
//!   (`mpsc`), nunca con sleeps ni relojes. Las esperas usan `recv_timeout`
//!   como límite de seguridad, no como mecanismo de sincronización.
//! - **Sin motores reales**: los servidores HTTP son los efímeros de
//!   `http::test_server`. Los estados de inferencia que conviene fijar sin
//!   carreras se siembran como entradas sintéticas **en las estructuras
//!   reales** del manager (nunca en registros paralelos).
//! - **SQLite real** solo en la prueba de «cero cambios ante rechazos»,
//!   contra una base temporal aislada (jamás la de la aplicación).
//! - **Fail-closed observable**: cada rechazo se comprueba por su código
//!   estable y, donde aplica, por la ausencia de efectos sobre el estado.
//! - Ejecutar con `--test-threads=1` (convención del proyecto).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::engines::chat::{ChatHttpClient, ChatMessage, ChatRequest, ChatRole};
use crate::engines::http::test_server::{chunked_response, spawn_chunked};
use crate::storage::ipc::{NewConversationInputDto, NewMessageInputDto};
use crate::storage::{
    ConversationSummary, ConversationWithMessages, DB_FILE_NAME, MessageRole, MessageStatus,
    StorageState,
};

use super::super::{
    ActiveEntry, ChatCancelOutcome, ChatEventSink, FinishedEntry, InferenceEventDto,
    InferenceManager, RequestEmitter, SinkClosed,
};
use super::ReconciliationReservation;

/// Límite de seguridad para las esperas por canal (mismo contrato que en
/// `authority/tests.rs` y `storage/guarded_tests.rs`): en el funcionamiento
/// normal nunca se dispara; solo se alcanza ante una regresión, con lo que la
/// prueba falla de forma llamativa en lugar de bloquearse indefinidamente.
const SAFETY_TIMEOUT: Duration = Duration::from_secs(8);

// ---------------------------------------------------------------------------
// Ayudantes de inferencia (mismo patrón que `chat_ipc/tests.rs`)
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
/// `chat_ipc/tests.rs`).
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

/// Descarta eventos hasta observar el primer `delta` (antes puede venir el
/// `meta` del motor).
fn wait_delta(rx: &mpsc::Receiver<InferenceEventDto>) {
    loop {
        if matches!(recv(rx), InferenceEventDto::Delta { .. }) {
            return;
        }
    }
}

/// Siembra una entrada activa sintética **en el estado real** del manager
/// (la misma estructura que usa producción): la prueba controla exactamente
/// qué estado lee la primitiva sin carreras de HTTP. Devuelve el emisor de
/// la entrada sembrada.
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
/// lista real del manager (T0.I3.2-C): la huella que sostiene la exclusión
/// de reconciliación hasta la confirmación verificada de la escritura.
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
/// `ipc_tests.rs`/`guarded_tests.rs`: los ficheros `-wal`/`-shm` pueden
/// seguir retenidos al cerrar).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = loop {
            let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = std::env::temp_dir()
                .join("lawa-reconciliation-tests")
                .join(format!(
                    "lawa-reconciliation-{tag}-{}-{n}",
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
            thread::sleep(Duration::from_millis(25));
        }
    }
}

/// Instantánea completo de la base (lecturas directas, sin guarda) para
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

// ---------------------------------------------------------------------------
// Inferencia reservada/activa frente a la reserva de reconciliación
// ---------------------------------------------------------------------------

#[test]
fn inferencia_reservada_bloquea_la_reserva_de_reconciliacion() {
    // `start()` ocupa el slot activo de forma síncrona antes de devolver:
    // desde ese instante la reconciliación no puede reservarse. El servidor
    // bloqueado garantiza que la inferencia sigue viva al comprobar.
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let ack = manager
        .start(port, 1, "perfil-1", request("hola"), true, sink)
        .expect("debería aceptar la petición");
    assert!(matches!(recv(&rx), InferenceEventDto::Started { .. }));

    let error = manager
        .reserve_reconciliation(None)
        .expect_err("una inferencia reservada bloquea la reconciliación");
    assert_eq!(error.code(), "inferenceActive");

    // La reserva rechazada no dejó nada atrás: la cancelación de limpieza
    // funciona con normalidad.
    manager.cancel(&ack.request_id).expect("limpieza");
}

#[test]
fn inferencia_activa_en_streaming_bloquea_la_reserva() {
    // Inferencia a mitad de generación (primer delta observado, segunda
    // lectura bloqueada): la reconciliación tampoco puede reservarse.
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let ack = manager
        .start(port, 1, "perfil-1", request("hola"), true, sink)
        .expect("debería aceptar la petición");
    assert!(matches!(recv(&rx), InferenceEventDto::Started { .. }));
    wait_delta(&rx);

    let error = manager
        .reserve_reconciliation(None)
        .expect_err("una inferencia activa bloquea la reconciliación");
    assert_eq!(error.code(), "inferenceActive");

    manager.cancel(&ack.request_id).expect("limpieza");
}

#[test]
fn la_reserva_de_reconciliacion_bloquea_una_inferencia_nueva() {
    // Reserva vigente → toda admisión de inferencia se rechaza con código
    // estable y sin emitir ningún evento (el rechazo ocurre antes de crear
    // emisor alguno). Al liberar, la admisión vuelve.
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let manager = manager();
    let reserva = manager
        .reserve_reconciliation(None)
        .expect("estado claro: la reserva debe concederse");

    let (sink, rx) = ChannelSink::paired();
    let error = manager
        .start(port, 1, "perfil-1", request("hola"), true, sink)
        .expect_err("una reserva vigente bloquea la admisión");
    assert_eq!(error.code, "reconciliationPending");
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "una petición rechazada no emite nada"
    );

    reserva.release().expect("liberación explícita");
    let (sink2, _rx2) = ChannelSink::paired();
    let ack = manager
        .start(port, 1, "perfil-1", request("hola"), true, sink2)
        .expect("tras liberar la admisión vuelve");
    manager.cancel(&ack.request_id).expect("limpieza");
}

#[test]
fn una_segunda_reserva_mientras_hay_una_vigente_se_rechaza() {
    // La exclusión es global: una sola reconciliación a la vez, y el rechazo
    // identifica la reserva vigente.
    let manager = manager();
    let primera = manager
        .reserve_reconciliation(None)
        .expect("primera reserva");
    let error = manager
        .reserve_reconciliation(None)
        .expect_err("segunda reserva concurrente");
    assert_eq!(error.code(), "reconciliationReserved");
    assert!(
        error.message().contains(&primera.ticket().to_string()),
        "el rechazo debe identificar la reserva vigente: {}",
        error.message()
    );
    drop(primera);
}

// ---------------------------------------------------------------------------
// Carrera: inferencia contra reconciliación (un solo ganador)
// ---------------------------------------------------------------------------

#[test]
fn intento_simultaneo_de_inferencia_y_reconciliacion_desempata_con_un_solo_ganador() {
    // Dos hilos sincronizados con barrera: uno lanza una inferencia real y
    // otro intenta reservar la reconciliación. Como la comprobación y la
    // reserva/admisión ocurren en la misma sección crítica, exactamente uno
    // puede ganar; el perdedor recibe el código estable correspondiente.
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let manager = manager();

    let barrier = Arc::new(Barrier::new(2));
    let (tx_inferencia, rx_inferencia) = mpsc::channel();
    let (tx_reserva, rx_reserva) = mpsc::channel();

    let manager_a = Arc::clone(&manager);
    let barrier_a = Arc::clone(&barrier);
    thread::spawn(move || {
        barrier_a.wait();
        let (sink, _rx) = ChannelSink::paired();
        let resultado = manager_a.start(port, 1, "perfil-1", request("hola"), true, sink);
        let _ = tx_inferencia.send(resultado);
    });

    let manager_b = Arc::clone(&manager);
    let barrier_b = Arc::clone(&barrier);
    thread::spawn(move || {
        barrier_b.wait();
        let resultado = manager_b.reserve_reconciliation(None);
        let _ = tx_reserva.send(resultado);
    });

    let inferencia = rx_inferencia
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("el hilo de inferencia debe terminar");
    let reserva = rx_reserva
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("el hilo de reserva debe terminar");

    match (inferencia, reserva) {
        (Ok(ack), Err(error)) => {
            // Ganó la inferencia: la reserva rechaza por estado real. El
            // código depende del punto en que la reserva consultó el estado:
            // - si la admisión ya ocupó el slot activo → `inferenceActive`;
            // - si la admisión estaba EN PREPARACIÓN (reservada, aún sin
            //   confirmar): `start()` son DOS secciones críticas separadas
            //   (reserva y confirmación) y la reserva de reconciliación puede
            //   consultar en la ventana legible entre ambas →
            //   `admissionPending`.
            // Ambos son el código estable correspondiente a un perdedor
            // COHERENTE: la inferencia ganó (quedó en preparación o ya
            // activa) y la reconciliación fue rechazada (exactamente un
            // ganador). La
            // aserción original sólo cubría el primer caso: un desenlace
            // alcanzable por la propia carrera de la prueba quedaba sin
            // contemplar. Prueba COMPLETADA en I3.2-E (no aserción rebajada:
            // el conjunto de rechazos legítimos se completa, no se suaviza).
            assert!(
                matches!(error.code(), "inferenceActive" | "admissionPending"),
                "código de perdedor inesperado para la carrera: {}",
                error.code()
            );
            manager.cancel(&ack.request_id).expect("limpieza");
        }
        (Err(start_error), Ok(reserva)) => {
            // Ganó la reconciliación: la admisión rechaza con código estable.
            assert_eq!(start_error.code, "reconciliationPending");
            drop(reserva);
        }
        (inferencia, reserva) => panic!(
            "exactamente un ganador debe prevalecer: inferencia={inferencia:?}, reserva={reserva:?}"
        ),
    }
}

// ---------------------------------------------------------------------------
// Cancelación pedida y terminaciones con escritura pendiente
// ---------------------------------------------------------------------------

#[test]
fn cancelacion_pedida_no_hace_segura_la_reconciliacion() {
    // Una cancelación pedida NO es una inferencia terminada: el flag sube y
    // la tarea se aborta, pero el slot solo se libera cuando el guard del
    // worker desmonta la entrada. Hasta entonces la reserva rechaza.
    let manager = manager();
    sembrar_activa(&manager, "inf-1");

    let resultado = manager.cancel("inf-1").expect("cancelación pedida");
    assert_eq!(resultado.outcome, ChatCancelOutcome::Cancelled);

    let error = manager
        .reserve_reconciliation(None)
        .expect_err("la cancelación pedida aún no ha terminado la inferencia");
    assert_eq!(error.code(), "cancellationPending");
}

#[test]
fn terminal_emitido_sin_desmontar_bloquea_la_reserva() {
    // El worker emitió su terminal pero el guard aún no lo desmonta: la
    // escritura terminal puede estar en vuelo. Mismo criterio que una
    // petición ya en la ventana de finalizados.
    let manager = manager();
    let emitter = sembrar_activa(&manager, "inf-1");
    emitter.terminal(InferenceEventDto::Cancelled {
        request_id: "inf-1".to_string(),
    });

    let error = manager
        .reserve_reconciliation(None)
        .expect_err("un terminal sin desmontar bloquea la reconciliación");
    assert_eq!(error.code(), "terminalWritePending");
}

#[test]
fn escritura_terminal_pendiente_tras_salir_de_la_lista_activa_bloquea() {
    // Cierre legítimo: la inferencia ya salió de la lista activa y su
    // terminal quedó registrado en la ventana. El backend no sabe si el
    // consumidor ya persistió el mensaje terminal: la política conservadora
    // bloquea la reserva (el cierre de recuperación es cosa del consumidor
    // futuro con reserva concedida, nunca de esta huella).
    let manager = manager();
    sembrar_terminada(&manager, "inf-terminada");

    let error = manager
        .reserve_reconciliation(Some("inf-terminada"))
        .expect_err("la escritura terminal pendiente bloquea la reconciliación");
    assert_eq!(error.code(), "terminalWritePending");
}

// ---------------------------------------------------------------------------
// El identificador del consumidor nunca prueba seguridad
// ---------------------------------------------------------------------------

#[test]
fn request_id_desconocido_o_ausente_no_prueba_seguridad() {
    // Con una inferencia activa real en el estado, ningún identificador que
    // el consumidor aporte —desconocido, ausente o el activo mismo— puede
    // hacer segura la reserva: la exclusión es global y solo lee estado real.
    let manager = manager();
    sembrar_activa(&manager, "inf-viva");

    for hint in [None, Some("inf-9999"), Some("inf-viva")] {
        let error = manager
            .reserve_reconciliation(hint)
            .expect_err("el estado real debe bloquear la reserva");
        assert_eq!(error.code(), "inferenceActive");
    }

    // A la inversa: con el estado real claro, un id desconocido tampoco
    // bloquea —la seguridad la da solo el estado global, nunca el id—.
    let libre: Arc<InferenceManager> = Arc::new(InferenceManager::with_client(stream_client()));
    let reserva = libre
        .reserve_reconciliation(Some("inf-9999"))
        .expect("estado global claro: la reserva se concede");
    drop(reserva);
}

// ---------------------------------------------------------------------------
// Credencial de reserva: liberación, invalidación y red de seguridad
// ---------------------------------------------------------------------------

#[test]
fn release_explicito_leva_la_exclusion() {
    let manager = manager();
    let reserva = manager
        .reserve_reconciliation(None)
        .expect("primera reserva");
    let ticket = reserva.ticket();
    reserva.release().expect("liberación explícita");

    // La exclusión se levantó: una nueva reserva se concede (con ticket
    // distinto; los tickets son monótonos por manager).
    let nueva = manager
        .reserve_reconciliation(None)
        .expect("tras liberar, nueva reserva");
    assert_ne!(nueva.ticket(), ticket);
    drop(nueva);
}

#[test]
fn credencial_ajena_o_invalidada_se_rechaza() {
    let manager = manager();
    let reserva = manager
        .reserve_reconciliation(None)
        .expect("reserva vigente");
    let ticket = reserva.ticket();

    // Credencial forjada (otro ticket): no puede liberar la reserva ajena y
    // la vigente sigue intacta.
    let forjada = ReconciliationReservation {
        manager: Arc::clone(&manager),
        ticket: ticket + 100,
    };
    let error = forjada
        .release()
        .expect_err("una credencial ajena no debe liberar");
    assert_eq!(error.code(), "invalidReservation");
    let sigue = manager
        .reserve_reconciliation(None)
        .expect_err("la reserva vigente debe seguir bloqueando");
    assert_eq!(sigue.code(), "reconciliationReserved");

    // Liberación legítima: la credencial queda invalidada; un identificador
    // duplicado con el mismo ticket ya no sirve.
    drop(sigue);
    reserva.release().expect("liberación legítima");
    let duplicada = ReconciliationReservation {
        manager: Arc::clone(&manager),
        ticket,
    };
    let error = duplicada
        .release()
        .expect_err("la credencial liberada debe estar invalidada");
    assert_eq!(error.code(), "invalidReservation");
}

#[test]
fn el_drop_levanta_la_reserva_sin_release_explicito() {
    // Red de seguridad: si el consumidor olvida liberar (o su flujo termina
    // sin hacerlo), el `Drop` levanta la exclusión —la inferencia nunca
    // queda bloqueada para siempre—.
    let manager = manager();
    let reserva = manager
        .reserve_reconciliation(None)
        .expect("reserva inicial");
    drop(reserva);

    let nueva = manager
        .reserve_reconciliation(None)
        .expect("el drop debe haber levantado la exclusión");
    drop(nueva);
}

#[test]
fn fallo_del_consumidor_no_deja_la_reserva_colgada() {
    // Reserva concedida → el consumidor encuentra un error y aborta su
    // flujo → libera. La admisión de inferencias vuelve de inmediato: una
    // reserva fallida no puede bloquear el chat para siempre.
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let manager = manager();
    let reserva = manager
        .reserve_reconciliation(None)
        .expect("reserva inicial");

    // (Simulación del error del consumidor: el flujo aborta y libera.)
    reserva.release().expect("liberación tras el error");

    let (sink, _rx) = ChannelSink::paired();
    let ack = manager
        .start(port, 1, "perfil-1", request("hola"), true, sink)
        .expect("la inferencia debe volver a ser admisible");
    manager.cancel(&ack.request_id).expect("limpieza");
}

// ---------------------------------------------------------------------------
// Cero cambios en SQLite ante rechazos de coordinación
// ---------------------------------------------------------------------------

#[test]
fn el_rechazo_de_coordinacion_no_toca_sqlite() {
    // Base temporal real sembrada con un turno en curso. Con una inferencia
    // activa, la reserva de reconciliación se rechaza: la instantánea
    // completa de la base debe ser idéntica y el estado del manager no debe
    // quedar con ninguna reserva colgada.
    let dir = TempDir::new("rechazo-sqlite");
    let state = dir.open_state();
    state
        .conversation_create(NewConversationInputDto {
            id: "c1".to_string(),
            title: "Turno interrumpido".to_string(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: 1000,
            updated_at_ms: 1000,
        })
        .expect("siembra");
    state
        .message_append(
            "c1",
            NewMessageInputDto {
                id: "m1".to_string(),
                role: MessageRole::User,
                content: "Pregunta".to_string(),
                reasoning_content: None,
                status: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                created_at_ms: 2000,
                ..Default::default()
            },
        )
        .expect("siembra");
    state
        .message_append(
            "c1",
            NewMessageInputDto {
                id: "m2".to_string(),
                role: MessageRole::Assistant,
                content: "Parcial".to_string(),
                reasoning_content: None,
                status: Some(MessageStatus::Streaming),
                request_id: None,
                profile_id: None,
                model_id: None,
                created_at_ms: 3000,
                ..Default::default()
            },
        )
        .expect("siembra");

    let antes = instantanea(&state);

    let port = spawn_stalled_sse(Duration::from_secs(6));
    let manager = manager();
    let (sink, _rx) = ChannelSink::paired();
    let ack = manager
        .start(port, 1, "perfil-1", request("hola"), true, sink)
        .expect("siembra de inferencia activa");

    let error = manager
        .reserve_reconciliation(Some("inf-9999"))
        .expect_err("la inferencia activa bloquea la reserva");
    assert_eq!(error.code(), "inferenceActive");

    // Cero efectos: la base quedó byte a byte como estaba y el manager no
    // guardó ninguna reserva tras el rechazo.
    assert_eq!(
        instantanea(&state),
        antes,
        "todo rechazo debe ser sin efectos"
    );
    let guard = manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert_eq!(guard.reconciliation, None, "el rechazo no deja reserva");
    drop(guard);

    manager.cancel(&ack.request_id).expect("limpieza");
    // Orden explícito de limpieza: el estado de SQLite se suelta antes que
    // el directorio, para que su `Drop` (con reintentos por `-wal`/`-shm`
    // retenidos en Windows) encuentre los handles ya cerrados.
    drop(state);
    drop(dir);
}

// ---------------------------------------------------------------------------
// Defecto 3 de I3.2-C: la exclusión de un turno persistido no la levantan
// ni el tiempo ni un cancel tardío
// ---------------------------------------------------------------------------

#[test]
fn exclusion_de_escritura_sin_confirmar_solo_cede_con_confirmacion_verificada() {
    // Turno del gateway: entrada en la ventana de clasificación (cierre
    // legítimo del worker) + escritura terminal SIN confirmar en la lista
    // `unconfirmed` (la admisión pertenecía a un turno persistido).
    let manager = manager();
    sembrar_terminada(&manager, "inf-1");
    sembrar_unconfirmed(&manager, "inf-1");

    // Un cancel tardío clasifica `alreadyCompleted` y retira la entrada de
    // la ventana de CLASIFICACIÓN. Con la lógica anterior a I3.2-C eso
    // LIBRABA la exclusión, como si SQLite hubiera recibido el terminal:
    // la clasificación prueba conocimiento del evento terminal, no de la
    // escritura. La exclusión debe MANTENERSE.
    let resultado = manager.cancel("inf-1").expect("cancel clasificado");
    assert_eq!(resultado.outcome, ChatCancelOutcome::AlreadyCompleted);
    let error = manager
        .reserve_reconciliation(None)
        .expect_err("un cancel tardío no confirma la escritura terminal");
    assert_eq!(error.code(), "terminalWritePending");

    // La única vía que la levanta es la confirmación verificada de la
    // escritura terminal (la llama el gateway con el par rastreado).
    manager.forget_terminal_write("inf-1");
    let reserva = manager
        .reserve_reconciliation(None)
        .expect("la confirmación verificada levanta la exclusión");
    drop(reserva);
}

#[test]
fn escritura_sin_confirmar_bloquea_aunque_la_ventana_haya_expirado() {
    // La ventana de clasificación expira (60 s) o se acota (32 entradas),
    // pero eso es memoria de CLASIFICACIÓN: una escritura terminal sin
    // confirmar de un turno persistido mantiene la exclusión aunque la
    // ventana quede vacía.
    let manager = manager();
    sembrar_unconfirmed(&manager, "inf-persistido");

    let error = manager
        .reserve_reconciliation(Some("inf-persistido"))
        .expect_err("una escritura sin confirmar mantiene la exclusión");
    assert_eq!(error.code(), "terminalWritePending");

    // Olvidarla (confirmación verificada) la levanta: la pista del
    // consumidor no hace seguro el estado, pero la confirmación sí.
    manager.forget_terminal_write("inf-persistido");
    let reserva = manager
        .reserve_reconciliation(None)
        .expect("sin pendientes la reserva se concede");
    drop(reserva);
}
