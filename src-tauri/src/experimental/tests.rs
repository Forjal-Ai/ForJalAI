//! Pruebas de la ruta experimental de IPC (T0.I3.3).
//!
//! Convenciones (heredadas del resto del crate):
//!
//! - **Deterministas**: las esperas del flujo vertical usan canales con
//!   límite de seguridad, nunca sleeps como mecanismo de sincronización.
//! - **Sin motores reales ni bases reales**: el destino es el motor de
//!   pruebas local de la propia ruta (loopback efímero) y las bases son
//!   temporales aisladas por prueba (jamás `<app-data>/conversations.sqlite3`).
//! - **Fail-closed observable**: cada rechazo se comprueba por su código
//!   estable y por la ausencia de efectos.
//! - Ejecutar con `--test-threads=1` (convención del proyecto).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::Url;

use crate::authority::{SessionAuthority, SessionId};
use crate::engines::basalt;
use crate::engines::chat::{ChatHttpClient, ChatMessage, ChatRequest, ChatRole, ChatStreamEnd};
use crate::engines::chat_ipc::session_gateway::{BeginTurnInput, ReconcileInput, RecoveredFinish};
use crate::engines::chat_ipc::{
    ChatCancelOutcome, ChatEventSink, InferenceEventDto, InferenceManager, SinkClosed,
};
use crate::storage::ipc::{MessageFinishInputDto, NewConversationInputDto, NewMessageInputDto};
use crate::storage::types::{
    MessageFinish, MessageProgress, NewConversation, NewMessage, StoredUsage,
};
use crate::storage::{ConversationStore, MessageRecord, MessageRole, MessageStatus, StoredError};

use super::engine::{EXPERIMENTAL_MODEL_ID, EngineScenario, ExperimentalEngine};
use super::{EXPERIMENTAL_WINDOW_LABEL, ExperimentalRuntime};

const LEGITIMATE_URL: &str = "http://localhost:1420/";
const OTHER_URL: &str = "http://localhost:9999/";

/// Límite de seguridad de las esperas del flujo vertical (mismo contrato que
/// `session_gateway/tests.rs`): en el funcionamiento normal nunca se alcanza.
const SAFETY_TIMEOUT: Duration = Duration::from_secs(15);

// ---------------------------------------------------------------------------
// Ayudantes
// ---------------------------------------------------------------------------

fn legitimate_url() -> Url {
    Url::parse(LEGITIMATE_URL).expect("URL legítima de prueba analizable")
}

fn other_url() -> Url {
    Url::parse(OTHER_URL).expect("URL ajena de prueba analizable")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("reloj del sistema")
        .as_millis() as i64
}

/// Directorio temporal aislado por prueba (nunca la base real ni la de otra
/// prueba): `<temp>/lawa-experimental-tests/<name>/conversations.sqlite3`.
fn test_db_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("lawa-experimental-tests")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir.join("conversations.sqlite3")
}

/// Runtime de prueba con motor de pruebas del escenario indicado y su
/// manager EXCLUSIVO expuesto (las pruebas de aislamiento/cancelación de
/// T0.I3.3-A lo necesitan para comprobar el cero efectos).
fn test_runtime_with_manager(
    name: &str,
    scenario: EngineScenario,
) -> (Arc<ExperimentalRuntime>, Arc<InferenceManager>) {
    let authority = Arc::new(SessionAuthority::new());
    let manager = Arc::new(InferenceManager::new());
    let engine = ExperimentalEngine::spawn(scenario);
    let runtime = Arc::new(ExperimentalRuntime::new(
        authority,
        Arc::clone(&manager),
        legitimate_url(),
        test_db_path(name),
        engine,
        super::StorageMode::Temporary,
    ));
    (runtime, manager)
}

/// Runtime de prueba con motor de pruebas del escenario indicado.
fn test_runtime(name: &str, scenario: EngineScenario) -> Arc<ExperimentalRuntime> {
    test_runtime_with_manager(name, scenario).0
}

/// Sink de prueba sobre canal (mismo patrón que `session_gateway/tests.rs`).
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

