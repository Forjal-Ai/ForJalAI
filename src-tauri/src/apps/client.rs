//! Hablar con una aplicación (T9, fase 2a): el protocolo MCP por su entrada y su
//! salida, un mensaje JSON por línea.
//!
//! Hay dos épocas y se admiten las dos: desde la revisión 2026-07-28 cada petición dice
//! su versión y no hay saludo; las anteriores empiezan por `initialize`. Se pregunta con
//! `server/discover`, como pide su guía, y se recuerda.
//!
//! No se fía de lo que llega: cada petición tiene su plazo, un mensaje tiene un tope,
//! lo que no se entiende se salta y nada de lo que haga la otra parte deja esperando a
//! quien llama. Si no lee lo que se le manda, tampoco: eso lo lleva otro hilo.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::projects::write::Digest;

/// La revisión sin saludo que se pide, y la última de las que lo llevan.
const MODERN: &str = "2026-07-28";
const LEGACY: &str = "2025-11-25";
/// Un mensaje más largo se da por perdido: sería memoria sin tope.
const MAX_MESSAGE: usize = 4 * 1024 * 1024;
/// Mensajes que esperan a que alguien los lea. Con más, la aplicación se queda parada
/// escribiendo hasta que se le vuelva a preguntar algo.
const MAX_WAITING: usize = 64;
/// Páginas de su lista de herramientas, y herramientas en total.
const MAX_PAGES: usize = 50;
pub(crate) const MAX_TOOLS: usize = 1_000;
/// Lo que ocupan todas sus definiciones.
const MAX_DEFINITIONS: usize = 8 * 1024 * 1024;
/// Cada cuánto se mira si el usuario lo ha parado.
const LOOK: Duration = Duration::from_millis(50);
/// Lo que se espera a la primera pregunta antes de probar con el saludo antiguo: las
/// hay que no contestan a lo que no conocen. Python tardó hasta 8 s en estar listo.
const PROBE: Duration = Duration::from_secs(12);
/// `UnsupportedProtocolVersionError`: es de las nuevas, pero no habla esa versión.
const WRONG_VERSION: i64 = -32_022;
const MAX_REASON_CHARS: usize = 300;
/// Lo que admite el protocolo en el nombre de una herramienta.
const MAX_TOOL_NAME: usize = 128;

/// Por qué no ha contestado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fault {
    /// No lo ha hecho a tiempo.
    Silent,
    /// Ha acabado, o ha cerrado su salida.
    Died,
    /// Lo ha parado el usuario.
    Cancelled,
    /// Un mensaje que no se acaba.
    TooLong,
    /// Habla versiones del protocolo que aquí no se conocen.
    Version,
    /// Ha dicho que no, y esto es lo que dice.
    Refused(String),
    /// Ha contestado algo que no se entiende.
    Nonsense,
}

/// Cómo se le habla. Se averigua la primera vez y se guarda con la aplicación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Era {
    Modern,
    Legacy,
}

/// Una herramienta, como la describe su autor. Nada de lo que dice se da por cierto.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoteTool {
    pub name: String,
    pub about: String,
    pub schema: Value,
    /// Dice que solo lee.
    pub says_read_only: bool,
}

impl RemoteTool {
    /// Cambia si cambia algo de lo que el usuario miró al elegirla.
    pub(crate) fn fingerprint(&self) -> String {
        let all = json!([self.name, self.about, self.schema, self.says_read_only]);
        Digest::of(all.to_string().as_bytes()).to_string()
    }
}

/// Lo que devuelve una llamada, ya en texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answer {
    pub text: String,
    /// La aplicación dice que no ha podido.
    pub failed: bool,
    /// Pide más datos a mitad: no se admite.
    pub asks: bool,
}

enum Heard {
    Line(Vec<u8>),
    TooLong,
    End,
}

