//! Servidor HTTP/SSE local de pruebas de la infraestructura de turnos
//! (T0.I3.3; compartido entre la ruta experimental y las pruebas de la ruta
//! protegida oficial en T0.I6).
//!
//! **Infraestructura de PRUEBAS, NO es el motor real** (Basalt ni ningún
//! otro): es el doble de red que el cliente de inferencia de producción
//! consume por sockets reales (loopback 127.0.0.1, puerto efímero, nunca el
//! puerto de un motor de producción). Sirve el contrato mínimo que la ruta
//! de resolución consume:
//!
//! - `GET /v1/models`: un único modelo compatible con chat, cargado y
//!   despierto (`parse_models` de producción lo acepta tal cual: la ruta de
//!   resolución de modelo es la de producción, no una copia).
//! - `POST /v1/chat/completions`: la respuesta guionizada por el escenario.
//!   Además REGISTRA la última petición recibida (observación de pruebas:
//!   permite verificar el historial conversacional que el cliente construye,
//!   sin fingir respuestas del motor).
//!
//! El escenario se elige con la variable de entorno
//! `LAWA_EXPERIMENTAL_ENGINE` (la lee `from_env` en la capa experimental:
//! este módulo no conoce variables de entorno; `stream` por defecto): las
//! pruebas manuales reinician la aplicación con el escenario deseado en vez
//! de dar control al frontend. Cada conexión se atiende en su propio hilo
//! (un escenario `stall` bloquea su conexión sin bloquear las demás); los
//! hilos mueren con el proceso.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

/// Escenario guionizado del motor de pruebas local.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineScenario {
    /// Flujo SSE completo: meta + fragmentos (contenido y razonamiento
    /// separados) + finish + usage + `[DONE]`.
    Stream,
    /// Flujo SSE que emite los primeros fragmentos y luego se queda
    /// bloqueado (conexión viva sin más datos) hasta que el cliente lo
    /// cierre: la cancelación se demuestra con un worker realmente bloqueado
    /// en una lectura.
    Stall,
    /// Flujo SSE con un evento de error en mitad del flujo (el worker falla
    /// con `streamAborted`).
    #[cfg_attr(not(feature = "experimental-ipc"), allow(dead_code))]
    StreamError,
    /// Error HTTP sin SSE, con su explicación (el worker falla con
    /// `engineRejected`).
    #[cfg_attr(not(feature = "experimental-ipc"), allow(dead_code))]
    Fail,
    /// Finalización no streaming (`stream: false`): JSON único.
    #[cfg_attr(not(feature = "experimental-ipc"), allow(dead_code))]
    Completion,
    /// Un modelo que usa herramientas (T8, fase 2b): cada petición recibe la
    /// respuesta siguiente, y la última se repite sin fin. También cuenta tokens
    /// (uno por cada tres caracteres del cuerpo).
    #[cfg_attr(not(test), allow(dead_code))]
    Script(Vec<Reply>),
}