/// Crea una conversación y admite un turno contra el motor de pruebas de la
/// propia ruta (mismo circuito que el flujo vertical, reutilizado por las
/// pruebas de cancelación de T0.I3.3-A). Devuelve el `requestId` rastreado y
/// el canal de eventos del turno.
fn begin_test_turn(
    runtime: &ExperimentalRuntime,
    session: &SessionId,
    conversation_id: &str,
    assistant_message_id: &str,
) -> (String, mpsc::Receiver<InferenceEventDto>) {
    runtime
        .guarded()
        .conversation_create(
            session,
            NewConversationInputDto {
                id: conversation_id.to_string(),
                title: "Turno de prueba".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                updated_at_ms: now_ms(),
            },
        )
        .expect("creación bajo autoridad vigente");
    let (sink, rx) = collecting_sink();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let request = ChatRequest {
        model: EXPERIMENTAL_MODEL_ID.to_string(),
        messages: vec![ChatMessage::new(
            ChatRole::User,
            "mensaje de prueba".to_string(),
        )],
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    let ack = runtime
        .gateway()
        .begin_turn(
            session,
            BeginTurnInput {
                conversation_id,
                user_message: NewMessageInputDto {
                    id: format!("{conversation_id}-user"),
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
                    status: Some(MessageStatus::Submitting),
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: now_ms(),
                    ..Default::default()
                },
                port: runtime.test_engine_port(),
                generation: 0,
                profile_id: "experimental-test-engine",
                request,
                stream: true,
                sink: dyn_sink,
            },
        )
        .expect("turno admitido bajo autoridad vigente");
    (ack.request_id, rx)
}

// ---------------------------------------------------------------------------
// Ciclo de vida del documento (máquina de estados)
// ---------------------------------------------------------------------------

#[test]
fn la_primera_navegacion_legitima_enlaza_el_documento_y_adquiere_autoridad() {
    let runtime = test_runtime("bind-ok", EngineScenario::Stream);
    // Sin navegación: la adquisición está cerrada (fail-closed).
    assert_eq!(runtime.status().document, "pending");
    let pending = runtime.session().unwrap_err();
    assert_eq!(pending.code, "authorityPending");

    // Primera navegación al documento legítimo: enlaza + adquiere + autoriza.
    assert!(runtime.on_navigation(&legitimate_url()));
    assert_eq!(runtime.status().document, "active");
    let session = runtime.session().expect("autoridad activa con credencial");
    assert_eq!(session.as_str().len(), 80);
}

#[test]
fn cualquier_navegacion_posterior_invalida_y_veta_incluso_la_misma_url() {
    let runtime = test_runtime("reload-veto", EngineScenario::Stream);
    assert!(runtime.on_navigation(&legitimate_url()));
    // Recarga completa (misma URL): transición incompatible.
    assert!(!runtime.on_navigation(&legitimate_url()));
    assert_eq!(runtime.status().document, "invalidated");
    let err = runtime.session().unwrap_err();
    assert_eq!(err.code, "authorityInvalidated");
    // Estado terminal: cualquier navegación posterior se veta sin cambios.
    assert!(!runtime.on_navigation(&legitimate_url()));
    assert!(!runtime.on_navigation(&other_url()));
    assert_eq!(runtime.status().document, "invalidated");
}

#[test]
fn la_navegacion_ajena_pendiente_invalida_sin_adquirir() {
    let runtime = test_runtime("foreign-nav", EngineScenario::Stream);
    assert!(!runtime.on_navigation(&other_url()));
    assert_eq!(runtime.status().document, "invalidated");
    // La autoridad murió: una navegación legítima posterior no la reabre.
    assert!(!runtime.on_navigation(&legitimate_url()));
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
}

#[test]
fn la_destruccion_del_webview_invalida_terminalmente() {
    let runtime = test_runtime("destroy", EngineScenario::Stream);
    assert!(runtime.on_navigation(&legitimate_url()));
    runtime.on_webview_destroyed();
    assert_eq!(runtime.status().document, "invalidated");
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
    // La autoridad no admite adquisiciones posteriores (política conservadora:
    // reinicio completo de la aplicación).
    assert!(!runtime.on_navigation(&legitimate_url()));
}

#[test]
fn la_carga_de_pagina_enlaza_si_la_navegacion_no_llego() {
    // Si `NavigationStarting` no se disparara (conducta de plataforma sin
    // verificar), el evento de carga del documento legítimo enlaza: la
    // adquisición nunca queda abierta de más ni cerrada de menos.
    let runtime = test_runtime("page-load-bind", EngineScenario::Stream);
    runtime.on_page_load(true, &legitimate_url());
    assert_eq!(runtime.status().document, "active");
    assert!(runtime.session().is_ok());
    // Una carga de página ajena en pendiente invalida.
    let runtime2 = test_runtime("page-load-foreign", EngineScenario::Stream);
    runtime2.on_page_load(true, &other_url());
    assert_eq!(runtime2.status().document, "invalidated");
}

#[test]
fn los_eventos_de_carga_iniciales_se_ignoran_y_lo_posterior_invalida() {
    let runtime = test_runtime("page-load-reload", EngineScenario::Stream);
    assert!(runtime.on_navigation(&legitimate_url()));
    // Inicio inicial: Started + Finished se ignoran (el documento carga).
    runtime.on_page_load(false, &legitimate_url());
    runtime.on_page_load(true, &legitimate_url());
    assert_eq!(runtime.status().document, "active");
    // Cualquier carga posterior al inicio: sustitución del documento.
    runtime.on_page_load(false, &legitimate_url());
    assert_eq!(runtime.status().document, "invalidated");
}

#[test]
fn la_autoridad_invalidada_bloquea_la_adquisicion_nueva() {
    // La política no reabre: tras invalidar, la autoridad subyacente también
    // bloquea adquisiciones (estado terminal de `SessionAuthority`).
    let runtime = test_runtime("no-reacquire", EngineScenario::Stream);
    runtime.on_webview_destroyed();
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");
    // Una segunda invalidación es idempotente (sin pánico ni cambios).
    runtime.on_webview_destroyed();
    assert_eq!(runtime.status().document, "invalidated");
}

// ---------------------------------------------------------------------------
// Motor de pruebas local
// ---------------------------------------------------------------------------

#[test]
fn el_escenario_se_mapea_desde_su_nombre_y_lo_desconocido_es_stream() {
    assert_eq!(EngineScenario::from_name("stream"), EngineScenario::Stream);
    assert_eq!(EngineScenario::from_name("stall"), EngineScenario::Stall);
    assert_eq!(
        EngineScenario::from_name("error"),
        EngineScenario::StreamError
    );
    assert_eq!(EngineScenario::from_name("fail"), EngineScenario::Fail);
    assert_eq!(
        EngineScenario::from_name("completion"),
        EngineScenario::Completion
    );
    // Un nombre desconocido se declara con el defecto (no se rechaza en
    // silencio ni se interpreta a medias).
    assert_eq!(
        EngineScenario::from_name("cualquiera"),
        EngineScenario::Stream
    );
    assert_eq!(EngineScenario::from_name(""), EngineScenario::Stream);
}

#[test]
fn el_motor_registra_la_ultima_peticion_de_chat() {
    // Observación de pruebas del motor compartido de turnos (T0.I6): el
    // cuerpo JSON de la última petición de chat queda registrado para poder
    // verificar el historial conversacional que construye el cliente (las
    // respuestas del motor siguen guionizadas por el escenario: el registro
    // NO cambia la respuesta). Petición HTTP cruda: el registro lo hace el
    // SERVIDOR, no el cliente de producción.
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let engine = ExperimentalEngine::spawn(EngineScenario::Stream);
    assert_eq!(engine.last_chat_request(), None, "sin petición aún: None");
    let body = concat!(
        r#"{"model":"experimental-model","stream":true,"messages":["#,
        r#"{"role":"user","content":"hola"}]}"#,
    );
    let request = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream =
        TcpStream::connect(("127.0.0.1", engine.port())).expect("conexión al motor de pruebas");
    stream
        .write_all(request.as_bytes())
        .expect("petición enviada");
    // El escenario `stream` completa la respuesta y cierra la conexión.
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .expect("respuesta completa");
    assert!(
        response.starts_with(b"HTTP/1.1 200 OK"),
        "respuesta del escenario stream"
    );
    let recorded = engine
        .last_chat_request()
        .expect("la petición de chat queda registrada");
    assert_eq!(
        recorded["model"],
        serde_json::json!("experimental-model"),
        "modelo registrado íntegro"
    );
    assert_eq!(
        recorded["messages"][0]["content"],
        serde_json::json!("hola"),
        "historial registrado íntegro"
    );
}

#[tokio::test]
async fn el_motor_sirve_modelos_que_la_resolucion_de_produccion_acepta() {
    // El contrato `/v1/models` del motor de pruebas lo parsea el código de
    // producción (`parse_models`) y la resolución de modelo de producción lo
    // auto-selecciona (único elegible, compatible y listo): la ruta
    // experimental reutiliza la resolución de producción, no una copia.
    let engine = ExperimentalEngine::spawn(EngineScenario::Stream);
    let http = crate::engines::http::LocalHttpClient::new();
    let response = http
        .get_json(engine.port(), basalt::MODELS_PATH)
        .await
        .expect("/v1/models responde");
    let models = basalt::parse_models(&response.json).expect("cuerpo parseable");
    let model = crate::engines::chat_ipc::resolve_model(&models, None)
        .expect("auto-selección del único elegible");
    assert_eq!(model, EXPERIMENTAL_MODEL_ID);
}

#[tokio::test]
async fn el_escenario_stream_produce_eventos_validos_para_el_cliente_de_produccion() {
    // El cliente de inferencia de producción habla por sockets reales con el
    // motor de pruebas: contenido y razonamiento separados, cierre y métricas.
    let engine = ExperimentalEngine::spawn(EngineScenario::Stream);
    let client =
        ChatHttpClient::with_stream_timeouts(Duration::from_secs(2), Duration::from_secs(10));
    let request = ChatRequest {
        model: EXPERIMENTAL_MODEL_ID.to_string(),
        messages: vec![ChatMessage::new(ChatRole::User, "hola".to_string())],
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let mut stream = client
        .stream(engine.port(), &request, cancel)
        .await
        .expect("flujo SSE abierto");
    let mut contents = String::new();
    let mut reasonings = String::new();
    // El motor de pruebas envía `usage` JUNTO al fragmento final con
    // `finish_reason`: el parser de producción lo fusiona DENTRO del evento
    // `Finish` (contrato documentado, no se duplica en `Metrics` aparte).
    let mut finish_usage = None;
    let mut saw_finish = false;
    loop {
        match stream.next().await {
            Ok(Some(crate::engines::chat::ChatStreamEvent::Delta {
                content,
                reasoning_content,
            })) => {
                contents.push_str(&content.unwrap_or_default());
                reasonings.push_str(&reasoning_content.unwrap_or_default());
            }
            Ok(Some(crate::engines::chat::ChatStreamEvent::Finish {
                finish_reason,
                usage,
                ..
            })) => {
                assert_eq!(finish_reason.as_deref(), Some("stop"));
                finish_usage = usage;
                saw_finish = true;
            }
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(err) => panic!("flujo SSE error: {err}"),
        }
    }
    assert!(matches!(stream.end(), ChatStreamEnd::Completed));
    assert!(!contents.is_empty());
    assert!(!reasonings.is_empty());
    assert!(saw_finish, "el escenario stream cierra con `stop`");
    let usage = finish_usage.expect("las métricas viajan dentro del cierre");
    assert_eq!(usage.total_tokens, 33);
}

#[tokio::test]
async fn el_escenario_completion_produce_resultado_no_streaming() {
    let engine = ExperimentalEngine::spawn(EngineScenario::Completion);
    let client = ChatHttpClient::new();
    let request = ChatRequest {
        model: EXPERIMENTAL_MODEL_ID.to_string(),
        messages: vec![ChatMessage::new(ChatRole::User, "hola".to_string())],
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    let completion = client
        .send(engine.port(), &request)
        .await
        .expect("finalización no streaming");
    assert!(!completion.content.is_empty());
    assert!(completion.finish_reason.is_some());
}

#[tokio::test]
async fn el_escenario_fail_responde_un_error_http_tipado() {
    let engine = ExperimentalEngine::spawn(EngineScenario::Fail);
    let client = ChatHttpClient::new();
    let request = ChatRequest {
        model: EXPERIMENTAL_MODEL_ID.to_string(),
        messages: vec![ChatMessage::new(ChatRole::User, "hola".to_string())],
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    let err = client.send(engine.port(), &request).await.unwrap_err();
    // El motor de pruebas explica el rechazo, así que llegan su estado y sus
    // palabras (T7, decisión 109). Sin explicación sería `httpStatus`: lo fija
    // `un_rechazo_explicado_dice_por_que` en `engines/chat.rs`.
    assert_eq!(err.code(), "engineRejected");
    assert_eq!(
        err,
        crate::engines::error::EngineError::Rejected {
            status: 500,
            reason: "fallo HTTP guionizado del motor de pruebas".to_string(),
        }
    );
}

// ---------------------------------------------------------------------------
// Runtime: base temporal y estado declarado
// ---------------------------------------------------------------------------

#[test]
fn el_runtime_declara_su_base_temporal_y_su_ruta() {
    let runtime = test_runtime("status", EngineScenario::Stream);
    let status = runtime.status();
    assert_eq!(status.route, "experimental-ipc");
    assert_eq!(status.window_label, "experimental");
    assert_eq!(status.event_delivery, "ipc-channel");
    assert_eq!(status.document, "pending");
    assert_eq!(status.legitimate_url, LEGITIMATE_URL);
    assert!(status.webview_destroyed_invalidates);
    assert!(status.storage_available);
    assert!(status.db_is_temporary);
    assert!(status.production_persistence_disabled);
    // La base es temporal del sistema operativo: jamás la del usuario.
    assert!(status.db_path.contains("lawa-experimental-tests"));
    assert!(status.db_path.ends_with("conversations.sqlite3"));
    // T0.I4: la ruta DECLARA el perfil que estampa en sus turnos (el frontend
    // lo consume sin duplicar la constante de Rust).
    assert_eq!(status.turn_profile_id, "experimental-test-engine");
    assert_eq!(status.test_engine.scenario, "stream");
    assert!(status.test_engine.port > 0);
}

#[test]
fn las_mutaciones_rechazan_mientras_el_documento_esta_pendiente() {
    // Sin documento enlazado no hay credencial: toda mutación se rechaza con
    // código estable (fail-closed; cero efectos).
    let runtime = test_runtime("pending-mutations", EngineScenario::Stream);
    let err = runtime.session().unwrap_err();
    assert_eq!(err.code, "authorityPending");
}

// ---------------------------------------------------------------------------
// Flujo vertical Rust: autoridad → gateway → motor de pruebas → SQLite
// ---------------------------------------------------------------------------

#[test]
fn flujo_vertical_con_autoridad_persistencia_y_terminal_verificado() {
    // Ruta completa SIN Tauri ni TypeScript: autoridad adquirida por el
    // evento de navegación real, conversación creada bajo guardia, turno
    // admitido por el gateway contra el motor de pruebas local (sockets
    // reales), terminal emitido y confirmado, y registro leído de la base.
    let runtime = test_runtime("vertical", EngineScenario::Stream);

    // 1) Autoridad: el documento legítimo enlaza y adquiere.
    assert!(runtime.on_navigation(&legitimate_url()));
    let session: SessionId = runtime.session().expect("autoridad activa");

    // 2) Conversación creada bajo la guardia (autoridad + store atómicos).
    let created = runtime
        .guarded()
        .conversation_create(
            &session,
            NewConversationInputDto {
                id: "conv-vertical".to_string(),
                title: "Turno vertical".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                updated_at_ms: now_ms(),
            },
        )
        .expect("creación bajo autoridad vigente");
    assert_eq!(created.id, "conv-vertical");

    // 3) Turno: par de mensajes persistido + admisión bajo la MISMA autoridad.
    let (sink, rx) = collecting_sink();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let request = ChatRequest {
        model: EXPERIMENTAL_MODEL_ID.to_string(),
        messages: vec![ChatMessage::new(
            ChatRole::User,
            "mensaje de prueba".to_string(),
        )],
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    let user_message = NewMessageInputDto {
        id: "msg-user-vertical".to_string(),
        role: MessageRole::User,
        content: "mensaje de prueba".to_string(),
        reasoning_content: None,
        status: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms: now_ms(),
        ..Default::default()
    };
    let assistant_message = NewMessageInputDto {
        id: "msg-asst-vertical".to_string(),
        role: MessageRole::Assistant,
        content: String::new(),
        reasoning_content: None,
        status: Some(MessageStatus::Submitting),
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms: now_ms(),
        ..Default::default()
    };
    let ack = runtime
        .gateway()
        .begin_turn(
            &session,
            BeginTurnInput {
                conversation_id: "conv-vertical",
                user_message,
                assistant_message,
                port: runtime.test_engine_port(),
                generation: 0,
                profile_id: "experimental-test-engine",
                request,
                stream: true,
                sink: dyn_sink,
            },
        )
        .expect("turno admitido bajo autoridad vigente");
    // El `started` se emite dentro de la propia admisión (antes del ack).
    let started = await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Started { .. })
    });
    assert!(matches!(
        started,
        InferenceEventDto::Started { ref request_id, .. } if *request_id == ack.request_id
    ));

    // 4) El worker emite su terminal REAL (evidencia positiva).
    let terminal = await_event(&rx, is_terminal);
    assert!(
        matches!(terminal, InferenceEventDto::Completed { .. }),
        "el escenario stream termina en completed: {terminal:?}"
    );

    // 5) Confirmación terminal vinculada al desenlace REAL: par rastreado +
    //    cierre coherente + verificación de la escritura.
    let record = runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-vertical",
            &ack.request_id,
            "msg-asst-vertical",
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
    assert_eq!(record.request_id.as_deref(), Some(ack.request_id.as_str()));
    assert_eq!(record.status, Some(MessageStatus::Completed));

    // 6) La base dice la verdad: el registro persistido es terminal y lleva
    //    el id sellado.
    let conversation = runtime
        .storage()
        .conversation_get("conv-vertical")
        .expect("lectura")
        .expect("la conversación existe");
    let assistant = conversation
        .messages
        .iter()
        .find(|message| message.id == "msg-asst-vertical")
        .expect("el mensaje asistente está persistido");
    assert_eq!(assistant.status, Some(MessageStatus::Completed));
    assert_eq!(
        assistant.request_id.as_deref(),
        Some(ack.request_id.as_str())
    );

    // 7) Un cierre que contradiga el desenlace REAL se rechaza sin escribir
    //    (vínculo E2): el par ya se consumió, así que es `untrackedTurn`.
    let rejected = runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-vertical",
            &ack.request_id,
            "msg-asst-vertical",
            MessageFinishInputDto {
                status: MessageStatus::Failed,
                content: String::new(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: Some(StoredError {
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
fn una_invalidacion_cierra_la_ruta_y_rechaza_toda_operacion_posterior() {
    // Invalidación terminal (destrucción del WebView) con autoridad vigente
    // previa y una conversación ya creada: toda operación posterior se
    // rechaza con código estable antes de tocar destino, red o base. La
    // recuperación de turnos interrumpidos exige autoridad viva (la
    // reconciliación la sostiene); tras la invalidación solo cabe reiniciar
    // completamente la aplicación (política conservadora).
    let runtime = test_runtime("invalidate-midturn", EngineScenario::Stream);
    assert!(runtime.on_navigation(&legitimate_url()));
    let session = runtime.session().expect("autoridad activa");
    runtime
        .guarded()
        .conversation_create(
            &session,
            NewConversationInputDto {
                id: "conv-midturn".to_string(),
                title: "Mid-turn".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                updated_at_ms: now_ms(),
            },
        )
        .expect("creación bajo autoridad vigente");

    // Invalidación (destrucción del WebView).
    runtime.on_webview_destroyed();

    // Toda operación posterior se rechaza con código estable: la credencial
    // ya no existe y la autoridad está muerta (cero efectos).
    assert_eq!(runtime.session().unwrap_err().code, "authorityInvalidated");

    // La base conserva lo escrito bajo autoridad vigente (la invalidación no
    // toca SQLite: solo cierra la ruta).
    let conversation = runtime
        .storage()
        .conversation_get("conv-midturn")
        .expect("lectura")
        .expect("la conversación creada sigue en la base");
    assert_eq!(conversation.conversation.id, "conv-midturn");
}

// ---------------------------------------------------------------------------
// T0.I3.3-A: aislamiento efectivo, procedencia de comandos y cancelación
// atómica frente a invalidaciones concurrentes
// ---------------------------------------------------------------------------

#[test]
fn el_directorio_temporal_es_exclusivo_por_instancia_y_nunca_elimina_ajenos() {
    // T0.I3.3-A defecto 5: el directorio temporal de la base es EXCLUSIVO por
    // instancia (creación exclusiva con sufijo `run-<pid>-<nanos>` y reintento
    // acotado) y la ruta no elimina NINGÚN directorio: lo que preexiste
    // pertenece a otra ejecución y se conserva intacto. La higiene de abajo
    // (borrado del base de esta prueba) es del propio base de prueba, no del
    // ayudante.
    let base = "lawa-experimental-tests/instancedir-exclusividad";
    let parent = std::env::temp_dir().join(base);
    let _ = std::fs::remove_dir_all(&parent); // higiene del base propio de la prueba
    std::fs::create_dir_all(parent.join("ejecucion-ajena")).expect("base de prueba");
    std::fs::write(parent.join("MARCA-BASE"), "ajena").expect("marca de base");
    std::fs::write(parent.join("ejecucion-ajena").join("MARCA"), "ajena").expect("marca ajena");

    let dir1 = super::create_instance_db_dir(base).expect("directorio exclusivo 1");
    let dir2 = super::create_instance_db_dir(base).expect("directorio exclusivo 2");
    let dir3 = super::create_instance_db_dir(base).expect("directorio exclusivo 3");

    assert_ne!(dir1, dir2, "cada instancia recibe un directorio propio");
    assert_ne!(dir2, dir3, "ningún directorio se reclama dos veces");
    assert!(dir1.is_dir() && dir2.is_dir() && dir3.is_dir(), "existen");
    // Cero eliminaciones: lo ajeno (y lo propio anterior) sobrevive.
    assert_eq!(
        std::fs::read_to_string(parent.join("MARCA-BASE")).expect("marca legible"),
        "ajena"
    );
    assert_eq!(
        std::fs::read_to_string(parent.join("ejecucion-ajena").join("MARCA"))
            .expect("marca ajena legible"),
        "ajena"
    );
    assert!(
        dir1.is_dir() && dir2.is_dir(),
        "los directorios anteriores sobreviven"
    );
}

#[test]
fn la_procedencia_solo_admite_la_ventana_experimental() {
    // T0.I3.3-A defectos 2/3/4: TODOS los comandos de la ruta verifican la
    // procedencia de la ventana invocante (la etiqueta la resuelve Tauri
    // desde el webview EMISOR del mensaje IPC —no desde el payload del
    // frontend—): ninguna otra ventana puede usar la autoridad interna
    // compartida. Los comandos del contrato antiguo (lecturas y campos
    // legacy) no eluden la comprobación: todos la ejecutan como primera
    // instrucción (verificable en `ipc.rs`).
    assert!(super::ipc::require_experimental_window_label("experimental").is_ok());
    for label in ["main", "", "otro-label", "EXPERIMENTAL"] {
        let err = super::ipc::require_experimental_window_label(label).unwrap_err();
        assert_eq!(err.code, "forbiddenWindow", "etiqueta {label:?} rechazada");
    }
}

#[test]
fn el_contrato_antiguo_con_profileid_no_elude_el_aislamiento() {
    // T0.I3.3-A defecto 1: la ruta experimental no consulta perfiles ni
    // motores de producción (ni supervisor ni almacén de perfiles). El
    // `profileId` del contrato antiguo se rechaza de forma EXPLÍCITA (no
    // enruta al supervisor ni se ignora en silencio); ausente/vacío → motor
    // de pruebas local declarado.
    assert!(super::ipc::ensure_no_managed_profile(None).is_ok());
    assert!(super::ipc::ensure_no_managed_profile(Some("")).is_ok());
    assert!(super::ipc::ensure_no_managed_profile(Some("   ")).is_ok());
    let err = super::ipc::ensure_no_managed_profile(Some("perfil-real")).unwrap_err();
    assert_eq!(err.code, "invalidRequest");
}

#[test]
fn la_cancelacion_exige_autoridad_vigente() {
    // T0.I3.3-A defecto 6 (compuerta fail-closed): sin autoridad vigente la
    // cancelación se rechaza con código estable y CERO efectos sobre el
    // manager (pendiente: adquisición cerrada; invalidada: estado terminal).
    let (runtime, manager) = test_runtime_with_manager("cancel-gates", EngineScenario::Stream);
    assert_eq!(
        runtime.cancel("inf-1").unwrap_err().code,
        "authorityPending"
    );
    assert!(runtime.on_navigation(&legitimate_url()));
    // Activa + id desconocido: el manager clasifica con su código estable.
    assert_eq!(
        runtime.cancel("inf-desconocida").unwrap_err().code,
        "requestUnknown"
    );
    // Invalidada: rechazo sin tocar el manager.
    runtime.on_webview_destroyed();
    assert_eq!(
        runtime.cancel("inf-1").unwrap_err().code,
        "authorityInvalidated"
    );
    assert_eq!(manager.cancel("inf-1").unwrap_err().code, "requestUnknown");
}

#[test]
fn la_cancelacion_es_atomica_frente_a_invalidaciones_concurrentes() {
    // T0.I3.3-A defecto 6: la validación de la autoridad y la cancelación se
    // ejecutan bajo la MISMA toma de bloqueo del ciclo de vida del documento
    // (`ExperimentalRuntime::cancel`; orden de bloqueos: documento → estado
    // del manager): una invalidación concurrente no puede intercalarse entre
    // validar y cancelar. Los dos órdenes linealizables se comprueban con un
    // turno realmente en vuelo (escenario `stall`: el worker queda bloqueado
    // en una lectura real):
    // (1) cancelación ANTES de la invalidación → legítima: el worker aborta y
    //     emite su terminal REAL `cancelled` (evidencia positiva);
    // (2) invalidación ANTES de la cancelación → la cancelación se rechaza
    //     con CERO efectos: la petición sigue activa en el manager y una
    //     consulta directa al manager (solo de pruebas) la clasifica.
    let (runtime, manager) = test_runtime_with_manager("cancel-atomic", EngineScenario::Stall);
    assert!(runtime.on_navigation(&legitimate_url()));
    let session = runtime.session().expect("autoridad activa");

    // (1) Cancelación legítima de un turno en vuelo.
    let (request_id, rx) = begin_test_turn(&runtime, &session, "conv-cancel-1", "msg-cancel-1");
    let result = runtime
        .cancel(&request_id)
        .expect("cancelación bajo autoridad vigente");
    assert_eq!(result.outcome, ChatCancelOutcome::Cancelled);
    assert_eq!(result.request_id, request_id);
    // El worker abortado emite su terminal REAL (el guard de la tarea no
    // libera el slot sin evidencia).
    let terminal = await_event(&rx, is_terminal);
    assert!(
        matches!(terminal, InferenceEventDto::Cancelled { .. }),
        "el terminal del worker cancelado es `cancelled`: {terminal:?}"
    );

    // (2) Invalidación antes de la cancelación: cero efectos sobre el
    //     manager (el turno 2 sigue activo; la cancelación de la ruta se
    //     rechaza sin clasificarlo ni consumirlo).
    let (request_id_2, _rx2) = begin_test_turn(&runtime, &session, "conv-cancel-2", "msg-cancel-2");
    runtime.on_webview_destroyed();
    assert_eq!(
        runtime.cancel(&request_id_2).unwrap_err().code,
        "authorityInvalidated"
    );
    // Prueba de cero efectos: el manager exclusivo de la ruta conserva la
    // petición activa y una consulta directa la clasifica como cancelable.
    let raw = manager
        .cancel(&request_id_2)
        .expect("la petición sigue activa: la cancelación rechazada no la tocó");
    assert_eq!(raw.outcome, ChatCancelOutcome::Cancelled);
}

#[test]
fn la_exclusion_de_admision_es_exclusiva_de_cada_ruta() {
    // T0.I3.3-A defecto 1 (aislamiento frente a motores de producción): cada
    // ruta experimental tiene su propio `InferenceManager`. Dos rutas con
    // turnos en vuelo simultáneos se admiten de forma independiente: la
    // exclusión de admisión rige DENTRO de cada manager, no entre rutas (ni
    // con producción: el manager de la ruta nunca es el de producción).
    let (runtime_a, _manager_a) = test_runtime_with_manager("aislamiento-a", EngineScenario::Stall);
    let (runtime_b, _manager_b) =
        test_runtime_with_manager("aislamiento-b", EngineScenario::Stream);
    assert!(runtime_a.on_navigation(&legitimate_url()));
    assert!(runtime_b.on_navigation(&legitimate_url()));
    let session_a = runtime_a.session().expect("autoridad A activa");
    let session_b = runtime_b.session().expect("autoridad B activa");

    // Turno A en vuelo (stall: bloqueado en una lectura real).
    let (request_id_a, rx_a) = begin_test_turn(&runtime_a, &session_a, "conv-aisl-a", "msg-aisl-a");
    // Turno B con el manager de A ocupado: se admite (exclusión por manager).
    let (_request_id_b, rx_b) =
        begin_test_turn(&runtime_b, &session_b, "conv-aisl-b", "msg-aisl-b");
    // B completa su flujo (evidencia positiva de independencia); A sigue en
    // vuelo y se cancela limpiamente al final.
    let terminal_b = await_event(&rx_b, is_terminal);
    assert!(
        matches!(terminal_b, InferenceEventDto::Completed { .. }),
        "la ruta B completa su turno con la ruta A ocupada: {terminal_b:?}"
    );
    let cancel_a = runtime_a.cancel(&request_id_a).expect("cancelación de A");
    assert_eq!(cancel_a.outcome, ChatCancelOutcome::Cancelled);
}

// ---------------------------------------------------------------------------
// T0.I3.3-B: separación efectiva de compilaciones (configuración, política de
// ventanas, inicialización independiente y verificación fail-closed)
// ---------------------------------------------------------------------------

#[test]
fn la_configuracion_empotrada_no_deja_ventanas_automaticas_en_la_compilacion_experimental() {
    // T0.I3.3-B: la ventana de producción se declara en `app.windows`
    // (tauri.conf.json) y Tauri la crea automáticamente ANTES del hook
    // `setup` del usuario (verificado en tauri 2.12.7 `src/app.rs::setup`).
    // `build.rs` vacía ese array en la compilación experimental mediante
    // `TAURI_CONFIG` —el mecanismo de fusión que la propia pila soporta—.
    // Esta prueba lee la configuración EFECTIVAMENTE EMPOTRADA (la misma
    // fuente que usa `run()`: `tauri::generate_context!`) y demuestra que no
    // queda ninguna ventana de configuración que criar: la única ventana
    // autorizada es la que crea `setup_experimental`. No es «la interfaz no
    // la llama»: la ventana ni siquiera existe en esta compilación.
    let context: tauri::Context<tauri::Wry> = tauri::generate_context!();
    let automaticas: Vec<&str> = context
        .config()
        .app
        .windows
        .iter()
        .filter(|w| w.create)
        .map(|w| w.label.as_str())
        .collect();
    assert!(
        automaticas.is_empty(),
        "la compilación experimental no debe dejar ventanas de configuración con creación automática: {automaticas:?}"
    );
}

#[test]
fn la_politica_de_ventanas_solo_autoriza_la_ventana_experimental() {
    // T0.I3.3-B: la política de ventanas de la compilación experimental
    // autoriza EXCLUSIVAMENTE la etiqueta `experimental`. Cualquier otra
    // etiqueta —la de producción (`main`), la vacía, variantes de mayúsculas
    // o con espacios— queda fuera: el barrido de `setup_experimental` y el
    // guardia de ventanas de `lib.rs` cierran las ventanas no autorizadas
    // usando exactamente esta función (decisión pura, probada aquí; el
    // cierre sobre un WebView real es un hecho de plataforma declarado).
    assert!(super::is_authorized_window_label(EXPERIMENTAL_WINDOW_LABEL));
    for label in [
        "main",
        "",
        "Experimental",
        "EXPERIMENTAL",
        "experimental ",
        " experimental",
        "main-2",
        "experimental-ipc",
    ] {
        assert!(
            !super::is_authorized_window_label(label),
            "la etiqueta «{label}» no debe estar autorizada"
        );
    }
}

// ---------------------------------------------------------------------------
// T0.I3.3-C: el ciclo de cancelación — la emisión del terminal NO es la
// finalización efectiva del worker (regresión del defecto reproducido en el
// WebView real con `LAWA_EXPERIMENTAL_ENGINE=stall`)
// ---------------------------------------------------------------------------

/// Límite de higiene del bloqueo del sink con compuerta: si el test no lo
/// libera (fallo de aserción antes de la liberación), el worker se desbloquea
/// igualmente y completa su desmontaje (nunca queda bloqueado para siempre).
const GATE_RELEASE_LIMIT: Duration = Duration::from_secs(10);

/// Sink de pruebas que entrega cada evento al canal del test y se BLOQUEA
/// tras entregar un terminal (hasta que el test lo libere).
///
/// Reproduce de forma determinista la ventana real que T0.I3.3-C corrige: la
/// entrega del terminal al consumidor (`tauri::ipc::Channel` → WebView2 → JS)
/// es ASINCRONA frente al desmontaje del worker (liberación del slot activo y
/// consolidación de la evidencia), así que el consumidor puede observar el
/// terminal —y actuar sobre él (confirmar y admitting otra inferencia)—
/// mientras el desmontaje del worker sigue pendiente.
struct GatedTerminalSink {
    tx: mpsc::Sender<InferenceEventDto>,
    /// `Mutex` porque `ChatEventSink` exige `Sync` y el `Receiver` de std no
    /// lo es: la cerradura se toma solo durante el bloqueo del worker.
    release_rx: Mutex<mpsc::Receiver<()>>,
}

impl ChatEventSink for GatedTerminalSink {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        self.tx.send(event.clone()).map_err(|_| SinkClosed)?;
        if is_terminal(event) {
            // El terminal ya fue entregado al consumidor: el worker se
            // bloquea aquí (desmontaje pendiente) hasta que el test lo
            // libere.
            let guard = self
                .release_rx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let _ = guard.recv_timeout(GATE_RELEASE_LIMIT);
        }
        Ok(())
    }
}

/// Sink con compuerta + el canal de eventos del test + la credencial de
/// liberación del worker bloqueado.
fn gated_sink() -> (
    Arc<GatedTerminalSink>,
    mpsc::Receiver<InferenceEventDto>,
    mpsc::Sender<()>,
) {
    let (tx, rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    (
        Arc::new(GatedTerminalSink {
            tx,
            release_rx: Mutex::new(release_rx),
        }),
        rx,
        release_tx,
    )
}

/// Admite un turno contra el motor de pruebas de la propia ruta con el sink
/// indicado (espejo del circuito del flujo vertical, con ids de la prueba).
/// Devuelve el `requestId` rastreado o el rechazo del gateway.
fn begin_gated_turn(
    runtime: &ExperimentalRuntime,
    session: &SessionId,
    conversation_id: &str,
    user_message_id: &str,
    assistant_message_id: &str,
    sink: Arc<dyn ChatEventSink>,
) -> Result<String, crate::engines::chat_ipc::session_gateway::SessionGatewayError> {
    let request = ChatRequest {
        model: EXPERIMENTAL_MODEL_ID.to_string(),
        messages: vec![ChatMessage::new(
            ChatRole::User,
            "mensaje de prueba".to_string(),
        )],
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    let ack = runtime.gateway().begin_turn(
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
                status: Some(MessageStatus::Submitting),
                request_id: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                ..Default::default()
            },
            port: runtime.test_engine_port(),
            generation: 0,
            profile_id: "experimental-test-engine",
            request,
            stream: true,
            sink,
        },
    )?;
    Ok(ack.request_id)
}

/// Admite el turno `ciclo` contra el motor de pruebas de la propia ruta con
/// el sink gated. Devuelve el `requestId`, el canal de eventos del turno y la
/// credencial de liberación del worker bloqueado, junto al id del mensaje
/// asistente del turno.
fn begin_cancelable_turn(
    runtime: &ExperimentalRuntime,
    session: &SessionId,
    ciclo: u32,
) -> (
    String,
    mpsc::Receiver<InferenceEventDto>,
    mpsc::Sender<()>,
    String,
) {
    let (sink, rx, release_tx) = gated_sink();
    let dyn_sink: Arc<dyn ChatEventSink> = sink;
    let user_id = format!("msg-u-{ciclo}");
    let assistant_id = format!("msg-a-{ciclo}");
    let request_id = begin_gated_turn(
        runtime,
        session,
        "conv-ciclo",
        &user_id,
        &assistant_id,
        dyn_sink,
    )
    .expect("el turno de la prueba se admite bajo autoridad vigente");
    (request_id, rx, release_tx, assistant_id)
}

/// Espera los dos fragmentos que el motor de pruebas emite antes de quedarse
/// bloqueado (escenario `stall`) y agrega el contenido y el razonamiento
/// recibidos: el parcial determinista que la confirmación conserva.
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

#[test]
fn tres_ciclos_de_generacion_cancelacion_confirmacion_y_nueva_admision() {
    // T0.I3.3-C — Regresión del defecto reproducido en el WebView real con
    // `LAWA_EXPERIMENTAL_ENGINE=stall`:
    //
    //   1. generación con contenido y razonamiento parciales,
    //   2. cancelación → el consumidor recibe el terminal `cancelled`,
    //   3. confirmación del terminal en SQLite (correcta, parcial conservado),
    //   4. un nuevo turno → el backend lo RECHAZA con `inferenceActive`: la
    //      autoridad permanece activa, el mensaje anterior figura como
    //      `cancelled` y la ruta queda bloqueada hasta reiniciar la
    //      aplicación.
    //
    // Causa raíz: se confundía la EMISIÓN del terminal con la FINALIZACIÓN
    // EFECTIVA del worker. El worker emitía el terminal al consumidor ANTES
    // de liberar el slot activo (`finish()`), y la confirmación terminal
    // (legítima: la evidencia positiva existe desde el momento de la emisión)
    // levantaba la exclusión del par mientras el slot seguía ocupado por la
    // petición muerta; la siguiente admisión encontraba el slot viejo y lo
    // rechazaba con `inferenceActive`.
    //
    // La prueba atraviesa la ruta real (runtime experimental + gateway +
    // manager + SQLite temporal + el servidor HTTP/SSE real de pruebas en
    // escenario `stall`) y demuestra TRES CICLOS consecutivos de
    // generación → cancelación → confirmación → nueva admisión SIN reiniciar
    // la aplicación. El sink con compuerta (`GatedTerminalSink`) sostiene la
    // ventana real de forma determinista: el terminal es observable por el
    // consumidor mientras el desmontaje del worker sigue pendiente.
    let (runtime, manager) =
        test_runtime_with_manager("ciclo-cancelacion-admision", EngineScenario::Stall);
    assert!(runtime.on_navigation(&legitimate_url()));
    let session = runtime.session().expect("autoridad activa");
    runtime
        .guarded()
        .conversation_create(
            &session,
            NewConversationInputDto {
                id: "conv-ciclo".to_string(),
                title: "Ciclos de cancelación".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                updated_at_ms: now_ms(),
            },
        )
        .expect("creación bajo autoridad vigente");

    // El turno 1 es la primera generación. Ciclo i (i = 1..=3): el turno i
    // ya está admitido; se espera su generación parcial, se cancela, se
    // confirma su terminal y se ADMITE el turno i+1 (la nueva admisión del
    // ciclo). El turno 4 (la admisión del tercer ciclo) se cierra también al
    // final (higiene: ningún rastro de exclusión al terminar).
    let (mut request_id, mut rx, mut release_tx, mut assistant_id) =
        begin_cancelable_turn(&runtime, &session, 1);
    for ciclo in 1..=3u32 {
        // (1) GENERACIÓN del turno `ciclo`: el motor emite dos fragmentos
        // (contenido + razonamiento) y se queda bloqueado.
        let (partial_content, partial_reasoning) = await_partial_deltas(&rx);

        // (2) CANCELACIÓN: interrumpe efectivamente la espera del worker
        // (flag + abort de la tarea) y el terminal `cancelled` llega al
        // consumidor. El sink gated lo entrega y se BLOQUEA después: el
        // desmontaje del worker queda pendiente mientras el test actúa —la
        // ventana real del defecto—.
        let cancel = runtime.cancel(&request_id).expect("cancelación");
        assert_eq!(
            cancel.outcome,
            ChatCancelOutcome::Cancelled,
            "ciclo {ciclo}: la cancelación en curso se clasifica `cancelled`"
        );
        let terminal = await_event(&rx, |event| {
            matches!(event, InferenceEventDto::Cancelled { .. })
        });
        assert!(
            matches!(
                terminal,
                InferenceEventDto::Cancelled { request_id: ref id, .. } if id == &request_id
            ),
            "ciclo {ciclo}: el terminal del worker cancelado es `cancelled`: {terminal:?}"
        );

        // (3) CONFIRMACIÓN: la escritura terminal en SQLite es legítima (la
        // evidencia positiva existe desde el momento de la emisión) y
        // conserva el contenido y el razonamiento parciales.
        let record = runtime
            .gateway()
            .confirm_terminal_write(
                &session,
                "conv-ciclo",
                &request_id,
                &assistant_id,
                MessageFinishInputDto {
                    status: MessageStatus::Cancelled,
                    content: partial_content.clone(),
                    reasoning_content: Some(partial_reasoning.clone()),
                    request_id: None, // el gateway sella con el id rastreado
                    profile_id: None,
                    model_id: None,
                    finish_reason: None,
                    error: None,
                    usage: None,
                    timings: None,
                },
            )
            .expect("confirmación con desenlace coherente");
        assert_eq!(record.status, Some(MessageStatus::Cancelled));
        assert_eq!(record.content, partial_content);
        assert_eq!(
            record.reasoning_content.as_deref(),
            Some(partial_reasoning.as_str())
        );
        assert_eq!(record.request_id.as_deref(), Some(request_id.as_str()));

        // (4) NUEVA ADMISIÓN (turno `ciclo + 1`): mientras el worker
        // cancelado SIGUE bloqueado en su desmontaje (la compuerta no se ha
        // liberado), el siguiente turno debe ser admitido —la emisión del
        // terminal no es la finalización efectiva del worker y la exclusión
        // no puede quedar bloqueada por la petición muerta—. Antes de la
        // corrección T0.I3.3-C: `inferenceActive`.
        let next_ciclo = ciclo + 1;
        let (next_sink, next_rx, next_release_tx) = gated_sink();
        let next_dyn_sink: Arc<dyn ChatEventSink> = next_sink;
        let next_assistant_id = format!("msg-a-{next_ciclo}");
        match begin_gated_turn(
            &runtime,
            &session,
            "conv-ciclo",
            &format!("msg-u-{next_ciclo}"),
            &next_assistant_id,
            next_dyn_sink,
        ) {
            Ok(next_request_id) => {
                // Higiene: liberar el desmontaje del turno cancelado (el
                // worker bloqueado en la compuerta completa su desmontaje).
                let _ = release_tx.send(());
                (request_id, rx, release_tx, assistant_id) =
                    (next_request_id, next_rx, next_release_tx, next_assistant_id);
            }
            Err(err) => {
                // El defecto: la nueva admisión fue rechazada mientras el
                // worker cancelado sigue bloqueado en su desmontaje. Se
                // libera la compuerta (el worker completa) y se declara el
                // defecto con su código estable.
                let _ = release_tx.send(());
                panic!(
                    "ciclo {ciclo}: la nueva admisión (turno {next_ciclo}) fue rechazada con \
                     «{}» ({}): la emisión del terminal del turno cancelado se confundió con su \
                     finalización efectiva —el slot activo seguía ocupado por la petición muerta \
                     (defecto T0.I3.3-C)",
                    err.code(),
                    err.message()
                );
            }
        }
    }

    // El turno 4 (la nueva admisión del tercer ciclo) se cierra también:
    // cancelación → terminal → confirmación (higiene: ningún rastro de
    // exclusión al terminar).
    let (partial_content, partial_reasoning) = await_partial_deltas(&rx);
    let cancel = runtime
        .cancel(&request_id)
        .expect("cancelación del turno final");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Cancelled { .. })
    });
    let record = runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-ciclo",
            &request_id,
            &assistant_id,
            MessageFinishInputDto {
                status: MessageStatus::Cancelled,
                content: partial_content,
                reasoning_content: Some(partial_reasoning),
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación del turno final");
    assert_eq!(record.status, Some(MessageStatus::Cancelled));
    let _ = release_tx.send(());

    // Estado final: ninguna inferencia activa, ninguna escritura sin
    // confirmar, ninguna evidencia pendiente (todos los turnos confirmados).
    let snapshot = manager.state_snapshot();
    assert_eq!(snapshot.active_request_id, None);
    assert_eq!(snapshot.pending_admission_request_id, None);
    assert_eq!(snapshot.unconfirmed, Vec::<String>::new());
    assert!(snapshot.terminal_outcomes.is_empty());
}

// ---------------------------------------------------------------------------
// T0.I3.3-D: persistencia incremental del progreso durante el streaming
// (defecto reproducido en el WebView real: el frontend recibía contenido y
// razonamiento parciales, pero el registro persistido quedaba vacío tras
// cancelar y abandonar —la reconciliación no puede recuperar lo que nunca se
// almacenó—)
// ---------------------------------------------------------------------------

/// Crea una conversación de prueba bajo la autoridad vigente.
fn create_test_conversation(runtime: &ExperimentalRuntime, session: &SessionId, id: &str) {
    runtime
        .guarded()
        .conversation_create(
            session,
            NewConversationInputDto {
                id: id.to_string(),
                title: "Prueba de progreso".to_string(),
                system_prompt: None,
                profile_id: None,
                model_id: None,
                created_at_ms: now_ms(),
                updated_at_ms: now_ms(),
            },
        )
        .expect("creación bajo autoridad vigente");
}

/// Envuelve el sink del consumidor con el persister de progreso: el mismo
/// cableado que `experimental_turn_begin` (T0.I3.3-D). Devuelve el persister
/// (observación de las pruebas) y el sink dinámico que recibe el gateway.
fn persister_wrapped_sink(
    runtime: &ExperimentalRuntime,
    session: &SessionId,
    assistant_message_id: &str,
    inner: Arc<dyn ChatEventSink>,
) -> (
    Arc<super::progress::TurnProgressPersister>,
    Arc<dyn ChatEventSink>,
) {
    let persister = super::progress::TurnProgressPersister::new(
        inner,
        session.clone(),
        runtime.guarded().clone(),
        assistant_message_id.to_string(),
    );
    (Arc::clone(&persister), persister)
}

/// Admite un turno con el sink indicado y el mensaje asistente en estado
/// `streaming` (el estado del panel): mismo circuito que `begin_test_turn`,
/// parametrizado por sink e ids. Devuelve el `requestId` rastreado.
fn begin_streaming_turn(
    runtime: &ExperimentalRuntime,
    session: &SessionId,
    conversation_id: &str,
    user_message_id: &str,
    assistant_message_id: &str,
    sink: Arc<dyn ChatEventSink>,
) -> String {
    let request = ChatRequest {
        model: EXPERIMENTAL_MODEL_ID.to_string(),
        messages: vec![ChatMessage::new(
            ChatRole::User,
            "mensaje de prueba".to_string(),
        )],
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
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
                port: runtime.test_engine_port(),
                generation: 0,
                profile_id: "experimental-test-engine",
                request,
                stream: true,
                sink,
            },
        )
        .expect("turno admitido bajo autoridad vigente");
    ack.request_id
}

/// Lectura directa del mensaje asistente persistido (la base es la verdad).
fn stored_message(
    runtime: &ExperimentalRuntime,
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
/// indicada en el mensaje. Las escrituras del persister son asíncronas (pool
/// de bloqueo): la sincronización se hace observando el estado declarado con
/// límite de seguridad —la escritura va a llegar y la observación la
/// detecta—, nunca con sleeps fijos como mecanismo.
fn await_stored_message(
    runtime: &ExperimentalRuntime,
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

/// Espera (con límite de seguridad) a que el persister declare la condición
/// indicada sobre sus estadísticas (mismo contrato de observación que
/// `await_stored_message`).
fn await_progress_stats(
    persister: &super::progress::TurnProgressPersister,
    description: &str,
    condition: impl Fn(&super::progress::TurnProgressStats) -> bool,
) -> super::progress::TurnProgressStats {
    let deadline = std::time::Instant::now() + SAFETY_TIMEOUT;
    loop {
        let stats = persister.stats();
        if condition(&stats) {
            return stats;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "el persister no declaró «{description}» dentro del límite de seguridad: {stats:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn el_progreso_incremental_se_persista_antes_del_terminal() {
    // T0.I3.3-D — Regresión del defecto reproducido en el WebView real con
    // `LAWA_EXPERIMENTAL_ENGINE=stall`: el frontend recibía contenido y
    // razonamiento parciales («Hola mundo» / «esto es un  razonamiento »),
    // pero el registro persistido quedaba con `content` vacío,
    // `reasoningContent` nulo y `requestId` nulo tras cancelar y abandonar:
    // la ruta experimental NO persistía el progreso durante el streaming.
    //
    // La prueba atraviesa la ruta real (runtime experimental + gateway +
    // persister + SQLite temporal + el servidor HTTP/SSE real en escenario
    // `stall`) y demuestra que el progreso queda almacenado ANTES del
    // terminal, con el `requestId` asociado por el backend.
    let runtime = test_runtime("progreso-incremental", EngineScenario::Stall);
    assert!(runtime.on_navigation(&legitimate_url()));
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-progreso");
    let (sink, rx) = collecting_sink();
    let (persister, dyn_sink) = persister_wrapped_sink(&runtime, &session, "msg-progreso-a", sink);
    let request_id = begin_streaming_turn(
        &runtime,
        &session,
        "conv-progreso",
        "msg-progreso-u",
        "msg-progreso-a",
        dyn_sink,
    );

    // (1) El motor emite dos fragmentos (contenido y razonamiento separados)
    //     y se queda bloqueado: el worker sigue vivo, AÚN no hay terminal.
    let (content, reasoning) = await_partial_deltas(&rx);
    assert_eq!(content, "Hola mundo");
    assert_eq!(reasoning, "esto es un  razonamiento ");

    // (2) Ambos están REALMENTE almacenados antes del terminal: el registro
    //     no terminal lleva el progreso acumulado y el `requestId` que el
    //     backend emitió al admitir (correlación aportada por el backend).
    let record = await_stored_message(
        &runtime,
        "conv-progreso",
        "msg-progreso-a",
        "contenido y razonamiento parciales almacenados con el requestId",
        |record| {
            record.content == content
                && record.reasoning_content.as_deref() == Some(reasoning.as_str())
                && record.request_id.as_deref() == Some(request_id.as_str())
        },
    );
    assert!(
        !record
            .status
            .expect("el asistente tiene estado")
            .is_terminal(),
        "el progreso se escribe sobre un mensaje NO terminal: {record:?}"
    );

    // (3) Cancelación: el worker se desbloquea y emite su terminal REAL
    //     `cancelled` (la entrega está diferida hasta el desmontaje).
    let cancel = runtime.cancel(&request_id).expect("cancelación");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Cancelled { .. })
    });

    // (4) El terminal fuerza el asentamiento final: el persister lo declara
    //     (ninguna escritura fallida en una ruta sana).
    let stats = await_progress_stats(&persister, "asentamiento final completado", |stats| {
        stats.finished && !stats.pending && !stats.writing
    });
    assert_eq!(
        stats.failures, 0,
        "ninguna escritura de progreso falló: {:?}",
        stats.last_error
    );

    // (5) La base conserva el parcial COMPLETO y exacto (sin duplicación: el
    //     contenido es el acumulado, no fragmentos añadidos).
    let record = stored_message(&runtime, "conv-progreso", "msg-progreso-a");
    assert_eq!(record.content, "Hola mundo");
    assert_eq!(
        record.reasoning_content.as_deref(),
        Some("esto es un  razonamiento ")
    );
    assert_eq!(record.request_id.as_deref(), Some(request_id.as_str()));
    assert!(
        !record
            .status
            .expect("el asistente tiene estado")
            .is_terminal(),
        "el progreso no escribe el terminal: {record:?}"
    );
}

/// Flujo compartido de las pruebas de abandono/reconciliación: turno en
/// escenario `stall` con persister, parciales almacenados, cancelación,
/// terminal `cancelled` y asentamiento final completado. Devuelve el
/// `requestId` y el parcial exacto almacenado.
fn begin_stalled_turn_with_stored_progress(
    name: &str,
    conversation_id: &str,
    user_message_id: &str,
    assistant_message_id: &str,
) -> (
    Arc<ExperimentalRuntime>,
    SessionId,
    String,
    (String, String),
) {
    let runtime = test_runtime(name, EngineScenario::Stall);
    assert!(runtime.on_navigation(&legitimate_url()));
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, conversation_id);
    let (sink, rx) = collecting_sink();
    let (persister, dyn_sink) =
        persister_wrapped_sink(&runtime, &session, assistant_message_id, sink);
    let request_id = begin_streaming_turn(
        &runtime,
        &session,
        conversation_id,
        user_message_id,
        assistant_message_id,
        dyn_sink,
    );
    let (content, reasoning) = await_partial_deltas(&rx);
    let stored = await_stored_message(
        &runtime,
        conversation_id,
        assistant_message_id,
        "parciales almacenados antes del terminal",
        |record| {
            record.content == content
                && record.reasoning_content.as_deref() == Some(reasoning.as_str())
                && record.request_id.as_deref() == Some(request_id.as_str())
        },
    );
    assert_eq!(stored.content, content);
    let cancel = runtime.cancel(&request_id).expect("cancelación");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Cancelled { .. })
    });
    // El asentamiento final queda completado antes de operar el par.
    let _stats = await_progress_stats(&persister, "asentamiento final", |stats| {
        stats.finished && !stats.pending && !stats.writing
    });
    (runtime, session, request_id, (content, reasoning))
}

