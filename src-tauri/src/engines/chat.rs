//! Cliente HTTP de inferencia contra el motor gestionado (Fase 2.1E.3B.1).
//!
//! Habla con `POST /v1/chat/completions` (API compatible con OpenAI) de un
//! motor ya verificado en el loopback. Esta capa es SOLO el cliente HTTP:
//! - El streaming SSE incremental llegó en la Fase 2.1E.3B.2 sobre el parser
//!   puro de [`super::sse`]: eventos tipados (`ChatStreamEvent`), límite por
//!   evento y acumulada, timeouts de conexión/inactividad/total, y puntos de
//!   cancelación mediante un testigo `AtomicBool` que la capa superior decide.
//! - Los comandos IPC, la generación activa y la cancelación gestionada llegan
//!   en la Fase 2.1E.3B.3 (aquí no hay estado de sesiones ni IDs de petición).
//!
//! Reglas de seguridad heredadas de [`super::http`] (Fase 2.0) y reforzadas:
//! - La URL se construye aquí (`http://127.0.0.1:{puerto}`); el puerto se
//!   valida antes de tocar la red y nunca se acepta una URL externa.
//! - Sin TLS, sin redirecciones, sin proxy del sistema.
//! - La petición se valida ANTES de enviarla: roles conocidos, tamaño máximo
//!   de mensajes y de cuerpo, modelo no vacío, temperatura dentro del rango
//!   declarado por el motor. Una petición inválida jamás llega al motor.
//! - La respuesta está limitada en bytes y se parsea sin inventar nada:
//!   `usage` y el resto de métricas solo existen si el motor las devolvió.
//!
//! Contrato verificado contra Basalt 0.5.7 (fuentes de `serve/`, solo lectura):
//! la API admite `stream: false` y responde un JSON `{ id, model, created,
//! choices: [{ index, message: { role, content }, finish_reason }], usage }`,
//! con `usage` opcional. Con `stream: true` responde SSE: eventos
//! `data: {json}\n\n`, comentarios `: keep-alive`, cierre `data: [DONE]`,
//! error en mitad de flujo como evento `{ "error": ... }`, y `usage` +
//! `timings` solo en el último fragmento. En ambos modos, un `finish_reason`
//! `"cancel"` se normaliza a `"stop"` porque el motor no distingue la
//! cancelación confirmada del final normal.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::EngineError;
use super::http::{build_url, validate_port};
use super::sse::{SseParser, SseProtocolError};

/// Ruta interna de inferencia. La fija este módulo, nunca el frontend.
pub const CHAT_PATH: &str = "/v1/chat/completions";

/// Tiempo máximo para establecer la conexión TCP con el motor.
pub const CHAT_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Tiempo máximo total de una generación sin streaming. La inferencia local
/// puede tardar minutos en el primer token; este tope evita peticiones
/// colgadas indefinidamente. El modo streaming (2.1E.3B.2) usa la política de
/// inactividad declarada más abajo.
pub const CHAT_TOTAL_TIMEOUT: Duration = Duration::from_secs(300);
/// Tiempo máximo de inactividad del flujo SSE entre lecturas de red. No es un
/// tope de generación: los tres motores dan señales de vida mientras leen y
/// mientras escriben (Basalt y Strata, `: keep-alive`; llama.cpp, un comentario
/// cada 30 s), así que solo una conexión muerta lo agota. (Fase 2.1E.3B.2)
///
/// No hay tope de duración ni de bytes: con los dos, un modelo lento o que piensa
/// mucho se quedaba a medias aunque siguiera escribiendo. Lo que limita una respuesta
/// es lo que se puede guardar de ella ([`super::chat_ipc`]) y el contexto del modelo
/// (decisión 139).
pub const CHAT_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// Tamaño máximo del cuerpo JSON de la petición (8 MiB). Protege la memoria; lo
/// que limita una conversación es el contexto del modelo ([`super::context_window`]).
pub const MAX_REQUEST_BYTES: usize = 8 * 1024 * 1024;
/// Y lo que pueden añadirle sus imágenes, ya escritas como texto (T13).
pub const MAX_PICTURES_BYTES: usize = 40 * 1024 * 1024;
/// Tamaño máximo de la respuesta de inferencia (4 MiB): una salida larga es
/// legítima aquí, pero sigue necesitando un límite duro.
pub const MAX_CHAT_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
/// Número máximo de mensajes por petición: los que caben en una conversación
/// guardada y sus instrucciones.
pub const MAX_MESSAGES: usize = 1_001;
/// Longitud máxima (en caracteres) de la pregunta que se envía. Los mensajes
/// anteriores no la tienen: una respuesta larga bloquearía la conversación.
pub const MAX_MESSAGE_CHARS: usize = 32_000;
/// Longitud máxima del identificador de modelo.
pub const MAX_MODEL_CHARS: usize = 256;
/// Rango de temperatura admitido por el motor (contrato de `serve/config.py`).
pub const MIN_TEMPERATURE: f64 = 0.0;
/// Rango de temperatura admitido por el motor (contrato de `serve/config.py`).
pub const MAX_TEMPERATURE: f64 = 2.0;
/// Tokens de salida máximos aceptables como parámetro del cliente.
pub const MAX_OUTPUT_TOKENS: u32 = 131_072;

/// Rol de un mensaje de conversación. Solo se admiten los tres roles que la
/// API del motor entiende; cualquier otro valor se rechaza en la validación.
///
/// Con `Deserialize` (`rename_all = "lowercase"`) un rol desconocido desde el
/// frontend (p. ej. `"tool"`) se rechaza en la deserialización del input IPC,
/// antes de cualquier validación o red (Fase 2.1E.3B.4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

impl ChatRole {
    /// Nombre en la API (`system` / `user` / `assistant`).
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// Una imagen, como se le manda al motor (T13). Va entera dentro de la petición: el motor admite
/// también una dirección, e iría a buscarla.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    data_url: Arc<str>,
    /// Los tokens que ocupará más o menos, por si el motor no los cuenta.
    tokens: u64,
}

impl Picture {
    /// `mime`: `image/png` o `image/jpeg`.
    pub(crate) fn new(mime: &str, bytes: &[u8], width: u32, height: u32) -> Self {
        // Medido con Ornith 9B: uno por cada cuadro de 32 por 32.
        const SIDE: u64 = 32;
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        Self {
            data_url: format!("data:{mime};base64,{data}").into(),
            tokens: u64::from(width).div_ceil(SIDE) * u64::from(height).div_ceil(SIDE),
        }
    }
}

/// Son megas de letras sin sentido.
impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} letras)", self.data_url.len())
    }
}

/// Mensaje de la conversación. `content` ya ha sido validado (no vacío de
/// más allá de lo permitido, longitud acotada).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    /// Los archivos que lleva la pregunta, ya como texto (T13). Va delante de ella. No cuenta para
    /// [`MAX_MESSAGE_CHARS`], que es de lo que escribe el usuario: cuánto puede ocupar lo decide
    /// el contexto del modelo ([`crate::documents::turn`]).
    pub attached: String,
    /// Las imágenes que lleva la pregunta, si el modelo las ve (T13).
    pub pictures: Vec<Picture>,
}

impl ChatMessage {
    pub(crate) fn new(role: ChatRole, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
            attached: String::new(),
            pictures: Vec::new(),
        }
    }

    /// Lo que ocupa, a ojo: para cuando el motor no lo cuenta.
    pub(crate) fn about_tokens(&self, letters_per_token: usize) -> u64 {
        let text = self.text().chars().count().div_ceil(letters_per_token) as u64;
        text + self
            .pictures
            .iter()
            .map(|picture| picture.tokens)
            .sum::<u64>()
    }

    /// Como lo pide la API: un texto o, con imágenes, una lista con ellas delante.
    fn to_content(&self) -> Value {
        let text = self.text();
        if self.pictures.is_empty() {
            return Value::from(text);
        }
        let picture = |picture: &Picture| {
            serde_json::json!({
                "type": "image_url",
                "image_url": { "url": &*picture.data_url },
            })
        };
        let mut parts: Vec<Value> = self.pictures.iter().map(picture).collect();
        if !text.trim().is_empty() {
            parts.push(serde_json::json!({ "type": "text", "text": text }));
        }
        Value::Array(parts)
    }

    /// Lo que lee el modelo.
    pub(crate) fn text(&self) -> Cow<'_, str> {
        match (self.attached.is_empty(), self.content.trim().is_empty()) {
            (true, _) => Cow::Borrowed(&self.content),
            // Solo ha mandado el archivo.
            (false, true) => Cow::Borrowed(&self.attached),
            (false, false) => Cow::Owned(format!("{}\n\n{}", self.attached, self.content)),
        }
    }
}

/// Cuánto piensa el modelo, si se le pide otra cosa que lo que hace por su cuenta
/// (T8, fase 1a). Lo normal no se manda: así no cambia nada para quien no toca el
/// control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Thinking {
    /// Contesta sin pensar.
    Off,
    /// Lo piensa más.
    Deep,
}

impl Thinking {
    /// Como se guarda y como viaja a la interfaz.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Deep => "deep",
        }
    }

    /// El `reasoning_effort` de llama.cpp.
    pub(crate) fn effort(self) -> &'static str {
        match self {
            Self::Off => "none",
            Self::Deep => "high",
        }
    }
}

/// Petición de inferencia en modo no streaming (Fase 2.1E.3B.1).
///
/// Los parámetros de muestreo son `Option`: solo se envían los que el usuario
/// haya fijado realmente, de modo que el motor aplica sus propios valores por
/// defecto documentados. No se inventa ninguno.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    /// En `f64` porque llega de un número JS (IEEE-754 doble): evitar el
    /// artefacto de precisión f32→f64 al serializar hacia el motor.
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    /// Solo para llama.cpp: los demás motores no conocen el campo.
    pub thinking: Option<Thinking>,
}

impl ChatRequest {
    /// Comprueba todas las restricciones internas del cliente. `Err` con el
    /// motivo legible; la petición nunca se envía si falla.
    pub fn validate(&self) -> Result<(), EngineError> {
        let invalid = |reason: &str| Err(EngineError::InvalidRequest(reason.to_string()));

        if self.model.trim().is_empty() {
            return invalid("el modelo está vacío");
        }
        if self.model.chars().count() > MAX_MODEL_CHARS {
            return invalid("el identificador de modelo es demasiado largo");
        }
        if self.model.chars().any(|c| c.is_control()) {
            return invalid("el identificador de modelo contiene caracteres de control");
        }
        if self.messages.is_empty() {
            return invalid("la conversación está vacía");
        }
        if self.messages.len() > MAX_MESSAGES {
            return invalid(&format!(
                "la conversación supera el máximo de {MAX_MESSAGES} mensajes"
            ));
        }
        if self
            .messages
            .last()
            .is_some_and(|question| question.content.chars().count() > MAX_MESSAGE_CHARS)
        {
            return invalid(&format!(
                "el mensaje supera el máximo de {MAX_MESSAGE_CHARS} caracteres"
            ));
        }
        if let Some(temperature) = self.temperature {
            if !temperature.is_finite()
                || temperature < MIN_TEMPERATURE
                || temperature > MAX_TEMPERATURE
            {
                return invalid(&format!(
                    "la temperatura debe estar entre {MIN_TEMPERATURE} y {MAX_TEMPERATURE}"
                ));
            }
        }
        if let Some(max_tokens) = self.max_tokens {
            if max_tokens == 0 || max_tokens > MAX_OUTPUT_TOKENS {
                return invalid(&format!(
                    "los tokens de salida deben estar entre 1 y {MAX_OUTPUT_TOKENS}"
                ));
            }
        }
        Ok(())
    }