/// Lo que contesta el motor de pruebas a una petición de [`EngineScenario::Script`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum Reply {
    /// Contesta con ese texto.
    Say(&'static str),
    /// Piensa, escribe `text` si no está vacío y pide una herramienta. Sus datos
    /// llegan a trozos de ese tamaño, partidos por donde caiga.
    Call {
        text: &'static str,
        name: &'static str,
        arguments: String,
        piece: usize,
    },
    /// Escribe despacio los datos de una herramienta, en ese número de trozos. Con
    /// `cut` se queda sin sitio a la mitad.
    #[cfg_attr(not(test), allow(dead_code))]
    Write {
        name: &'static str,
        arguments: String,
        pieces: usize,
        pause: Duration,
        cut: bool,
    },
    /// Piensa ese número de letras y pide una herramienta; sin ella, se queda sin sitio.
    #[cfg_attr(not(test), allow(dead_code))]
    Think {
        letters: usize,
        call: Option<(&'static str, String)>,
    },
    /// Piensa eso y pide una herramienta.
    #[cfg_attr(not(test), allow(dead_code))]
    Said {
        thought: String,
        call: (&'static str, String),
    },
    /// Pide esa herramienta varias veces en la misma respuesta.
    #[cfg_attr(not(test), allow(dead_code))]
    Repeat {
        name: &'static str,
        arguments: String,
        times: usize,
    },
}

impl Reply {
    #[cfg(test)]
    pub fn call(name: &'static str, arguments: Value) -> Self {
        Self::Call {
            text: "",
            name,
            arguments: arguments.to_string(),
            piece: 1_000,
        }
    }
}

impl EngineScenario {
    /// Escenario desde un nombre estable (`stream`/`stall`/`error`/`fail`/
    /// `completion`). Un nombre desconocido se declara usando el defecto
    /// `stream`: no se interpreta a medias ni se rechaza en silencio.
    ///
    /// Solo la ruta experimental la consume (su `from_env` lee el escenario
    /// del entorno); en la compilación normal el motor compartido se compila
    /// para pruebas y ninguna las invoca, así que el dead_code se autoriza
    /// fuera de la feature experimental.
    #[cfg_attr(not(feature = "experimental-ipc"), allow(dead_code))]
    pub fn from_name(name: &str) -> Self {
        match name.trim() {
            "stream" => Self::Stream,
            "stall" => Self::Stall,
            "error" => Self::StreamError,
            "fail" => Self::Fail,
            "completion" => Self::Completion,
            _ => Self::Stream,
        }
    }

    /// Nombre estable del escenario (para el estado declarado).
    pub fn name(&self) -> &'static str {
        match self {
            Self::Stream => "stream",
            Self::Stall => "stall",
            Self::StreamError => "error",
            Self::Fail => "fail",
            Self::Completion => "completion",
            Self::Script(_) => "script",
        }
    }
}

/// Fragmentos del flujo `stream`/`stall`/`error`: (delay_ms, texto,
/// razonamiento).
const STREAM_CHUNKS: [(u64, &str, &str); 4] = [
    (120, "Hola", "esto es un "),
    (120, " mundo", " razonamiento "),
    (120, " de la ", " de pruebas "),
    (120, "ruta experimental.", "local."),
];

/// Motor de pruebas local: un listener efímero en loopback que atiende
/// todas las conexiones que lleguen hasta que el proceso muera.
pub struct ExperimentalEngine {
    port: u16,
    scenario: EngineScenario,
    /// Observación de pruebas (T0.I6): el cuerpo JSON de la ÚLTIMA petición
    /// `POST /v1/chat/completions` recibida (o el marcador de cuerpo no
    /// JSON). Permite verificar el historial conversacional que el cliente
    /// construye sin fingir respuestas del motor. `None` hasta la primera
    /// petición de chat. Superficie de OBSERVACIÓN de pruebas (mismo patrón
    /// que `ManagerStateSnapshot` del manager): la consumen las suites de
    /// ambas rutas; en las compilaciones sin prueba de la ruta que la lee su
    /// exclusión deliberada se declara (mismo `cfg_attr` que los comandos
    /// heredados de la separación de compilaciones).
    #[cfg_attr(not(test), allow(dead_code))]
    last_request: Arc<Mutex<Option<Value>>>,
    /// Todas las peticiones de chat de [`EngineScenario::Script`], en orden.
    #[cfg_attr(not(test), allow(dead_code))]
    requests: Arc<Mutex<Vec<Value>>>,
}

impl ExperimentalEngine {
    /// Levanta el motor de pruebas y devuelve su puerto efímero.
    pub fn spawn(scenario: EngineScenario) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .expect("el loopback experimental necesita un puerto disponible");
        let port = listener
            .local_addr()
            .expect("dirección local disponible")
            .port();
        // Copia para el hilo servidor (la instancia se conserva para el
        // estado declarado: `scenario_name`).
        let server_scenario = scenario.clone();
        let last_request = Arc::new(Mutex::new(None));
        let recorder = Arc::clone(&last_request);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let script = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                // Clone por conexión: cada conexión atiende su propio hilo
                // con su copia del escenario (mismo patrón que el motor de
                // pruebas del harness).
                let scenario = server_scenario.clone();
                let recorder = Arc::clone(&recorder);
                let script = Arc::clone(&script);
                thread::spawn(move || handle(stream, &scenario, &recorder, &script));
            }
        });
        Self {
            port,
            scenario,
            last_request,
            requests,
        }
    }

    /// Las peticiones de chat recibidas hasta ahora por un guion.
    #[cfg(test)]
    pub fn chat_requests(&self) -> Vec<Value> {
        self.requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Puerto efímero del motor (lo aporta Rust; el frontend nunca).
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Estado declarado del motor (para el estado de la ruta). Lo consume la
    /// ruta experimental (su estado declarado incluye el motor de pruebas); en
    /// la compilación normal el motor compartido solo se compila para pruebas y
    /// ninguna las consulta, así que el dead_code se autoriza fuera de la
    /// feature experimental (mismo patrón que `last_chat_request`).
    #[cfg_attr(not(feature = "experimental-ipc"), allow(dead_code))]
    pub fn status(&self) -> ExperimentalEngineStatus {
        ExperimentalEngineStatus {
            port: self.port,
            scenario: self.scenario.name(),
        }
    }

    /// Observación de pruebas (T0.I6): el cuerpo JSON de la última petición
    /// de chat recibida (clon; `None` si aún no llegó ninguna o el cuerpo no
    /// era JSON analizable).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn last_chat_request(&self) -> Option<Value> {
        self.last_request
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

/// Estado declarado del motor de pruebas en el estado de la ruta. Solo lo
/// consume la ruta experimental (ver [`ExperimentalEngine::status`]): fuera de
/// la feature experimental el dead_code se autoriza.
#[cfg_attr(not(feature = "experimental-ipc"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalEngineStatus {
    pub port: u16,
    pub scenario: &'static str,
}

