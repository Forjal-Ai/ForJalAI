//! Pruebas del conector IPC (Fase 2.1E.3B.3).
//!
//! Todas usan servidores HTTP efímeros de [`crate::engines::http::test_server`]
//! y un sink de canal: no hay app Tauri real, no se carga ningún modelo y no
//! se toca el motor externo. El runtime de Tauri (`tauri::async_runtime`)
//! funciona standalone en pruebas unitarias, así que el worker real es el
//! mismo que en producción.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::*;
use crate::engines::chat::{self, ChatMessage, ChatRole};
use crate::engines::config::{EngineProfile, ExpertCache, GpuMode, GpuSelection, KvCache};
use crate::engines::http::test_server::{
    chunked_response, full_response, spawn, spawn_capturing, spawn_chunked,
};
use crate::processes::{Supervisor, SupervisorConfig};
use serde_json::json;

/// Lo que puede fallar al enviar un mensaje o al responderlo. Rust lo explica
/// en español; la interfaz lo dice en el idioma del usuario, por su código
/// (`plainText.test.ts` comprueba que tenga una frase para cada uno).
#[test]
fn cada_fallo_de_una_respuesta_tiene_su_codigo() {
    use EngineError::*;
    let tokens = (2, 1);
    let engine = [
        InvalidPort("80".into()),
        Unreachable,
        Timeout,
        Redirect,
        TooLarge,
        HttpStatus(500),
        Rejected {
            status: 400,
            reason: "bad role".into(),
        },
        ContextFull {
            tokens: tokens.0,
            limit: tokens.1,
        },
        QuestionTooLong {
            tokens: tokens.0,
            limit: tokens.1,
        },
        InvalidJson,
        BadStructure,
        InvalidRequest("vacía".into()),
        Disconnected,
        Cancelled,
        StreamIncomplete,
        StreamAborted("out of memory".into()),
        Other,
    ];
    let before = [
        ChatIpcError::invalid_request("vacía"),
        ChatIpcError::inference_active(),
        ChatIpcError::no_managed_service(),
        ChatIpcError::invalid_profile("a"),
        ChatIpcError::profile_not_running("a"),
        ChatIpcError::generation_changed(),
        ChatIpcError::no_model_available(&[]),
        ChatIpcError::model_selection_required(&["a", "b"]),
        ChatIpcError::model_not_available("a"),
        ChatIpcError::model_unavailable("a"),
        ChatIpcError::model_incompatible("a"),
    ];
    let mut codes: Vec<String> = engine
        .iter()
        .map(|error| error.code().to_string())
        .chain(before.into_iter().map(|error| error.code))
        .collect();
    codes.sort();
    codes.dedup();
    crate::engines::golden::assert_golden("chat_error_codes", &codes);
    // Lo que dice el motor viaja sin adornos: la frase la pone la interfaz.
    assert_eq!(engine[15].to_string(), "out of memory");
}

// ---------------------------------------------------------------------------
// Ayudantes
// ---------------------------------------------------------------------------

/// Sink de prueba sobre canal. `close` simula un frontend que deja de
/// escuchar (el receptor se dropea y además se marca cerrado).
struct ChannelSink {
    tx: mpsc::Sender<InferenceEventDto>,
    closed: AtomicBool,
}

impl ChannelSink {
    fn paired() -> (Arc<Self>, mpsc::Receiver<InferenceEventDto>) {
        let (tx, rx) = mpsc::channel();
        (
            Arc::new(Self {
                tx,
                closed: AtomicBool::new(false),
            }),
            rx,
        )
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

impl ChatEventSink for ChannelSink {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        if self.closed.load(Ordering::Acquire) {
            return Err(SinkClosed);
        }
        self.tx.send(event.clone()).map_err(|_| SinkClosed)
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

/// Recibe el próximo evento con tiempo límite; falla si no llega.
fn recv(rx: &mpsc::Receiver<InferenceEventDto>) -> InferenceEventDto {
    rx.recv_timeout(Duration::from_secs(8))
        .expect("debería llegar un evento")
}

fn recv_within(rx: &mpsc::Receiver<InferenceEventDto>, ms: u64) -> Option<InferenceEventDto> {
    rx.recv_timeout(Duration::from_millis(ms)).ok()
}

/// Recibe hasta el terminal (inclusive). Si no llega ningún terminal, falla.
fn until_terminal(rx: &mpsc::Receiver<InferenceEventDto>) -> Vec<InferenceEventDto> {
    let mut events = Vec::new();
    loop {
        let event = recv(rx);
        let terminal = is_terminal(&event);
        events.push(event);
        if terminal {
            return events;
        }
    }
}

/// Cuenta los eventos terminales de una lista.
fn terminal_count(events: &[InferenceEventDto]) -> usize {
    events.iter().filter(|event| is_terminal(event)).count()
}

/// Cliente con tiempos cortos y lecturas generosas (los servidores de prueba
/// bloquean lecturas a propósito).
fn stream_client() -> ChatHttpClient {
    ChatHttpClient::with_stream_timeouts(Duration::from_millis(400), Duration::from_secs(30))
}

/// Cliente con tiempos agresivos para probar fallos de red sin esperas.
fn impatient_client() -> ChatHttpClient {
    ChatHttpClient::with_stream_timeouts(Duration::from_millis(200), Duration::from_millis(1_000))
}

fn manager() -> Arc<InferenceManager> {
    Arc::new(InferenceManager::with_client(stream_client()))
}

fn impatient_manager() -> Arc<InferenceManager> {
    Arc::new(InferenceManager::with_client(impatient_client()))
}

/// Identificador real reportado por Basalt 0.5.7 en `/v1/models` (evidencia
/// de la 2.1E.3B.5.1). Sustituye al antiguo `"default"` fijo: las pruebas
/// verifican ahora que el id del motor viaja tal cual hasta el HTTP.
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

/// Cierre con métricas (el patrón real de Basalt: `usage` solo en el último).
fn finish_chunk() -> String {
    r#"{"choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":7,"total_tokens":12}}"#
        .to_string()
}

/// Cierre sin métricas.
fn finish_plain() -> String {
    r#"{"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#.to_string()
}

fn done_chunk() -> Vec<u8> {
    b"data: [DONE]\n\n".to_vec()
}

/// Cabecera SSE con transfer-encoding chunked.
fn sse_header() -> Vec<u8> {
    chunked_response("200 OK", "text/event-stream")
}

/// Servidor SSE estándar: dos deltas, cierre con métricas y `[DONE]`.
fn spawn_standard_sse() -> u16 {
    spawn_chunked(
        sse_header(),
        vec![
            sse(&delta_chunk("Hola")),
            sse(&delta_chunk(" mundo")),
            sse(&finish_chunk()),
            done_chunk(),
        ],
        vec![Duration::ZERO; 4],
        true,
    )
}

/// Inicia un stream contra `port` y devuelve su `requestId`.
fn start_stream(
    manager: &Arc<InferenceManager>,
    sink: Arc<ChannelSink>,
    port: u16,
    generation: u64,
) -> String {
    manager
        .start(port, generation, "perfil-1", request("hola"), true, sink)
        .expect("debería aceptar la petición")
        .request_id
}

// ---------------------------------------------------------------------------
// Ciclo de eventos (streaming y no streaming)
// ---------------------------------------------------------------------------

#[test]
fn started_se_emite_antes_de_devolver_el_request_id() {
    let port = spawn_standard_sse();
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    // Para cuando `start` devuelve, el evento de aceptación ya está en el
    // canal: el frontend no puede perderse nada posterior.
    let ack = manager
        .start(port, 1, "perfil-1", request("hola"), true, sink.clone())
        .expect("aceptada");
    let first = recv(&rx);
    assert!(
        matches!(&first, InferenceEventDto::Started { request_id, profile_id }
            if request_id == &ack.request_id && profile_id == "perfil-1"),
        "el primer evento debe ser started: {first:?}"
    );
}

#[test]
fn flujo_streaming_ordenado_con_metricas_reales() {
    let port = spawn_standard_sse();
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);

    //started primero (ya comprobado), luego meta → deltas → finish → metrics
    // → completed, con índices monótonos e identidad consistente.
    let mut types = Vec::new();
    let mut indexes = Vec::new();
    for event in &events[1..] {
        match event {
            InferenceEventDto::Meta { .. } => types.push("meta"),
            InferenceEventDto::Delta { .. } => types.push("delta"),
            InferenceEventDto::Metrics { .. } => types.push("metrics"),
            InferenceEventDto::Finish { .. } => types.push("finish"),
            InferenceEventDto::Completed { .. } => types.push("completed"),
            other => panic!("evento inesperado: {other:?}"),
        }
        if let Some(index) = match event {
            InferenceEventDto::Meta { index, .. }
            | InferenceEventDto::Delta { index, .. }
            | InferenceEventDto::Metrics { index, .. }
            | InferenceEventDto::Finish { index, .. } => Some(*index),
            _ => None,
        } {
            indexes.push(index);
        }
    }
    assert_eq!(
        types,
        vec!["meta", "delta", "delta", "finish", "metrics", "completed"]
    );
    let mut expected_index = 1;
    for index in indexes {
        assert_eq!(index, expected_index, "los índices deben ser monótonos");
        expected_index += 1;
    }
    for event in &events {
        match event {
            InferenceEventDto::Started { request_id: id, .. }
            | InferenceEventDto::Meta { request_id: id, .. }
            | InferenceEventDto::Delta { request_id: id, .. }
            | InferenceEventDto::Metrics { request_id: id, .. }
            | InferenceEventDto::Finish { request_id: id, .. }
            | InferenceEventDto::Completed { request_id: id } => {
                assert_eq!(id, &request_id, "todos los eventos llevan el requestId");
            }
            other => panic!("evento inesperado: {other:?}"),
        }
    }
    let deltas: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            InferenceEventDto::Delta { text, .. } => Some(
                text.as_deref()
                    .expect("un delta de contenido debe traer texto"),
            ),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, vec!["Hola", " mundo"]);
    // Las métricas son las del motor, no inventadas.
    let metrics = events
        .iter()
        .find_map(|event| match event {
            InferenceEventDto::Metrics { usage, .. } => Some(usage),
            _ => None,
        })
        .expect("debería emitir metrics");
    assert_eq!(
        metrics.as_ref().unwrap(),
        &ChatUsageDto {
            prompt_tokens: 5,
            completion_tokens: 7,
            total_tokens: 12
        }
    );
    assert_eq!(terminal_count(&events), 1);
}

#[test]
fn flujo_sin_metricas_no_inventa_ninguna() {
    let port = spawn_chunked(
        sse_header(),
        vec![
            sse(&delta_chunk("sin")),
            sse(&delta_chunk(" métricas")),
            sse(&finish_plain()),
            done_chunk(),
        ],
        vec![Duration::ZERO; 4],
        true,
    );
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InferenceEventDto::Metrics { .. }))
    );
    assert_eq!(terminal_count(&events), 1);
}