#[test]
fn la_reconciliacion_conserva_exactamente_el_progreso_persistido() {
    // T0.I3.3-D — Reconciliación con contenido y razonamiento NO vacíos: el
    // recorrido del runbook (cancelar → abandonar la confirmación terminal →
    // consultar el registro no terminal → reconciliar) demuestra que el
    // cierre honesto PRESERVA exactamente lo almacenado por el progreso
    // incremental (contenido, razonamiento y atribución), porque el
    // consumidor sólo aporta el desenlace.
    let (runtime, session, request_id, (content, reasoning)) =
        begin_stalled_turn_with_stored_progress(
            "progreso-reconciliacion",
            "conv-reconcilia",
            "msg-recon-u",
            "msg-recon-a",
        );

    // (1) Abandono de la escritura terminal: el mensaje sigue NO terminal
    //     (la escritura falló de verdad) → veredicto `false`, la exclusión se
    //     libera y cero escrituras.
    let abandoned = runtime
        .gateway()
        .abandon_terminal_write(&session, &request_id, "conv-reconcilia", "msg-recon-a")
        .expect("abandono bajo autoridad vigente");
    assert!(
        !abandoned.confirmed,
        "el mensaje no terminal se resuelve como escritura fallida: {abandoned:?}"
    );
    assert!(
        !abandoned
            .record
            .status
            .expect("el asistente tiene estado")
            .is_terminal()
    );

    // (2) Reconciliación con desenlace honesto (`disconnected`): el
    //     consumidor sólo aporta el desenlace; los datos se preservan del
    //     registro almacenado.
    let reconciled = runtime
        .gateway()
        .reconcile_interrupted_turn(
            &session,
            ReconcileInput {
                conversation_id: "conv-reconcilia",
                message_id: "msg-recon-a",
                interrupted_request_id: Some(&request_id),
                finish: RecoveredFinish {
                    status: MessageStatus::Disconnected,
                    finish_reason: None,
                    error: Some(StoredError {
                        code: "recoveredByPanel".to_string(),
                        message: "Desenlace declarado por la prueba experimental.".to_string(),
                    }),
                },
            },
        )
        .expect("reconciliación bajo autoridad vigente");
    assert!(reconciled.written, "el mensaje no terminal se cierra");

    // (3) Preservación EXACTA: el registro reconciliado conserva el contenido
    //     y el razonamiento que el progreso incremental había almacenado
    //     (no vacíos) y la atribución del backend.
    let record = &reconciled.record;
    assert_eq!(record.status, Some(MessageStatus::Disconnected));
    assert_eq!(record.content, content);
    assert_eq!(record.content, "Hola mundo");
    assert!(!record.content.is_empty(), "contenido conservado no vacío");
    assert_eq!(
        record.reasoning_content.as_deref(),
        Some(reasoning.as_str())
    );
    assert!(!reasoning.is_empty(), "razonamiento conservado no vacío");
    assert_eq!(record.request_id.as_deref(), Some(request_id.as_str()));
    assert_eq!(
        record.error.as_ref().map(|error| error.code.as_str()),
        Some("recoveredByPanel")
    );
}