// ---------------------------------------------------------------------------
// Atención de conexiones
// ---------------------------------------------------------------------------

/// Atiende UNA conexión: consume la petición HTTP (línea + cabeceras +
/// cuerpo) y responde según el escenario y la ruta pedida. Las peticiones de
/// chat se REGISTRAN (observación de pruebas de historial, T0.I6).
fn handle(
    mut stream: TcpStream,
    scenario: &EngineScenario,
    recorder: &Arc<Mutex<Option<Value>>>,
    requests: &Mutex<Vec<Value>>,
) {
    let mut reader = match stream.try_clone() {
        Ok(peer) => BufReader::new(peer),
        Err(_) => return,
    };
    let mut request_line = String::new();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => return,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            Ok(_) => {
                if request_line.is_empty() {
                    request_line = line.trim().to_string();
                }
                let lower = line.to_ascii_lowercase();
                if let Some(rest) = lower.strip_prefix("content-length:") {
                    content_length = rest.trim().parse().unwrap_or(0);
                }
            }
            Err(_) => return,
        }
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        let _ = reader.read_exact(&mut body);
    }
    // La ruta se compara contra el contrato consumido por la resolución de
    // producción (`basalt::MODELS_PATH` y el endpoint de chat).
    if request_line.starts_with("GET ") && request_line.contains("/v1/models") {
        models(&mut stream);
    } else if let EngineScenario::Script(_) = scenario
        && request_line.contains("/input_tokens")
    {
        let tokens = String::from_utf8_lossy(&body).chars().count() / 3;
        respond(
            &mut stream,
            200,
            "application/json",
            &json!({ "input_tokens": tokens }).to_string(),
        );
    } else if request_line.starts_with("POST ") && request_line.contains("/v1/chat/completions") {
        record_chat_request(recorder, &body);
        match scenario {
            EngineScenario::Stream => stream_sse(&mut stream, false),
            EngineScenario::Stall => stream_sse(&mut stream, true),
            EngineScenario::StreamError => stream_error(&mut stream),
            EngineScenario::Fail => fail(&mut stream),
            EngineScenario::Completion => completion(&mut stream),
            EngineScenario::Script(replies) => {
                let at = {
                    let mut requests = requests
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    requests.push(serde_json::from_slice(&body).unwrap_or(Value::Null));
                    requests.len() - 1
                };
                if let Some(reply) = replies.get(at).or(replies.last()) {
                    scripted(&mut stream, reply);
                }
            }
        }
    } else {
        not_found(&mut stream);
    }
}

/// Registra el cuerpo de la última petición de chat (T0.I6): JSON analizable
/// tal cual; cuerpo no vacío no JSON → marcador declarado (`malformedBody`),
/// nunca se descarta en silencio. Cuerpo vacío → `None` explícito.
fn record_chat_request(recorder: &Arc<Mutex<Option<Value>>>, body: &[u8]) {
    let parsed = if body.is_empty() {
        None
    } else {
        Some(
            serde_json::from_slice::<Value>(body)
                .unwrap_or_else(|_| json!({ "malformedBody": true })),
        )
    };
    if let Ok(mut slot) = recorder.lock() {
        *slot = parsed;
    }
}

/// `GET /v1/models`: un único modelo compatible con chat, cargado y
/// despierto. El contrato es el que `parse_models` de producción lee (las
/// rutas usan la resolución de modelo de producción, no una copia).
fn models(stream: &mut TcpStream) {
    let body = json!({
        "object": "list",
        "data": [{
            "id": EXPERIMENTAL_MODEL_ID,
            "created": 1_700_000_000i64,
            "owned_by": "experimental",
            "status": { "value": "loaded" },
            "asleep": false,
            "meta": { "n_ctx": 8192 },
            "architecture": {
                "input_modalities": ["text"],
                "output_modalities": ["text"],
            },
        }],
    })
    .to_string();
    respond(stream, 200, "application/json", &body);
}