#[test]
fn modo_no_streaming_emite_result_y_completed() {
    let body = br#"{"id":"c-1","model":"m-test","choices":[{"index":0,"message":{"role":"assistant","content":"Respuesta completa"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":4,"total_tokens":7}}"#;
    let port = spawn(move |_| full_response("200 OK", "application/json", body));
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = manager
        .start(port, 1, "perfil-1", request("hola"), false, sink)
        .expect("aceptada")
        .request_id;
    let events = until_terminal(&rx);
    assert_eq!(events.len(), 3, "started → result → completed");
    match (&events[0], &events[1], &events[2]) {
        (
            InferenceEventDto::Started {
                request_id: id1, ..
            },
            InferenceEventDto::Result {
                request_id: id2,
                content,
                reasoning_content,
                model,
                finish_reason,
                usage,
            },
            InferenceEventDto::Completed { request_id: id3 },
        ) => {
            assert_eq!(id1, &request_id);
            assert_eq!(id2, &request_id);
            assert_eq!(id3, &request_id);
            assert_eq!(content, "Respuesta completa");
            // El motor no trajo `reasoning_content`: `None` legítimo, nunca
            // cadena vacía ni razonamiento inventado.
            assert_eq!(reasoning_content, &None);
            assert_eq!(model.as_deref(), Some("m-test"));
            assert_eq!(finish_reason.as_deref(), Some("stop"));
            assert_eq!(
                usage.as_ref().unwrap(),
                &ChatUsageDto {
                    prompt_tokens: 3,
                    completion_tokens: 4,
                    total_tokens: 7
                }
            );
        }
        other => panic!("secuencia inesperada: {other:?}"),
    }
    // `reasoningContent` se serializa SIEMPRE en el Result (null si el motor
    // no lo separó): el frontend no distingue entre "ausente" y "sin leer".
    // Regresión 2.1E.3B.5.2: se comprueba el OBJETO JSON COMPLETO (las claves
    // exactas que lee la guard del frontend). La aserción anterior leía una
    // sola clave, y acceder a una clave inexistente en `serde_json::Value`
    // también devuelve `Null`: pasaba incluso con el contrato roto en
    // snake_case.
    assert_eq!(
        serde_json::to_value(&events[1]).expect("serializable"),
        json!({
            "type": "result",
            "requestId": request_id,
            "content": "Respuesta completa",
            "reasoningContent": null,
            "model": "m-test",
            "finishReason": "stop",
            "usage": { "promptTokens": 3, "completionTokens": 4, "totalTokens": 7 }
        })
    );
}

/// Descarta eventos hasta observar el primer `delta` (antes puede venir el
/// `meta` del motor).
fn wait_delta(rx: &mpsc::Receiver<InferenceEventDto>) {
    loop {
        let event = recv(rx);
        if matches!(event, InferenceEventDto::Delta { .. }) {
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// Concurrencia: una sola inferencia activa
// ---------------------------------------------------------------------------

/// Servidor que emite un primer delta y luego deja la lectura bloqueada
/// `bloqueo` (el cliente está a mitad de generación).
fn spawn_stalled_sse(bloqueo: Duration) -> u16 {
    spawn_chunked(
        sse_header(),
        vec![sse(&delta_chunk("Primera")), sse(&delta_chunk("Segunda"))],
        vec![Duration::ZERO, bloqueo],
        true,
    )
}

#[test]
fn segunda_peticion_simultanea_se_rechaza_con_codigo_estable() {
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let manager = manager();
    let (sink1, rx1) = ChannelSink::paired();
    let first = start_stream(&manager, sink1.clone(), port, 1);
    // La primera ya emitió started y su primer delta.
    assert!(matches!(recv(&rx1), InferenceEventDto::Started { .. }));
    wait_delta(&rx1);

    // Segunda concurrente sobre la misma generación: rechazo estable, sin
    // tocar la activa.
    let (sink2, rx2) = ChannelSink::paired();
    let error = manager
        .start(port, 1, "perfil-1", request("otra"), true, sink2)
        .expect_err("debería rechazar la concurrente");
    assert_eq!(error.code, "inferenceActive");
    assert_eq!(
        rx2.recv_timeout(Duration::from_millis(200)).is_err(),
        true,
        "una petición rechazada no emite nada"
    );

    // La activa sigue viva y se puede cancelar normalmente.
    let cancel = manager.cancel(&first).expect("cancelar la activa");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    let events = until_terminal(&rx1);
    assert_eq!(terminal_count(&events), 1);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Cancelled { request_id } if request_id == &first
    ));
}

#[test]
fn cambio_de_generacion_reemplaza_a_la_activa() {
    let port_vieja = spawn_stalled_sse(Duration::from_secs(6));
    let port_nueva = spawn_standard_sse();
    let manager = manager();
    let (sink1, rx1) = ChannelSink::paired();
    let vieja = start_stream(&manager, sink1, port_vieja, 4);

    // Un send de otra generación cancela la activa: su terminal llega antes
    // de aceptar la nueva (el frontend nunca ve dos inferencias vivas).
    let (sink2, rx2) = ChannelSink::paired();
    let nueva = manager
        .start(
            port_nueva,
            5,
            "perfil-1",
            request("nueva época"),
            true,
            sink2,
        )
        .expect("debería aceptar la nueva generación")
        .request_id;
    assert_ne!(vieja, nueva);

    let events1 = until_terminal(&rx1);
    assert_eq!(terminal_count(&events1), 1);
    assert!(matches!(
        events1.last().unwrap(),
        InferenceEventDto::Cancelled { request_id } if request_id == &vieja
    ));

    // La nueva corre normal hasta su terminal.
    let events2 = until_terminal(&rx2);
    assert!(
        matches!(&events2[0], InferenceEventDto::Started { request_id, .. } if request_id == &nueva)
    );
    assert!(matches!(
        events2.last().unwrap(),
        InferenceEventDto::Completed { request_id } if request_id == &nueva
    ));

    // La reemplazada queda recordada un rato: su cancel responde estable.
    let cancel = manager.cancel(&vieja).expect("cancel tardío de la vieja");
    assert_eq!(cancel.outcome, ChatCancelOutcome::AlreadyCompleted);
}

// ---------------------------------------------------------------------------
// Cancelación
// ---------------------------------------------------------------------------

#[test]
fn cancelacion_con_lectura_bloqueada_tarda_menos_de_un_segundo() {
    // El servidor emite un delta y congela la lectura 6 s: el único modo de
    // salir rápido es cerrar el socket desde el cliente (abort de la tarea).
    let port = spawn_stalled_sse(Duration::from_secs(6));
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = start_stream(&manager, sink, port, 1);
    assert!(matches!(recv(&rx), InferenceEventDto::Started { .. }));
    wait_delta(&rx);

    let started = Instant::now();
    let cancel = manager.cancel(&request_id).expect("cancelar en curso");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    // El terminal `cancelled` debe llegar en la misma ventana, medido desde
    // la orden de cancelación (criterio de la fase: < 1 s).
    let events = until_terminal(&rx);
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(1_000),
        "la cancelación tardó {elapsed:?}, debe ser < 1 s"
    );
    assert_eq!(terminal_count(&events), 1);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Cancelled { request_id: id } if id == &request_id
    ));
}

#[test]
fn cancelacion_termina_una_peticion_no_streaming() {
    // Ruta no-streaming con respuesta chunked que se demora en llegar.
    let header = chunked_response("200 OK", "application/json");
    let body = br#"{"choices":[{"index":0,"message":{"role":"assistant","content":"tarde"},"finish_reason":"stop"}]}"#;
    let port = spawn_chunked(
        header,
        vec![body.to_vec()],
        vec![Duration::from_millis(1_500)],
        true,
    );
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = manager
        .start(port, 1, "perfil-1", request("hola"), false, sink)
        .expect("aceptada")
        .request_id;
    assert!(matches!(recv(&rx), InferenceEventDto::Started { .. }));

    let started = Instant::now();
    let cancel = manager.cancel(&request_id).expect("cancelar");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    let events = until_terminal(&rx);
    assert!(started.elapsed() < Duration::from_millis(1_000));
    assert_eq!(terminal_count(&events), 1);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Cancelled { request_id: id } if id == &request_id
    ));
}

#[test]
fn cancelacion_es_idempotente_y_clasifica_las_tardias() {
    let port = spawn_standard_sse();
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Completed { .. }
    ));

    // Primera cancelación tardía: ya terminó → alreadyCompleted.
    let first = manager.cancel(&request_id).expect("cancel tardío");
    assert_eq!(first.outcome, ChatCancelOutcome::AlreadyCompleted);
    // La segunda ya no la conoce (se descarta al clasificarla): código
    // estable requestUnknown, nunca un falso `cancelled`.
    let second = manager
        .cancel(&request_id)
        .expect_err("segundo cancel tardío");
    assert_eq!(second.code, "requestUnknown");
    // Ningún evento nuevo tras el terminal.
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn cancelacion_de_peticion_desconocida_es_estable() {
    let manager = manager();
    let error = manager
        .cancel("no-existe")
        .expect_err("debería desconocerla");
    assert_eq!(error.code, "requestUnknown");
}

#[test]
fn cancelacion_rapida_emite_exactamente_un_terminal() {
    // Cancelar mientras el flujo casi termina provoca la carrera terminal
    // completado-vs-cancelado; por contrato debe llegar uno y solo uno.
    let port = spawn_standard_sse();
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = start_stream(&manager, sink, port, 1);
    // Cancelar sin esperar: puede ganar el worker o el cancel.
    let outcome = manager.cancel(&request_id).map(|r| r.outcome);
    let events = until_terminal(&rx);
    assert_eq!(
        terminal_count(&events),
        1,
        "exactamente un terminal, eventos: {events:?}"
    );
    match outcome.expect("el cancel siempre clasifica") {
        ChatCancelOutcome::Cancelled => {
            // Si el backend respondió `cancelled`, el terminal fue el suyo
            // o el worker terminó justo después (suprimido por el emisor).
        }
        ChatCancelOutcome::AlreadyCompleted => {
            assert!(matches!(
                events.last().unwrap(),
                InferenceEventDto::Completed { .. }
            ));
        }
    }
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "ningún evento tras el terminal"
    );
}

// ---------------------------------------------------------------------------
// Fallos del motor: cada uno con su terminal y su código
// ---------------------------------------------------------------------------

/// Terminales que llevan código de error del dominio.
fn failed_code(events: &[InferenceEventDto]) -> Option<String> {
    events.iter().find_map(|event| match event {
        InferenceEventDto::Failed { code, .. } => Some(code.clone()),
        _ => None,
    })
}

#[test]
fn flujo_sin_done_se_reporta_como_incompleto() {
    // El servidor cierra limpio (chunk final HTTP) pero sin `data: [DONE]`.
    let port = spawn_chunked(
        sse_header(),
        vec![sse(&delta_chunk("mitad")), sse(&finish_plain())],
        vec![Duration::ZERO; 2],
        true,
    );
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert_eq!(terminal_count(&events), 1);
    assert_eq!(failed_code(&events).as_deref(), Some("streamIncomplete"));
    // El texto leído hasta el corte se emitió: no se pierde ni se inventa.
    assert!(
        events
            .iter()
            .any(|event| matches!(event, InferenceEventDto::Delta { text, .. } if text.as_deref() == Some("mitad")))
    );
}

#[test]
fn corte_brusco_de_conexion_es_desconexion() {
    // Se corta la TCP sin chunk final: error de transporte, no de petición.
    let port = spawn_chunked(
        sse_header(),
        vec![sse(&delta_chunk("parcial"))],
        vec![Duration::ZERO],
        false,
    );
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert_eq!(terminal_count(&events), 1);
    assert!(
        matches!(
            events.last().unwrap(),
            InferenceEventDto::Disconnected { .. }
        ),
        "eventos: {events:?}"
    );
}