    /// Serializa el cuerpo de la petición ya validada, con `stream: false`
    /// explícito (ruta no-streaming de la Fase 2.1E.3B.1, intacta).
    pub fn to_payload(&self) -> Result<Value, EngineError> {
        self.build_payload(false)
    }

    /// Serializa el cuerpo para el modo streaming (Fase 2.1E.3B.2): mismo
    /// cuerpo y validación, con `stream: true` explícito. Los parámetros no
    /// fijados siguen sin enviarse: el motor aplica sus defectos documentados.
    pub fn to_payload_stream(&self) -> Result<Value, EngineError> {
        self.build_payload(true)
    }

    fn build_payload(&self, stream: bool) -> Result<Value, EngineError> {
        self.validate()?;
        Ok(self.payload_with(self.messages.iter(), stream))
    }

    /// El mismo cuerpo con otros mensajes: para contar lo que ocuparía.
    pub(crate) fn payload_with<'a>(
        &self,
        messages: impl Iterator<Item = &'a ChatMessage>,
        stream: bool,
    ) -> Value {
        let mut payload = serde_json::Map::new();
        payload.insert("model".into(), Value::String(self.model.clone()));
        payload.insert("stream".into(), Value::Bool(stream));
        let messages: Vec<Value> = messages
            .map(|message| {
                serde_json::json!({
                    "role": message.role.as_str(),
                    "content": message.to_content(),
                })
            })
            .collect();
        payload.insert("messages".into(), Value::Array(messages));
        if let Some(temperature) = self.temperature {
            payload.insert("temperature".into(), Value::from(temperature));
        }
        if let Some(max_tokens) = self.max_tokens {
            payload.insert("max_tokens".into(), Value::from(max_tokens));
        }
        if let Some(thinking) = self.thinking {
            payload.insert("reasoning_effort".into(), Value::from(thinking.effort()));
        }
        Value::Object(payload)
    }
}

/// Lo que puede medir una petición. Las imágenes tienen su propio sitio.
fn check_size(payload: &Value, bytes: usize) -> Result<(), EngineError> {
    let messages = payload.get("messages").and_then(Value::as_array);
    let has_pictures = messages
        .into_iter()
        .flatten()
        .any(|message| message["content"].is_array());
    let most = MAX_REQUEST_BYTES + if has_pictures { MAX_PICTURES_BYTES } else { 0 };
    if bytes <= most {
        return Ok(());
    }
    Err(EngineError::InvalidRequest(format!(
        "la petición supera el máximo de {most} bytes"
    )))
}

/// Métricas de una generación, presentes solo si el motor las devolvió.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

/// Respuesta completa de una generación no streaming.
///
/// Regla del proyecto: ningún campo se rellena si el motor no lo devolvió.
/// `content` puede ser cadena vacía (respuesta vacía legítima); `usage`,
/// `finish_reason`, `id`, `model` y `created` son `None` si no llegaron.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatCompletion {
    pub id: Option<String>,
    pub model: Option<String>,
    pub created: Option<i64>,
    pub content: String,
    /// Razonamiento del motor (`message.reasoning_content`), SIEMPRE separado
    /// de `content` (Fase 2.1E.3B.4.1). `None` si el motor no lo devolvió.
    pub reasoning_content: Option<String>,
    /// `stop` / `length` / ... ya normalizado (ver `normalize_finish_reason`).
    pub finish_reason: Option<String>,
    pub usage: Option<ChatUsage>,
}

/// Normaliza el motivo de finalización: el motor reporta `"cancel"` de forma
/// indistinguible del final normal, y la aplicación lo trata como `"stop"`
/// (la cancelación confirmada por el motor no puede afirmarse, contrato
/// verificado de Basalt 0.5.7).
pub fn normalize_finish_reason(reason: &str) -> String {
    if reason == "cancel" {
        "stop".to_string()
    } else {
        reason.to_string()
    }
}

/// Extrae `usage` de un objeto `usage` ya localizado. Ninguna métrica se
/// inventa: si faltan componentes fiables, no hay métricas. `total_tokens`
/// puede omitirse: se deriva solo de lo que el motor sí devolvió.
fn parse_usage_object(object: &serde_json::Map<String, Value>) -> Option<ChatUsage> {
    let prompt = object.get("prompt_tokens").and_then(Value::as_u64)?;
    let completion = object.get("completion_tokens").and_then(Value::as_u64)?;
    let total = object
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(prompt + completion);
    Some(ChatUsage {
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: total,
    })
}

/// Tokens de una respuesta: los de `usage` o, si no viene (llama.cpp no lo manda
/// en streaming), los de `timings`. Su documentación da la equivalencia: el
/// contexto ocupado es `prompt_n + cache_n + predicted_n`.
fn parse_usage(json: &Value) -> Option<ChatUsage> {
    if let Some(usage) = json
        .get("usage")
        .and_then(Value::as_object)
        .and_then(parse_usage_object)
    {
        return Some(usage);
    }
    let count = |key: &str| json.get("timings")?.get(key)?.as_u64();
    let prompt = count("prompt_n")? + count("cache_n")?;
    let completion = count("predicted_n")?;
    Some(ChatUsage {
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: prompt + completion,
    })
}

/// Lo que se lee, como mucho, de la explicación de un rechazo.
const MAX_REJECTION_BYTES: usize = 16 * 1024;
/// Lo que se enseña, como mucho, de las palabras del motor.
const MAX_REASON_CHARS: usize = 300;

/// Por qué rechazó el motor la petición. Sin explicación legible, solo el
/// código HTTP.
async fn rejection(mut response: reqwest::Response) -> EngineError {
    let status = response.status().as_u16();
    let mut body: Vec<u8> = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if body.len() + chunk.len() > MAX_REJECTION_BYTES {
            return EngineError::HttpStatus(status);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|json| parse_rejection(status, &json))
        .unwrap_or(EngineError::HttpStatus(status))
}

/// Strata 0.2.34 y Basalt 0.11 dicen que no cabe solo en el mensaje: «request exceeds the
/// context window: prompt (88921 tokens) leaves no room to answer in the context (32768); …».
fn too_long(message: &str) -> Option<(u64, u64)> {
    let rest = message.strip_prefix("request exceeds the context window: prompt (")?;
    let number = |text: &str| {
        let end = text.find(|c: char| !c.is_ascii_digit())?;
        text[..end].parse().ok()
    };
    let (_, context) = rest.rsplit_once("the context (")?;
    Some((number(rest)?, number(context)?))
}

/// Forma de llama.cpp 1.2.0, observada el 2026-12-22:
/// `{"error":{"code":400,"message":"…","type":"exceed_context_size_error",
/// "n_prompt_tokens":8760,"n_ctx":8192}}`.
fn parse_rejection(status: u16, json: &Value) -> Option<EngineError> {
    let error = json.get("error")?;
    let number = |key: &str| error.get(key).and_then(Value::as_u64);
    if error.get("type").and_then(Value::as_str) == Some("exceed_context_size_error")
        && let (Some(tokens), Some(limit)) = (number("n_prompt_tokens"), number("n_ctx"))
    {
        return Some(EngineError::ContextFull { tokens, limit });
    }
    let message = error.get("message").and_then(Value::as_str);
    if let Some((tokens, limit)) = message.and_then(too_long) {
        return Some(EngineError::ContextFull { tokens, limit });
    }
    let reason: String = message
        .or_else(|| error.as_str())?
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_REASON_CHARS)
        .collect();
    let reason = reason.trim().to_string();
    (!reason.is_empty()).then_some(EngineError::Rejected { status, reason })
}

/// Extrae el resultado de `/v1/chat/completions` (no streaming).
///
/// Estructura esperada: `choices[0].message.content` (string). Todo lo demás
/// es opcional. Un JSON sin `choices` o con `content` no-string es
/// `BadStructure`.
pub fn parse_completion(json: &Value) -> Result<ChatCompletion, EngineError> {
    let choice = json
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .ok_or(EngineError::BadStructure)?;
    let content = choice
        .get("message")
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .ok_or(EngineError::BadStructure)?;

    let usage = parse_usage(json);

    let finish_reason = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .map(normalize_finish_reason);

    let reasoning_content = choice
        .get("message")
        .and_then(|message| message.get("reasoning_content"))
        .and_then(non_empty_str_ref);

    Ok(ChatCompletion {
        id: get_string(json, "id"),
        model: get_string(json, "model"),
        created: json.get("created").and_then(Value::as_i64),
        content: content.to_string(),
        reasoning_content,
        finish_reason,
        usage,
    })
}

/// Variante de [`non_empty_str`] sobre una referencia ya resuelta.
fn non_empty_str_ref(value: &Value) -> Option<String> {
    non_empty_str(Some(value))
}

fn get_string(json: &Value, key: &str) -> Option<String> {
    json.get(key).and_then(Value::as_str).map(str::to_string)
}

// --------------------------------------------------------------------------
// Contrato interno de eventos de streaming (Fase 2.1E.3B.2)
// --------------------------------------------------------------------------

/// Tiempo medido por el motor, tal como lo devolvió: campos numéricos con los
/// nombres que llama.cpp/Basalt publican en el último fragmento. Cada campo
/// es `Option`: existe solo si el motor lo incluyó; lo que no llegó no existe,
/// nunca se rellena ni se estima. Claves desconocidas se ignoran.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTimings {
    pub prompt_ms: Option<f64>,
    pub prompt_per_second: Option<f64>,
    pub prompt_per_token_ms: Option<f64>,
    pub predicted_ms: Option<f64>,
    pub predicted_per_second: Option<f64>,
    pub predicted_per_token_ms: Option<f64>,
}