/// Id del modelo del motor de pruebas: la ruta de resolución de producción
/// lo auto-selecciona (único elegible) sin que el frontend lo elija. El
/// nombre es histórico (T0.I3.3): el motor lo comparte la infraestructura de
/// pruebas de ambas rutas desde T0.I6.
pub const EXPERIMENTAL_MODEL_ID: &str = "experimental-model";

fn sse_header() -> Vec<u8> {
    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n"
        .to_vec()
}

/// Un chunk HTTP real (`<len>\r\n<data>\r\n`) cuyo cuerpo es un evento SSE.
fn sse_chunk(stream: &mut TcpStream, data: &str) {
    let body = format!("data: {data}\n\n").into_bytes();
    let framed = format!("{:x}\r\n", body.len())
        .into_bytes()
        .into_iter()
        .chain(body)
        .chain(b"\r\n".iter().copied())
        .collect::<Vec<u8>>();
    let _ = stream.write_all(&framed);
    let _ = stream.flush();
}

/// Piensa eso y pide esa herramienta; sin ella, se queda sin sitio. Devuelve cómo acaba.
fn think_and_call(
    stream: &mut TcpStream,
    thought: &str,
    call: Option<&(&'static str, String)>,
) -> &'static str {
    sse_chunk(stream, &delta_json("", thought));
    let Some((name, arguments)) = call else {
        return "length";
    };
    let call = json!({
        "index": 0, "id": "t", "type": "function",
        "function": { "name": name, "arguments": arguments },
    });
    let delta = json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [call] } }] });
    sse_chunk(stream, &delta.to_string());
    "tool_calls"
}

/// Como llama.cpp 1.2.0: primero cuánto ha leído, luego lo que piensa y escribe,
/// los trozos de la herramienta y, en el último, el motivo y los tiempos.
fn scripted(stream: &mut TcpStream, reply: &Reply) {
    let _ = stream.write_all(&sse_header());
    let progress = json!({
        "choices": [{ "index": 0, "delta": { "role": "assistant", "content": null } }],
        "prompt_progress": { "total": 100, "cache": 0, "processed": 100, "time_ms": 5 },
    });
    sse_chunk(stream, &meta_json());
    sse_chunk(stream, &progress.to_string());
    let finish = match reply {
        Reply::Say(text) => {
            sse_chunk(stream, &delta_json(text, ""));
            "stop"
        }
        Reply::Call {
            text,
            name,
            arguments,
            piece,
        } => {
            sse_chunk(stream, &delta_json(text, "pienso"));
            let call = |extra: Value| {
                json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [extra] } }] })
                    .to_string()
            };
            let opening = json!({
                "index": 0, "id": "abc", "type": "function",
                "function": { "name": name, "arguments": "" },
            });
            sse_chunk(stream, &call(opening));
            let letters: Vec<char> = arguments.chars().collect();
            for part in letters.chunks(*piece) {
                let part: String = part.iter().collect();
                let more = json!({ "index": 0, "function": { "arguments": part } });
                sse_chunk(stream, &call(more));
            }
            "tool_calls"
        }
        Reply::Write {
            name,
            arguments,
            pieces,
            pause,
            cut,
        } => {
            let call = |call: Value| {
                json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [call] } }] })
                    .to_string()
            };
            let start = json!({
                "index": 0, "id": "w", "type": "function",
                "function": { "name": name, "arguments": "" },
            });
            sse_chunk(stream, &call(start));
            let letters: Vec<char> = arguments.chars().collect();
            let size = letters.len().div_ceil(*pieces).max(1);
            let sent = if *cut { pieces / 2 } else { *pieces };
            for part in letters.chunks(size).take(sent) {
                thread::sleep(*pause);
                let part: String = part.iter().collect();
                let more = json!({ "index": 0, "function": { "arguments": part } });
                sse_chunk(stream, &call(more));
            }
            if *cut { "length" } else { "tool_calls" }
        }
        Reply::Think { letters, call } => {
            think_and_call(stream, &"p".repeat(*letters), call.as_ref())
        }
        Reply::Said { thought, call } => think_and_call(stream, thought, Some(call)),
        Reply::Repeat {
            name,
            arguments,
            times,
        } => {
            for index in 0..*times {
                let call = json!({
                    "index": index, "id": format!("c{index}"), "type": "function",
                    "function": { "name": name, "arguments": arguments },
                });
                let delta =
                    json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [call] } }] });
                sse_chunk(stream, &delta.to_string());
            }
            "tool_calls"
        }
    };
    let end = json!({
        "choices": [{ "index": 0, "delta": {}, "finish_reason": finish }],
        "timings": {
            "prompt_n": 90, "cache_n": 10, "prompt_ms": 100.0,
            "predicted_n": 20, "predicted_ms": 500.0, "predicted_per_second": 40.0,
        },
    });
    sse_chunk(stream, &end.to_string());
    sse_chunk(stream, "[DONE]");
    let _ = stream.write_all(b"0\r\n\r\n");
    let _ = stream.flush();
}