#[test]
fn error_del_motor_en_el_flujo_es_stream_aborted() {
    let port = spawn_chunked(
        sse_header(),
        vec![
            sse(&delta_chunk("voy")),
            sse(r#"{"error":{"message":"sin memoria GPU"}}"#),
        ],
        vec![Duration::ZERO; 2],
        true,
    );
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert_eq!(failed_code(&events).as_deref(), Some("streamAborted"));
    assert_eq!(terminal_count(&events), 1);
}

#[test]
fn motor_ausente_en_el_puerto_es_fallo_de_conexion() {
    // Puerto que fue y ya no está: tras el drop del listener nada escucha.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("dirección").port();
    drop(listener);
    let manager = impatient_manager();
    let (sink, rx) = ChannelSink::paired();
    start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert_eq!(terminal_count(&events), 1);
    let code = failed_code(&events).expect("debería ser failed");
    // En loopback Windows el rechazo puede llegar como unreachable o como
    // timeout según cómo responda la pila TCP; ambos son fallos de conexión.
    assert!(
        matches!(code.as_str(), "unreachable" | "timeout"),
        "código inesperado: {code}"
    );
}

#[test]
fn http_error_del_motor_lleva_su_codigo() {
    let port = spawn(|_| full_response("500 Internal Server Error", "application/json", b"{}"));
    let manager = impatient_manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = manager
        .start(port, 1, "perfil-1", request("hola"), false, sink)
        .expect("aceptada")
        .request_id;
    let events = until_terminal(&rx);
    assert_eq!(failed_code(&events).as_deref(), Some("httpStatus"));
    assert_eq!(terminal_count(&events), 1);
    assert!(
        matches!(&events[0], InferenceEventDto::Started { request_id: id, .. } if id == &request_id)
    );
}

// ---------------------------------------------------------------------------
// Receptor cerrado
// ---------------------------------------------------------------------------

#[test]
fn receptor_cerrado_suprime_eventos_y_no_deja_inferencias_vivas() {
    let port = spawn_standard_sse();
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let cerrado = start_stream(&manager, sink.clone(), port, 1);
    assert!(matches!(recv(&rx), InferenceEventDto::Started { .. }));
    // El frontend deja de escuchar a mitad de la inferencia.
    sink.close();
    drop(rx);
    // La tarea no se queda viva ni bloquea el slot: cuando su guard se
    // desmonta (el flujo del servidor termina aunque el canal esté cerrado),
    // una nueva petición entra. Reintentar hasta que el slot esté libre es
    // el observable objetivo de la limpieza.
    let deadline = Instant::now() + Duration::from_secs(8);
    let nueva;
    loop {
        let (sink2, rx2) = ChannelSink::paired();
        match manager.start(port, 1, "perfil-1", request("renace"), true, sink2) {
            Ok(ack) => {
                nueva = ack.request_id;
                let events = until_terminal(&rx2);
                assert!(
                    matches!(&events[0], InferenceEventDto::Started { request_id, .. }
                    if request_id == &nueva)
                );
                assert!(matches!(
                    events.last().unwrap(),
                    InferenceEventDto::Completed { .. }
                ));
                break;
            }
            Err(error) if error.code == "inferenceActive" => {
                if Instant::now() >= deadline {
                    panic!("la inferencia con receptor cerrado no se desmontó");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => panic!("rechazo inesperado: {error:?}"),
        }
    }
    // La cerrada quedó terminada y recordada: su cancel responde estable,
    // nunca un falso `cancelled`.
    let cancel = manager
        .cancel(&cerrado)
        .expect("cancel tardío de la cerrada");
    assert_eq!(cancel.outcome, ChatCancelOutcome::AlreadyCompleted);
}

// ---------------------------------------------------------------------------
// Resolución del destino verificado
// ---------------------------------------------------------------------------

/// Store temporal con un perfil guardado (mismo patrón que los tests de
/// `store`; ningún archivo real del usuario se toca).
fn temp_store(tag: &str) -> (ProfileStore, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lwb-chatipc-{tag}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("crear directorio temporal");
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
fn resolucion_del_triangulo_perfil_lanzamiento() {
    // Perfil pedido = perfil lanzado, puerto coincidente → ok.
    let target = resolve_binding("perfil-1", "perfil-1", 8123, 4, 8123).expect("ok");
    assert_eq!(target.profile_id, "perfil-1");
    assert_eq!(target.port, 8123);
    assert_eq!(target.generation, 4);

    // Perfil pedido distinto del que corre → profileNotRunning.
    let error =
        resolve_binding("perfil-2", "perfil-1", 8123, 4, 8123).expect_err("debería rechazar");
    assert_eq!(error.code, "profileNotRunning");

    // El perfil se editó con el motor vivo (puertos divergen) →
    // generationChanged.
    let error =
        resolve_binding("perfil-1", "perfil-1", 8123, 4, 9000).expect_err("debería rechazar");
    assert_eq!(error.code, "generationChanged");
}

#[test]
fn sin_servicio_gestionado_no_hay_inferencia() {
    let (store, dir) = temp_store("sin-servicio");
    store
        .create(&draft_profile("perfil-1", 8123))
        .expect("guardar perfil");
    let supervisor = Supervisor::new(SupervisorConfig::default());
    // Nada lanzado: el único destino posible no existe.
    let error =
        resolve_managed(&supervisor, &store, "perfil-1").expect_err("sin servicio no hay destino");
    assert_eq!(error.code, "noManagedService");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn perfil_inexistente_es_invalido_antes_que_nada() {
    let (store, dir) = temp_store("perfil-fantasma");
    let supervisor = Supervisor::new(SupervisorConfig::default());
    let error = resolve_managed(&supervisor, &store, "no-existe").expect_err("perfil ausente");
    assert_eq!(error.code, "invalidProfile");
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------------------
// Resolución que acepta los DOS motores gestionados (T1.7B-2, decisión 73)
// ---------------------------------------------------------------------------

/// Almacén de Strata sobre directorio temporal (mismo patrón que
/// [`temp_store`]; ningún archivo real del usuario se toca).
fn temp_strata_store(tag: &str) -> (crate::engines::strata_service::StrataProfileStore, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lwb-chatipc-strata-{tag}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("crear directorio temporal");
    (
        crate::engines::strata_service::StrataProfileStore::new(dir.clone()),
        dir,
    )
}

/// Perfil de Strata válido (solo datos: las rutas no se comprueban aquí).
fn strata_draft(id: &str, port: u16) -> crate::engines::strata_service::StrataProfile {
    crate::engines::strata_service::StrataProfile {
        id: id.to_string(),
        name: format!("Perfil {id}"),
        install_root: "C:\\Strata\\0.2.29".to_string(),
        run_config: "C:\\Strata\\0.2.29\\run.json".to_string(),
        family: "qwen".to_string(),
        model: "IQ3_S".to_string(),
        context_tokens: 32_768,
        port,
        tuning: Default::default(),
    }
}

/// La costura de la ruta protegida consulta los DOS almacenes: un perfil
/// que solo vive en el de Strata se resuelve por el camino de Strata (sin
/// servicio gestionado vivo no hay destino: `noManagedService`, no
/// `invalidProfile`), mientras el camino legacy de Basalt
/// ([`resolve_managed`]) sigue rechazándolo. En ningún almacén: el mismo
/// rechazo que el camino de Basalt daría.
#[test]
fn la_costura_acepta_perfiles_de_los_dos_motores() {
    let (store, dir) = temp_store("costura-dos-motores");
    let (strata, strata_dir) = temp_strata_store("costura-dos-motores");
    let llama = crate::engines::llama::LlamaProfileStore::new(strata_dir.join("llama"));
    let supervisor = Supervisor::new(SupervisorConfig::default());
    strata
        .create(&strata_draft("perfil-strata", 8200))
        .expect("guardar perfil de Strata");

    // Perfil de Strata SIN servicio gestionado vivo: no hay destino posible
    // (la costura encontró el perfil: el rechazo es el del triángulo, no
    // «perfil inexistente»). El camino de éxito completo comparte con
    // Basalt el triángulo ya probado en [`resolve_binding`].
    let error = resolve_managed_engines(&supervisor, &store, &strata, &llama, "perfil-strata")
        .expect_err("sin servicio no hay destino");
    assert_eq!(error.code, "noManagedService");

    // El camino legacy de Basalt sigue siendo solo Basalt: el mismo perfil
    // es «inexistente» para él (contrato byte a byte intacto).
    let error = resolve_managed(&supervisor, &store, "perfil-strata")
        .expect_err("Basalt no conoce ese perfil");
    assert_eq!(error.code, "invalidProfile");

    // En ningún almacén: mismo rechazo estable que el camino de Basalt.
    let error = resolve_managed_engines(&supervisor, &store, &strata, &llama, "perfil-fantasma")
        .expect_err("en ningún almacén");
    assert_eq!(error.code, "invalidProfile");

    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(strata_dir);
}

/// Basalt se consulta PRIMERO: un perfil que vive en el almacén de Basalt
/// sigue el camino de Basalt byte a byte (aunque el mismo identificador
/// existiera también en el de Strata, lo cual la política de ids no
/// permite en la práctica).
#[test]
fn basalt_se_consulta_primero() {
    let (store, dir) = temp_store("costura-basalt-primero");
    let (strata, strata_dir) = temp_strata_store("costura-basalt-primero");
    let llama = crate::engines::llama::LlamaProfileStore::new(strata_dir.join("llama"));
    let supervisor = Supervisor::new(SupervisorConfig::default());
    store
        .create(&draft_profile("perfil-1", 8123))
        .expect("guardar perfil de Basalt");
    strata
        .create(&strata_draft("perfil-1", 9999))
        .expect("guardar el mismo id en Strata");
    // Sin servicio gestionado vivo: responde el camino de Basalt.
    let error = resolve_managed_engines(&supervisor, &store, &strata, &llama, "perfil-1")
        .expect_err("sin servicio no hay destino");
    assert_eq!(error.code, "noManagedService");
    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(strata_dir);
}

// ---------------------------------------------------------------------------
// Chat contra un servicio que imita a Strata (T1.7B-2)
// ---------------------------------------------------------------------------

/// Cuerpo `/v1/models` con la forma OpenAI-compatible de Strata (verificada
/// de solo lectura el 2026-12-12 en `serve/server.py`: `data[].id`,
/// `status.value`, `meta.n_ctx`, `architecture.{input,output}_modalities`).
const STRATA_MODELS_JSON: &str = concat!(
    r#"{"object":"list","data":["#,
    r#"{"id":"modelo-strata","object":"model","created":1795899167,"#,
    r#""owned_by":"strata","status":{"value":"loaded"},"#,
    r#""meta":{"n_ctx":32768},"#,
    r#""architecture":{"input_modalities":["text"],"output_modalities":["text"]}}]}"#
);

/// El chat completo funciona contra un servidor loopback que imita la API
/// documentada de Strata: `/health` declara `service: "strata"`, la lista
/// de modelos la parsea el MISMO parseador de Basalt, el modelo resuelve
/// sin elección (único elegible) y el turno llega a `/v1/chat/completions`
/// con el id tal cual. El Strata real nunca se toca (fixture de solo
/// lectura).
#[test]
fn el_chat_funciona_contra_un_servicio_que_imita_a_strata() {
    let (port, captured) = spawn_capturing(|method, path, _body| match (method, path) {
        ("GET", "/health") => full_response(
            "200 OK",
            "application/json",
            br#"{"status":"ok","service":"strata","loaded":true}"#,
        ),
        ("GET", "/v1/models") => {
            full_response("200 OK", "application/json", STRATA_MODELS_JSON.as_bytes())
        }
        _ => {
            let mut body = Vec::new();
            body.extend(sse(&delta_chunk("Hola")));
            body.extend(sse(&finish_plain()));
            body.extend(done_chunk());
            full_response("200 OK", "text/event-stream", &body)
        }
    });

    // 1) La lista de modelos de Strata la parsea el parseador compartido.
    let json: serde_json::Value =
        serde_json::from_str(STRATA_MODELS_JSON).expect("JSON de fixture válido");
    let models = basalt::parse_models(&json).expect("forma OpenAI-compatible reconocida");
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "modelo-strata");
    assert_eq!(models[0].owned_by.as_deref(), Some("strata"));
    assert_eq!(models[0].status.as_deref(), Some("loaded"));
    assert_eq!(models[0].context_tokens, Some(32_768));
    // Sin elección: único modelo elegible (cargado, despierto, chat).
    assert!(chat_compatible(&models[0]));
    assert!(model_ready_now(&models[0]));
    assert_eq!(
        resolve_model(&models, None).expect("único modelo elegible"),
        "modelo-strata"
    );

    // 2) El turno completo viaja a `/v1/chat/completions` con el id real.
    let request = build_request(&send_input("hola"), "modelo-strata").expect("petición válida");
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    manager
        .start(port, 1, "perfil-strata", request, true, sink)
        .expect("aceptada");
    let events = until_terminal(&rx);
    assert!(
        matches!(events.last().unwrap(), InferenceEventDto::Completed { .. }),
        "eventos: {events:?}"
    );
    let captured = captured.lock().expect("captura disponible");
    let chat_requests: Vec<&(String, String, String)> = captured
        .iter()
        .filter(|(method, path, _)| method == "POST" && path == chat::CHAT_PATH)
        .collect();
    assert_eq!(
        chat_requests.len(),
        1,
        "una sola petición de chat al servicio"
    );
    let payload: serde_json::Value =
        serde_json::from_str(&chat_requests[0].2).expect("el cuerpo debe ser JSON");
    assert_eq!(payload["model"], "modelo-strata");
    assert_eq!(payload["stream"], true);
}

// ---------------------------------------------------------------------------
// Validación del input del frontend
// ---------------------------------------------------------------------------

fn send_input(prompt: &str) -> ChatSendInput {
    ChatSendInput {
        profile_id: "perfil-1".to_string(),
        prompt: Some(prompt.to_string()),
        system: None,
        messages: None,
        temperature: None,
        max_tokens: None,
        thinking: None,
        stream: true,
        model: None,
    }
}

/// Un mensaje del contrato nuevo `messages`.
fn msg(role: ChatRole, content: &str) -> ChatMessageInputDto {
    ChatMessageInputDto {
        id: None,
        role,
        content: content.to_string(),
        attached: String::new(),
        pictures: Vec::new(),
    }
}

/// Input del contrato nuevo: historial sin campos legacy.
fn send_messages(messages: Vec<ChatMessageInputDto>) -> ChatSendInput {
    ChatSendInput {
        profile_id: "perfil-1".to_string(),
        prompt: None,
        system: None,
        messages: Some(messages),
        temperature: None,
        max_tokens: None,
        thinking: None,
        stream: true,
        model: None,
    }
}

/// Historial sintético de `count` mensajes cuyo último es `user`.
fn history_of(count: usize) -> Vec<ChatMessageInputDto> {
    (0..count)
        .map(|index| {
            let role = if index == count - 1 || index % 2 == 0 {
                ChatRole::User
            } else {
                ChatRole::Assistant
            };
            msg(role, &format!("mensaje {index}"))
        })
        .collect()
}

#[test]
fn input_valido_construye_la_peticion_con_el_modelo_resuelto() {
    let mut input = send_input("hola");
    input.system = Some("sé breve".to_string());
    input.temperature = Some(0.7);
    input.max_tokens = Some(128);
    let request = build_request(&input, TEST_MODEL).expect("válida");
    assert_eq!(request.model, TEST_MODEL);
    assert_eq!(request.messages.len(), 2);
    assert_eq!(request.messages[0].role, ChatRole::System);
    assert_eq!(request.messages[1].content, "hola");
    assert_eq!(request.temperature, Some(0.7));
    assert_eq!(request.max_tokens, Some(128));
}

#[test]
fn mensaje_vacio_se_rechaza_sin_tocar_la_red() {
    let error = build_request(&send_input("   "), TEST_MODEL).expect_err("vacío");
    assert_eq!(error.code, "invalidRequest");
    assert_eq!(
        build_request(&send_input(""), TEST_MODEL).expect_err("vacío también"),
        error
    );
}

#[test]
fn temperatura_fuera_de_rango_se_rechaza() {
    let mut input = send_input("hola");
    input.temperature = Some(2.5);
    let error = build_request(&input, TEST_MODEL).expect_err("fuera de rango");
    assert_eq!(error.code, "invalidRequest");
    let mut input = send_input("hola");
    input.temperature = Some(f64::NAN);
    assert_eq!(
        build_request(&input, TEST_MODEL).expect_err("NaN").code,
        "invalidRequest"
    );
}

#[test]
fn limite_de_tokens_se_verifica_antes_que_nada() {
    let mut input = send_input("hola");
    input.max_tokens = Some(0);
    assert_eq!(
        build_request(&input, TEST_MODEL).expect_err("cero").code,
        "invalidRequest"
    );
    let mut input = send_input("hola");
    input.max_tokens = Some(131_073);
    assert_eq!(
        build_request(&input, TEST_MODEL)
            .expect_err("excesivo")
            .code,
        "invalidRequest"
    );
}

#[test]
fn mensaje_demasiado_largo_se_rechaza() {
    let largo = "a".repeat(super::super::chat::MAX_MESSAGE_CHARS + 1);
    let error = build_request(&send_input(&largo), TEST_MODEL).expect_err("demasiado largo");
    assert_eq!(error.code, "invalidRequest");
}

// ---------------------------------------------------------------------------
// Razonamiento separado del contenido (Fase 2.1E.3B.4.1)
// ---------------------------------------------------------------------------

/// Un fragmento SSE de SOLO razonamiento (`delta.reasoning_content`).
fn reasoning_chunk(reasoning: &str) -> String {
    format!(
        r#"{{"id":"chat-1","model":"m-test","choices":[{{"index":0,"delta":{{"reasoning_content":"{reasoning}"}}}}]}}"#
    )
}

/// Un fragmento SSE con contenido y razonamiento en el MISMO delta: deben
/// viajar juntos, en un solo evento, sin fusionarse entre sí.
fn both_chunk(text: &str, reasoning: &str) -> String {
    format!(
        r#"{{"id":"chat-1","model":"m-test","choices":[{{"index":0,"delta":{{"content":"{text}","reasoning_content":"{reasoning}"}}}}]}}"#
    )
}

/// Extrae `(texto, razonamiento)` de cada delta, en orden de emisión.
fn delta_parts(events: &[InferenceEventDto]) -> Vec<(Option<String>, Option<String>)> {
    events
        .iter()
        .filter_map(|event| match event {
            InferenceEventDto::Delta {
                text,
                reasoning_content,
                ..
            } => Some((text.clone(), reasoning_content.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn deltas_de_razonamiento_contenido_y_ambos_conservan_separacion_y_orden() {
    // Motor que intercala: razonamiento → contenido → ambos en un fragmento.
    let port = spawn_chunked(
        sse_header(),
        vec![
            sse(&reasoning_chunk("pienso")),
            sse(&delta_chunk("hola")),
            sse(&both_chunk(" mundo", "reviso")),
            sse(&finish_plain()),
            done_chunk(),
        ],
        vec![Duration::ZERO; 5],
        true,
    );
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Completed { .. }
    ));
    // Orden del canal conservado; separación estricta: ningún campo mezcla.
    assert_eq!(
        delta_parts(&events),
        vec![
            (None, Some("pienso".to_string())),
            (Some("hola".to_string()), None),
            (Some(" mundo".to_string()), Some("reviso".to_string())),
        ]
    );
    for (text, reasoning) in delta_parts(&events) {
        let text = text.unwrap_or_default();
        assert!(!text.contains("pienso") && !text.contains("reviso"));
        let reasoning = reasoning.unwrap_or_default();
        assert!(!reasoning.contains("hola") && !reasoning.contains("mundo"));
    }
    // Un delta de solo razonamiento NO serializa `text`: nada vacío ni
    // inventado (la ausencia se representa omitiendo el campo).
    let only_reasoning = serde_json::to_value(
        events
            .iter()
            .find(|event| matches!(event, InferenceEventDto::Delta { reasoning_content, .. } if reasoning_content.is_some()))
            .expect("debería emitir un delta de razonamiento"),
    )
    .expect("serializable");
    assert!(only_reasoning.get("text").is_none());
    assert_eq!(only_reasoning["reasoningContent"], "pienso");
}

#[test]
fn razonamiento_fragmentado_en_medio_de_una_emoji_se_reensambla() {
    // Un mismo evento SSE escrito en dos chunks HTTP que cortan la secuencia
    // UTF-8 de la emoji por el medio: el reensamblado es del parser SSE, el
    // IPC debe emitir un solo delta con el texto íntegro.
    let full = sse(&reasoning_chunk("veo 🧠"));
    let emoji_start = full
        .iter()
        .position(|byte| *byte == 0xF0)
        .expect("la emoji empieza con 0xF0");
    let split = emoji_start + 2;
    let port = spawn_chunked(
        sse_header(),
        vec![
            full[..split].to_vec(),
            full[split..].to_vec(),
            sse(&finish_plain()),
            done_chunk(),
        ],
        vec![Duration::ZERO; 4],
        true,
    );
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert_eq!(
        delta_parts(&events),
        vec![(None, Some("veo 🧠".to_string()))]
    );
}

#[test]
fn cancelacion_durante_razonamiento_conserva_el_parcial() {
    // El motor razona y se congela: al cancelar, el razonamiento ya leído se
    // conserva y el terminal es `cancelled`; nunca se emite contenido que el
    // motor no dio.
    let port = spawn_chunked(
        sse_header(),
        vec![
            sse(&reasoning_chunk("pienso mucho")),
            sse(&reasoning_chunk("nunca llega")),
        ],
        vec![Duration::ZERO, Duration::from_secs(6)],
        true,
    );
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = start_stream(&manager, sink, port, 1);
    // Se drenan los eventos previos GUARDÁNDOLOS: el razonamiento parcial
    // ya emitido forma parte del resultado observable de la cancelación.
    let mut events = Vec::new();
    loop {
        let event = recv(&rx);
        let delta = matches!(event, InferenceEventDto::Delta { .. });
        events.push(event);
        if delta {
            break;
        }
    }
    assert!(matches!(
        events.first().unwrap(),
        InferenceEventDto::Started { .. }
    ));
    let cancel = manager.cancel(&request_id).expect("cancelar en curso");
    assert_eq!(cancel.outcome, ChatCancelOutcome::Cancelled);
    events.extend(until_terminal(&rx));
    assert_eq!(terminal_count(&events), 1);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Cancelled { request_id: id } if id == &request_id
    ));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, InferenceEventDto::Delta { reasoning_content: Some(r), .. } if r == "pienso mucho")),
        "el razonamiento parcial debe conservarse: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InferenceEventDto::Delta { text: Some(_), .. })),
        "el motor no dio contenido visible: no se inventa: {events:?}"
    );
}

#[test]
fn no_streaming_separa_la_respuesta_del_razonamiento() {
    let body: &[u8] = r#"{"id":"c-1","model":"m-test","choices":[{"index":0,"message":{"role":"assistant","content":"dos más dos","reasoning_content":"sumo unidades"},"finish_reason":"stop"}]}"#.as_bytes();
    let port = spawn(move |_| full_response("200 OK", "application/json", body));
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    manager
        .start(port, 1, "perfil-1", request("2+2"), false, sink)
        .expect("aceptada");
    let events = until_terminal(&rx);
    let (content, reasoning) = events
        .iter()
        .find_map(|event| match event {
            InferenceEventDto::Result {
                content,
                reasoning_content,
                ..
            } => Some((content.clone(), reasoning_content.clone())),
            _ => None,
        })
        .expect("debería emitir result");
    // La respuesta final NO contiene el razonamiento: campos separados.
    assert_eq!(content, "dos más dos");
    assert_eq!(reasoning.as_deref(), Some("sumo unidades"));
    assert!(!content.contains("sumo"));
}

// ---------------------------------------------------------------------------
// Historial multi-turno hacia el motor (Fase 2.1E.3B.4.1)
// ---------------------------------------------------------------------------

#[test]
fn el_historial_multiturno_llega_al_endpoint_en_orden() {
    // Prueba de extremo a extremo del contrato nuevo: el historial validado
    // por `build_request` se envía tal cual a /v1/chat/completions (captura
    // HTTP real contra servidor efímero; el motor externo nunca se toca).
    let (port, captured) = spawn_capturing(|_, _, _| {
        let mut body = Vec::new();
        body.extend(sse(&delta_chunk("Hola")));
        body.extend(sse(&finish_plain()));
        body.extend(done_chunk());
        full_response("200 OK", "text/event-stream", &body)
    });
    let input = send_messages(vec![
        msg(ChatRole::System, "sé breve"),
        msg(ChatRole::User, "primera pregunta"),
        msg(ChatRole::Assistant, "primera respuesta"),
        msg(ChatRole::User, "pregunta actual"),
    ]);
    let request = build_request(&input, TEST_MODEL).expect("historial válido");
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    manager
        .start(port, 1, "perfil-1", request, true, sink)
        .expect("aceptada");
    let events = until_terminal(&rx);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Completed { .. }
    ));

    let captured = captured.lock().expect("captura disponible");
    assert_eq!(captured.len(), 1, "una sola petición al motor");
    assert_eq!(captured[0].0, "POST");
    assert_eq!(captured[0].1, chat::CHAT_PATH);
    let payload: serde_json::Value =
        serde_json::from_str(&captured[0].2).expect("el cuerpo debe ser JSON");
    assert_eq!(payload["model"], TEST_MODEL);
    assert_eq!(payload["stream"], true);
    let messages = payload["messages"].as_array().expect("messages array");
    assert_eq!(messages.len(), 4);
    let roles: Vec<&str> = messages
        .iter()
        .map(|message| message["role"].as_str().expect("rol"))
        .collect();
    let contents: Vec<&str> = messages
        .iter()
        .map(|message| message["content"].as_str().expect("contenido"))
        .collect();
    assert_eq!(roles, ["system", "user", "assistant", "user"]);
    assert_eq!(
        contents,
        [
            "sé breve",
            "primera pregunta",
            "primera respuesta",
            "pregunta actual"
        ]
    );
    // El turno actual viaja exactamente una vez (no duplicado).
    assert_eq!(
        contents.iter().filter(|c| **c == "pregunta actual").count(),
        1
    );
}

#[test]
fn historial_que_supera_el_limite_de_bytes_se_rechaza_sin_tocar_la_red() {
    // Muchas respuestas largas, válidas una a una y en número, que juntas
    // superan MAX_REQUEST_BYTES (T8, fase 1a: 8 MiB en lugar de 256 KiB): el
    // cliente lo detecta al serializar y emite terminal `failed` con código
    // estable sin abrir la conexión.
    let (port, captured) = spawn_capturing(|_, _, _| {
        full_response("200 OK", "text/event-stream", b"data: [DONE]\n\n")
    });
    let mut messages = Vec::new();
    let bloque = "a".repeat(chat::MAX_REQUEST_BYTES / 60);
    for index in 0..80 {
        let role = if index % 2 == 0 {
            ChatRole::User
        } else {
            ChatRole::Assistant
        };
        messages.push(msg(role, &bloque));
    }
    messages.push(msg(ChatRole::User, "actual"));
    let request =
        build_request(&send_messages(messages), TEST_MODEL).expect("válida por mensaje y número");
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    manager
        .start(port, 1, "perfil-1", request, true, sink)
        .expect("el manager la acepta: el límite de bytes lo fija el cliente");
    let events = until_terminal(&rx);
    assert_eq!(terminal_count(&events), 1);
    assert_eq!(failed_code(&events).as_deref(), Some("invalidRequest"));
    assert!(
        captured.lock().expect("captura disponible").is_empty(),
        "la red no se tocó: sin truncados silenciosos"
    );
}

// ---------------------------------------------------------------------------
// Validación del contrato `messages` (Fase 2.1E.3B.4.1)
// ---------------------------------------------------------------------------

#[test]
fn mezclar_los_dos_contratos_se_rechaza_por_ambiguedad() {
    let mut input = send_messages(vec![msg(ChatRole::User, "hola")]);
    input.prompt = Some("otro".to_string());
    assert_eq!(
        build_request(&input, TEST_MODEL)
            .expect_err("prompt + messages")
            .code,
        "invalidRequest"
    );
    let mut input = send_messages(vec![msg(ChatRole::User, "hola")]);
    input.system = Some("sé breve".to_string());
    assert_eq!(
        build_request(&input, TEST_MODEL)
            .expect_err("system + messages")
            .code,
        "invalidRequest"
    );
}

#[test]
fn sin_contrato_alguno_se_rechaza() {
    let mut input = send_messages(vec![msg(ChatRole::User, "hola")]);
    input.messages = None;
    assert_eq!(
        build_request(&input, TEST_MODEL)
            .expect_err("ni prompt ni messages")
            .code,
        "invalidRequest"
    );
}

#[test]
fn historial_invalido_se_rechaza_antes_de_la_red() {
    // Vacío.
    assert_eq!(
        build_request(&send_messages(Vec::new()), TEST_MODEL)
            .expect_err("vacío")
            .code,
        "invalidRequest"
    );
    // Contenido en blanco.
    assert_eq!(
        build_request(&send_messages(vec![msg(ChatRole::User, "   ")]), TEST_MODEL)
            .expect_err("en blanco")
            .code,
        "invalidRequest"
    );
    // El último mensaje no es del usuario (el turno actual falta al final).
    assert_eq!(
        build_request(
            &send_messages(vec![
                msg(ChatRole::User, "pregunta"),
                msg(ChatRole::Assistant, "respuesta"),
            ]),
            TEST_MODEL
        )
        .expect_err("último no user")
        .code,
        "invalidRequest"
    );
    // `system` fuera de la primera posición.
    assert_eq!(
        build_request(
            &send_messages(vec![
                msg(ChatRole::User, "pregunta"),
                msg(ChatRole::System, "instrucción suelta"),
                msg(ChatRole::User, "actual"),
            ]),
            TEST_MODEL
        )
        .expect_err("system fuera de lugar")
        .code,
        "invalidRequest"
    );
}

#[test]
fn el_limite_de_mensajes_se_verifica_en_el_historial() {
    assert!(build_request(&send_messages(history_of(chat::MAX_MESSAGES)), TEST_MODEL).is_ok());
    let error = build_request(
        &send_messages(history_of(chat::MAX_MESSAGES + 1)),
        TEST_MODEL,
    )
    .expect_err("un mensaje de más");
    assert_eq!(error.code, "invalidRequest");
}

#[test]
fn rol_desconocido_se_rechaza_en_la_deserializacion() {
    // Un rol que el dominio no conoce (`tool`) ni siquiera llega a la
    // validación: serde lo rechaza al deserializar el input del comando.
    let json = json!({
        "profileId": "perfil-1",
        "messages": [
            { "role": "tool", "content": "salida de herramienta" },
            { "role": "user", "content": "pregunta actual" },
        ]
    });
    let error = serde_json::from_value::<ChatSendInput>(json)
        .expect_err("el rol `tool` no existe en el dominio");
    assert!(
        error.to_string().contains("tool"),
        "el error debe señalar el valor offending: {error}"
    );
}

#[test]
fn el_contrato_legacy_deserializa_sin_messages() {
    // Compatibilidad 3B.3: el payload antiguo (solo `prompt` ± `system`)
    // sigue deserializando y construyendo la misma petición que antes.
    let legacy = json!({ "profileId": "perfil-1", "prompt": "hola", "system": "sé breve" });
    let input: ChatSendInput = serde_json::from_value(legacy).expect("legacy válido");
    assert!(input.messages.is_none());
    assert_eq!(input.prompt.as_deref(), Some("hola"));
    assert_eq!(input.system.as_deref(), Some("sé breve"));
    assert!(input.stream, "stream sigue siendo `true` por defecto");
    let request = build_request(&input, TEST_MODEL).expect("petición legacy");
    assert_eq!(request.messages.len(), 2);
    assert_eq!(request.messages[0].role, ChatRole::System);
    assert_eq!(request.messages[1].content, "hola");
}

// ---------------------------------------------------------------------------
// Resolución dinámica del modelo real (Fase 2.1E.3B.5.1)
// ---------------------------------------------------------------------------

/// Fábrica de `EngineModel` para probar la resolución sin tocar la red.
fn engine_model(id: &str, status: Option<&str>, asleep: Option<bool>) -> EngineModel {
    EngineModel {
        id: id.to_string(),
        created: None,
        owned_by: None,
        status: status.map(str::to_string),
        asleep,
        context_tokens: None,
        input_modalities: None,
        output_modalities: None,
        thinking: Vec::new(),
        tools: None,
    }
}

/// Modelo con modalidades explícitas (el patrón real de Basalt 0.5.7:
/// `text`/`text` en `architecture`).
fn text_model(id: &str) -> EngineModel {
    EngineModel {
        input_modalities: Some(vec!["text".to_string()]),
        output_modalities: Some(vec!["text".to_string()]),
        ..engine_model(id, Some("loaded"), Some(false))
    }
}

#[test]
fn un_solo_modelo_elegible_se_resuelve_auto_con_su_id_real() {
    // Evidencia real: Basalt 0.5.7 sirve «Qwen3.8-Flash-Next UD-IQ2_XS»,
    // cargado y despierto. Sin elección del frontend, ese es el id enviado.
    let models = vec![engine_model(TEST_MODEL, Some("loaded"), Some(false))];
    assert_eq!(
        resolve_model(&models, None).expect("auto-select"),
        TEST_MODEL
    );
}

#[test]
fn sin_modelos_el_error_concreta_que_no_hay_ninguno() {
    let error = resolve_model(&[], None).expect_err("motor sin modelos");
    assert_eq!(error.code, "noModelAvailable");
    assert!(
        error.message.contains("ningún modelo"),
        "el mensaje debe explicar el motivo real: {}",
        error.message
    );
}

#[test]
fn ningun_modelo_compatible_concreta_el_motivo() {
    // Hay modelos, pero todos declaran modalidades sin texto de salida.
    let image_only = EngineModel {
        output_modalities: Some(vec!["image".to_string()]),
        ..text_model("generador-imagenes")
    };
    let error = resolve_model(&[image_only], None).expect_err("sin chat posible");
    assert_eq!(error.code, "noModelAvailable");
    assert!(
        error.message.contains("compatibles"),
        "el mensaje debe hablar de incompatibilidad: {}",
        error.message
    );
}

#[test]
fn ningun_modelo_cargado_concreta_el_motivo() {
    let models = vec![engine_model("modelo-descargado", Some("not_loaded"), None)];
    let error = resolve_model(&models, None).expect_err("nada listo");
    assert_eq!(error.code, "noModelAvailable");
    assert!(
        error.message.contains("cargado"),
        "el mensaje debe hablar del estado de carga: {}",
        error.message
    );
}

#[test]
fn varios_elegibles_exigen_eleccion_y_el_backend_no_elige() {
    let models = vec![text_model("modelo-a"), text_model("modelo-b")];
    let error = resolve_model(&models, None).expect_err("ambigüedad real");
    assert_eq!(error.code, "modelSelectionRequired");
    assert!(error.message.contains("modelo-a"), "{error:?}");
    assert!(error.message.contains("modelo-b"), "{error:?}");
}

#[test]
fn modelos_no_elegibles_no_cuentan_para_la_eleccion() {
    // Solo uno está cargado y despierto: los demás (dormido, sin cargar,
    // incompatible) no convierten la elección en ambigua.
    let asleep = EngineModel {
        asleep: Some(true),
        ..engine_model("dormido", Some("loaded"), Some(true))
    };
    let unloaded = engine_model("descargado", Some("not_loaded"), None);
    let image = EngineModel {
        output_modalities: Some(vec!["image".to_string()]),
        ..text_model("vision")
    };
    let models = vec![asleep, unloaded, image, text_model("modelo-usable")];
    assert_eq!(
        resolve_model(&models, None).expect("hay uno solo elegible"),
        "modelo-usable"
    );
}

#[test]
fn modality_ausente_es_desconocida_nunca_incompatible() {
    // Basalt puede no reportar `architecture`: la ausencia no se declara
    // incompatibilidad.
    let models = vec![engine_model("sin-arquitectura", Some("loaded"), None)];
    assert_eq!(
        resolve_model(&models, None).expect("compatible por desconocido"),
        "sin-arquitectura"
    );
}

#[test]
fn eleccion_explicita_valida_usa_exactamente_el_id_pedido() {
    let models = vec![text_model("modelo-a"), text_model("modelo-b")];
    assert_eq!(
        resolve_model(&models, Some("modelo-b")).expect("elegido y válido"),
        "modelo-b"
    );
    // Con espacios alrededor se recorta; con un solo modelo elegible la
    // elección explícita también es legítima.
    assert_eq!(
        resolve_model(&models, Some("  modelo-a ")).expect("recortada"),
        "modelo-a"
    );
}

#[test]
fn eleccion_en_blanco_se_trata_como_ausencia_de_eleccion() {
    let models = vec![text_model("unico-elegible")];
    assert_eq!(
        resolve_model(&models, Some("   ")).expect("vacío = auto"),
        "unico-elegible"
    );
}

#[test]
fn eleccion_inexistente_se_rechaza_con_model_not_available() {
    let models = vec![text_model("modelo-a")];
    let error = resolve_model(&models, Some("no-existe")).expect_err("id inventado");
    assert_eq!(error.code, "modelNotAvailable");
    assert!(error.message.contains("no-existe"), "{error:?}");
}

#[test]
fn eleccion_no_cargada_o_dormida_se_rechaza_con_model_unavailable() {
    let models = vec![
        engine_model("descargado", Some("not_loaded"), None),
        engine_model("dormido", Some("loaded"), Some(true)),
    ];
    for id in ["descargado", "dormido"] {
        let error = resolve_model(&models, Some(id)).expect_err("no puede generar ahora");
        assert_eq!(error.code, "modelUnavailable", "en {id}");
        assert!(error.message.contains(id), "{error:?}");
    }
}

#[test]
fn eleccion_incompatible_se_rechaza_con_model_incompatible() {
    let vision = EngineModel {
        input_modalities: Some(vec!["text".to_string(), "image".to_string()]),
        output_modalities: Some(vec!["image".to_string()]),
        ..engine_model("vision", Some("loaded"), Some(false))
    };
    let error = resolve_model(&[vision], Some("vision")).expect_err("no genera texto");
    assert_eq!(error.code, "modelIncompatible");
    assert!(error.message.contains("vision"), "{error:?}");
}

#[test]
fn recheck_detecta_servicio_perdido_o_cambiado() {
    let target = ResolvedTarget {
        profile_id: "perfil-1".to_string(),
        port: 45_123,
        generation: 7,
    };
    // El servicio se paró durante la consulta de modelos.
    let error = recheck_binding(&target, None).expect_err("sin servicio ya");
    assert_eq!(error.code, "noManagedService");
    // Otra generación (reinicio).
    let error =
        recheck_binding(&target, Some((8, "perfil-1", 45_123))).expect_err("otra generación");
    assert_eq!(error.code, "generationChanged");
    // Otro perfil.
    assert_eq!(
        recheck_binding(&target, Some((7, "otro-perfil", 45_123)))
            .expect_err("otro perfil")
            .code,
        "generationChanged"
    );
    // Otro puerto.
    assert_eq!(
        recheck_binding(&target, Some((7, "perfil-1", 45_999)))
            .expect_err("otro puerto")
            .code,
        "generationChanged"
    );
    // Vinculación intacta: sigue siendo el mismo servicio verificado.
    recheck_binding(&target, Some((7, "perfil-1", 45_123))).expect("sin cambio");
}

#[tokio::test]
async fn query_models_lee_la_lista_viva_del_motor() {
    // Servidor efímero con el cuerpo real de Basalt 0.5.7 (duplicado en
    // `data` y `models`); lo que se lee es la lista con la que se resolverá
    // el modelo del envío.
    let port = spawn(|_| {
        let body = serde_json::to_vec(&json!({
            "object": "list",
            "data": [{
                "id": TEST_MODEL,
                "created": 1_795_899_167_i64,
                "owned_by": "basalt",
                "status": { "value": "loaded" },
                "asleep": false,
                "meta": { "n_ctx": 131_072 },
                "architecture": {
                    "input_modalities": ["text"],
                    "output_modalities": ["text"]
                }
            }],
            "models": [{ "id": TEST_MODEL, "status": { "value": "loaded" } }]
        }))
        .expect("JSON válido");
        full_response("200 OK", "application/json", &body)
    });
    let models = query_models(port).await.expect("lista viva");
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, TEST_MODEL);
    assert!(chat_compatible(&models[0]));
    assert!(model_ready_now(&models[0]));
}