impl ChatTimings {
    /// Extrae las métricas de tiempo del objeto `timings` del motor. `None` si
    /// el objeto no existe o no aporta ningún número utilizable.
    fn parse(json: &Value) -> Option<Self> {
        let timings = json.get("timings").and_then(Value::as_object)?;
        let number = |key: &str| timings.get(key).and_then(Value::as_f64);
        let parsed = Self {
            prompt_ms: number("prompt_ms"),
            prompt_per_second: number("prompt_per_second"),
            prompt_per_token_ms: number("prompt_per_token_ms"),
            predicted_ms: number("predicted_ms"),
            predicted_per_second: number("predicted_per_second"),
            predicted_per_token_ms: number("predicted_per_token_ms"),
        };
        let any = parsed.prompt_ms.is_some()
            || parsed.prompt_per_second.is_some()
            || parsed.prompt_per_token_ms.is_some()
            || parsed.predicted_ms.is_some()
            || parsed.predicted_per_second.is_some()
            || parsed.predicted_per_token_ms.is_some();
        if any { Some(parsed) } else { None }
    }
}

/// Evento del contrato interno de una generación en streaming (Fase 2.1E.3B.2).
///
/// Es un contrato tipado y serializable (`camelCase`, discriminador `type`)
/// pensado para reutilizarse tal cual como carga de eventos IPC en la Fase
/// 3B.3. Reglas del contrato (contrato verificado de Basalt 0.5.7):
/// - `meta` viaja una sola vez, al principio, solo con lo que el motor dio.
/// - `delta` separa contenido visible de razonamiento; al menos uno de los
///   dos campos está presente y no vacío. Los fragmentos llegan en el orden
///   del motor.
/// - `metrics` solo existe si el motor envió `usage` o `timings`.
/// - `finish` anuncia el motivo de cierre (normalizado) y puede llevar las
///   métricas del fragmento final; llega antes de la confirmación `[DONE]`.
/// Ningún evento incluye campos que el motor no haya devuelto.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum ChatStreamEvent {
    /// Metadatos de la respuesta (identificador, modelo, creación).
    #[serde(rename_all = "camelCase")]
    Meta {
        id: Option<String>,
        model: Option<String>,
        created: Option<i64>,
    },
    /// Fragmento incremental de contenido o de razonamiento.
    #[serde(rename_all = "camelCase")]
    Delta {
        content: Option<String>,
        reasoning_content: Option<String>,
    },
    /// Trozos de las herramientas que pide el modelo (T8, fase 2b). El chat
    /// normal no ofrece ninguna y no los mira.
    #[serde(rename_all = "camelCase")]
    ToolCalls { pieces: Vec<ToolCallPiece> },
    /// Cuánto ha leído ya de la petición. Solo llega si se le pide
    /// (`return_progress`).
    #[serde(rename_all = "camelCase")]
    Reading { processed: u64, total: u64 },
    /// Métricas del motor (usage y/o timings) en un fragmento sin cierre.
    #[serde(rename_all = "camelCase")]
    Metrics {
        usage: Option<ChatUsage>,
        timings: Option<ChatTimings>,
    },
    /// Motivo de finalización declarado por el motor (normalizado).
    #[serde(rename_all = "camelCase")]
    Finish {
        finish_reason: Option<String>,
        usage: Option<ChatUsage>,
        timings: Option<ChatTimings>,
    },
}

/// Un trozo de una herramienta que pide el modelo: llegan partidas, y `index` dice
/// de cuál es cada trozo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallPiece {
    pub index: u64,
    pub id: Option<String>,
    pub name: Option<String>,
    pub arguments: Option<String>,
}

fn parse_tool_calls(delta: Option<&Value>) -> Vec<ToolCallPiece> {
    let calls = delta.and_then(|delta| delta.get("tool_calls")?.as_array());
    calls
        .into_iter()
        .flatten()
        .map(|call| {
            let function = call.get("function");
            ToolCallPiece {
                index: call.get("index").and_then(Value::as_u64).unwrap_or(0),
                id: non_empty_str(call.get("id")),
                name: non_empty_str(function.and_then(|f| f.get("name"))),
                arguments: non_empty_str(function.and_then(|f| f.get("arguments"))),
            }
        })
        .collect()
}

/// Señal de fin del flujo: el motor cerró con `data: [DONE]`. No es un evento
/// de datos, sino el reconocimiento de la señal documentada de Basalt; el
/// lector lo entrega como `Some(None)` (fin normal) al consumidor.
const SSE_DONE: &str = "[DONE]";

/// Traduce un fragmento JSON del flujo SSE a eventos del contrato interno.
///
/// `Ok(vec![])` es legítimo: hay fragmentos sin carga utilizable (p. ej. un
/// `delta` vacío o eventos desconocidos), y se ignoran sin error. Un evento de
/// error del motor en mitad del flujo es `Err(StreamAborted)`.
pub fn parse_stream_chunk(json: &Value) -> Result<Vec<ChatStreamEvent>, EngineError> {
    // Error en mitad de flujo (contrato verificado): `{ "error": ... }`.
    if let Some(error) = json.get("error") {
        let reason = error
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| error.as_str().map(str::to_string))
            .unwrap_or_else(|| "el motor no detalló el motivo".to_string());
        return Err(EngineError::StreamAborted(reason));
    }
    let mut events: Vec<ChatStreamEvent> = Vec::new();

    // Metadatos de la respuesta: solo los campos que el motor incluyó.
    let id = get_string(json, "id");
    let model = get_string(json, "model");
    let created = json.get("created").and_then(Value::as_i64);
    if id.is_some() || model.is_some() || created.is_some() {
        events.push(ChatStreamEvent::Meta { id, model, created });
    }

    let progress = |key: &str| json.get("prompt_progress")?.get(key)?.as_u64();
    if let (Some(processed), Some(total)) = (progress("processed"), progress("total")) {
        events.push(ChatStreamEvent::Reading { processed, total });
    }

    // Fragmento del único choice que la API local produce (`index: 0`).
    let choice = json
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first());
    if let Some(choice) = choice {
        let delta = choice.get("delta");
        let content = non_empty_str(delta.and_then(|d| d.get("content")));
        let reasoning_content = non_empty_str(delta.and_then(|d| d.get("reasoning_content")));
        if content.is_some() || reasoning_content.is_some() {
            events.push(ChatStreamEvent::Delta {
                content,
                reasoning_content,
            });
        }
        let pieces = parse_tool_calls(delta);
        if !pieces.is_empty() {
            events.push(ChatStreamEvent::ToolCalls { pieces });
        }
        if let Some(finish_reason) = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            // `null` o cadena vacía: el fragmento no declara finalización.
            .filter(|reason| !reason.is_empty())
            .map(normalize_finish_reason)
        {
            events.push(ChatStreamEvent::Finish {
                finish_reason: Some(finish_reason),
                usage: None,
                timings: None,
            });
        }
    }

    // Métricas del fragmento final (usage/timings), si las hay. Un cierre con
    // métricas en el mismo fragmento las lleva dentro: no se duplican en un
    // `Metrics` aparte.
    let usage = parse_usage(json);
    let timings = ChatTimings::parse(json);
    if usage.is_some() || timings.is_some() {
        let merged_into_finish = matches!(events.last_mut(), Some(ChatStreamEvent::Finish { .. }));
        if merged_into_finish {
            if let Some(ChatStreamEvent::Finish {
                usage: finish_usage,
                timings: finish_timings,
                ..
            }) = events.last_mut()
            {
                *finish_usage = usage;
                *finish_timings = timings;
            }
        } else {
            events.push(ChatStreamEvent::Metrics { usage, timings });
        }
    }
    Ok(events)
}