#[test]
fn la_admision_nueva_es_posible_tras_cancelar_abandonar_y_reconciliar() {
    // T0.I3.3-D — Admisión después de cancelar y reconciliar: el recorrido
    // completo del runbook (parciales almacenados → cancelar → abandonar →
    // reconciliar → OTRO turno) demuestra que la ruta queda disponible para
    // una nueva inferencia sin reiniciar la aplicación y que el mensaje
    // reconciliado no se corrompe.
    let (runtime, session, request_id, _partial) = begin_stalled_turn_with_stored_progress(
        "progreso-admision",
        "conv-admision",
        "msg-adm-u",
        "msg-adm-a",
    );
    let abandoned = runtime
        .gateway()
        .abandon_terminal_write(&session, &request_id, "conv-admision", "msg-adm-a")
        .expect("abandono bajo autoridad vigente");
    assert!(!abandoned.confirmed);
    runtime
        .gateway()
        .reconcile_interrupted_turn(
            &session,
            ReconcileInput {
                conversation_id: "conv-admision",
                message_id: "msg-adm-a",
                interrupted_request_id: Some(&request_id),
                finish: RecoveredFinish {
                    status: MessageStatus::Disconnected,
                    finish_reason: None,
                    error: Some(StoredError {
                        code: "recoveredByPanel".to_string(),
                        message: "Desenlace declarado por la prueba experimental.".to_string(),
                    }),
                },
            },
        )
        .expect("reconciliación bajo autoridad vigente");

    // La nueva admisión es posible: la exclusión se liberó (abandono +
    // reconciliación) y el worker cancelado ya está desmontado (el terminal
    // se observó tras su finalización efectiva).
    let (sink, rx) = collecting_sink();
    let (_persister, dyn_sink) = persister_wrapped_sink(&runtime, &session, "msg-adm-b", sink);
    let request_id_2 = begin_streaming_turn(
        &runtime,
        &session,
        "conv-admision",
        "msg-adm-u2",
        "msg-adm-b",
        dyn_sink,
    );

    // El segundo turno genera y se cierra limpiamente (higiene: ningún rastro
    // de exclusión al terminar).
    let (partial2_content, partial2_reasoning) = await_partial_deltas(&rx);
    let cancel2 = runtime
        .cancel(&request_id_2)
        .expect("cancelación del 2º turno");
    assert_eq!(cancel2.outcome, ChatCancelOutcome::Cancelled);
    await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Cancelled { .. })
    });
    runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-admision",
            &request_id_2,
            "msg-adm-b",
            MessageFinishInputDto {
                status: MessageStatus::Cancelled,
                content: partial2_content,
                reasoning_content: Some(partial2_reasoning),
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación del 2º turno");

    // El mensaje reconciliado primero sigue `disconnected` con su progreso:
    // el segundo turno no lo corrompió.
    let first = stored_message(&runtime, "conv-admision", "msg-adm-a");
    assert_eq!(first.status, Some(MessageStatus::Disconnected));
    assert_eq!(first.content, "Hola mundo");
    assert_eq!(first.request_id.as_deref(), Some(request_id.as_str()));
}