#[tokio::test]
async fn query_models_propaga_el_error_del_transport() {
    // Un 500 en /v1/models nunca puede interpretarse como «motor sin
    // modelos»: viaja el código HTTP estable.
    let port = spawn(|_| full_response("500 Internal Server Error", "application/json", b"{}"));
    let error = query_models(port).await.expect_err("fallo del motor");
    assert_eq!(error.code, "httpStatus");
}

#[test]
fn el_id_resuelto_viaja_exacto_al_http_del_motor() {
    // Extremo a extremo del tramo final (2.1E.3B.5.1): el id resuelto de la
    // lista viva se serializa byte a byte en el cuerpo del POST, sin
    // normalizar ni sustituir por ningún id fijo.
    let (port, captured) = spawn_capturing(|_, _, _| {
        let mut body = Vec::new();
        body.extend(sse(&delta_chunk("Hola")));
        body.extend(sse(&finish_plain()));
        body.extend(done_chunk());
        full_response("200 OK", "text/event-stream", &body)
    });
    let resolved = resolve_model(&[text_model(TEST_MODEL)], None).expect("auto-select");
    let request = build_request(&send_input("hola"), &resolved).expect("válida");
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    manager
        .start(port, 1, "perfil-1", request, true, sink)
        .expect("aceptada");
    let events = until_terminal(&rx);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Completed { .. }
    ));

    let captured = captured.lock().expect("captura disponible");
    assert_eq!(captured.len(), 1);
    let payload: serde_json::Value =
        serde_json::from_str(&captured[0].2).expect("el cuerpo debe ser JSON");
    assert_eq!(payload["model"], TEST_MODEL);
}