pub(crate) struct Client {
    /// `None` cuando ya se le ha cerrado la entrada.
    say: Option<Sender<Vec<u8>>>,
    heard: Receiver<Heard>,
    next: u64,
    era: Era,
    /// Líneas que no eran mensajes.
    pub noise: usize,
}

/// Pasa lo que escribe la aplicación, de línea en línea, hasta que acabe.
fn listen(mut output: impl Read, tell: &SyncSender<Heard>) {
    let mut line = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let read = match output.read(&mut chunk) {
            Ok(read) if read > 0 => read,
            _ => break,
        };
        for part in chunk[..read].split_inclusive(|byte| *byte == b'\n') {
            if line.len() + part.len() > MAX_MESSAGE {
                let _ = tell.send(Heard::TooLong);
                return;
            }
            line.extend_from_slice(part);
            if part.ends_with(b"\n") && tell.send(Heard::Line(std::mem::take(&mut line))).is_err() {
                return;
            }
        }
    }
    let _ = tell.send(Heard::End);
}

fn reason(error: &Value) -> String {
    let text = error["message"].as_str().unwrap_or("sin motivo");
    text.chars().take(MAX_REASON_CHARS).collect()
}

impl Client {
    /// `input` y `output` son la entrada y la salida de la aplicación. Falla solo si
    /// Windows no puede crear un hilo más.
    pub(crate) fn new(
        mut input: impl Write + Send + 'static,
        output: impl Read + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tell, heard) = sync_channel(MAX_WAITING);
        let (say, pending) = channel::<Vec<u8>>();
        let thread = |name: &str| std::thread::Builder::new().name(format!("app-{name}"));
        thread("lee").spawn(move || listen(output, &tell))?;
        thread("escribe").spawn(move || {
            // Al soltar `say` se acaba, y con él la entrada: la aplicación lo nota.
            for message in pending {
                if input
                    .write_all(&message)
                    .and_then(|()| input.flush())
                    .is_err()
                {
                    return;
                }
            }
        })?;
        Ok(Self {
            say: Some(say),
            heard,
            next: 0,
            era: Era::Modern,
            noise: 0,
        })
    }

    pub(crate) fn era(&self) -> Era {
        self.era
    }

    /// Le cierra la entrada: es como se le dice que acabe.
    pub(crate) fn hang_up(&mut self) {
        self.say = None;
    }

    fn send(&mut self, message: &Value) -> Result<(), Fault> {
        let mut line = message.to_string().into_bytes();
        line.push(b'\n');
        let say = self.say.as_ref().ok_or(Fault::Died)?;
        say.send(line).map_err(|_| Fault::Died)
    }

    /// Pide algo y espera su respuesta, `limit` como mucho.
    fn ask(
        &mut self,
        method: &str,
        mut params: Map<String, Value>,
        limit: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, Fault> {
        self.next += 1;
        let id = self.next;
        if self.era == Era::Modern {
            params.insert(
                "_meta".to_string(),
                json!({
                    "io.modelcontextprotocol/protocolVersion": MODERN,
                    "io.modelcontextprotocol/clientCapabilities": {},
                    "io.modelcontextprotocol/clientInfo": who(),
                }),
            );
        }
        self.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params,
        }))?;
        let end = Instant::now() + limit;
        loop {
            let cancelled = cancel.load(Ordering::Relaxed);
            if cancelled || Instant::now() >= end {
                // El saludo no se puede cancelar.
                if method != "initialize" {
                    self.send(&json!({
                        "jsonrpc": "2.0",
                        "method": "notifications/cancelled",
                        "params": { "requestId": id },
                    }))?;
                }
                return Err(if cancelled {
                    Fault::Cancelled
                } else {
                    Fault::Silent
                });
            }
            let line = match self.heard.recv_timeout(LOOK) {
                Ok(Heard::Line(line)) => line,
                Ok(Heard::TooLong) => return Err(Fault::TooLong),
                Ok(Heard::End) | Err(RecvTimeoutError::Disconnected) => return Err(Fault::Died),
                Err(RecvTimeoutError::Timeout) => continue,
            };
            let Ok(Value::Object(mut message)) = serde_json::from_slice::<Value>(&line) else {
                self.noise += usize::from(!line.trim_ascii().is_empty());
                continue;
            };
            let theirs = message.remove("id").unwrap_or(Value::Null);
            if let Some(method) = message.get("method").and_then(Value::as_str) {
                // Las antiguas podían preguntar: solo se contesta a «¿sigues ahí?». A
                // las nuevas no se les contesta nunca.
                if self.era == Era::Legacy && !theirs.is_null() {
                    let reply = if method == "ping" {
                        json!({ "jsonrpc": "2.0", "id": theirs, "result": {} })
                    } else {
                        json!({
                            "jsonrpc": "2.0",
                            "id": theirs,
                            "error": { "code": -32_601, "message": "Not supported" },
                        })
                    };
                    self.send(&reply)?;
                }
                continue;
            }
            // La respuesta a algo que ya no se espera llega tarde: se salta.
            if theirs != json!(id) {
                continue;
            }
            if let Some(result) = message.remove("result") {
                return Ok(result);
            }
            let error = message.remove("error").unwrap_or_default();
            if error["code"].as_i64() == Some(WRONG_VERSION) {
                return Err(self.other_version(&error["data"]["supported"]));
            }
            return Err(Fault::Refused(reason(&error)));
        }
    }

    /// Qué se hace con las versiones que dice hablar: si alguna es de las antiguas, se
    /// le habla así.
    fn other_version(&mut self, supported: &Value) -> Fault {
        let old = supported
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|version| version <= LEGACY);
        if old {
            // Lo ve `greet`, que es quien saluda.
            self.era = Era::Legacy;
        }
        Fault::Version
    }

    /// El primer contacto. `known` es la época, si se sabe de otra vez.
    pub(crate) fn greet(
        &mut self,
        known: Option<Era>,
        limit: Duration,
        cancel: &AtomicBool,
    ) -> Result<(), Fault> {
        let end = Instant::now() + limit;
        self.era = known.unwrap_or(Era::Modern);
        if self.era == Era::Modern {
            let probe = if known.is_some() {
                limit
            } else {
                limit.min(PROBE)
            };
            match self.ask("server/discover", Map::new(), probe, cancel) {
                Ok(found) => {
                    let versions = &found["supportedVersions"];
                    let speaks = |version: &str| {
                        versions
                            .as_array()
                            .is_none_or(|all| all.iter().any(|one| one == version))
                    };
                    if speaks(MODERN) {
                        return Ok(());
                    }
                    self.other_version(versions);
                    if self.era == Era::Modern {
                        return Err(Fault::Version);
                    }
                }
                Err(Fault::Version) if self.era == Era::Legacy => {}
                // No la conoce, o calla: es de las antiguas.
                Err(Fault::Refused(_) | Fault::Silent) if known.is_none() => {}
                Err(fault) => return Err(fault),
            }
            self.era = Era::Legacy;
        }
        let hello = json!({
            "protocolVersion": LEGACY, "capabilities": {}, "clientInfo": who(),
        });
        let left = end.saturating_duration_since(Instant::now());
        self.ask("initialize", object(hello), left, cancel)?;
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
    }

    /// Todas sus herramientas que son para un modelo. Una mal escrita no estropea las
    /// demás.
    pub(crate) fn tools(
        &mut self,
        limit: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<RemoteTool>, Fault> {
        let end = Instant::now() + limit;
        let mut all: Vec<RemoteTool> = Vec::new();
        let mut size = 0;
        let mut params = Map::new();
        for _ in 0..MAX_PAGES {
            let left = end.saturating_duration_since(Instant::now());
            let mut page = self.ask("tools/list", params, left, cancel)?;
            let Value::Array(tools) = page["tools"].take() else {
                return Err(Fault::Nonsense);
            };
            for tool in tools {
                size += tool.to_string().len();
                let Some(tool) = read_tool(tool) else {
                    continue;
                };
                if all.len() < MAX_TOOLS && !all.iter().any(|known| known.name == tool.name) {
                    all.push(tool);
                }
            }
            if size > MAX_DEFINITIONS {
                return Err(Fault::TooLong);
            }
            match page["nextCursor"].take() {
                Value::String(cursor) => {
                    params = object(json!({ "cursor": cursor }));
                }
                _ => return Ok(all),
            }
        }
        Err(Fault::Nonsense)
    }

    pub(crate) fn call(
        &mut self,
        tool: &str,
        arguments: &Value,
        limit: Duration,
        cancel: &AtomicBool,
    ) -> Result<Answer, Fault> {
        let params = object(json!({ "name": tool, "arguments": arguments }));
        let result = match self.ask("tools/call", params, limit, cancel) {
            // Lo dice ella, como cualquier otra respuesta suya: que se lea igual.
            Err(Fault::Refused(why)) => {
                return Ok(Answer {
                    text: why,
                    failed: true,
                    asks: false,
                });
            }
            other => other?,
        };
        if !result.is_object() {
            return Err(Fault::Nonsense);
        }
        Ok(read_answer(&result))
    }
}