#[test]
fn el_progreso_tardio_no_modifica_un_registro_terminal() {
    // T0.I3.3-D — Progreso retrasado después del terminal: la protección es
    // doble. (a) El store la garantiza estructuralmente
    // (`save_message_progress` responde `terminalConflict` sobre un mensaje
    // terminal y deja el estado anterior intacto); (b) el persister la
    // respeta: ante ese rechazo se DETIENE y lo declara (no reintenta contra
    // un turno ya cerrado). La prueba alimenta eventos manualmente (sin
    // worker: lo que se ejerce es el comportamiento del persister frente al
    // store real): un progreso programado antes del cierre y ejecutado
    // después no puede corromper el registro terminal.
    let runtime = test_runtime("progreso-tardio", EngineScenario::Stream);
    assert!(runtime.on_navigation(&legitimate_url()));
    // La prueba escribe directamente en el store (sin los comandos IPC, que
    // esperan con `wait_if_settled`): espera a que la recuperación de arranque
    // se asiente, o podría cerrar como interrumpido el mensaje `streaming`
    // recién insertado (carrera de la prueba, no del producto).
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    assert_eq!(snapshot.phase, super::recovery::RecoveryPhase::Done);
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-tardio");
    runtime
        .guarded()
        .message_append(
            &session,
            "conv-tardio",
            NewMessageInputDto {
                id: "msg-tardio-u".to_string(),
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
        )
        .expect("inserción del usuario");
    runtime
        .guarded()
        .message_append(
            &session,
            "conv-tardio",
            NewMessageInputDto {
                id: "msg-tardio-a".to_string(),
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
        )
        .expect("inserción del asistente");

    let (sink, _rx) = collecting_sink();
    let persister = super::progress::TurnProgressPersister::new(
        sink,
        session.clone(),
        runtime.guarded().clone(),
        "msg-tardio-a".to_string(),
    );

    // (1) Progreso parcial (los mismos eventos que emitiría el worker).
    persister
        .emit(&InferenceEventDto::Started {
            request_id: "inf-manual".to_string(),
            profile_id: "experimental-test-engine".to_string(),
        })
        .expect("el consumidor acepta el evento");
    persister
        .emit(&InferenceEventDto::Delta {
            request_id: "inf-manual".to_string(),
            index: 1,
            text: Some("parcial".to_string()),
            reasoning_content: Some("razón".to_string()),
        })
        .expect("el consumidor acepta el evento");

    // (2) El progreso se almacena (la escritura retrasada cubre el motor en
    //     silencio: no llegan más eventos).
    let stored = await_stored_message(
        &runtime,
        "conv-tardio",
        "msg-tardio-a",
        "parcial almacenado",
        |record| {
            record.content == "parcial"
                && record.reasoning_content.as_deref() == Some("razón")
                && record.request_id.as_deref() == Some("inf-manual")
        },
    );
    assert!(
        !stored
            .status
            .expect("el asistente tiene estado")
            .is_terminal()
    );

    // (3) Otro escritor autorizado cierra el registro como terminal (el
    //     consumidor confirma antes de que el progreso retrasado llegue).
    runtime
        .guarded()
        .message_finish(
            &session,
            "msg-tardio-a",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "final cerrada".to_string(),
                reasoning_content: None, // COALESCE conserva el razonamiento almacenado
                request_id: Some("inf-manual".to_string()),
                profile_id: None,
                model_id: None,
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("escritura terminal");

    // (4) Progreso TARDÍO (fragmento que llega después del cierre): el store
    //     lo rechaza (`terminalConflict`) y el persister se detiene
    //     declarándolo.
    persister
        .emit(&InferenceEventDto::Delta {
            request_id: "inf-manual".to_string(),
            index: 2,
            text: Some(" tarde".to_string()),
            reasoning_content: None,
        })
        .expect("el consumidor acepta el evento");
    let stats = await_progress_stats(&persister, "rechazo del progreso tardío", |stats| {
        stats.halted || stats.failures > 0
    });
    assert!(
        stats.halted,
        "el persister se detuvo ante el terminalConflict: {stats:?}"
    );
    assert!(
        stats
            .last_error
            .as_deref()
            .unwrap_or_default()
            .contains("terminalConflict"),
        "el rechazo se declaró: {:?}",
        stats.last_error
    );

    // (5) El registro terminal quedó INTACTO: ni el contenido ni el estado
    //     fueron modificados por el progreso tardío.
    let record = stored_message(&runtime, "conv-tardio", "msg-tardio-a");
    assert_eq!(record.status, Some(MessageStatus::Completed));
    assert_eq!(record.content, "final cerrada");
    assert_eq!(record.reasoning_content.as_deref(), Some("razón"));
    assert_eq!(record.request_id.as_deref(), Some("inf-manual"));
}

#[test]
fn los_fallos_de_escritura_de_progreso_se_declaran_y_detienen_el_persister() {
    // T0.I3.3-D — Coordinación con la invalidación: un turno en vuelo con el
    // persister activo; la autoridad de la ruta muere (destrucción del
    // WebView) y la siguiente escritura de progreso se rechaza con
    // `authorityInvalidated`. El persister lo DECLARA y se DETIENE (categoría
    // de fallo: la ruta cerró); la base conserva el último progreso
    // exitosamente escrito (turno NO terminal: recuperable).
    let runtime = test_runtime("progreso-invalidacion", EngineScenario::Stream);
    assert!(runtime.on_navigation(&legitimate_url()));
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-invalidacion");
    let (sink, rx) = collecting_sink();
    let (persister, dyn_sink) =
        persister_wrapped_sink(&runtime, &session, "msg-invalidacion-a", sink);
    let request_id = begin_streaming_turn(
        &runtime,
        &session,
        "conv-invalidacion",
        "msg-invalidacion-u",
        "msg-invalidacion-a",
        dyn_sink,
    );

    // (1) El primer progreso se almacena con éxito (escritura inmediata de la
    //     agrupación: asocia el `requestId` cuanto antes; el contenido llega
    //     con la escritura agrupada siguiente).
    let _started = await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Started { .. })
    });
    await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Delta { .. })
    });
    let stored = await_stored_message(
        &runtime,
        "conv-invalidacion",
        "msg-invalidacion-a",
        "primer progreso almacenado",
        |record| {
            record.request_id.as_deref() == Some(request_id.as_str()) && !record.content.is_empty()
        },
    );
    let first_content = stored.content.clone();

    // (2) La autoridad muere (destrucción del WebView experimental): las
    //     escrituras posteriores se rechazan con `authorityInvalidated`.
    runtime.on_webview_destroyed();

    // (3) El persister declara el fallo y se detiene (el worker sigue emitiendo
    //     y la siguiente escritura programada falla de forma fatal).
    let stats = await_progress_stats(&persister, "fallo de autoridad declarado", |stats| {
        stats.halted
    });
    assert!(
        stats
            .last_error
            .as_deref()
            .unwrap_or_default()
            .contains("authorityInvalidated"),
        "el rechazo de autoridad se declaró: {:?}",
        stats.last_error
    );

    // (4) La base conserva el último progreso exitoso (el turno NO terminal
    //     sigue recuperable: la invalidación no corrompe ni cierra la base).
    let record = stored_message(&runtime, "conv-invalidacion", "msg-invalidacion-a");
    assert_eq!(record.content, first_content);
    assert!(!record.content.is_empty());
    assert!(
        !record
            .status
            .expect("el asistente tiene estado")
            .is_terminal()
    );

    // (5) Detenido significa detenido: el worker completa su turno y NINGÚN
    //     progreso posterior se escribe (la detención bloquea toda
    //     programación por construcción: ni eventos ni asentamientos).
    await_event(&rx, is_terminal);
    let final_stats = persister.stats();
    assert_eq!(
        final_stats.writes, stats.writes,
        "detenido: cero escrituras posteriores: {final_stats:?}"
    );
    assert!(final_stats.halted);
}