// ---------------------------------------------------------------------------
// Serialización real del contrato IPC (regresión 2.1E.3B.5.2)
// ---------------------------------------------------------------------------
//
// El contrato entre `chat_ipc.rs` y `src/lib/inference.ts` es camelCase hasta
// en los nombres de los CAMPOS de las variantes del enum. `rename_all` sobre
// un enum solo renombra las VARIANTES; los campos de una variante `Struct`
// conservan el nombre Rust salvo `rename_all_fields`. Con `ChatSendAck` sin
// `rename_all` y `InferenceEventDto` sin `rename_all_fields`, el `invoke` y el
// canal devolvían JSON perfectamente válido para Rust (`request_id`,
// `profile_id`, `chat_id`, `finish_reason`) y sin embargo ininteligible para
// las guards del frontend: el turno se cerraba con
// «ipcRejected — Respuesta de envío no reconocida (sin requestId)» y los
// eventos se descartaban. Las pruebas siguientes fallan con ese contrato roto
// y no pueden pasar por otro camino.

/// Recorre el JSON ya serializado y devuelve las claves que contienen `_`, con
/// su ruta. Es la firma del contrato roto: la guard del frontend ignora esas
/// claves (no declara un error propio) y el turno se cierra sin `requestId`.
fn collect_snake_case_keys(value: &serde_json::Value, path: &str, found: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                let child_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                if key.contains('_') {
                    found.push(child_path.clone());
                }
                collect_snake_case_keys(child, &child_path, found);
            }
        }
        serde_json::Value::Array(items) => {
            for (position, child) in items.iter().enumerate() {
                collect_snake_case_keys(child, &format!("{path}[{position}]"), found);
            }
        }
        _ => {}
    }
}