/// Quién dice ser ForJalAI. Sin nada del equipo ni del usuario.
fn who() -> Value {
    json!({ "name": "forjalai", "version": env!("CARGO_PKG_VERSION") })
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// ¿Se puede leer entero ese nombre? Sale en la tarjeta del permiso: no puede llevar nada
/// que no se vea, ni ser tan largo que tape lo demás.
fn is_plain(name: &str) -> bool {
    let odd = |c: char| c.is_control() || c == ' ' || crate::skills::hidden_char(c, None, None);
    !name.is_empty() && name.chars().count() <= MAX_TOOL_NAME && !name.chars().any(odd)
}

/// `None` si no se entiende, o si es para una ventana suya y no para el modelo.
fn read_tool(mut tool: Value) -> Option<RemoteTool> {
    let name = tool["name"].as_str().filter(|name| is_plain(name))?;
    let name = name.to_string();
    let for_model = tool["_meta"]["ui"]["visibility"]
        .as_array()
        .is_none_or(|who| who.iter().any(|one| one == "model"));
    let schema = tool["inputSchema"].take();
    (for_model && schema.is_object()).then(|| RemoteTool {
        name,
        about: tool["description"].as_str().unwrap_or_default().to_string(),
        schema,
        says_read_only: tool["annotations"]["readOnlyHint"] == true,
    })
}

/// El texto de una respuesta. Lo que no es texto se nombra y no se abre.
fn read_answer(result: &Value) -> Answer {
    if result["resultType"] == "input_required" {
        return Answer {
            text: String::new(),
            failed: true,
            asks: true,
        };
    }
    let parts: Vec<String> = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|part| {
            let text = part["text"]
                .as_str()
                .or_else(|| part["resource"]["text"].as_str());
            match (text, part["type"].as_str()) {
                (Some(text), _) => text.to_string(),
                (None, Some("image")) => "(Una imagen: no se puede ver.)".to_string(),
                (None, Some("audio")) => "(Un sonido: no se puede oír.)".to_string(),
                (None, Some("resource_link")) => format!(
                    "(Un enlace, sin abrir: {})",
                    part["uri"].as_str().unwrap_or_default()
                ),
                (None, _) => "(Algo que no es texto: no se abre.)".to_string(),
            }
        })
        .collect();
    let text = match &result["structuredContent"] {
        Value::Null => parts.join("\n"),
        data if parts.is_empty() => data.to_string(),
        _ => parts.join("\n"),
    };
    Answer {
        text,
        failed: result["isError"] == true,
        asks: false,
    }
}

#[cfg(test)]
mod tests;