#[test]
fn el_progreso_conserva_metadata_y_metricas_del_motor() {
    // T0.I3.3-D — Conservación de metadatos y métricas cuando estén
    // disponibles: el turno `stream` completa su flujo (meta con el modelo,
    // métricas de cierre) y el progreso persistido conserva el modelo, el
    // perfil declarado y el uso de tokens; la confirmación terminal posterior
    // (sin métricas propias del consumidor) las CONSERVA por COALESCE del
    // store.
    let runtime = test_runtime("progreso-metricas", EngineScenario::Stream);
    assert!(runtime.on_navigation(&legitimate_url()));
    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-metricas");
    let (sink, rx) = collecting_sink();
    let (persister, dyn_sink) = persister_wrapped_sink(&runtime, &session, "msg-metricas-a", sink);
    let request_id = begin_streaming_turn(
        &runtime,
        &session,
        "conv-metricas",
        "msg-metricas-u",
        "msg-metricas-a",
        dyn_sink,
    );

    // El turno completa: terminal `completed` + asentamiento final.
    await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Completed { .. })
    });
    await_progress_stats(&persister, "asentamiento final", |stats| {
        stats.finished && !stats.pending && !stats.writing
    });

    // Metadatos y métricas almacenados: modelo real informado por el motor,
    // perfil declarado de la ruta y uso de tokens reportado.
    let record = stored_message(&runtime, "conv-metricas", "msg-metricas-a");
    assert_eq!(record.model_id.as_deref(), Some(EXPERIMENTAL_MODEL_ID));
    assert_eq!(
        record.profile_id.as_deref(),
        Some("experimental-test-engine")
    );
    let usage = record.usage.expect("las métricas del motor se conservaron");
    assert_eq!(usage.prompt_tokens, 11);
    assert_eq!(usage.completion_tokens, 22);
    assert_eq!(usage.total_tokens, 33);
    assert_eq!(record.request_id.as_deref(), Some(request_id.as_str()));
    assert!(!record.content.is_empty());
    assert!(
        !record
            .status
            .expect("el asistente tiene estado")
            .is_terminal()
    );

    // La confirmación terminal (desenlace `completed` coherente) sin métricas
    // propias del consumidor conserva las almacenadas (COALESCE del store).
    let confirmed = runtime
        .gateway()
        .confirm_terminal_write(
            &session,
            "conv-metricas",
            &request_id,
            "msg-metricas-a",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: record.content.clone(),
                reasoning_content: record.reasoning_content.clone(),
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: None,
                timings: None,
            },
        )
        .expect("confirmación con desenlace coherente");
    assert_eq!(confirmed.status, Some(MessageStatus::Completed));
    assert_eq!(confirmed.usage, record.usage);
    assert_eq!(confirmed.model_id.as_deref(), Some(EXPERIMENTAL_MODEL_ID));
}

// ---------------------------------------------------------------------------
// T0.I5 — Modo de almacenamiento persistente y recuperación de arranque
// ---------------------------------------------------------------------------

/// Runtime sobre una ruta de base YA sembrada (sin barrido: `test_db_path`
/// eliminaría la siembra). Mismo cableado que `test_runtime`, con el modo de
/// almacenamiento indicado.
fn runtime_on(
    db: PathBuf,
    scenario: EngineScenario,
    storage_mode: super::StorageMode,
) -> Arc<ExperimentalRuntime> {
    Arc::new(ExperimentalRuntime::new(
        Arc::new(SessionAuthority::new()),
        Arc::new(InferenceManager::new()),
        legitimate_url(),
        db,
        ExperimentalEngine::spawn(scenario),
        storage_mode,
    ))
}