/// Toda carga que cruza el IPC (el `ack`, el resultado de cancelación, un
/// evento del canal) debe serializarse en camelCase en TODAS sus claves.
fn assert_camel_case(value: &serde_json::Value, label: &str) {
    let mut found = Vec::new();
    collect_snake_case_keys(value, "", &mut found);
    assert!(
        found.is_empty(),
        "{label}: el JSON serializado trae claves snake_case que la guard del \
         frontend descartaría en silencio: {found:?}"
    );
}

/// La forma exacta del error que producia el contrato roto: el `ack` con la
/// clave del dominio Rust. Se fija aquí para que quede probado que el frontend
/// la rechaza (la prueba espejo vive en `src/lib/__tests__/inferenceGuards.test.ts`).
fn ack_con_contrato_roto() -> serde_json::Value {
    json!({ "request_id": "inf-7" })
}

#[test]
fn el_ack_de_envio_serializa_request_id_en_camel_case() {
    // Regresión directa del fallo real reportado: `ChatSendAck` carecía de
    // `rename_all`, así que `basalt_chat_send` devolvía `{"request_id": …}`.
    // La petición se había aceptado y el worker corría, pero el controlador
    // declaraba el turno como fallido porque no encontraba `requestId`.
    let ack = ChatSendAck {
        context: None,
        request_id: "inf-7".to_string(),
    };
    let value = serde_json::to_value(&ack).expect("serializable");
    assert_eq!(value, json!({ "requestId": "inf-7" }));
    // Cadena exacta: es literalmente lo que Tauri inyecta en el `Promise` del
    // `invoke`, sin espacio de claves que valga.
    assert_eq!(
        serde_json::to_string(&ack).expect("serializable"),
        r#"{"requestId":"inf-7"}"#
    );
    assert_camel_case(&value, "ChatSendAck");
    // El contrato roto NUNCA es lo que se emite.
    assert_ne!(value, ack_con_contrato_roto());
    // Y con lo que se ha enviado de la conversación (T8, fase 1a).
    let ack = ChatSendAck {
        context: Some(ContextReport {
            omitted: 4,
            first_read_id: Some("m5".to_string()),
            input_tokens: 10,
            context_tokens: 20,
            exact: true,
        }),
        ..ack
    };
    assert_eq!(
        serde_json::to_value(&ack).expect("serializable"),
        json!({
            "requestId": "inf-7",
            "context": {
                "omitted": 4,
                "firstReadId": "m5",
                "inputTokens": 10,
                "contextTokens": 20,
                "exact": true
            }
        })
    );
}