/// JSON de un fragmento delta con contenido y razonamiento separados.
fn delta_json(text: &str, reasoning: &str) -> String {
    json!({
        "choices": [{
            "index": 0,
            "delta": { "content": text, "reasoning_content": reasoning },
        }],
    })
    .to_string()
}

fn meta_json() -> String {
    json!({
        "id": "chatcmpl-experimental",
        "model": EXPERIMENTAL_MODEL_ID,
        "created": 1_700_000_000i64,
        "choices": [{ "index": 0, "delta": {} }],
    })
    .to_string()
}

/// Flujo SSE completo (`stall=false`) o parcial seguido de bloqueo
/// (`stall=true`: la cancelación se demuestra con el worker bloqueado en una
/// lectura real).
fn stream_sse(stream: &mut TcpStream, stall: bool) {
    let _ = stream.write_all(&sse_header());
    let _ = stream.flush();
    sse_chunk(stream, &meta_json());
    let mut written = 0;
    for (delay_ms, text, reasoning) in STREAM_CHUNKS {
        if stall && written >= 2 {
            break;
        }
        if delay_ms > 0 {
            thread::sleep(Duration::from_millis(delay_ms));
        }
        sse_chunk(stream, &delta_json(text, reasoning));
        written += 1;
    }
    if stall {
        // Conexión viva sin más datos hasta que el cliente la cierre
        // (cancelación/abort): el worker queda bloqueado en una lectura real.
        let mut buf = [0u8; 512];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        return;
    }
    sse_chunk(
        stream,
        &json!({
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": "stop",
            }],
            "usage": {
                "prompt_tokens": 11,
                "completion_tokens": 22,
                "total_tokens": 33,
            },
        })
        .to_string(),
    );
    sse_chunk(stream, "[DONE]");
    let _ = stream.write_all(b"0\r\n\r\n");
    let _ = stream.flush();
}

/// Flujo SSE con un evento de error en mitad del flujo (el parser del
/// cliente lo traduce en `streamAborted`, terminal `failed`).
fn stream_error(stream: &mut TcpStream) {
    let _ = stream.write_all(&sse_header());
    let _ = stream.flush();
    sse_chunk(stream, &meta_json());
    sse_chunk(stream, &delta_json("Parcial ", "antes del error."));
    sse_chunk(
        stream,
        &json!({ "error": { "message": "fallo guionizado del motor de pruebas" } }).to_string(),
    );
    let _ = stream.write_all(b"0\r\n\r\n");
    let _ = stream.flush();
}

/// Error HTTP sin SSE, con su explicación (el cliente lo clasifica
/// `engineRejected`).
fn fail(stream: &mut TcpStream) {
    let body =
        json!({ "error": { "message": "fallo HTTP guionizado del motor de pruebas" } }).to_string();
    respond(stream, 500, "application/json", &body);
}

/// Finalización no streaming: JSON único con el contrato que
/// `parse_completion` consume (`choices[0].message.content` ±
/// `reasoning_content`, `finish_reason`, `usage`).
fn completion(stream: &mut TcpStream) {
    let body = json!({
        "id": "chatcmpl-experimental",
        "model": EXPERIMENTAL_MODEL_ID,
        "created": 1_700_000_000i64,
        "choices": [{
            "index": 0,
            "message": {
                "content": "Respuesta no streaming del motor de pruebas.",
                "reasoning_content": "Razonamiento no streaming.",
            },
            "finish_reason": "stop",
        }],
        "usage": {
            "prompt_tokens": 7,
            "completion_tokens": 9,
            "total_tokens": 16,
        },
    })
    .to_string();
    respond(stream, 200, "application/json", &body);
}

fn not_found(stream: &mut TcpStream) {
    let body =
        json!({ "error": { "message": "ruta desconocida del motor de pruebas" } }).to_string();
    respond(stream, 404, "application/json", &body);
}

fn respond(stream: &mut TcpStream, status: u16, content_type: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}