/// Espera (con límite de seguridad) a que la recuperación de arranque se
/// asiente (no está en curso) y devuelve su instantánea. La recuperación se
/// dispara al enlazar el documento; su trabajo es acotado (cierres atómicos
/// del store), así que la espera converge —no es un sleep como mecanismo de
/// sincronización— (mismo contrato que `await_stored_message`).
fn await_startup_recovery(
    runtime: &ExperimentalRuntime,
    description: &str,
) -> super::recovery::StartupRecoverySnapshot {
    let deadline = std::time::Instant::now() + SAFETY_TIMEOUT;
    loop {
        let snapshot = runtime.startup_recovery().snapshot();
        if snapshot.phase != super::recovery::RecoveryPhase::Running {
            return snapshot;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "la recuperación de arranque no se asentó («{description}») dentro del límite de seguridad: {snapshot:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Fecha sembrada de los turnos de prueba de recuperación (entero fijo: las
/// pruebas verifican conservación EXACTA de fechas, no cercanía al reloj).
const RECUPERACION_FECHA_MS: i64 = 1_700_000_000_000;

#[test]
fn el_modo_de_almacenamiento_se_declara_en_el_estado() {
    // Modo temporal (defecto, T0.I3.3-A): base exclusiva por instancia y
    // recuperación de arranque sin empezar (autoridad aún no adquirida).
    let temporal = test_runtime("modo-temporal", EngineScenario::Stream);
    let status = temporal.status();
    assert_eq!(status.storage_mode, "temporary");
    assert!(status.db_is_temporary);
    assert_eq!(status.startup_recovery.state, "pending");
    assert_eq!(status.startup_recovery.reconciled_count, 0);
    assert!(status.startup_recovery.error.is_none());
    assert!(status.production_persistence_disabled);

    // Modo persistente (T0.I5): la base es estable (los datos sobreviven
    // entre ejecuciones); la ruta de la base la fija el cableado (Rust), el
    // modo se DECLARA en el estado.
    let persistente = runtime_on(
        test_db_path("modo-persistente"),
        EngineScenario::Stream,
        super::StorageMode::Persistent,
    );
    let status = persistente.status();
    assert_eq!(status.storage_mode, "persistent");
    assert!(!status.db_is_temporary);
    assert!(status.production_persistence_disabled);
    assert!(status.storage_available);
    // La base persistente del test jamás es la real del usuario.
    assert!(status.db_path.contains("lawa-experimental-tests"));
}

#[test]
fn el_modo_persistente_se_selecciona_de_forma_explicita_por_el_entorno() {
    // Contrato de selección (T0.I5): `LAWA_EXPERIMENTAL_PERSISTENT` se
    // activa si y sólo si vale `1` o `true` (trim + case-insensitive);
    // ausente o cualquier otro valor: modo temporal. La suite se ejecuta
    // con `--test-threads=1` (convención del proyecto): modificar la
    // variable de entorno global del proceso dentro de la prueba y
    // restaurarla es seguro.
    let save = std::env::var(super::EXPERIMENTAL_PERSISTENT_ENV).ok();
    let mut restaurar = |valor: Option<&str>| match valor {
        Some(valor) => unsafe {
            std::env::set_var(super::EXPERIMENTAL_PERSISTENT_ENV, valor);
        },
        None => unsafe {
            std::env::remove_var(super::EXPERIMENTAL_PERSISTENT_ENV);
        },
    };
    unsafe {
        std::env::set_var(super::EXPERIMENTAL_PERSISTENT_ENV, "1");
    }
    assert!(super::persistent_mode_from_env());
    unsafe {
        std::env::set_var(super::EXPERIMENTAL_PERSISTENT_ENV, "true");
    }
    assert!(super::persistent_mode_from_env());
    unsafe {
        std::env::set_var(super::EXPERIMENTAL_PERSISTENT_ENV, " TRUE ");
    }
    assert!(super::persistent_mode_from_env());
    unsafe {
        std::env::set_var(super::EXPERIMENTAL_PERSISTENT_ENV, "0");
    }
    assert!(!super::persistent_mode_from_env());
    unsafe {
        std::env::set_var(super::EXPERIMENTAL_PERSISTENT_ENV, "yes");
    }
    assert!(!super::persistent_mode_from_env());
    unsafe {
        std::env::remove_var(super::EXPERIMENTAL_PERSISTENT_ENV);
    }
    assert!(!super::persistent_mode_from_env());
    restaurar(save.as_deref());
}

#[test]
fn la_variable_de_la_ruta_protegida_no_altera_la_seleccion_experimental() {
    // T0.I6-C: conservación del funcionamiento experimental. La ruta
    // protegida (predeterminada en la compilación normal) y la ruta
    // experimental son COMPILACIONES SEPARADAS: en la compilación
    // experimental el módulo protegido no existe y la variable
    // `LAWA_PROTECTED_WORKSPACE` no la lee nada. La selección
    // experimental (`LAWA_EXPERIMENTAL_PERSISTENT`) la ignora: con
    // cualquier valor que tenga —incluido uno que en la compilación normal
    // sería inválido— el modo experimental obedece SOLO a su propia
    // variable.
    let save_persistent = std::env::var(super::EXPERIMENTAL_PERSISTENT_ENV).ok();
    let save_protected = std::env::var("LAWA_PROTECTED_WORKSPACE").ok();
    let restaurar = |name: &str, value: Option<&str>| match value {
        Some(valor) => unsafe {
            std::env::set_var(name, valor);
        },
        None => unsafe {
            std::env::remove_var(name);
        },
    };
    for protected_value in ["1", "0", "invalido", ""] {
        unsafe {
            std::env::set_var("LAWA_PROTECTED_WORKSPACE", protected_value);
        }
        unsafe {
            std::env::set_var(super::EXPERIMENTAL_PERSISTENT_ENV, "1");
        }
        assert!(
            super::persistent_mode_from_env(),
            "variable protegida «{protected_value}»: el modo persistente obedece su propia variable"
        );
        unsafe {
            std::env::set_var(super::EXPERIMENTAL_PERSISTENT_ENV, "0");
        }
        assert!(
            !super::persistent_mode_from_env(),
            "variable protegida «{protected_value}»: el modo temporal obedece su propia variable"
        );
    }
    restaurar(
        super::EXPERIMENTAL_PERSISTENT_ENV,
        save_persistent.as_deref(),
    );
    restaurar("LAWA_PROTECTED_WORKSPACE", save_protected.as_deref());
}

/// Siembra una conversación con un turno NO terminal (lo que deja una
/// ejecución muerta a mitad de un turno): usuario + asistente `streaming` con
/// contenido, razonamiento, `requestId`, perfil, modelo, métricas parciales y
/// fecha fija. La base se abre/cierra directamente vía el store (la exclusividad
/// la libera al caer el store), de modo que el runtime bajo prueba la abre como
/// primer dueño. Devuelve la ruta de la base.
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
                profile_id: Some("experimental-test-engine".to_string()),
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
    // T0.I5 — La prueba central de la recuperación de arranque: una ejecución
    // nueva (runtime sobre la base sembrada) detecta al enlazar el documento
    // los turnos NO terminales de la ejecución anterior y los reconcilia
    // AUTOMÁTICAMENTE. La interrupción es demostrable (exclusividad del
    // almacenamiento + ciclo de vida del backend aún virgen): no se mira el
    // `requestId` ni se infiere nada.
    //
    // La siembra deja: (1) un turno NO terminal con contenido, razonamiento,
    // `requestId`, perfil, modelo, métricas parciales y fecha fija; (2) un
    // mensaje asistente TERMINAL anterior en la MISMA conversación (no debe
    // tocarse); (3) una segunda conversación con su propio turno no terminal.
    let db = seed_non_terminal_turn("recuperacion-conservacion", "conv-rec");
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
                MessageFinish {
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

    // Ejecución nueva: abre la base (primera dueña: la exclusividad la
    // tomó al abrir) y enlaza el documento → la recuperación se dispara.
    let runtime = runtime_on(db, EngineScenario::Stream, super::StorageMode::Persistent);
    assert!(runtime.on_navigation(&legitimate_url()));
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    assert_eq!(snapshot.phase, super::recovery::RecoveryPhase::Done);
    // Los dos turnos no terminales (uno por conversación) fueron procesados.
    assert_eq!(snapshot.reconciled_count, 2);
    assert!(snapshot.error.is_none());

    // El turno interrumpido quedó cerrado con el desenlace DECLARADO…
    let recovered = stored_message(&runtime, "conv-rec", "conv-rec-assistant");
    assert_eq!(recovered.status, Some(MessageStatus::Failed));
    assert_eq!(
        recovered.finish_reason.as_deref(),
        Some(super::recovery::RECOVERY_FINISH_REASON)
    );
    let error = recovered.error.expect("el error declarado");
    assert_eq!(error.code, super::recovery::RECOVERY_ERROR_CODE);
    assert_eq!(error.message, super::recovery::RECOVERY_ERROR_MESSAGE);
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
    assert_eq!(
        recovered.profile_id.as_deref(),
        Some("experimental-test-engine")
    );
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

    // Secuencia de mensajes preservada SIN duplicación: usuario(1),
    // asistente interrumpido(2), asistente terminal(3).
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
        Some(super::recovery::RECOVERY_FINISH_REASON)
    );
}

#[test]
fn la_recuperacion_es_idempotente_y_segura_ante_interrupciones_propias() {
    // T0.I5 — Seguridad ante interrupciones durante el propio proceso de
    // recuperación: se simula una ejecución anterior que murió A MITAD de la
    // recuperación (un turno ya cerrado con el desenlace honesto, otro aún
    // NO terminal). La ejecución siguiente re-ejecuta la recuperación desde
    // el inicio: cierra SOLO lo que queda no terminal (éxito idempotente de
    // lo ya cerrado: no se reescribe) y no toca ningún terminal.
    let db = seed_non_terminal_turn("recuperacion-idempotente", "conv-idem");
    {
        // La «ejecución anterior» cierra UNO de los dos no terminales antes
        // de morir (queda el otro pendiente): simula la interrupción a mitad
        // de la recuperación.
        let store = ConversationStore::open(&db).expect("re-abre para cerrar uno");
        store
            .append_message(
                "conv-idem",
                NewMessage {
                    id: "conv-idem-segundo".to_string(),
                    role: MessageRole::Assistant,
                    content: "otro parcial".to_string(),
                    reasoning_content: None,
                    status: Some(MessageStatus::Streaming),
                    request_id: Some("req-segundo".to_string()),
                    profile_id: None,
                    model_id: None,
                    created_at_ms: RECUPERACION_FECHA_MS + 2,
                    ..Default::default()
                },
            )
            .expect("appendea el segundo no terminal");
        store
            .finish_message(
                "conv-idem-assistant",
                MessageFinish {
                    status: MessageStatus::Failed,
                    content: "parcial persistido".to_string(),
                    reasoning_content: Some("razón también persistida".to_string()),
                    request_id: Some("req-interrumpida".to_string()),
                    profile_id: Some("experimental-test-engine".to_string()),
                    model_id: Some("modelo-interrumpido".to_string()),
                    finish_reason: Some(super::recovery::RECOVERY_FINISH_REASON.to_string()),
                    error: Some(StoredError {
                        code: super::recovery::RECOVERY_ERROR_CODE.to_string(),
                        message: super::recovery::RECOVERY_ERROR_MESSAGE.to_string(),
                    }),
                    usage: Some(StoredUsage {
                        prompt_tokens: 7,
                        completion_tokens: 11,
                        total_tokens: 18,
                    }),
                    timings: None,
                },
            )
            .expect("cierra el primero (la ejecución anterior murió después)");
    }

    // Ejecución siguiente: la recuperación sólo encuentra el que quedó NO
    // terminal (el enumerado filtra por estado no terminal).
    let runtime = runtime_on(
        db.clone(),
        EngineScenario::Stream,
        super::StorageMode::Persistent,
    );
    assert!(runtime.on_navigation(&legitimate_url()));
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    assert_eq!(snapshot.phase, super::recovery::RecoveryPhase::Done);
    assert_eq!(
        snapshot.reconciled_count, 1,
        "sólo se procesó lo que quedaba no terminal"
    );
    // El ya cerrado NO se reescribe (conserva exactamente su desenlace).
    let cerrado = stored_message(&runtime, "conv-idem", "conv-idem-assistant");
    assert_eq!(cerrado.status, Some(MessageStatus::Failed));
    assert_eq!(cerrado.content, "parcial persistido");
    assert_eq!(cerrado.created_at_ms, RECUPERACION_FECHA_MS + 1);
    // El pendiente quedó cerrado ahora.
    let pendiente = stored_message(&runtime, "conv-idem", "conv-idem-segundo");
    assert_eq!(pendiente.status, Some(MessageStatus::Failed));
    assert_eq!(pendiente.content, "otro parcial");

    // Otra ejecución más (reinicio completo): nada que reconciliar (idempo-
    // tencia entre ejecuciones: la base ya está limpia) y ningún registro
    // tocado.
    drop(runtime);
    let runtime2 = runtime_on(db, EngineScenario::Stream, super::StorageMode::Persistent);
    assert!(runtime2.on_navigation(&legitimate_url()));
    let snapshot2 = await_startup_recovery(&runtime2, "segunda recuperación asentada");
    assert_eq!(snapshot2.phase, super::recovery::RecoveryPhase::Done);
    assert_eq!(snapshot2.reconciled_count, 0);
    let cerrado2 = stored_message(&runtime2, "conv-idem", "conv-idem-assistant");
    assert_eq!(cerrado2.status, Some(MessageStatus::Failed));
    assert_eq!(cerrado2.content, "parcial persistido");
}

#[test]
fn la_recuperacion_no_toca_las_inferencias_activas_de_la_ejecucion_actual() {
    // T0.I5 — La recuperación automática NO reconcilia inferencias activas de
    // la ejecución actual: se dispara al enlazar el documento (antes de que
    // esta ejecución pueda admitir ningún turno) y sólo se ejecuta UNA vez
    // (`spawn_once`). Un turno de ESTA ejecución (escenario `stall`: worker
    // vivo, mensaje no terminal con progreso almacenado) no es tocado por la
    // recuperación: su estado no terminal es legítimo (el turno va en vuelo).
    let runtime = test_runtime("recuperacion-activa", EngineScenario::Stall);
    assert!(runtime.on_navigation(&legitimate_url()));
    // Recuperación de arranque sobre base fresca: asentada con cero registros.
    let snapshot = await_startup_recovery(&runtime, "recuperación de arranque");
    assert_eq!(snapshot.phase, super::recovery::RecoveryPhase::Done);
    assert_eq!(snapshot.reconciled_count, 0);

    let session = runtime.session().expect("autoridad activa");
    create_test_conversation(&runtime, &session, "conv-activa");
    let (sink, rx) = collecting_sink();
    let (_persister, dyn_sink) = persister_wrapped_sink(&runtime, &session, "msg-activa-a", sink);
    let request_id = begin_streaming_turn(
        &runtime,
        &session,
        "conv-activa",
        "msg-activa-u",
        "msg-activa-a",
        dyn_sink,
    );
    // El turno en vuelo almacena su progreso (mensaje NO terminal).
    await_event(&rx, |event| {
        matches!(event, InferenceEventDto::Delta { .. })
    });
    let stored = await_stored_message(
        &runtime,
        "conv-activa",
        "msg-activa-a",
        "progreso parcial almacenado",
        |record| !record.content.is_empty(),
    );
    assert!(!stored.content.is_empty());

    // La recuperación NO se re-ejecuta (una sola vez por ejecución) y el
    // turno activo de ESTA ejecución sigue NO terminal (no fue reconciliado).
    let snapshot = runtime.startup_recovery().snapshot();
    assert_eq!(snapshot.phase, super::recovery::RecoveryPhase::Done);
    assert_eq!(
        snapshot.reconciled_count, 0,
        "la recuperación no procesó el turno activo de la ejecución actual"
    );
    let record = stored_message(&runtime, "conv-activa", "msg-activa-a");
    assert!(
        !record
            .status
            .expect("el asistente tiene estado")
            .is_terminal(),
        "el turno activo no fue reconciliado por la recuperación de arranque"
    );

    // Limpieza determinista: cancelar el turno y observar su terminal REAL
    // (el worker `stall` queda bloqueado en una lectura hasta cancelar).
    runtime.cancel(&request_id).expect("cancelación admitida");
    await_event(&rx, is_terminal);
}

#[test]
fn una_escritura_tardia_no_modifica_un_mensaje_recuperado() {
    // T0.I5 — Protección frente a escrituras tardías sobre mensajes ya
    // terminales por la recuperación: un `message_progress` retrasado (la vía
    // real sería un proceso muerto que ya no escribe; la protección del store
    // debe sostener cualquier intento) sobre el mensaje recuperado se
    // rechaza con `terminalConflict` y el registro recuperado queda INTACTO.
    let db = seed_non_terminal_turn("recuperacion-tardia", "conv-tardia");
    let runtime = runtime_on(db, EngineScenario::Stream, super::StorageMode::Persistent);
    assert!(runtime.on_navigation(&legitimate_url()));
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    assert_eq!(snapshot.phase, super::recovery::RecoveryPhase::Done);
    assert_eq!(snapshot.reconciled_count, 1);

    let recovered = stored_message(&runtime, "conv-tardia", "conv-tardia-assistant");
    assert_eq!(recovered.status, Some(MessageStatus::Failed));

    // Escritura tardía de progreso sobre el mensaje ya terminal: el store la
    // rechaza (protección estructural) y el registro no se toca.
    let session = runtime.session().expect("autoridad activa");
    let err = runtime
        .guarded()
        .message_progress(
            &session,
            "conv-tardia-assistant",
            crate::storage::ipc::MessageProgressInputDto {
                content: Some("escritura tardía".to_string()),
                reasoning_content: None,
                status: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                usage: None,
                timings: None,
            },
        )
        .expect_err("la escritura tardía sobre un terminal se rechaza");
    assert_eq!(err.code(), "terminalConflict");

    let after = stored_message(&runtime, "conv-tardia", "conv-tardia-assistant");
    assert_eq!(after.status, Some(MessageStatus::Failed));
    assert_eq!(after.content, "parcial persistido");
    assert_eq!(
        after.reasoning_content.as_deref(),
        Some("razón también persistida")
    );
}

// ---------------------------------------------------------------------------
// T0.I5-A — Linearización con la recuperación de arranque: la espera no
// trata `pending` ni `running` como asentados y el vencimiento del límite de
// seguridad produce un rechazo tipado (nunca permite una operación
// incompatible sobre una base no reconciliada).
// ---------------------------------------------------------------------------

/// Límite CORTO de las pruebas de la espera de linearización: ejercita el
/// vencimiento de forma determinista sobre los estados no asentados (el
/// límite de producción NO se toca: las pruebas lo acortan, nunca lo
/// amplían).
const ESPERA_LINEALIZACION_PRUEBA: Duration = Duration::from_millis(50);

#[test]
fn la_espera_de_linearizacion_no_trata_pending_como_asentado() {
    // Estado inicial real (documento sin enlazar: la recuperación aún no se
    // ha disparado). Nada puede asentarlo desde fuera del enlace del
    // documento: la espera vence y RECHAZA con el código tipado —no devuelve
    // asentado— y el estado declarado no se modifica.
    let recovery = super::recovery::StartupRecovery::new();
    assert_eq!(
        recovery.snapshot().phase,
        super::recovery::RecoveryPhase::Pending
    );
    let err = recovery
        .wait_within(ESPERA_LINEALIZACION_PRUEBA)
        .expect_err("pending no es asentado: la espera debe vencer");
    assert_eq!(
        err.code,
        super::recovery::RECOVERY_WAIT_REJECTION_CODE,
        "el rechazo es tipado y visible"
    );
    assert!(!err.message.is_empty());
    // Cero efectos sobre el estado declarado: sigue pendiente.
    assert_eq!(
        recovery.snapshot().phase,
        super::recovery::RecoveryPhase::Pending
    );
    // El rechazo se propaga íntegro por la capa IPC (espejo del `?` con el
    // que los comandos de la ruta lo traducen a `ChatIpcError`).
    let ipc = crate::engines::chat_ipc::ChatIpcError::from(err);
    assert_eq!(ipc.code, super::recovery::RECOVERY_WAIT_REJECTION_CODE);
    assert!(!ipc.message.is_empty());
}

#[test]
fn la_espera_de_linearizacion_no_trata_running_como_asentado() {
    // `running` sin desenlace publicado tampoco es asentado: la espera
    // vence y rechaza tipado (una recuperación en curso no autoriza
    // operaciones incompatibles sobre la base). Sello de pruebas: el estado
    // se sostiene de forma determinista (la recuperación real avanza sola en
    // el pool de bloqueo).
    let recovery = super::recovery::StartupRecovery::new();
    recovery.set_phase_for_test(super::recovery::RecoveryPhase::Running);
    let err = recovery
        .wait_within(ESPERA_LINEALIZACION_PRUEBA)
        .expect_err("running no es asentado: la espera debe vencer");
    assert_eq!(
        err.code,
        super::recovery::RECOVERY_WAIT_REJECTION_CODE,
        "el rechazo es tipado y visible"
    );
    assert_eq!(
        recovery.snapshot().phase,
        super::recovery::RecoveryPhase::Running,
        "el vencimiento no modifica el estado declarado"
    );
}

#[test]
fn la_espera_de_linearizacion_despierta_con_el_desenlace_publicado() {
    // Un esperador bloqueado en `running` devuelve Ok SOLO cuando se publica
    // el desenlace: `done`/`failed` son desenlaces publicados (el rechazo de
    // una recuperación fallida se declara en el estado y la operación puede
    // continuar); un desenlace ya publicado no se vuelve a esperar.
    let recovery = Arc::new(super::recovery::StartupRecovery::new());
    recovery.set_phase_for_test(super::recovery::RecoveryPhase::Running);
    let esperador = {
        let recovery = Arc::clone(&recovery);
        std::thread::spawn(move || recovery.wait_within(SAFETY_TIMEOUT))
    };
    // Desenlace publicado mientras el esperador está bloqueado (o antes de
    // que bloquee: la condición se reevalúa bajo el mutex en ambos casos —
    // no hay pérdida de notificaciones).
    recovery.set_phase_for_test(super::recovery::RecoveryPhase::Done);
    esperador
        .join()
        .expect("el esperador no entró en pánico")
        .expect("desenlace publicado: la espera devuelve Ok");

    // `failed` también es desenlace publicado (límite CERO: no se espera
    // nada, el desenlace ya existe).
    let failed = super::recovery::StartupRecovery::new();
    failed.set_phase_for_test(super::recovery::RecoveryPhase::Failed);
    assert!(failed.wait_within(Duration::ZERO).is_ok());
    // Idem `done`: Ok inmediato con desenlace ya publicado.
    let done = super::recovery::StartupRecovery::new();
    done.set_phase_for_test(super::recovery::RecoveryPhase::Done);
    assert!(done.wait_within(Duration::ZERO).is_ok());
}

#[test]
fn la_espera_de_linearizacion_linealiza_con_la_recuperacion_real() {
    // Base sembrada con un turno interrumpido: sin enlazar el documento la
    // espera vence con rechazo tipado (`pending` no es asentado); al
    // enlazar, la recuperación se dispara y la espera linealiza hasta su
    // asentamiento: devuelve Ok SOLO con el desenlace publicado —el primer
    // listado de la ruta lee una base ya reconciliada—.
    let db = seed_non_terminal_turn("linearizacion-real", "conv-lin");
    let runtime = runtime_on(db, EngineScenario::Stream, super::StorageMode::Persistent);
    let err = runtime
        .startup_recovery()
        .wait_within(ESPERA_LINEALIZACION_PRUEBA)
        .expect_err("pending no es asentado: la espera debe vencer");
    assert_eq!(
        err.code,
        super::recovery::RECOVERY_WAIT_REJECTION_CODE,
        "el rechazo es tipado y visible"
    );

    // Enlace del documento: la recuperación se dispara (una sola vez) y la
    // espera real (límite de seguridad) devuelve Ok con el desenlace ya
    // publicado.
    assert!(runtime.on_navigation(&legitimate_url()));
    runtime
        .startup_recovery()
        .wait_within(SAFETY_TIMEOUT)
        .expect("la recuperación real se asienta");
    let snapshot = runtime.startup_recovery().snapshot();
    assert_eq!(snapshot.phase, super::recovery::RecoveryPhase::Done);
    assert_eq!(snapshot.reconciled_count, 1);
    // La espera linealizó: cuando devuelve Ok la base YA está reconciliada.
    let recovered = stored_message(&runtime, "conv-lin", "conv-lin-assistant");
    assert_eq!(recovered.status, Some(MessageStatus::Failed));
    // Desenlace publicado: la espera ya no bloquea (Ok inmediato).
    assert!(
        runtime
            .startup_recovery()
            .wait_within(Duration::ZERO)
            .is_ok()
    );
}

// ---------------------------------------------------------------------------
// T0.I5-A — Contador de recuperación: refleja los registros YA reconciliados
// cuando un fallo interrumpe la recuperación.
// ---------------------------------------------------------------------------

/// Siembra FUERA del store una fila asistente NO terminal HUÉRFANA (su
/// conversación no existe): corrupción externa que la regla del store
/// prohíbe (la FK la aplica el store POR CONEXIÓN; sólo cabe una escritura
/// ajena a la conexión gestionada). La conexión de siembra DESACTIVA la FK
/// explícitamente (esta compilación de SQLite la trae activa por defecto) y
/// cierra antes de que la ruta bajo prueba abra la base. La enumeración de
/// la recuperación SÍ ve la fila (lee la tabla `messages`); su
/// reconciliación la rechaza (`conversationNotFound`, la conversación no
/// existe): fallo determinista por registro.
fn seed_fila_huerfana(db: &std::path::Path, conversation_id: &str, message_id: &str) {
    let conn = rusqlite::Connection::open(db).expect("la siembra huérfana abre la base");
    conn.pragma_update(None, "foreign_keys", "OFF")
        .expect("la siembra desactiva la FK en su conexión");
    conn.execute(
        "INSERT INTO messages (id, conversation_id, seq, role, content, status, created_at_ms) \
         VALUES (?1, ?2, 1, 'assistant', 'parcial huérfano', 'streaming', ?3)",
        rusqlite::params![message_id, conversation_id, RECUPERACION_FECHA_MS],
    )
    .expect("la siembra inserta la fila huérfana");
}

/// Lee el estado persistido de una fila fuera del store (la fila huérfana no
/// tiene conversación: `conversation_get` no la alcanza). `None` si la fila
/// no existe.
fn read_raw_status(db: &std::path::Path, message_id: &str) -> Option<String> {
    let conn = rusqlite::Connection::open(db).expect("la lectura huérfana abre la base");
    conn.query_row(
        "SELECT status FROM messages WHERE id = ?1",
        rusqlite::params![message_id],
        |row| row.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

#[test]
fn el_contador_de_recuperacion_refleja_lo_reconciliado_antes_del_fallo() {
    // T0.I5-A — El contador de recuperación refleja los registros YA
    // reconciliados cuando un fallo interrumpe la recuperación: la base
    // lleva (1) un turno NO terminal recuperable —primero en el orden de
    // enumeración (`conversation_id` asc)— y (2) una fila asistente HUÉRFANA
    // (corrupción externa que la regla del store prohíbe) cuyo rechazo
    // (`conversationNotFound`) detiene la recuperación. El desenlace
    // DECLARA el fallo CON el recuento real de lo ya reconciliado (un 0
    // ocultaría el progreso de la recuperación interrumpida).
    let db = seed_non_terminal_turn("recuperacion-contador", "conv-a");
    seed_fila_huerfana(&db, "conv-z-huerfana", "conv-z-huerfana-assistant");

    let runtime = runtime_on(
        db.clone(),
        EngineScenario::Stream,
        super::StorageMode::Persistent,
    );
    assert!(runtime.on_navigation(&legitimate_url()));
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    assert_eq!(
        snapshot.phase,
        super::recovery::RecoveryPhase::Failed,
        "el primer rechazo se declara y termina la recuperación"
    );
    assert_eq!(
        snapshot.reconciled_count, 1,
        "el contador refleja los registros ya reconciliados antes del fallo"
    );
    let (code, message) = snapshot.error.expect("el rechazo se declara íntegro");
    assert_eq!(code, "conversationNotFound");
    assert!(message.contains("conv-z-huerfana"));

    // El turno recuperable ANTERIOR al fallo quedó cerrado con el desenlace
    // declarado (el progreso previo al fallo no se pierde).
    let recovered = stored_message(&runtime, "conv-a", "conv-a-assistant");
    assert_eq!(recovered.status, Some(MessageStatus::Failed));
    assert_eq!(
        recovered.finish_reason.as_deref(),
        Some(super::recovery::RECOVERY_FINISH_REASON)
    );
    assert_eq!(recovered.content, "parcial persistido");
    // La fila huérfana NO se tocó: la recuperación declara y se detiene
    // (sin reintentos a ciegas contra un registro irreconciliable).
    assert_eq!(
        read_raw_status(&db, "conv-z-huerfana-assistant").as_deref(),
        Some("streaming")
    );
}

// ---------------------------------------------------------------------------
// T0.I5 — Pruebas ENTRE PROCESOS (auxiliar propio; almacenamiento aislado)
// ---------------------------------------------------------------------------
//
// Las pruebas de reinicio usan almacenamiento de pruebas aislado
// (`test_db_path`) y PROCESOS PROPIOS (el auxiliar de `super::xproc`, el
// propio binario de pruebas re-ejecutándose en modo ignorado): nunca se
// limita a reconstruir un objeto en memoria. Una ejecución siembra/muere y
// la siguiente abre la misma base: la persistencia y la recuperación se
// verifican entre ejecuciones independientes de verdad.

#[cfg(windows)]
use super::xproc::{
    INTERRUMPIDA_CONVERSACION, INTERRUMPIDO_CONTENIDO, INTERRUMPIDO_MODELO, INTERRUMPIDO_PERFIL,
    INTERRUMPIDO_RAZONAMIENTO, INTERRUMPIDO_REQUEST_ID, INTERRUMPIDO_USAGE, RENOMBRO_TITULO,
    SEMILLA_TERMINAL_1, SEMILLA_TERMINAL_2, SEMILLA_TERMINAL_3, lanzar_interrumpido,
    lanzar_semilla, lanzar_verificacion,
};

/// Hidrata una conversación sembrada desde la base y verifica la
/// conservación EXACTA de su historial terminal completo (usuario +
/// asistente `completed`: rol, contenido, razonamiento, `requestId`, perfil,
/// modelo, métricas, motivo de fin, error ausente y fechas fijas). Devuelve
/// la conversación leída (la comparación posterior de título/fechas es de la
/// prueba).
#[cfg(windows)]
fn hydrated_conversation(
    runtime: &ExperimentalRuntime,
    semilla: &super::xproc::SemillaTerminal,
) -> crate::storage::ConversationWithMessages {
    let conversation = runtime
        .storage()
        .conversation_get(semilla.id)
        .expect("lectura")
        .expect("la conversación sembrada existe");
    assert_eq!(conversation.messages.len(), 2);
    let user = &conversation.messages[0];
    assert_eq!(user.role, MessageRole::User);
    assert_eq!(user.content, semilla.usuario_contenido);
    assert_eq!(user.created_at_ms, semilla.fecha_ms);
    let assistant = &conversation.messages[1];
    assert_eq!(assistant.role, MessageRole::Assistant);
    assert_eq!(assistant.status, Some(MessageStatus::Completed));
    assert_eq!(assistant.content, semilla.asistente_contenido);
    assert_eq!(
        assistant.reasoning_content.as_deref(),
        Some(semilla.asistente_razonamiento)
    );
    assert_eq!(
        assistant.request_id.as_deref(),
        Some(semilla.asistente_request_id)
    );
    assert_eq!(
        assistant.profile_id.as_deref(),
        Some("experimental-test-engine")
    );
    assert_eq!(
        assistant.model_id.as_deref(),
        Some(semilla.asistente_modelo)
    );
    assert_eq!(assistant.usage, Some(semilla.usage));
    assert_eq!(assistant.finish_reason.as_deref(), Some("stop"));
    assert!(assistant.error.is_none());
    assert_eq!(assistant.created_at_ms, semilla.fecha_ms + 1);
    conversation
}

#[cfg(windows)]
#[test]
fn varias_conversaciones_persisten_entre_ejecuciones_independientes() {
    // T0.I5 — Persistencia ENTRE PROCESOS independientes con VARIAS
    // conversaciones (ampliada en T0.I5-A):
    //
    // - Ejecución 1 (proceso real, auxiliar `zsemilla`): siembra TRES
    //   conversaciones con historial terminal completo y MUERE (el sistema
    //   operativo libera la exclusividad).
    // - Ejecución 2 (esta prueba): abre la misma base y las encuentra
    //   íntegras (varias conversaciones + conservación exacta), RENOMBRA una
    //   y ELIMINA otra (mutaciones protegidas por la autoridad interna) y
    //   cierra su store (la exclusividad la libera el sistema operativo).
    // - Ejecución 3 (proceso real independiente, auxiliar `zverificar`):
    //   reabre la misma base y verifica el estado mutado: renombrado
    //   persistente, eliminación persistente y conservación exacta de las
    //   conversaciones no modificadas.
    let db = test_db_path("xproc-persistencia");
    lanzar_semilla(&db);

    let runtime = runtime_on(
        db.clone(),
        EngineScenario::Stream,
        super::StorageMode::Persistent,
    );
    assert!(runtime.on_navigation(&legitimate_url()));
    // Sin turnos interrumpidos: la recuperación no tiene nada que cerrar.
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    assert_eq!(snapshot.phase, super::recovery::RecoveryPhase::Done);
    assert_eq!(snapshot.reconciled_count, 0);

    // Listado (lo que consume el frontend al iniciar): VARIAS conversaciones
    // en el orden del store (`updatedAtMs` desc, `id` asc).
    let summaries = runtime.storage().conversations_list().expect("listado");
    assert_eq!(summaries.len(), 3, "las tres conversaciones sembradas");
    assert_eq!(summaries[0].id, SEMILLA_TERMINAL_3.id);
    assert_eq!(summaries[1].id, SEMILLA_TERMINAL_2.id);
    assert_eq!(summaries[2].id, SEMILLA_TERMINAL_1.id);
    assert_eq!(summaries[0].title, SEMILLA_TERMINAL_3.titulo);
    assert_eq!(summaries[1].title, SEMILLA_TERMINAL_2.titulo);
    assert_eq!(summaries[2].title, SEMILLA_TERMINAL_1.titulo);
    for summary in &summaries {
        assert_eq!(summary.message_count, 2, "historial completo de la siembra");
    }

    // Hidratación: TODAS las conversaciones conservan título, fechas y
    // contenido EXACTOS (baseline de conservación de las no modificadas).
    let primera = hydrated_conversation(&runtime, &SEMILLA_TERMINAL_1);
    assert_eq!(primera.conversation.title, SEMILLA_TERMINAL_1.titulo);
    assert_eq!(
        primera.conversation.created_at_ms,
        SEMILLA_TERMINAL_1.fecha_ms
    );
    hydrated_conversation(&runtime, &SEMILLA_TERMINAL_2);
    hydrated_conversation(&runtime, &SEMILLA_TERMINAL_3);

    // Renombrado persistente (mutación protegida por la autoridad interna:
    // SQLite es la fuente de verdad).
    let session = runtime.session().expect("autoridad activa");
    let renamed = runtime
        .guarded()
        .conversation_rename(&session, SEMILLA_TERMINAL_2.id, RENOMBRO_TITULO)
        .expect("renombrado bajo autoridad vigente");
    assert!(renamed, "el renombrado cambió la fila sembrada");
    // Eliminación persistente (con sus mensajes: la FK los elimina en
    // cascada).
    let deleted = runtime
        .guarded()
        .conversation_delete(&session, SEMILLA_TERMINAL_3.id)
        .expect("borrado bajo autoridad vigente");
    assert!(deleted, "la conversación sembrada existía y fue borrada");
    // Cierre del store de la ejecución 2: la exclusividad la libera el
    // sistema operativo (la verificación entre procesos reabre la base).
    drop(runtime);

    // Ejecución 3 — PROCESO REAL independiente: reabre la misma base y
    // verifica el estado mutado («ok» pasa; «error:<detalle>» falla la
    // prueba con el detalle declarado).
    lanzar_verificacion(&db);
}

#[cfg(windows)]
#[test]
fn la_terminacion_inesperada_del_proceso_anterior_se_recupera_al_arrancar() {
    // T0.I5 — Recuperación tras una TERMINACIÓN INESPERADA de un proceso
    // auxiliar de pruebas: la ejecución 1 deja un turno NO terminal y se
    // queda viva con la exclusividad; la prueba la TERMINA de forma abrupta
    // (TerminateProcess: el SO libera la exclusividad, no nosotros). La
    // ejecución 2 abre la misma base y la recuperación de arranque reconcilia
    // el turno interrumpido automáticamente, preservando sus datos.
    let db = test_db_path("xproc-interrumpido");
    let mut auxiliar = lanzar_interrumpido(&db);
    auxiliar.matar().expect("el auxiliar murió");

    let runtime = runtime_on(db, EngineScenario::Stream, super::StorageMode::Persistent);
    assert!(runtime.on_navigation(&legitimate_url()));
    let snapshot = await_startup_recovery(&runtime, "recuperación asentada");
    assert_eq!(
        snapshot.phase,
        super::recovery::RecoveryPhase::Done,
        "la recuperación de una ejecución muerta se declara: {:?}",
        snapshot.error
    );
    assert_eq!(snapshot.reconciled_count, 1);

    let recovered = stored_message(
        &runtime,
        INTERRUMPIDA_CONVERSACION,
        &format!("{INTERRUMPIDA_CONVERSACION}-assistant"),
    );
    assert_eq!(recovered.status, Some(MessageStatus::Failed));
    assert_eq!(
        recovered.finish_reason.as_deref(),
        Some(super::recovery::RECOVERY_FINISH_REASON)
    );
    // Conservación exacta de lo que el proceso muerto dejó almacenado.
    assert_eq!(recovered.content, INTERRUMPIDO_CONTENIDO);
    assert_eq!(
        recovered.reasoning_content.as_deref(),
        Some(INTERRUMPIDO_RAZONAMIENTO)
    );
    assert_eq!(
        recovered.request_id.as_deref(),
        Some(INTERRUMPIDO_REQUEST_ID)
    );
    assert_eq!(recovered.profile_id.as_deref(), Some(INTERRUMPIDO_PERFIL));
    assert_eq!(recovered.model_id.as_deref(), Some(INTERRUMPIDO_MODELO));
    assert_eq!(recovered.usage, Some(INTERRUMPIDO_USAGE));
}

#[cfg(windows)]
#[test]
fn dos_instancias_no_pueden_usar_la_misma_base_persistente_a_la_vez() {
    // T0.I5 — Exclusividad entre dos procesos sobre el almacenamiento
    // persistente: mientras un proceso vivo sostiene la exclusividad (auxiliar
    // con la base abierta), una segunda instancia NO puede usarla: la abre con
    // `storageOccupied` (sin tocar el archivo) y la ruta lo DECLARA (estado
    // de almacenamiento no disponible + rechazos tipados). Al morir el proceso
    // dueño, el SO libera la exclusividad y la instancia siguiente la abre.
    let db = test_db_path("xproc-exclusividad");
    let mut auxiliar = lanzar_interrumpido(&db);
    // El auxiliar tiene la base ABIERTA (store real) y sostiene la exclusividad.

    // Segunda instancia incompatible: la base no se abre (cero efectos).
    let segunda = runtime_on(
        db.clone(),
        EngineScenario::Stream,
        super::StorageMode::Persistent,
    );
    let status = segunda.status();
    assert!(!status.storage_available);
    let error = status.storage_error.expect("el rechazo se declara");
    assert_eq!(error.code, "storageOccupied");
    // Las operaciones de la ruta rechazan con el código del dominio (la base
    // no está abierta): el listado y las mutaciones fallan tipados.
    let err = segunda
        .storage()
        .conversations_list()
        .expect_err("sin base abierta no hay listado");
    assert_eq!(err.code, "storageOccupied");

    // Muere el proceso dueño: el SO libera la exclusividad (no la app).
    auxiliar.matar().expect("el auxiliar murió");

    // Tercera instancia: la base ya es libre y se abre (los datos del auxiliar
    // siguen intactos: nada se eliminó).
    let tercera = runtime_on(db, EngineScenario::Stream, super::StorageMode::Persistent);
    assert!(tercera.status().storage_available);
    let summaries = tercera
        .storage()
        .conversations_list()
        .expect("listado tras liberar la exclusividad");
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].id, INTERRUMPIDA_CONVERSACION);
}