/// Los diez eventos del canal con los valores que el worker produce de verdad,
/// y el JSON exacto que recibe el frontend. Cualquier renombrado de un campo
/// del enum (o la pérdida de `rename_all_fields`) rompe aquí.
fn evento_con_su_json() -> Vec<(InferenceEventDto, serde_json::Value)> {
    let timings = ChatTimings {
        prompt_ms: Some(12.5),
        prompt_per_second: Some(400.0),
        prompt_per_token_ms: Some(2.5),
        predicted_ms: Some(1_536.0),
        predicted_per_second: Some(26.0),
        predicted_per_token_ms: Some(38.5),
    };
    let usage = ChatUsageDto {
        prompt_tokens: 5,
        completion_tokens: 7,
        total_tokens: 12,
    };
    vec![
        (
            InferenceEventDto::Started {
                request_id: "inf-1".to_string(),
                profile_id: "perfil-1".to_string(),
            },
            json!({ "type": "started", "requestId": "inf-1", "profileId": "perfil-1" }),
        ),
        (
            InferenceEventDto::Meta {
                request_id: "inf-1".to_string(),
                index: 1,
                chat_id: Some("chat-1".to_string()),
                model: Some(TEST_MODEL.to_string()),
                created: Some(1_795_899_167_i64),
            },
            json!({
                "type": "meta",
                "requestId": "inf-1",
                "index": 1,
                "chatId": "chat-1",
                "model": TEST_MODEL,
                "created": 1_795_899_167_i64
            }),
        ),
        (
            InferenceEventDto::Delta {
                request_id: "inf-1".to_string(),
                index: 2,
                text: Some("Hola".to_string()),
                reasoning_content: Some("pienso".to_string()),
            },
            json!({
                "type": "delta",
                "requestId": "inf-1",
                "index": 2,
                "text": "Hola",
                "reasoningContent": "pienso"
            }),
        ),
        (
            InferenceEventDto::Metrics {
                request_id: "inf-1".to_string(),
                index: 3,
                usage: Some(usage.clone()),
                timings: Some(timings.clone()),
            },
            json!({
                "type": "metrics",
                "requestId": "inf-1",
                "index": 3,
                "usage": { "promptTokens": 5, "completionTokens": 7, "totalTokens": 12 },
                "timings": {
                    "promptMs": 12.5,
                    "promptPerSecond": 400.0,
                    "promptPerTokenMs": 2.5,
                    "predictedMs": 1_536.0,
                    "predictedPerSecond": 26.0,
                    "predictedPerTokenMs": 38.5
                }
            }),
        ),
        (
            InferenceEventDto::Finish {
                request_id: "inf-1".to_string(),
                index: 4,
                reason: "stop".to_string(),
            },
            json!({ "type": "finish", "requestId": "inf-1", "index": 4, "reason": "stop" }),
        ),
        (
            InferenceEventDto::Result {
                request_id: "inf-1".to_string(),
                content: "Respuesta".to_string(),
                reasoning_content: None,
                model: Some(TEST_MODEL.to_string()),
                finish_reason: Some("stop".to_string()),
                usage: Some(usage),
            },
            json!({
                "type": "result",
                "requestId": "inf-1",
                "content": "Respuesta",
                "reasoningContent": null,
                "model": TEST_MODEL,
                "finishReason": "stop",
                "usage": { "promptTokens": 5, "completionTokens": 7, "totalTokens": 12 }
            }),
        ),
        (
            InferenceEventDto::Completed {
                request_id: "inf-1".to_string(),
            },
            json!({ "type": "completed", "requestId": "inf-1" }),
        ),
        (
            InferenceEventDto::Cancelled {
                request_id: "inf-1".to_string(),
            },
            json!({ "type": "cancelled", "requestId": "inf-1" }),
        ),
        (
            InferenceEventDto::Failed {
                request_id: "inf-1".to_string(),
                code: "streamIncomplete".to_string(),
                message: "El flujo terminó sin [DONE]".to_string(),
            },
            json!({
                "type": "failed",
                "requestId": "inf-1",
                "code": "streamIncomplete",
                "message": "El flujo terminó sin [DONE]"
            }),
        ),
        (
            InferenceEventDto::Disconnected {
                request_id: "inf-1".to_string(),
            },
            json!({ "type": "disconnected", "requestId": "inf-1" }),
        ),
    ]
}

#[test]
fn los_diez_eventos_del_canal_serializan_su_json_exacto_en_camel_case() {
    let mut observados = Vec::new();
    for (index, (event, expected)) in evento_con_su_json().into_iter().enumerate() {
        let value = serde_json::to_value(&event).expect("serializable");
        assert_eq!(
            value, expected,
            "el evento {index} debe serializar exactamente las claves que lee la guard TS"
        );
        assert_camel_case(&value, &format!("InferenceEventDto #{index}"));
        // `requestId` está en TODOS los eventos: sin él la guard los descarta
        // todos, incluido el terminal.
        assert_eq!(
            value.get("requestId").and_then(|v| v.as_str()),
            Some("inf-1"),
            "el evento {index} debe llevar requestId"
        );
        observados.push(value["type"].as_str().expect("discriminante").to_string());
    }
    // Conjunto cerrado de discriminantes que conoce `inference.ts`; un nombre
    // de variante en snake_case caería en el `default` de la guard y se
    // descartaría declarado.
    assert_eq!(
        observados,
        vec![
            "started",
            "meta",
            "delta",
            "metrics",
            "finish",
            "result",
            "completed",
            "cancelled",
            "failed",
            "disconnected"
        ]
    );
}

#[test]
fn el_delta_omite_los_campos_ausentes_pero_nunca_deja_de_ser_camel_case() {
    // Solo contenido: `reasoningContent` no viaja (tampoco en snake_case).
    let solo_texto = serde_json::to_value(InferenceEventDto::Delta {
        request_id: "inf-2".to_string(),
        index: 3,
        text: Some("Hola".to_string()),
        reasoning_content: None,
    })
    .expect("serializable");
    assert_eq!(
        solo_texto,
        json!({ "type": "delta", "requestId": "inf-2", "index": 3, "text": "Hola" })
    );
    assert!(solo_texto.get("reasoning_content").is_none());
    // Solo razonamiento: viaja `reasoningContent`, el campo explícito del
    // contrato, y no viaja `text`.
    let solo_razonamiento = serde_json::to_value(InferenceEventDto::Delta {
        request_id: "inf-2".to_string(),
        index: 4,
        text: None,
        reasoning_content: Some("pienso".to_string()),
    })
    .expect("serializable");
    assert_eq!(
        solo_razonamiento,
        json!({
            "type": "delta",
            "requestId": "inf-2",
            "index": 4,
            "reasoningContent": "pienso"
        })
    );
    assert!(solo_razonamiento.get("text").is_none());
    assert_camel_case(&solo_texto, "delta solo-texto");
    assert_camel_case(&solo_razonamiento, "delta solo-razonamiento");
}

#[test]
fn la_cancelacion_y_el_error_ipc_serializan_sus_claves_camel_case() {
    // `isChatCancelResult` exige `requestId` + `outcome` en {"cancelled",
    // "alreadyCompleted"}; con `request_id` o `already_completed` el resultado
    // se declara no reconocido y el turno queda incierto.
    let resultado = ChatCancelResult {
        request_id: "inf-4".to_string(),
        outcome: ChatCancelOutcome::AlreadyCompleted,
    };
    assert_eq!(
        serde_json::to_value(&resultado).expect("serializable"),
        json!({ "requestId": "inf-4", "outcome": "alreadyCompleted" })
    );
    assert_eq!(
        serde_json::to_value(&ChatCancelOutcome::Cancelled).expect("serializable"),
        json!("cancelled")
    );
    assert_camel_case(
        &serde_json::to_value(&resultado).expect("serializable"),
        "ChatCancelResult",
    );
    // El rechazo estructurado: la guard `asChatIpcError` lee `code` + `message`.
    let error = ChatIpcError::inference_active();
    let valor = serde_json::to_value(&error).expect("serializable");
    assert_eq!(
        valor,
        json!({ "code": "inferenceActive", "message": error.message })
    );
    assert_camel_case(&valor, "ChatIpcError");
}

#[test]
fn los_eventos_reales_del_streaming_serializan_el_contrato_del_frontend() {
    // No fixtures escritos a mano: se toma el JSON que el worker emite de
    // verdad por el canal, y se exige que cada evento sea aceptable por la
    // guard del frontend.
    let port = spawn_standard_sse();
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    let valores: Vec<serde_json::Value> = events
        .iter()
        .map(|event| serde_json::to_value(event).expect("serializable"))
        .collect();

    for valor in &valores {
        assert_camel_case(valor, "evento real del streaming");
        // Correlación: el `requestId` del `ack` es literalmente la clave del
        // JSON de todos los eventos (única vía de atribución del controlador).
        assert_eq!(
            valor.get("requestId").and_then(|v| v.as_str()),
            Some(request_id.as_str()),
            "evento real sin requestId correlacionable: {valor}"
        );
    }
    let tipos: Vec<&str> = valores
        .iter()
        .map(|valor| valor["type"].as_str().expect("discriminante"))
        .collect();
    assert_eq!(
        tipos,
        vec![
            "started",
            "meta",
            "delta",
            "delta",
            "finish",
            "metrics",
            "completed"
        ]
    );
    // `started` es el evento que la guard descarta si el campo llega como
    // `profile_id` (el frontend entonces no sabe de qué perfil habla).
    assert_eq!(valores[0]["profileId"], json!("perfil-1"));
    // Las métricas reales del motor, ya en camelCase.
    assert_eq!(
        valores[5]["usage"],
        json!({ "promptTokens": 5, "completionTokens": 7, "totalTokens": 12 })
    );
    // El motor no informó tiempos: `null` explícito, clave presente.
    assert_eq!(valores[5]["timings"], serde_json::Value::Null);
    assert_eq!(terminal_count(&events), 1);
}
// ---------------------------------------------------------------------------
// T0.I3.2-E — Evidencia positiva del ciclo de vida (nivel del manager)
// ---------------------------------------------------------------------------