/// Devuelve la cadena solo si existe y no está vacía (un `""` del motor es un
/// fragmento vacío legítimo, no un contenido que entregar).
fn non_empty_str(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// Cliente POST restringido al loopback para la API de inferencia.
///
/// Dos clientes internos deliberadamente separados:
/// - `client`: ruta no-streaming (Fase 2.1E.3B.1), con su timeout total corto
///   (la respuesta llega entera o no llega).
/// - `stream_client`: ruta streaming (Fase 2.1E.3B.2), sin timeout total de
///   petición —la generación dura lo que tarde el motor— y con `read_timeout`
///   como política de inactividad entre lecturas de red.
#[derive(Debug)]
pub struct ChatHttpClient {
    client: reqwest::Client,
    stream_client: reqwest::Client,
}

impl ChatHttpClient {
    /// Cliente con los tiempos de producción de inferencia.
    pub fn new() -> Self {
        Self::with_timeouts(CHAT_CONNECT_TIMEOUT, CHAT_TOTAL_TIMEOUT)
    }

    /// Cliente con tiempos configurables para la ruta no-streaming (usado por
    /// las pruebas). La ruta streaming queda con sus tiempos de producción.
    pub fn with_timeouts(connect: Duration, total: Duration) -> Self {
        Self {
            client: build_client(connect, Some(total), None),
            stream_client: build_client(CHAT_CONNECT_TIMEOUT, None, Some(CHAT_STREAM_IDLE_TIMEOUT)),
        }
    }

    /// Cliente con los tiempos de la ruta streaming configurables (conexión e
    /// inactividad entre lecturas). Usado por las pruebas; la ruta no-streaming
    /// queda con sus tiempos de producción.
    pub fn with_stream_timeouts(connect: Duration, idle: Duration) -> Self {
        Self {
            client: build_client(CHAT_CONNECT_TIMEOUT, Some(CHAT_TOTAL_TIMEOUT), None),
            stream_client: build_client(connect, None, Some(idle)),
        }
    }

    /// Envía una petición de inferencia no streaming al puerto verificado.
    pub async fn send(
        &self,
        port: u16,
        request: &ChatRequest,
    ) -> Result<ChatCompletion, EngineError> {
        parse_completion(&self.send_with(port, request, Default::default()).await?)
    }

    /// Como [`Self::send`], con parámetros propios del motor (`extra`) y la
    /// respuesta entera: la prueba de velocidad lee de ella los `timings`.
    ///
    /// Orden estricto: valida petición y puerto antes de tocar la red; el
    /// cuerpo se serializa y mide aquí (nunca se delega el límite); la URL se
    /// construye internamente.
    pub async fn send_with(
        &self,
        port: u16,
        request: &ChatRequest,
        extra: serde_json::Map<String, Value>,
    ) -> Result<Value, EngineError> {
        let mut payload = request.to_payload()?;
        if let Some(fields) = payload.as_object_mut() {
            fields.extend(extra);
        }
        validate_port(port)?;
        let body = serde_json::to_vec(&payload).map_err(|_| {
            EngineError::InvalidRequest("la petición no pudo serializarse".to_string())
        })?;
        check_size(&payload, body.len())?;

        let url = build_url(port, CHAT_PATH);
        let mut response = self
            .client
            .post(&url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = response.status();
        // Política de redirecciones `none`: un 3xx llega aquí y se rechaza.
        if status.is_redirection() {
            return Err(EngineError::Redirect);
        }
        if !status.is_success() {
            return Err(rejection(response).await);
        }
        if response
            .content_length()
            .is_some_and(|len| len > MAX_CHAT_RESPONSE_BYTES as u64)
        {
            return Err(EngineError::TooLarge);
        }

        // Lectura por partes: el límite se aplica sobre bytes reales, aunque
        // el servidor declare un Content-Length pequeño o ausente.
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(map_reqwest_error)? {
            if bytes.len() + chunk.len() > MAX_CHAT_RESPONSE_BYTES {
                return Err(EngineError::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }

        serde_json::from_slice(&bytes).map_err(|_| EngineError::InvalidJson)
    }

    /// Abre una generación en streaming (Fase 2.1E.3B.2) contra el puerto
    /// verificado y devuelve el lector incremental.
    ///
    /// Orden estricto, igual que la ruta no-streaming: valida petición y
    /// puerto antes de tocar la red; el cuerpo se serializa y mide aquí; la
    /// URL se construye internamente. Además:
    /// - La respuesta debe ser `text/event-stream`: cualquier otro contenido
    ///   se rechaza sin leerlo (`BadStructure`).
    /// - La cancelación se prepara con un testigo compartido (`cancel`): el
    ///   lector lo comprueba antes de cada espera de red y entre eventos. Una
    ///   señal ya publicada antes de la primera lectura aborta el flujo sin
    ///   tocar la red (nunca se envía una petición cancelada de origen).
    pub async fn stream(
        &self,
        port: u16,
        request: &ChatRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<ChatStream, EngineError> {
        self.stream_payload(port, &request.to_payload_stream()?, cancel)
            .await
    }

    /// Lo mismo con el cuerpo ya escrito: el de un turno con herramientas (T8,
    /// fase 2b) lleva más cosas que una pregunta.
    pub(crate) async fn stream_payload(
        &self,
        port: u16,
        payload: &Value,
        cancel: Arc<AtomicBool>,
    ) -> Result<ChatStream, EngineError> {
        validate_port(port)?;
        if cancel.load(Ordering::Relaxed) {
            return Err(EngineError::Cancelled);
        }
        let body = serde_json::to_vec(payload).map_err(|_| {
            EngineError::InvalidRequest("la petición no pudo serializarse".to_string())
        })?;
        check_size(payload, body.len())?;

        let url = build_url(port, CHAT_PATH);
        let response = self
            .stream_client
            .post(&url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .body(body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = response.status();
        // Política de redirecciones `none`: un 3xx llega aquí y se rechaza.
        if status.is_redirection() {
            return Err(EngineError::Redirect);
        }
        if !status.is_success() {
            return Err(rejection(response).await);
        }
        // El flujo debe declararse SSE. Un `Content-Type` distinto (p. ej.
        // JSON de error con código 200) no se interpreta.
        let is_event_stream = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| {
                value
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .eq_ignore_ascii_case("text/event-stream")
            });
        if !is_event_stream {
            return Err(EngineError::BadStructure);
        }

        Ok(ChatStream {
            response,
            parser: SseParser::new(),
            buffered: VecDeque::new(),
            pending_done: false,
            meta_emitted: false,
            finished: false,
            cancel,
        })
    }
}

impl Default for ChatHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Construye un cliente reqwest para el loopback (Fases 2.0 y 2.1E.3B).
/// Sin backend TLS: solo HTTP plano. `total` es el timeout global de la
/// petición; `idle` (Fase 2.1E.3B.2) limita el tiempo entre lecturas del
/// cuerpo (inactividad) sin imponer un tope a la duración total.
fn build_client(
    connect: Duration,
    total: Option<Duration>,
    idle: Option<Duration>,
) -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(connect)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy();
    if let Some(total) = total {
        builder = builder.timeout(total);
    }
    if let Some(idle) = idle {
        builder = builder.read_timeout(idle);
    }
    builder
        .build()
        .expect("el cliente HTTP local debe poder crearse")
}

/// Lector incremental de una generación en streaming (Fase 2.1E.3B.2).
///
/// Entrega eventos en el orden emitido por el motor mediante [`next`](Self::next).
/// `Ok(None)` marca el fin solo tras la señal `[DONE]` (finalización normal,
/// confirmable con [`end`](Self::end)). Cada anomalía se distingue por su
/// código de error (`Disconnected`, `StreamIncomplete`, `Timeout`,
/// `Cancelled`, …) y el texto entregado hasta ese punto es todo lo que hay.
///
/// Puntos de cancelación (preparados para la Fase 2.1E.3B.3): se comprueba el
/// testigo antes de cada espera de red y entre eventos, y la comprobación es
/// no bloqueante. Al cancelarse, la conexión se abandona (`drop` de la
/// respuesta), que es la única vía sin dependencias nuevas para cerrar el
/// stream desde el lado del cliente.
#[derive(Debug)]
pub struct ChatStream {
    response: reqwest::Response,
    parser: SseParser,
    /// Eventos decodificados que el consumidor aún no ha recibido.
    buffered: VecDeque<ChatStreamEvent>,
    /// Se recibió `data: [DONE]` mientras `buffered` seguía en vuelo.
    pending_done: bool,
    /// El motor repite sus metadatos en cada fragmento; el contrato entrega
    /// `Meta` una sola vez, con el primer fragmento que los trae.
    meta_emitted: bool,
    finished: bool,
    cancel: Arc<AtomicBool>,
}

impl ChatStream {
    /// Marca el flujo como terminado (fin anormal) y devuelve el error que lo
    /// provocó: cualquier error devuelto por [`next`](Self::next) deja el
    /// flujo cerrado y `end()` lo refleja como `Aborted` o `Cancelled`.
    fn fail(&mut self, error: EngineError) -> EngineError {
        self.finished = true;
        error
    }

    /// Próximos eventos. Nunca hay un final falso: `Ok(None)` ocurre solo
    /// tras la señal `[DONE]` (finalización normal, confirmable con
    /// [`end`](Self::end) como `Completed`). Cada anomalía tiene su propio
    /// código: `StreamIncomplete` (EOF sin señal del motor), `Disconnected`
    /// (corte violento de la conexión), `Timeout` (inactividad), `Cancelled`
    /// (cancelación) o el error que corresponda. El texto entregado hasta ese
    /// punto es todo lo que hay.
    pub async fn next(&mut self) -> Result<Option<ChatStreamEvent>, EngineError> {
        loop {
            if self.finished {
                return Ok(None);
            }
            if let Some(event) = self.buffered.pop_front() {
                return Ok(Some(event));
            }
            if self.pending_done {
                self.finished = true;
                return Ok(None);
            }
            if self.cancel.load(Ordering::Relaxed) {
                self.finished = true;
                return Err(EngineError::Cancelled);
            }
            let chunk = match self.response.chunk().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => {
                    // EOF sin `[DONE]`: la señal documentada del motor no llegó.
                    self.finished = true;
                    return Err(EngineError::StreamIncomplete);
                }
                Err(error) => {
                    self.finished = true;
                    return Err(map_stream_error(error));
                }
            };
            let events = self
                .parser
                .push(&chunk)
                .map_err(|error| self.fail(map_sse_error(error)))?;
            for data in events {
                if data == SSE_DONE {
                    // Señal documentada de finalización: no se decodifica.
                    self.pending_done = true;
                    break;
                }
                let json = serde_json::from_str::<Value>(&data)
                    .map_err(|_| self.fail(EngineError::InvalidJson))?;
                let chunk_events = parse_stream_chunk(&json).map_err(|error| self.fail(error))?;
                for event in chunk_events {
                    // El contrato documentado: el motor repite `id`/`model` en
                    // cada fragmento; `Meta` se entrega solo la primera vez.
                    if matches!(event, ChatStreamEvent::Meta { .. }) {
                        if self.meta_emitted {
                            continue;
                        }
                        self.meta_emitted = true;
                    }
                    self.buffered.push_back(event);
                }
            }
        }
    }

    /// Declaración de cómo terminó el flujo, tras el `None` o el error.
    pub fn end(&self) -> ChatStreamEnd {
        if self.pending_done {
            ChatStreamEnd::Completed
        } else if self.cancel.load(Ordering::Relaxed) {
            ChatStreamEnd::Cancelled
        } else if self.finished {
            // El flujo se cortó (EOF, error de lectura o límite).
            ChatStreamEnd::Aborted
        } else {
            ChatStreamEnd::InProgress
        }
    }
}

/// Cómo terminó una generación en streaming (Fase 2.1E.3B.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatStreamEnd {
    /// `data: [DONE]`: finalización normal confirmada por el motor.
    Completed,
    /// Cancelación solicitada por la app (Fase 2.1E.3B.3).
    Cancelled,
    /// El flujo se cortó antes de tiempo: desconexión, EOF sin señal o un trozo
    /// desmesurado.
    Aborted,
    /// La generación sigue viva (el lector no ha terminado).
    InProgress,
}

fn map_sse_error(error: SseProtocolError) -> EngineError {
    match error {
        SseProtocolError::LineTooLong | SseProtocolError::EventTooLarge => EngineError::TooLarge,
        SseProtocolError::InvalidUtf8 => EngineError::InvalidJson,
    }
}

/// Errores tras aceptar la respuesta: un fallo al leer el cuerpo (cierre
/// violento, error de transporte) es una desconexión, no un fallo de conexión.
/// Errores tras aceptar la respuesta: un fallo al leer el cuerpo (cierre
/// violento, EOF a mitad de chunking, error de transporte) es una
/// desconexión, no un fallo de conexión. En reqwest 0.12 el EOF inesperado del
/// transfer-encoding llega envuelto como `Decode`, no como `Body`, así que se
/// comprueban ambas clases.
fn map_stream_error(error: reqwest::Error) -> EngineError {
    if error.is_timeout() {
        EngineError::Timeout
    } else if error.is_body() || error.is_decode() || error.is_connect() {
        EngineError::Disconnected
    } else {
        EngineError::Other
    }
}

fn map_reqwest_error(error: reqwest::Error) -> EngineError {
    if error.is_timeout() {
        EngineError::Timeout
    } else if error.is_connect() {
        EngineError::Unreachable
    } else if error.is_redirect() {
        EngineError::Redirect
    } else {
        EngineError::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request() -> ChatRequest {
        ChatRequest {
            model: "Qwen3.8-Flash-Next UD-IQ2_XS".to_string(),
            messages: vec![
                ChatMessage::new(ChatRole::System, "Responde breve.".to_string()),
                ChatMessage::new(ChatRole::User, "Hola".to_string()),
            ],
            temperature: None,
            max_tokens: None,
            thinking: None,
        }
    }

    #[test]
    fn solo_las_imagenes_pueden_pesar_mas() {
        let with = |content: Value| json!({ "messages": [{ "role": "user", "content": content }] });
        let (text, pictures) = (with(json!("hola")), with(json!([{ "type": "image_url" }])));
        assert!(check_size(&text, MAX_REQUEST_BYTES).is_ok());
        assert!(check_size(&text, MAX_REQUEST_BYTES + 1).is_err());
        assert!(check_size(&pictures, MAX_REQUEST_BYTES + MAX_PICTURES_BYTES).is_ok());
        assert!(check_size(&pictures, MAX_REQUEST_BYTES + MAX_PICTURES_BYTES + 1).is_err());
    }

    #[test]
    fn una_imagen_ocupa_segun_lo_que_mide() {
        let mut message = ChatMessage::new(ChatRole::User, "doce letras.");
        assert_eq!(message.about_tokens(3), 4);
        // Una pantalla completa: llama.cpp cuenta 2.040 con Ornith.
        message
            .pictures
            .push(Picture::new("image/png", b"x", 1_920, 1_080));
        assert_eq!(message.about_tokens(3), 4 + 2_040);
    }

    fn client() -> ChatHttpClient {
        ChatHttpClient::with_timeouts(Duration::from_millis(500), Duration::from_millis(1000))
    }

    fn json_ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    /// Fixture fiel de una respuesta no-streaming de Basalt 0.5.7 (campos
    /// reales verificados; ningún dato simulado se usa como métrica real).
    fn completion_body() -> &'static str {
        r#"{"id":"chatcmpl-1","object":"chat.completion","created":1796000000,
        "model":"Qwen3.8-Flash-Next UD-IQ2_XS",
        "choices":[{"index":0,"message":{"role":"assistant","content":"Hola. "},
        "finish_reason":"stop"}],
        "usage":{"prompt_tokens":21,"completion_tokens":4,"total_tokens":25}}"#
    }

    // ---------- Validación de la petición (nunca llega al motor si falla) --

    #[test]
    fn una_peticion_minima_es_valida() {
        request().validate().expect("petición mínima válida");
    }

    #[test]
    fn rechaza_modelo_vacio_o_con_control() {
        let mut r = request();
        r.model = "  ".to_string();
        assert_eq!(
            r.validate().err().unwrap().code(),
            "invalidRequest",
            "modelo vacío"
        );
        let mut r = request();
        r.model = "modelo\nmalicioso".to_string();
        assert_eq!(
            r.validate().err().unwrap().code(),
            "invalidRequest",
            "caracteres de control"
        );
        let mut r = request();
        r.model = "m".repeat(MAX_MODEL_CHARS + 1);
        assert_eq!(
            r.validate().err().unwrap().code(),
            "invalidRequest",
            "modelo demasiado largo"
        );
    }

    #[test]
    fn rechaza_conversaciones_fuera_de_limites() {
        let mut r = request();
        r.messages = Vec::new();
        assert_eq!(
            r.validate().err().unwrap().code(),
            "invalidRequest",
            "conversación vacía"
        );

        let mut r = request();
        r.messages = vec![ChatMessage::new(ChatRole::User, "x".repeat(MAX_MESSAGE_CHARS + 1)); 1];
        assert_eq!(
            r.validate().err().unwrap().code(),
            "invalidRequest",
            "mensaje demasiado largo"
        );

        let mut r = request();
        r.messages = vec![ChatMessage::new(ChatRole::User, "x"); MAX_MESSAGES + 1];
        assert_eq!(
            r.validate().err().unwrap().code(),
            "invalidRequest",
            "demasiados mensajes"
        );
    }

    #[test]
    fn rechaza_parametros_fuera_del_rango_del_motor() {
        for temperature in [-0.1f64, 2.1, f64::NAN, f64::INFINITY] {
            let mut r = request();
            r.temperature = Some(temperature);
            assert_eq!(
                r.validate().err().unwrap().code(),
                "invalidRequest",
                "temperatura {temperature} debe rechazarse"
            );
        }
        for temperature in [0.0f64, 0.7, 2.0] {
            let mut r = request();
            r.temperature = Some(temperature);
            r.validate()
                .unwrap_or_else(|_| panic!("temperatura {temperature} debe aceptarse"));
        }
        for max_tokens in [0u32, MAX_OUTPUT_TOKENS + 1] {
            let mut r = request();
            r.max_tokens = Some(max_tokens);
            assert_eq!(
                r.validate().err().unwrap().code(),
                "invalidRequest",
                "max_tokens {max_tokens} debe rechazarse"
            );
        }
    }

    #[test]
    fn el_payload_fija_stream_false_y_omite_parametros_no_fijados() {
        let payload = request().to_payload().expect("serializable");
        assert_eq!(payload["stream"], json!(false));
        assert_eq!(payload["model"], request().model);
        assert!(payload.get("temperature").is_none());
        assert!(payload.get("max_tokens").is_none());
        let messages = payload["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[0]["content"], "Responde breve.");
        assert_eq!(messages[1]["role"], "user");
    }

    #[test]
    fn el_payload_incluye_los_parametros_fijados() {
        let mut r = request();
        r.temperature = Some(0.7);
        r.max_tokens = Some(512);
        let payload = r.to_payload().expect("serializable");
        assert_eq!(payload["temperature"], json!(0.7));
        assert_eq!(payload["max_tokens"], json!(512));
    }

    // ---------- Parseo de la respuesta (nunca inventa métricas) ------------

    #[test]
    fn parsea_la_respuesta_real_de_basalt() {
        let value: Value = serde_json::from_str(completion_body()).unwrap();
        let completion = parse_completion(&value).expect("respuesta válida");
        assert_eq!(completion.id.as_deref(), Some("chatcmpl-1"));
        assert_eq!(
            completion.model.as_deref(),
            Some("Qwen3.8-Flash-Next UD-IQ2_XS")
        );
        assert_eq!(completion.created, Some(1796000000));
        assert_eq!(completion.content, "Hola. ");
        assert_eq!(completion.finish_reason.as_deref(), Some("stop"));
        let usage = completion.usage.expect("usage presente");
        assert_eq!(usage.prompt_tokens, 21);
        assert_eq!(usage.completion_tokens, 4);
        assert_eq!(usage.total_tokens, 25);
    }

    #[test]
    fn sin_usage_no_se_inventan_las_metricas() {
        let value = json!({
            "id": "c1",
            "choices": [{ "message": { "role": "assistant", "content": "x" } }]
        });
        let completion = parse_completion(&value).expect("usage es opcional");
        assert_eq!(completion.usage, None);
        assert_eq!(completion.finish_reason, None);
    }

    #[test]
    fn total_tokens_se_deriva_si_el_motor_no_lo_devuelve() {
        let value = json!({
            "choices": [{ "message": { "role": "assistant", "content": "x" } }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 5 }
        });
        let completion = parse_completion(&value).expect("usage parcial es válido");
        let usage = completion.usage.unwrap();
        assert_eq!(usage.total_tokens, 15);
    }

    #[test]
    fn usage_incompleto_no_es_usage() {
        // Un usage sin componentes fiables no debe producir métricas parciales.
        let value = json!({
            "choices": [{ "message": { "role": "assistant", "content": "x" } }],
            "usage": { "completion_tokens": 5 }
        });
        let completion = parse_completion(&value).expect("usage ausente es válido");
        assert_eq!(completion.usage, None);
    }

    #[test]
    fn finish_reason_cancel_se_normaliza_a_stop() {
        assert_eq!(normalize_finish_reason("cancel"), "stop");
        assert_eq!(normalize_finish_reason("stop"), "stop");
        assert_eq!(normalize_finish_reason("length"), "length");
        let value = json!({
            "choices": [{
                "message": { "role": "assistant", "content": "parcial" },
                "finish_reason": "cancel"
            }]
        });
        let completion = parse_completion(&value).expect("cancel es válido");
        assert_eq!(completion.finish_reason.as_deref(), Some("stop"));
    }

    #[test]
    fn estructura_inesperada_es_bad_structure() {
        for value in [
            json!({}),
            json!([]),
            json!({ "choices": [] }),
            json!({ "choices": [{ "message": { "role": "assistant" } }] }),
            json!({ "choices": [{ "message": { "content": 42 } }] }),
        ] {
            assert_eq!(
                parse_completion(&value),
                Err(EngineError::BadStructure),
                "estructura debería rechazarse: {value}"
            );
        }
    }

    #[test]
    fn content_multibyte_se_conserva() {
        let value = json!({
            "choices": [{ "message": { "role": "assistant", "content": "ñ→漢🔥" } }]
        });
        let completion = parse_completion(&value).expect("UTF-8 válido");
        assert_eq!(completion.content, "ñ→漢🔥");
    }

    // ---------- Cliente contra servidores de diagnóstico controlados -------
    // Ninguna prueba toca el Basalt de desarrollo (127.0.0.1:8081): todos los
    // servidores levantan en puertos efímeros propios de las pruebas.

    use crate::engines::http::test_server::spawn_capturing;

    #[tokio::test]
    async fn envia_post_a_la_ruta_fija_con_cuerpo_valido() {
        let body = completion_body().to_string();
        let (port, captured) = spawn_capturing(move |method, path, request_body| {
            assert_eq!(method, "POST");
            assert_eq!(path, CHAT_PATH);
            // El cuerpo recibido debe ser la petición serializada.
            let payload: Value = serde_json::from_str(request_body).expect("JSON enviado");
            assert_eq!(payload["stream"], json!(false));
            assert_eq!(payload["messages"].as_array().unwrap().len(), 2);
            json_ok(&body).into_bytes()
        });
        let completion = client()
            .send(port, &request())
            .await
            .expect("generación válida");
        assert_eq!(completion.content, "Hola. ");
        assert_eq!(completion.usage.unwrap().total_tokens, 25);
        let captured = captured.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].0, "POST");
        assert_eq!(captured[0].1, CHAT_PATH);
    }

    #[tokio::test]
    async fn una_peticion_invalida_no_toca_la_red() {
        let body = completion_body().to_string();
        let (port, captured) = spawn_capturing(move |_, _, _| json_ok(&body).into_bytes());
        let mut invalid = request();
        invalid.messages = Vec::new();
        let error = client()
            .send(port, &invalid)
            .await
            .expect_err("debe rechazarse antes de enviar");
        assert_eq!(error.code(), "invalidRequest");
        assert!(
            captured.lock().unwrap().is_empty(),
            "el motor no debe recibir la petición inválida"
        );
    }

    #[tokio::test]
    async fn nunca_consulta_un_puerto_invalido() {
        // Sin servidor: si intentara conectar, fallaría por otro motivo.
        let error = client()
            .send(80, &request())
            .await
            .expect_err("puerto reservado");
        assert_eq!(error.code(), "invalidPort");
    }

    #[tokio::test]
    async fn un_error_http_se_propaga_con_el_codigo() {
        let (port, captured) = spawn_capturing(|_, _, _| {
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n"
                .as_bytes()
                .to_vec()
        });
        let error = client()
            .send(port, &request())
            .await
            .expect_err("500 debería fallar");
        assert_eq!(error, EngineError::HttpStatus(500));
        assert_eq!(captured.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn un_json_malformado_es_un_error() {
        let body = "{no json!!";
        let (port, _captured) = spawn_capturing(move |_, _, _| {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
        });
        let error = client()
            .send(port, &request())
            .await
            .expect_err("no debería aceptar JSON inválido");
        assert_eq!(error.code(), "invalidJson");
    }

    #[tokio::test]
    async fn limita_el_tamano_de_la_respuesta() {
        // Respuesta real que supera el límite (4 MiB + margen), sin
        // Content-Length: el límite debe aplicarse sobre bytes reales.
        let padding = "x".repeat(MAX_CHAT_RESPONSE_BYTES + 1024);
        let body = format!(
            r#"{{"choices":[{{"message":{{"role":"assistant","content":"{padding}"}}}}]}}"#
        );
        let (port, _captured) = spawn_capturing(move |_, _, _| {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}"
            )
            .into_bytes()
        });
        let error = client()
            .send(port, &request())
            .await
            .expect_err("debería rechazar la respuesta gigante");
        assert_eq!(error.code(), "tooLarge");
    }

    #[tokio::test]
    async fn agota_el_tiempo_de_espera() {
        let (port, _captured) = spawn_capturing(|_, _, _| {
            // Acepta la conexión y lee la petición, pero nunca responde.
            std::thread::sleep(Duration::from_secs(5));
            Vec::new()
        });
        let error = client()
            .send(port, &request())
            .await
            .expect_err("debería expirar");
        assert_eq!(error.code(), "timeout");
    }

    #[tokio::test]
    async fn un_servidor_no_disponible_falla_de_forma_acotada() {
        // Puerto recién cerrado: nadie escucha.
        let listener =
            std::net::TcpListener::bind("127.0.0.1:0").expect("debería poder reservar un puerto");
        let port = listener
            .local_addr()
            .expect("dirección local disponible")
            .port();
        drop(listener);
        let error = client()
            .send(port, &request())
            .await
            .expect_err("no debería haber servidor");
        // En Windows un puerto loopback cerrado puede manifestarse como
        // timeout (el firewall local descarta el SYN) en lugar de unreachable.
        assert!(
            matches!(error.code(), "unreachable" | "timeout"),
            "se esperaba unreachable o timeout, obtenido {}",
            error.code()
        );
    }

    // ======================================================================
    // Streaming SSE (Fase 2.1E.3B.2)
    // ======================================================================
    // Ninguna prueba toca el Basalt de desarrollo (127.0.0.1:8081): todos los
    // servidores levantan en puertos efímeros propios de las pruebas.

    use crate::engines::http::test_server::{chunked_response, full_response, spawn_chunked};

    /// Cliente de pruebas para la ruta streaming: tiempos cortos pero con
    /// margen para servidores locales que escriben fragmentos lentos.
    fn stream_client() -> ChatHttpClient {
        ChatHttpClient::with_stream_timeouts(Duration::from_millis(500), Duration::from_secs(5))
    }

    /// Cabecera SSE con transfer-encoding chunked; el cierre del cuerpo lo
    /// controla `spawn_chunked` con su parámetro `terminate`.
    fn sse_header() -> Vec<u8> {
        chunked_response("200 OK", "text/event-stream")
    }

    fn meta_chunk() -> String {
        let chunk = json!({
            "id": "chatcmpl-9",
            "model": "Qwen3.8-Flash-Next UD-IQ2_XS",
            "created": 1796000123,
            "choices": [{ "index": 0, "delta": {} }],
        });
        format!("data: {chunk}\n\n")
    }

    fn delta_chunk(content: &str, reasoning: Option<&str>) -> String {
        let mut delta = serde_json::Map::new();
        if let Some(reasoning) = reasoning {
            delta.insert("reasoning_content".to_string(), json!(reasoning));
        }
        if !content.is_empty() {
            delta.insert("content".to_string(), json!(content));
        }
        // Fragmento mínimo, sin metadatos: estos viajan en `meta_chunk` y su
        // duplicación en cada fragmento la cubre
        // `la_peticion_de_streaming_llega_con_stream_true`.
        let chunk = json!({ "choices": [{ "index": 0, "delta": Value::Object(delta) }] });
        format!("data: {chunk}\n\n")
    }

    fn finish_chunk(reason: &str) -> String {
        let chunk = json!({
            "choices": [{ "index": 0, "delta": {}, "finish_reason": reason }],
        });
        format!("data: {chunk}\n\n")
    }

    fn metrics_chunk(usage: Value, timings: Value) -> String {
        let chunk = json!({
            "choices": [{ "index": 0, "delta": {} }],
            "usage": usage,
            "timings": timings,
        });
        format!("data: {chunk}\n\n")
    }

    fn done_chunk() -> String {
        "data: [DONE]\n\n".to_string()
    }

    fn sse_chunks(events: &[String]) -> Vec<Vec<u8>> {
        events
            .iter()
            .map(|event| event.as_bytes().to_vec())
            .collect()
    }

    fn no_waits(count: usize) -> Vec<Duration> {
        vec![Duration::ZERO; count]
    }

    async fn collect_events(stream: &mut ChatStream) -> Result<Vec<ChatStreamEvent>, EngineError> {
        let mut events = Vec::new();
        while let Some(event) = stream.next().await? {
            events.push(event);
        }
        Ok(events)
    }

    // ---------- Petición: el streaming pide explícitamente stream: true ----

    #[test]
    fn el_payload_de_streaming_fija_stream_true() {
        let payload = request().to_payload_stream().expect("serializable");
        assert_eq!(payload["stream"], json!(true));
        assert_eq!(payload["model"], request().model);
        assert!(payload.get("temperature").is_none());
        assert_eq!(payload["messages"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn la_peticion_de_streaming_llega_con_stream_true() {
        let mut body = sse_chunks(&[
            meta_chunk(),
            delta_chunk("Hola", None),
            finish_chunk("stop"),
            done_chunk(),
        ]);
        let body_bytes: Vec<u8> = body.drain(..).flatten().collect();
        let (port, captured) = spawn_capturing(move |method, path, request_body| {
            assert_eq!(method, "POST");
            assert_eq!(path, CHAT_PATH);
            let payload: Value = serde_json::from_str(request_body).expect("JSON enviado");
            assert_eq!(payload["stream"], json!(true));
            full_response("200 OK", "text/event-stream", &body_bytes)
        });
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert_eq!(stream.end(), ChatStreamEnd::InProgress);
        let events = collect_events(&mut stream).await.expect("flujo completo");
        assert_eq!(
            events,
            vec![
                ChatStreamEvent::Meta {
                    id: Some("chatcmpl-9".to_string()),
                    model: Some("Qwen3.8-Flash-Next UD-IQ2_XS".to_string()),
                    created: Some(1796000123),
                },
                ChatStreamEvent::Delta {
                    content: Some("Hola".to_string()),
                    reasoning_content: None,
                },
                ChatStreamEvent::Finish {
                    finish_reason: Some("stop".to_string()),
                    usage: None,
                    timings: None,
                },
            ],
            "eventos en el orden del motor"
        );
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
        assert_eq!(captured.lock().unwrap().len(), 1);
    }

    #[test]
    fn el_contrato_de_eventos_es_serializable_en_camel_case() {
        // El contrato se reutilizará tal cual como carga IPC (Fase 3B.3).
        let value = serde_json::to_value(&ChatStreamEvent::Delta {
            content: Some("hola".to_string()),
            reasoning_content: Some("pienso".to_string()),
        })
        .unwrap();
        assert_eq!(
            value,
            json!({ "type": "delta", "content": "hola", "reasoningContent": "pienso" })
        );
        let value = serde_json::to_value(&ChatStreamEvent::Finish {
            finish_reason: Some("stop".to_string()),
            usage: None,
            timings: None,
        })
        .unwrap();
        assert_eq!(
            value,
            json!({ "type": "finish", "finishReason": "stop", "usage": null, "timings": null })
        );
    }

    #[test]
    fn un_fragmento_sin_carga_no_produce_eventos() {
        let events = parse_stream_chunk(&json!({
            "id": "chatcmpl-9",
            "choices": [{ "index": 0, "delta": {} }]
        }))
        .expect("fragmento legítimo sin carga");
        assert_eq!(events.len(), 1, "solo los metadatos del fragmento");
    }

    // ---------- Fragmentación arbitraria de la red -------------------------

    #[tokio::test]
    async fn cada_lectura_puede_ser_un_evento_incompleto() {
        // Cada evento del motor viaja partido en dos lecturas de red: el
        // parser debe ensamblar sin emitir nada hasta el evento completo.
        let meta = meta_chunk();
        let delta = delta_chunk("Mundo", None);
        let finish = finish_chunk("stop");
        let body = vec![
            meta[..meta.len() / 2].as_bytes().to_vec(),
            meta[meta.len() / 2..].as_bytes().to_vec(),
            delta[..delta.len() / 2].as_bytes().to_vec(),
            delta[delta.len() / 2..].as_bytes().to_vec(),
            finish.as_bytes().to_vec(),
            done_chunk().as_bytes().to_vec(),
        ];
        let port = spawn_chunked(sse_header(), body, no_waits(6), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream).await.expect("flujo ensamblado");
        assert_eq!(events.len(), 3);
        assert_eq!(
            events[1],
            ChatStreamEvent::Delta {
                content: Some("Mundo".to_string()),
                reasoning_content: None,
            }
        );
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    #[tokio::test]
    async fn varios_eventos_pueden_llegar_en_una_sola_lectura() {
        // Meta + dos deltas + finish + [DONE] en un único fragmento de red:
        // el lector debe repartirlos en orden y reconocer el fin.
        let joined: Vec<u8> = [
            meta_chunk(),
            delta_chunk("Hola", None),
            delta_chunk(" mundo", None),
            finish_chunk("stop"),
            done_chunk(),
        ]
        .join("")
        .into_bytes();
        let port = spawn_chunked(sse_header(), vec![joined], no_waits(1), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream).await.expect("flujo completo");
        assert_eq!(events.len(), 4);
        assert_eq!(
            events[1..3],
            [
                ChatStreamEvent::Delta {
                    content: Some("Hola".to_string()),
                    reasoning_content: None,
                },
                ChatStreamEvent::Delta {
                    content: Some(" mundo".to_string()),
                    reasoning_content: None,
                },
            ],
            "el orden de concatenación debe preservarse"
        );
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    #[tokio::test]
    async fn un_caracter_utf8_partido_entre_lecturas_se_reensambla() {
        // La UTF-8 de '你' (E4 BD A0) se parte entre dos lecturas: nunca debe
        // aparecer texto corrupto ni un error de decodificación.
        let event = delta_chunk("你好🔥ñ", None);
        let bytes = event.as_bytes();
        let start = bytes.windows(3).position(|w| w == "你".as_bytes()).unwrap();
        assert!(start + 1 < bytes.len());
        let body = vec![
            bytes[..start + 1].to_vec(),
            bytes[start + 1..].to_vec(),
            done_chunk().into_bytes(),
        ];
        let port = spawn_chunked(sse_header(), body, no_waits(3), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream)
            .await
            .expect("UTF-8 reensamblada");
        assert_eq!(
            events[0],
            ChatStreamEvent::Delta {
                content: Some("你好🔥ñ".to_string()),
                reasoning_content: None,
            }
        );
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    #[tokio::test]
    async fn lf_y_crlf_y_comentarios_de_keep_alive_se_aceptan() {
        // El contrato documenta `data: {json}\n\n` y comentarios `: keep-alive`.
        // El lector debe tolerar terminadores CRLF y descartar comentarios.
        let body: Vec<u8> = [
            ": keep-alive\r\n\r\n".to_string(),
            meta_chunk().replace("\n\n", "\r\n\r\n"),
            "\n".to_string(),
            delta_chunk("ñ con eñe → ✓", None).replace("\n\n", "\r\n\r\n"),
            ": ping\n\n".to_string(),
            finish_chunk("stop").replace("\n\n", "\r\n\r\n"),
            done_chunk().replace("\n\n", "\r\n\r\n"),
        ]
        .join("")
        .into_bytes();
        let port = spawn_chunked(sse_header(), vec![body], no_waits(1), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream)
            .await
            .expect("CRLF y comentarios OK");
        assert_eq!(events.len(), 3, "Meta + Delta + Finish");
        assert_eq!(
            events[1],
            ChatStreamEvent::Delta {
                content: Some("ñ con eñe → ✓".to_string()),
                reasoning_content: None,
            },
            "el texto unicode debe conservarse intacto"
        );
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    // ---------- Contenido, razonamiento y métricas --------------------------

    #[tokio::test]
    async fn content_y_reasoning_viajan_separados_y_en_orden() {
        let events_in = vec![
            meta_chunk(),
            delta_chunk("", Some("primero pienso")),
            delta_chunk("luego digo", None),
            delta_chunk("", Some("ahora reviso")),
            finish_chunk("stop"),
            done_chunk(),
        ];
        let port = spawn_chunked(
            sse_header(),
            sse_chunks(&events_in),
            no_waits(events_in.len()),
            true,
        );
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream).await.expect("flujo completo");
        assert_eq!(
            events[1..4],
            [
                ChatStreamEvent::Delta {
                    content: None,
                    reasoning_content: Some("primero pienso".to_string()),
                },
                ChatStreamEvent::Delta {
                    content: Some("luego digo".to_string()),
                    reasoning_content: None,
                },
                ChatStreamEvent::Delta {
                    content: None,
                    reasoning_content: Some("ahora reviso".to_string()),
                },
            ]
        );
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    #[tokio::test]
    async fn usage_y_timings_del_motor_se_entregan_sin_duplicar() {
        // Fragmento final con métricas aparte + cierre aparte: un `Metrics` y
        // un `Finish`, sin inventar nada.
        let usage = json!({
            "prompt_tokens": 21, "completion_tokens": 4, "total_tokens": 25, "desconocido": 1
        });
        let timings = json!({
            "prompt_ms": 120.5,
            "predicted_per_second": 18.4,
            "predicted_ms": 217.0,
            "campo_desconocido": "se ignora"
        });
        let events_in = vec![
            meta_chunk(),
            delta_chunk("Hola. ", None),
            metrics_chunk(usage.clone(), timings.clone()),
            finish_chunk("stop"),
            done_chunk(),
        ];
        let port = spawn_chunked(
            sse_header(),
            sse_chunks(&events_in),
            no_waits(events_in.len()),
            true,
        );
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream).await.expect("flujo completo");
        assert_eq!(events.len(), 4);
        let ChatStreamEvent::Metrics { usage, timings } = &events[2] else {
            panic!("se esperaba Metrics, obtenido {:?}", events[2]);
        };
        let usage = usage.as_ref().expect("usage del motor");
        assert_eq!(
            (
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.total_tokens
            ),
            (21, 4, 25)
        );
        let timings = timings.as_ref().expect("timings del motor");
        assert_eq!(timings.prompt_ms, Some(120.5));
        assert_eq!(timings.predicted_per_second, Some(18.4));
        assert_eq!(timings.predicted_ms, Some(217.0));
        assert_eq!(
            timings.predicted_per_token_ms, None,
            "lo que el motor no dio no existe"
        );
        let ChatStreamEvent::Finish {
            finish_reason,
            usage,
            timings,
        } = &events[3]
        else {
            panic!("se esperaba Finish, obtenido {:?}", events[3]);
        };
        assert_eq!(finish_reason.as_deref(), Some("stop"));
        assert!(
            usage.is_none() && timings.is_none(),
            "sin duplicación de métricas"
        );
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    #[tokio::test]
    async fn metricas_en_el_mismo_fragmento_del_cierre_viajan_en_finish() {
        // usage+timings en el fragmento con finish_reason: se integran en el
        // `Finish` y no se emite un `Metrics` adicional.
        let chunk = json!({
            "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 },
            "timings": { "predicted_per_second": 20.0 }
        });
        let events_in = vec![
            delta_chunk("Hola. ", None),
            format!("data: {chunk}\n\n"),
            done_chunk(),
        ];
        let port = spawn_chunked(
            sse_header(),
            sse_chunks(&events_in),
            no_waits(events_in.len()),
            true,
        );
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream).await.expect("flujo completo");
        assert_eq!(events.len(), 2);
        let ChatStreamEvent::Finish {
            finish_reason,
            usage,
            timings,
        } = &events[1]
        else {
            panic!("se esperaba Finish integrado, obtenido {:?}", events[1]);
        };
        assert_eq!(finish_reason.as_deref(), Some("stop"));
        assert_eq!(usage.as_ref().unwrap().total_tokens, 15);
        assert_eq!(timings.as_ref().unwrap().predicted_per_second, Some(20.0));
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    #[tokio::test]
    async fn sin_metricas_del_motor_no_se_inventan() {
        let events_in = vec![
            delta_chunk("Hola", None),
            finish_chunk("length"),
            done_chunk(),
        ];
        let port = spawn_chunked(
            sse_header(),
            sse_chunks(&events_in),
            no_waits(events_in.len()),
            true,
        );
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream).await.expect("flujo completo");
        assert_eq!(events.len(), 2, "ningún Metrics fantasma");
        let ChatStreamEvent::Finish {
            finish_reason,
            usage,
            timings,
        } = &events[1]
        else {
            panic!("se esperaba Finish");
        };
        assert_eq!(finish_reason.as_deref(), Some("length"));
        assert!(usage.is_none() && timings.is_none());
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    #[tokio::test]
    async fn en_streaming_finish_reason_cancel_se_normaliza_a_stop() {
        // Contratos verificados: el motor usa "cancel" al cortar por usuario y
        // eso es indistinguible de un cierre normal desde el transporte.
        let events_in = vec![
            delta_chunk("parcial", None),
            finish_chunk("cancel"),
            done_chunk(),
        ];
        let port = spawn_chunked(
            sse_header(),
            sse_chunks(&events_in),
            no_waits(events_in.len()),
            true,
        );
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream).await.expect("flujo completo");
        assert_eq!(events.len(), 2);
        let ChatStreamEvent::Finish { finish_reason, .. } = &events[1] else {
            panic!("se esperaba Finish");
        };
        assert_eq!(finish_reason.as_deref(), Some("stop"));
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    // ---------- Anomalías del flujo -----------------------------------------

    #[tokio::test]
    async fn un_json_invalido_en_evento_es_invalid_json() {
        let body = vec![
            meta_chunk().into_bytes(),
            "data: {esto no es json!!}\n\n".as_bytes().to_vec(),
            done_chunk().into_bytes(),
        ];
        let port = spawn_chunked(sse_header(), body, no_waits(3), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Meta { .. }))
        ));
        let error = stream.next().await.expect_err("evento corrupto");
        assert_eq!(error.code(), "invalidJson");
        assert_eq!(stream.end(), ChatStreamEnd::Aborted);
    }

    #[tokio::test]
    async fn un_evento_de_error_del_motor_abortar_el_fluxo() {
        // Contrato verificado: el motor puede emitir `{"error": {...}}` en
        // mitad del flujo; debe distinguirse de un corte de transporte.
        let body = vec![
            meta_chunk().into_bytes(),
            delta_chunk("parcial", None).into_bytes(),
            "data: {\"error\":{\"message\":\"el motor abortó la generación\"}}\n\n"
                .as_bytes()
                .to_vec(),
        ];
        let port = spawn_chunked(sse_header(), body, no_waits(3), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Meta { .. }))
        ));
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Delta { .. }))
        ));
        let error = stream.next().await.expect_err("error del motor");
        assert_eq!(error.code(), "streamAborted");
        assert!(
            error.to_string().contains("el motor abortó la generación"),
            "el motivo del motor debe conservarse: {error}"
        );
        assert_eq!(stream.end(), ChatStreamEnd::Aborted);
    }

    #[tokio::test]
    async fn campos_desconocidos_del_motor_se_ignoran() {
        // Versiones futuras del motor pueden añadir claves: se ignoran sin
        // error y sin interpretarlas.
        let chunk = json!({
            "id": "chatcmpl-9",
            "unknown_field": [1, 2, 3],
            "choices": [{
                "index": 0,
                "delta": { "content": "ok", "weird": { "n": 1 } },
                "extra": true
            }]
        });
        let body = vec![
            format!("data: {chunk}\n\n").into_bytes(),
            done_chunk().into_bytes(),
        ];
        let port = spawn_chunked(sse_header(), body, no_waits(2), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        let events = collect_events(&mut stream)
            .await
            .expect("desconocidos ignorados");
        assert_eq!(events.len(), 2, "Meta + Delta, nada más");
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    // ---------- Distinción de finales: normal / incompleto / corte ----------

    #[tokio::test]
    async fn eof_sin_done_es_respuesta_incompleta() {
        // El servidor termina la conexión limpiamente (chunk final) sin haber
        // enviado `data: [DONE]`: no es una desconexión, falta la señal.
        let body = sse_chunks(&[
            meta_chunk(),
            delta_chunk("parcial", None),
            finish_chunk("stop"),
        ]);
        let port = spawn_chunked(sse_header(), body, no_waits(3), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Meta { .. }))
        ));
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Delta { .. }))
        ));
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Finish { .. }))
        ));
        let error = stream.next().await.expect_err("EOF sin señal");
        assert_eq!(error.code(), "streamIncomplete");
        assert_eq!(stream.end(), ChatStreamEnd::Aborted);
    }

    #[tokio::test]
    async fn corte_de_conexion_en_mitad_es_desconexion() {
        // Sin chunk final HTTP: el transporte se corta de golpe, el cuerpo
        // queda truncado. Debe distinguirse de `streamIncomplete`.
        let body = sse_chunks(&[meta_chunk(), delta_chunk("parcial", None)]);
        let port = spawn_chunked(sse_header(), body, no_waits(2), false);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Meta { .. }))
        ));
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Delta { .. }))
        ));
        let error = stream.next().await.expect_err("corte violento");
        assert_eq!(error.code(), "disconnected");
        assert_eq!(stream.end(), ChatStreamEnd::Aborted);
    }

    #[tokio::test]
    async fn la_inactividad_del_motor_agota_el_timeout_de_lectura() {
        // El motor envía un evento y luego calla: el read_timeout (política de
        // inactividad) debe cortar.
        let body = vec![meta_chunk().into_bytes(), done_chunk().into_bytes()];
        let port = spawn_chunked(
            sse_header(),
            body,
            vec![Duration::ZERO, Duration::from_secs(3)],
            true,
        );
        let client = ChatHttpClient::with_stream_timeouts(
            Duration::from_millis(500),
            Duration::from_millis(400),
        );
        let mut stream = client
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Meta { .. }))
        ));
        let error = stream.next().await.expect_err("motor callado");
        assert_eq!(error.code(), "timeout");
        assert_eq!(stream.end(), ChatStreamEnd::Aborted);
    }

    /// Cuenta los trozos de texto hasta que el flujo acaba, y dice cómo.
    async fn read_all(stream: &mut ChatStream) -> (usize, Result<(), EngineError>) {
        let mut pieces = 0;
        loop {
            match stream.next().await {
                Ok(Some(ChatStreamEvent::Delta { .. })) => pieces += 1,
                Ok(Some(_)) => {}
                Ok(None) => return (pieces, Ok(())),
                Err(error) => return (pieces, Err(error)),
            }
        }
    }

    #[tokio::test]
    async fn mientras_el_motor_escriba_no_hay_tope_de_tiempo() {
        // Un trozo cada 100 ms, muy por debajo del plazo de silencio (500 ms) y durante
        // cinco veces ese plazo.
        let mut body = vec![meta_chunk()];
        body.extend((0..25).map(|_| delta_chunk("sigue ", None)));
        body.push(done_chunk());
        let waits = vec![Duration::from_millis(100); body.len()];
        let port = spawn_chunked(sse_header(), sse_chunks(&body), waits, true);
        let client = ChatHttpClient::with_stream_timeouts(
            Duration::from_millis(500),
            Duration::from_millis(500),
        );
        let mut stream = client
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert_eq!(read_all(&mut stream).await, (25, Ok(())));
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    #[tokio::test]
    async fn una_respuesta_larga_llega_entera() {
        // Como los escribe llama.cpp: 275 bytes por palabra. Con un tope de 4 MiB, a las
        // 15.252 se cortaba con «demasiado grande».
        let piece = "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"reasoning_content\":\" modelo\"}}],\"created\":1796000123,\"id\":\"chatcmpl-Zk3uV9QpLr7sXw2TyB5nMc8dHf4gJ6aE\",\"model\":\"Qwen3.8-27B-UD-Q4_K_XL.gguf\",\"system_fingerprint\":\"b13368-0a1b2c3d4\",\"object\":\"chat.completion.chunk\"}\n\n";
        assert_eq!(piece.len(), 275);
        let mut body = vec![piece.repeat(1_000).into_bytes(); 40];
        body.push(done_chunk().into_bytes());
        let waits = no_waits(body.len());
        let port = spawn_chunked(sse_header(), body, waits, true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert_eq!(read_all(&mut stream).await, (40_000, Ok(())));
        assert_eq!(stream.end(), ChatStreamEnd::Completed);
    }

    // ---------- Cancelación (puntos preparados para la Fase 3B.3) -----------

    #[tokio::test]
    async fn una_cancelacion_previa_no_toca_la_red() {
        let (port, captured) = spawn_capturing(|_, _, _| Vec::new());
        let cancel = Arc::new(AtomicBool::new(true));
        let error = stream_client()
            .stream(port, &request(), cancel)
            .await
            .expect_err("cancelada de origen");
        assert_eq!(error.code(), "cancelled");
        assert!(
            captured.lock().unwrap().is_empty(),
            "una petición ya cancelada no debe llegar al motor"
        );
    }

    #[tokio::test]
    async fn cancelar_en_mitad_aborta_el_fluxo_marca_cancelled() {
        // Fragmentos separados por un retardo: la cancelación se detecta en el
        // siguiente punto de comprobación (antes de la próxima espera de red).
        let body = sse_chunks(&[
            meta_chunk(),
            delta_chunk("primero", None),
            delta_chunk("luego", None),
            finish_chunk("stop"),
            done_chunk(),
        ]);
        let waits = vec![
            Duration::ZERO,
            Duration::from_millis(200),
            Duration::from_millis(200),
            Duration::from_millis(200),
            Duration::from_millis(200),
        ];
        let port = spawn_chunked(sse_header(), body, waits, true);
        let cancel = Arc::new(AtomicBool::new(false));
        let mut stream = stream_client()
            .stream(port, &request(), Arc::clone(&cancel))
            .await
            .expect("flujo aceptado");
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Meta { .. }))
        ));
        cancel.store(true, Ordering::Relaxed);
        let error = stream.next().await.expect_err("cancelación a mitad");
        assert_eq!(error.code(), "cancelled");
        assert_eq!(stream.end(), ChatStreamEnd::Cancelled);
        // Tras la cancelación el flujo queda cerrado: no hay más eventos.
        assert!(matches!(stream.next().await, Ok(None)));
    }

    // ---------- Límites y validaciones previas a la red ---------------------

    #[tokio::test]
    async fn un_solo_trozo_desmesurado_no_se_acumula() {
        // Una línea sin fin: la corta el lector, que es quien la tiene en memoria.
        let huge = delta_chunk(&"y".repeat(super::super::sse::MAX_LINE_BYTES + 4096), None);
        let body = vec![meta_chunk().into_bytes(), huge.into_bytes()];
        let port = spawn_chunked(sse_header(), body, no_waits(2), true);
        let mut stream = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect("flujo aceptado");
        assert!(matches!(
            stream.next().await,
            Ok(Some(ChatStreamEvent::Meta { .. }))
        ));
        let error = stream.next().await.expect_err("flujo gigante");
        assert_eq!(error.code(), "tooLarge");
        assert_eq!(stream.end(), ChatStreamEnd::Aborted);
    }

    /// Cuerpos reales de llama.cpp 1.2.0.
    #[tokio::test]
    async fn un_rechazo_explicado_dice_por_que() {
        for (body, expected) in [
            (
                r#"{"error":{"code":400,"message":"request (8760 tokens) exceeds the available context size (8192 tokens), try increasing it","type":"exceed_context_size_error","n_prompt_tokens":8760,"n_ctx":8192}}"#,
                EngineError::ContextFull {
                    tokens: 8760,
                    limit: 8192,
                },
            ),
            // Strata 0.2.34 (2026-12-25), y Basalt cuando es la respuesta la que no cabe.
            (
                r#"{"error": {"type": "invalid_request_error", "message": "request exceeds the context window: prompt (88921 tokens) leaves no room to answer in the context (32768); requests are never truncated"}}"#,
                EngineError::ContextFull {
                    tokens: 88_921,
                    limit: 32_768,
                },
            ),
            (
                r#"{"error": {"message": "request exceeds the context window: prompt (30000 tokens) + max tokens (4096) exceeds the context (32768)"}}"#,
                EngineError::ContextFull {
                    tokens: 30_000,
                    limit: 32_768,
                },
            ),
            (
                r#"{"error":{"code":400,"message":"plantilla\nno válida","type":"invalid_request_error"}}"#,
                EngineError::Rejected {
                    status: 400,
                    reason: "plantilla no válida".to_string(),
                },
            ),
            ("no es json", EngineError::HttpStatus(400)),
            (r#"{"error":{"message":" "}}"#, EngineError::HttpStatus(400)),
        ] {
            let (port, _) = spawn_capturing(move |_, _, _| {
                format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .into_bytes()
            });
            let error = stream_client()
                .stream(port, &request(), Arc::new(AtomicBool::new(false)))
                .await
                .expect_err("rechazo");
            assert_eq!(error, expected);
        }
    }

    /// llama.cpp en streaming: sin `usage`, con los recuentos en `timings`.
    #[test]
    fn sin_usage_los_tokens_salen_de_los_recuentos_de_timings() {
        let chunk = |timings: Value| parse_usage(&json!({ "choices": [], "timings": timings }));
        assert_eq!(
            chunk(json!({ "cache_n": 236, "prompt_n": 1, "predicted_n": 35 })),
            Some(ChatUsage {
                prompt_tokens: 237,
                completion_tokens: 35,
                total_tokens: 272,
            })
        );
        // Con un recuento de menos no se da una cifra a medias.
        assert_eq!(chunk(json!({ "prompt_n": 1, "predicted_n": 35 })), None);
    }

    #[tokio::test]
    async fn un_codigo_no_exitoso_se_propaga_en_streaming() {
        let (port, captured) = spawn_capturing(|_, _, _| {
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n"
                .as_bytes()
                .to_vec()
        });
        let error = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect_err("503 debería fallar");
        assert_eq!(error, EngineError::HttpStatus(503));
        assert_eq!(captured.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn una_redireccion_se_rechaza_en_streaming() {
        let (port, _captured) = spawn_capturing(|_, _, _| {
            "HTTP/1.1 302 Found\r\nLocation: /otro-sitio\r\nContent-Length: 0\r\n\r\n"
                .as_bytes()
                .to_vec()
        });
        let error = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect_err("redirección prohibida");
        assert_eq!(error.code(), "redirect");
    }

    #[tokio::test]
    async fn un_content_type_que_no_es_event_stream_se_rechaza() {
        // Un 200 con JSON (p. ej. un error serializado) no debe interpretarse
        // nunca como flujo SSE.
        let (port, _captured) = spawn_capturing(|_, _, _| {
            full_response("200 OK", "application/json", completion_body().as_bytes())
        });
        let error = stream_client()
            .stream(port, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect_err("no es SSE");
        assert_eq!(error.code(), "badStructure");
    }

    #[tokio::test]
    async fn nunca_consulta_un_puerto_invalido_en_streaming() {
        let error = stream_client()
            .stream(80, &request(), Arc::new(AtomicBool::new(false)))
            .await
            .expect_err("puerto reservado");
        assert_eq!(error.code(), "invalidPort");
    }

    #[tokio::test]
    async fn una_peticion_invalida_no_toca_la_red_en_streaming() {
        let (port, captured) = spawn_capturing(|_, _, _| Vec::new());
        let mut invalid = request();
        invalid.messages = Vec::new();
        let error = stream_client()
            .stream(port, &invalid, Arc::new(AtomicBool::new(false)))
            .await
            .expect_err("debe rechazarse antes de enviar");
        assert_eq!(error.code(), "invalidRequest");
        assert!(
            captured.lock().unwrap().is_empty(),
            "el motor no debe recibir la petición inválida"
        );
    }
}