/// Espera el desmontaje del worker (`finish()`, que corre inmediatamente
/// tras emitir su terminal, en la misma tarea): el evento terminal (canal)
/// sincroniza «terminal emitido»; esta condición sólo OBSERVA el desmontaje
/// que le sigue de forma determinista. El límite es una caperuza de seguridad
/// (regresión), no un mecanismo de sincronización.
fn esperar_desmontaje(manager: &Arc<InferenceManager>) {
    let limite = Instant::now() + Duration::from_secs(8);
    loop {
        let desmontado = manager
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .active
            .is_none();
        if desmontado {
            return;
        }
        assert!(Instant::now() < limite, "el worker no se desmontó a tiempo");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn las_admisiones_crudas_no_acumulan_evidencia_positive() {
    // T0.I3.2-E: sólo las peticiones RASTREADAS (escritura terminal esperada)
    // acumulan evidencia positiva; las admisiones crudas no la necesitan y no
    // la registran (el conjunto crecería sin límite con cada envío).
    let port = spawn_standard_sse();
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let request_id = start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Completed { .. }
    ));
    esperar_desmontaje(&manager);
    let estado = manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(
        estado.terminal_outcomes.is_empty(),
        "las admisiones crudas no acumulan evidencia"
    );
}

#[test]
fn la_evidencia_de_un_turno_rastreado_se_consolida_al_desmontar() {
    // T0.I3.2-E: una admisión rastreada (escritura terminal esperada) que
    // completa con normalidad deja la evidencia positiva de su terminal REAL
    // (consolidada por el desmontaje), y el olvido verificado la olvida junto
    // con las demás huellas de exclusión.
    let port = spawn_standard_sse();
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    let ticket = manager
        .reserve_admission(1, true)
        .expect("la admisión rastreada se reserva");
    let request_id = ticket.request_id().to_string();
    // La reserva ya registró la escritura esperada sin confirmar.
    let ack = ticket
        .commit("perfil-1", port, request("hola"), true, sink)
        .expect("la admisión rastreada se confirma");
    assert_eq!(ack.request_id, request_id);
    let events = until_terminal(&rx);
    assert!(matches!(
        events.last().unwrap(),
        InferenceEventDto::Completed { .. }
    ));
    esperar_desmontaje(&manager);
    assert_eq!(
        manager.recorded_terminal_outcome(&request_id),
        Some(TerminalOutcome::Completed),
        "el terminal real deja evidencia positiva consolidada"
    );
    // El olvido verificado borra las tres huellas (ventana, lista de no
    // confirmadas y evidencia).
    manager.forget_terminal_write(&request_id);
    assert_eq!(manager.recorded_terminal_outcome(&request_id), None);
    let estado = manager
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(estado.unconfirmed.is_empty());
    assert!(estado.finished.is_empty());
    drop(estado);
}

// ---------------------------------------------------------------------------
// Conversaciones largas (T8, fase 1a)
// ---------------------------------------------------------------------------

/// `pairs` preguntas con su respuesta, de `chars` letras cada mensaje, y la
/// pregunta actual.
fn long_history(pairs: usize, chars: usize) -> Vec<ChatMessageInputDto> {
    let text = "a".repeat(chars);
    let mut messages: Vec<ChatMessageInputDto> = (0..pairs)
        .flat_map(|_| [msg(ChatRole::User, &text), msg(ChatRole::Assistant, &text)])
        .collect();
    messages.push(msg(ChatRole::User, "pregunta actual"));
    messages
}

/// Lo envía de verdad a un motor de mentira. Devuelve cuántos mensajes le han
/// llegado.
fn deliver(messages: Vec<ChatMessageInputDto>) -> usize {
    let (port, captured) = spawn_capturing(|_, _, _| {
        let mut body = Vec::new();
        body.extend(sse(&delta_chunk("Hola")));
        body.extend(sse(&finish_plain()));
        body.extend(done_chunk());
        full_response("200 OK", "text/event-stream", &body)
    });
    let request = build_request(&send_messages(messages), TEST_MODEL).expect("se acepta");
    let (sink, rx) = ChannelSink::paired();
    manager()
        .start(port, 1, "perfil-1", request, true, sink)
        .expect("aceptada");
    let events = until_terminal(&rx);
    assert!(
        matches!(events.last(), Some(InferenceEventDto::Completed { .. })),
        "{:?}",
        events.last()
    );
    let captured = captured.lock().expect("captura disponible");
    let payload: serde_json::Value = serde_json::from_str(&captured[0].2).expect("JSON");
    payload["messages"].as_array().expect("mensajes").len()
}

/// El destino de una pregunta y lo que ese motor dice de su modelo.
fn destination(profile_id: &str, port: u16) -> (ResolvedTarget, Vec<EngineModel>) {
    let target = ResolvedTarget {
        profile_id: profile_id.to_string(),
        port,
        generation: 1,
    };
    let model = EngineModel {
        context_tokens: Some(4_000),
        ..text_model(TEST_MODEL)
    };
    (target, vec![model])
}

#[tokio::test]
async fn lo_que_no_cabe_se_recorta_y_se_dice_desde_donde_ha_leido() {
    let (port, _) =
        spawn_capturing(|_, _, _| full_response("404 Not Found", "application/json", b"{}"));
    let mut messages = long_history(40, 300);
    for (index, message) in messages.iter_mut().enumerate() {
        message.id = Some(format!("m{index}"));
    }
    for profile_id in ["llama_a", "un-basalt"] {
        let (target, models) = destination(profile_id, port);
        let input = send_messages(messages.clone());
        let (request, report) = prepare_request(&target, &models, &input)
            .await
            .expect("se envía");
        let report = report.expect("se sabe cuánto cabe");
        assert_eq!(report.omitted, 60);
        assert_eq!(report.first_read_id.as_deref(), Some("m60"));
        assert!(!report.exact);
        assert_eq!(request.messages.len(), 21);
    }
    // Sin saber cuánto cabe viaja entera, y no se afirma nada.
    let (target, mut models) = destination("un-basalt", port);
    models[0].context_tokens = None;
    let (request, report) = prepare_request(&target, &models, &send_messages(messages))
        .await
        .expect("se envía");
    assert_eq!((request.messages.len(), report), (81, None));
}

#[tokio::test]
async fn cuanto_piensa_viaja_con_la_pregunta_a_cualquier_motor() {
    let mut input = send_messages(vec![msg(ChatRole::User, "hola")]);
    let effort_in = async |profile: &str, input: &ChatSendInput| {
        let (target, models) = destination(profile, 1);
        let (request, _) = prepare_request(&target, &models, input)
            .await
            .expect("sale");
        request
            .to_payload()
            .expect("válida")
            .get("reasoning_effort")
            .cloned()
    };
    // Strata y Basalt entienden el mismo campo que llama.cpp (T10, fase 2).
    for profile in ["llama_a", "un-strata"] {
        // Lo normal no manda nada: la petición es la de siempre.
        input.thinking = None;
        assert_eq!(effort_in(profile, &input).await, None);
        input.thinking = Some(Thinking::Off);
        assert_eq!(effort_in(profile, &input).await, Some(json!("none")));
        input.thinking = Some(Thinking::Deep);
        assert_eq!(effort_in(profile, &input).await, Some(json!("high")));
    }

    // En el contrato, con sus nombres; lo que no existe se rechaza.
    let read = |value: serde_json::Value| serde_json::from_value::<ChatSendInput>(value);
    let base = json!({ "profileId": "p", "prompt": "hola" });
    assert_eq!(read(base.clone()).expect("sin nivel").thinking, None);
    let with = |level: &str| {
        let mut value = base.clone();
        value["thinking"] = json!(level);
        read(value)
    };
    assert_eq!(with("off").expect("válido").thinking, Some(Thinking::Off));
    assert_eq!(with("deep").expect("válido").thinking, Some(Thinking::Deep));
    assert!(with("mucho").is_err());
}

#[test]
fn con_treinta_y_dos_respuestas_se_puede_seguir() {
    assert_eq!(deliver(long_history(32, 20)), 65);
}

#[test]
fn con_mas_de_256_kib_se_puede_seguir() {
    assert_eq!(deliver(long_history(20, 9_000)), 41);
}

#[test]
fn una_respuesta_anterior_muy_larga_no_bloquea_la_conversacion() {
    assert_eq!(deliver(long_history(1, 40_000)), 3);
}

/// Un motor que no para de escribir `piece`. Apunta si le cierran la conexión.
fn endless_engine(piece: &str) -> (u16, Arc<AtomicBool>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
    let port = listener.local_addr().expect("dirección").port();
    let stopped = Arc::new(AtomicBool::new(false));
    let body = sse(&delta_chunk(piece));
    let told = Arc::clone(&stopped);
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("conexión");
        let mut request = BufReader::new(stream.try_clone().expect("clon"));
        let mut line = String::new();
        while request.read_line(&mut line).expect("cabecera") > 2 {
            line.clear();
        }
        stream.write_all(&sse_header()).expect("cabecera");
        let chunk = [
            format!("{:x}\r\n", body.len()).into_bytes(),
            body,
            b"\r\n".to_vec(),
        ]
        .concat();
        while stream.write_all(&chunk).is_ok() {}
        told.store(true, Ordering::Release);
    });
    (port, stopped)
}

#[test]
fn lo_que_ya_no_cabe_guardado_acaba_bien_y_para_el_motor() {
    // Con «ñ», que ocupa dos bytes: lo que cuenta la base son letras.
    let (port, stopped) = endless_engine(&"ñ".repeat(3_000));
    let manager = manager();
    let (sink, rx) = ChannelSink::paired();
    start_stream(&manager, sink, port, 1);
    let events = until_terminal(&rx);

    let text: String = events
        .iter()
        .filter_map(|event| match event {
            InferenceEventDto::Delta { text, .. } => text.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(text, "ñ".repeat(MAX_CONTENT_CHARS));
    assert!(
        events.iter().any(
            |event| matches!(event, InferenceEventDto::Finish { reason, .. } if reason == "tooLong")
        ),
        "tiene que decir por qué acaba"
    );
    assert!(matches!(
        events.last(),
        Some(InferenceEventDto::Completed { .. })
    ));
    let limit = Instant::now() + Duration::from_secs(5);
    while !stopped.load(Ordering::Acquire) {
        assert!(Instant::now() < limit, "el motor sigue escribiendo");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn lo_pensado_y_lo_escrito_tienen_cada_uno_su_sitio() {
    let mut room = AnswerRoom::new();
    let mut piece = |content: usize, reasoning: usize| {
        let mut event = ChatStreamEvent::Delta {
            content: (content > 0).then(|| "é".repeat(content)),
            reasoning_content: (reasoning > 0).then(|| "x".repeat(reasoning)),
        };
        let fits = room.fit(&mut event);
        let ChatStreamEvent::Delta {
            content,
            reasoning_content,
        } = event
        else {
            unreachable!("sigue siendo un trozo de texto");
        };
        let count = |text: Option<String>| text.map(|text| text.chars().count());
        (fits, count(content), count(reasoning_content))
    };
    let all = MAX_CONTENT_CHARS;
    // Justo lo que cabe, cabe.
    assert_eq!(piece(0, all), (true, None, Some(all)));
    assert_eq!(piece(10, 0), (true, Some(10), None));
    // Lo pensado ya no cabe; lo escrito, sí, y no se pierde.
    assert_eq!(piece(5, 1), (false, Some(5), Some(0)));
    assert_eq!(piece(all, 0), (false, Some(all - 15), None));
    // Lo que no es texto pasa siempre.
    assert!(room.fit(&mut ChatStreamEvent::Metrics {
        usage: None,
        timings: None,
    }));
}
