//! El turno en el que el modelo usa herramientas (T8, fases 2b y 3a).
//!
//! El modelo pide una, Rust la ejecuta y le devuelve el resultado, y así hasta
//! que contesta. Todo dentro del mismo turno: para lo demás (admisión, guardado,
//! recuperación, «Detener») es una respuesta como otra cualquiera.
//!
//! El chat normal no pasa por aquí ([`super::run_stream`]), y la interfaz no
//! tiene forma de mandar mensajes de herramienta: solo existen en este archivo.
//!
//! Lo que frena a un modelo que no acaba:
//! - los pasos por pregunta ([`max_steps`]);
//! - [`MAX_SAME`] peticiones iguales seguidas;
//! - [`MAX_ERRORS`] errores seguidos;
//! - [`MAX_CUTS`] veces que lo que escribe no le cabe;
//! - [`MAX_DENIED`] veces que el usuario dice que no a una aplicación.
//!
//! En los cinco casos se le deja contestar con lo que sabe y se dice en pantalla.
//! El límite de verdad, sin embargo, es el contexto: se cuenta antes de cada
//! petición y, si se llena, se hace sitio ([`Turn::make_room`]).

use std::borrow::Cow;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::compact;
use super::{
    AnswerRoom, ChatUsageDto, ContentIndex, InferenceEventDto, RequestEmitter, TOO_LONG,
    WorkingDto, emit_stream_event, note, terminal_for_error,
};
use crate::apps::permit::Reply;
use crate::apps::turn::{DENIED, SOURCE as APP};
use crate::engines::chat::{
    ChatHttpClient, ChatMessage, ChatRequest, ChatRole, ChatStreamEvent, ChatTimings, ChatUsage,
    Thinking, ToolCallPiece,
};
use crate::engines::context_window::{self, Counter, Left};
use crate::engines::disk_memory::Watch;
use crate::engines::error::EngineError;
use crate::engines::http::LocalHttpClient;
use crate::engines::tool_loop::{Aim, Leave, Stage, Step, StepEnd, StepStatus, Tool, ToolOutcome};
use crate::projects::tools::SOURCE as PROJECT;
use crate::storage::StoredChange;

/// Pasos por pregunta, como mucho. Con 32.768 tokens, 24: en las medidas de lectura
/// nunca hicieron falta más de 18. A un modelo con más sitio, que puede con encargos
/// más grandes, se le dan más.
fn max_steps(context: u64) -> i64 {
    (context * 24 / 32_768).clamp(24, 64) as i64
}

/// Peticiones de herramienta en una misma respuesta. Las demás no se miran.
const MAX_CALLS: usize = 24;
/// A la tercera petición igual seguida, se para.
const MAX_SAME: usize = 3;
const MAX_ERRORS: usize = 5;
/// A la segunda vez que no le cabe lo que escribe, se para: en un equipo lento cada
/// intento son minutos.
const MAX_CUTS: usize = 2;
/// Un «No» no es un error: el modelo no se ha equivocado. Al segundo en la misma respuesta
/// ya no se le deja pedir más, y no se vuelve a molestar al usuario (T9, fase 2c).
const MAX_DENIED: usize = 2;
/// Un modelo que se atasca escribiendo los datos de una herramienta.
const MAX_ARGUMENTS_BYTES: usize = 256 * 1024;
const MAX_NAME_CHARS: usize = 64;
/// Cada cuánto se enseña lo que va escribiendo.
pub(super) const SHOW_EVERY: Duration = Duration::from_millis(250);
/// Un texto de una petición que merece la pena quitar para hacer sitio.
const LONG_TEXT: usize = 400;
/// Lo último que se enseña de lo que va escribiendo.
const TAIL_LINES: usize = 12;
const TAIL_CHARS: usize = 1_200;

/// Con qué cuenta el modelo en un turno.
pub(crate) struct ToolTurn {
    pub tools: Vec<Tool>,
    /// Tokens del contexto del modelo.
    pub context: u64,
    /// Quien los cuenta; sin nadie, se estiman.
    pub counter: Option<Counter>,
    /// Pasos que ya están dados al empezar: una habilidad que ha llamado el usuario
    /// (T9, fase 1b).
    pub given: Vec<Step>,
    /// Lo que se le pregunta antes de nada.
    pub ask_first: Option<AskFirst>,
    /// El usuario ha elegido una aplicación para esta pregunta (T9, fase 2c): la primera
    /// petición solo lleva sus herramientas, y tiene que usar una. Decírselo solo con
    /// palabras dio 4 de 8; así, 8 de 8 (2026-12-23).
    pub first: Option<Vec<String>>,
    /// Guarda un paso que ya ha acabado, o que ha cambiado.
    pub record: Arc<dyn Fn(&Step) + Send + Sync>,
    pub ending: Ending,
    /// Para resumir los turnos anteriores si a mitad ya no caben (T10, fase 2).
    pub recall: Option<Recall>,
}

/// De qué son los mensajes de la petición, y dónde se guarda un resumen.
pub(crate) struct Recall {
    pub ids: Vec<Option<String>>,
    pub save: Arc<compact::Save>,
}

/// Lo que se hace cuando el modelo da la respuesta por acabada (T10, fase 1).
#[derive(Default)]
pub(crate) struct Ending {
    /// Si le queda algo por hacer, lo que se le dice para que siga. Una vez.
    pub remind: Option<Arc<Remind>>,
    /// Lo que se hace al acabar bien, antes de decirlo.
    pub after: Option<Arc<After>>,
}

pub(crate) type Remind = dyn Fn() -> Option<&'static str> + Send + Sync;

/// Aplica lo que ha propuesto, si el usuario lo dejó hacer sin preguntar, y dice cómo han
/// quedado los cambios (T10, fase 1). No se llama si la respuesta se corta o se para: lo que
/// se quedó a medias lo decide el usuario.
pub(crate) type After = dyn Fn() -> Vec<StoredChange> + Send + Sync;

/// Una pregunta corta de la aplicación antes de contestar: ¿cuál de estas toca? (T9,
/// fase 1b). Si es alguna, el turno empieza con esa herramienta ya usada.
///
/// En Programar el modelo se lanza a mirar el código y casi nunca cargaba una
/// habilidad por su cuenta: de 0 a 3 veces de 10. Preguntándoselo, 40 de 45
/// (2026-12-23). La pregunta y su respuesta no viajan después.
pub(crate) struct AskFirst {
    pub question: &'static str,
    pub options: Vec<String>,
    pub none: &'static str,
    /// La herramienta, y el dato en el que va la opción elegida.
    pub tool: &'static str,
    pub argument: &'static str,
}

/// Lo que puede escribir para decidirlo, pensar incluido. Suelen ser de 100 a 250
/// tokens; con un modelo lento, más sería una espera larga para una duda.
const MAX_FIRST_TOKENS: u64 = 400;

/// Los campos de la petición que ofrecen las herramientas.
pub(crate) fn tool_fields(tools: &[Tool]) -> Map<String, Value> {
    fields_of(&tools.iter().collect::<Vec<_>>())
}

fn fields_of(tools: &[&Tool]) -> Map<String, Value> {
    let mut fields = Map::new();
    // Una habilidad que llama el usuario vale también sin herramientas.
    if !tools.is_empty() {
        let definitions = tools.iter().map(|tool| tool.definition.clone()).collect();
        fields.insert("tools".into(), Value::Array(definitions));
        fields.insert("parallel_tool_calls".into(), Value::Bool(false));
    }
    fields
}

/// Que conteste sin usar las herramientas. Siguen delante, para que el motor aproveche lo leído.
///
/// llama.cpp, desde la 1.3.0, se lo diría además por su cuenta: una frase en inglés al final de la
/// última pregunta. Lo que el modelo ha leído con las herramientas va detrás, y tendría que
/// releerlo todo. ForJalAI ya se lo dice, al final y en su idioma.
pub(super) fn use_no_tools(body: &mut Map<String, Value>) {
    body.insert("tool_choice".into(), "none".into());
    body.insert("prompt_hints".into(), false.into());
}

/// Por qué se ha dejado de ofrecer herramientas. Viaja y se guarda como motivo
/// del final de la respuesta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Halt {
    Steps,
    Same,
    Errors,
    /// No le cabe lo que quiere escribir.
    Room,
    /// El usuario no le deja usar las aplicaciones.
    Denied,
}

impl Halt {
    fn code(self) -> &'static str {
        match self {
            Self::Steps => "toolLimit",
            Self::Same => "toolRepeat",
            Self::Errors => "toolErrors",
            Self::Room => "toolRoom",
            Self::Denied => "toolDenied",
        }
    }
}

/// Una herramienta que ha pedido el modelo, ya con todos sus trozos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Call {
    id: String,
    name: String,
    arguments: String,
}

/// Junta los trozos por su índice. El JSON solo se lee cuando está entero.
fn join(calls: &mut Vec<Call>, piece: ToolCallPiece) {
    // Un índice disparatado no reserva memoria.
    let index = usize::try_from(piece.index).unwrap_or(usize::MAX);
    if index > calls.len() || index >= MAX_CALLS {
        return;
    }
    if index == calls.len() {
        calls.push(Call::default());
    }
    let call = &mut calls[index];
    if let Some(id) = piece.id {
        call.id = id;
    }
    if let Some(name) = piece.name {
        call.name.push_str(&name);
    }
    if let Some(arguments) = piece.arguments
        && call.arguments.len() + arguments.len() <= MAX_ARGUMENTS_BYTES + 1
    {
        call.arguments.push_str(&arguments);
    }
}

/// Un texto de un JSON que todavía se está escribiendo, hasta donde llegue. Los
/// datos de una herramienta son un objeto plano: basta con leer sus textos uno
/// detrás de otro.
fn so_far(arguments: &str, field: &str) -> Option<String> {
    let mut rest = arguments;
    let mut key: Option<String> = None;
    while let Some(at) = rest.find('"') {
        // Un número o un `true` también van detrás de dos puntos, pero no acaban ahí.
        let is_value = rest[..at].trim_end().ends_with(':');
        let (text, end) = string_at(&rest[at + 1..]);
        match (&key, is_value) {
            (Some(name), true) if name == field => return Some(text),
            (_, true) => key = None,
            (_, false) => key = Some(text),
        }
        rest = &rest[at + 1 + end?..];
    }
    None
}

/// El texto que empieza ahí, detrás de sus comillas, y dónde acaba; `None` si aún
/// no ha acabado.
fn string_at(raw: &str) -> (String, Option<usize>) {
    let mut escaped = false;
    let mut end = None;
    for (at, byte) in raw.bytes().enumerate() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => {
                end = Some(at);
                break;
            }
            _ => {}
        }
    }
    let mut body = &raw[..end.unwrap_or(raw.len())];
    // A medias puede acabar en mitad de un carácter escrito como `\u00f1`.
    loop {
        if let Ok(text) = serde_json::from_str::<String>(&format!("\"{body}\"")) {
            return (text, end.map(|at| at + 1));
        }
        match body.char_indices().next_back() {
            Some((at, _)) if body.len() - at <= 12 && end.is_none() => body = &body[..at],
            _ => return (String::new(), end.map(|at| at + 1)),
        }
    }
}

/// Las últimas líneas de lo que va escribiendo, sin pasarse.
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let last = lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n");
    let skip = last.chars().count().saturating_sub(TAIL_CHARS);
    last.chars().skip(skip).collect()
}

/// Lo que ha contestado el modelo a una petición.
#[derive(Default)]
struct Round {
    text: String,
    reasoning: String,
    calls: Vec<Call>,
    finish: Option<String>,
}

/// El resultado de una herramienta, tal como lo lee el modelo.
struct ToolResult {
    call_id: String,
    text: String,
    brief: String,
    step: Step,
}

/// Lo que pidió el modelo de una vez, y lo que se le contestó. O lo que dijo al querer
/// acabar, y lo que se le recordó.
struct Exchange {
    asked: Value,
    results: Vec<ToolResult>,
    reminder: Option<Cow<'static, str>>,
    /// Son sus apuntes de lo que ya no tiene delante.
    notes: bool,
}

/// Lo que hizo en los pasos que ya no tiene delante. Se le recuerda con sus apuntes.
#[derive(Default)]
struct Past {
    read: Vec<String>,
    proposed: Vec<String>,
}

/// Como mucho se le recuerdan estos archivos.
const MAX_RECALLED: usize = 40;
/// Lo que pensó en un paso, si es más corto, no dice nada: «ahora, el siguiente».
const MIN_FINDING: usize = 30;

impl Past {
    fn add(&mut self, step: &Step) {
        if step.source != PROJECT || step.error.is_some() {
            return;
        }
        let Some(path) = &step.target else { return };
        let (list, name) = if step.tool.starts_with("propose_") {
            (&mut self.proposed, path.clone())
        } else if let (Some(first), Some(last), Some(total)) =
            (step.first_line, step.last_line, step.total)
        {
            let whole = first <= 1 && last >= total;
            let lines = format!("{path} (líneas {first} a {last} de {total})");
            (&mut self.read, if whole { path.clone() } else { lines })
        } else {
            return;
        };
        if !list.contains(&name) {
            list.push(name);
        }
    }

    /// Lo que se le dice detrás de sus apuntes.
    fn told(&self) -> String {
        let named = |list: &[String]| {
            let from = list.len().saturating_sub(MAX_RECALLED);
            list[from..].join(", ")
        };
        let mut told = "(Aviso de la aplicación.) Esos son tus apuntes: lo más antiguo que \
                        leíste ya no lo tienes delante."
            .to_string();
        if !self.read.is_empty() {
            let read = named(&self.read);
            told.push_str(&format!(
                " Ya has leído {read}: vuelve a leerlos solo si necesitas algo exacto."
            ));
        }
        if !self.proposed.is_empty() {
            let proposed = named(&self.proposed);
            told.push_str(&format!(
                " Ya has propuesto cambios en {proposed}: están hechos, y si los lees salen con \
                 ellos."
            ));
        }
        told.push_str(" Sigue con lo que te pidió el usuario.");
        told
    }
}

struct Turn {
    client: Arc<ChatHttpClient>,
    emitter: Arc<RequestEmitter>,
    port: u16,
    request: ChatRequest,
    tools: Vec<Arc<Tool>>,
    fields: Map<String, Value>,
    /// Los de la primera petición, si el usuario ha elegido una aplicación.
    first: Option<Map<String, Value>>,
    context: u64,
    counter: Option<Counter>,
    record: Arc<dyn Fn(&Step) + Send + Sync>,
    ending: Ending,
    recall: Option<Recall>,
    past: Past,
    watch: Option<Arc<Watch>>,
    cancel: Arc<AtomicBool>,
    index: ContentIndex,
    /// Lo escrito en todas las peticiones es un solo mensaje.
    room: AnswerRoom,
    /// Ya se ha dicho qué modelo contesta.
    introduced: bool,
    exchanges: Vec<Exchange>,
    steps: i64,
    last_call: Option<(String, String)>,
    same: usize,
    errors: usize,
    cuts: usize,
    denied: usize,
    halt: Option<Halt>,
    /// Ya se le ha hecho sitio por quedarse sin él pensando.
    squeezed: bool,
    /// Hay texto, o pensamiento, de una petición anterior.
    wrote: bool,
    thought: bool,
    completion_tokens: u64,
    last_usage: Option<ChatUsage>,
    prompt_ms: f64,
    predicted_ms: f64,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    client: Arc<ChatHttpClient>,
    emitter: Arc<RequestEmitter>,
    index: ContentIndex,
    port: u16,
    request: ChatRequest,
    turn: ToolTurn,
    watch: Option<Arc<Watch>>,
    cancel: Arc<AtomicBool>,
) {
    let (given, ask_first) = (turn.given, turn.ask_first);
    let first = turn.first.map(|names| {
        let chosen: Vec<&Tool> = turn
            .tools
            .iter()
            .filter(|tool| names.iter().any(|name| *name == tool.name))
            .collect();
        let mut fields = fields_of(&chosen);
        if !chosen.is_empty() {
            fields.insert("tool_choice".into(), "required".into());
        }
        fields
    });
    let mut turn = Turn {
        first: first.filter(|fields| !fields.is_empty()),
        client,
        emitter: Arc::clone(&emitter),
        port,
        request,
        fields: tool_fields(&turn.tools),
        tools: turn.tools.into_iter().map(Arc::new).collect(),
        context: turn.context,
        counter: turn.counter,
        record: turn.record,
        ending: turn.ending,
        recall: turn.recall,
        past: Past::default(),
        watch,
        cancel,
        index,
        room: AnswerRoom::new(),
        introduced: false,
        exchanges: Vec::new(),
        steps: 0,
        last_call: None,
        same: 0,
        errors: 0,
        cuts: 0,
        denied: 0,
        halt: None,
        squeezed: false,
        wrote: false,
        thought: false,
        completion_tokens: 0,
        last_usage: None,
        prompt_ms: 0.0,
        predicted_ms: 0.0,
    };
    let request_id = emitter.request_id.clone();
    for step in given {
        turn.steps = step.position;
        turn.save(&step).await;
        turn.show(&step);
    }
    let started = turn.begin(ask_first).await;
    let answered = match started {
        Ok(()) => turn.answer().await,
        Err(error) => Err(error),
    };
    match answered {
        Ok(()) => {
            emitter.terminal(InferenceEventDto::Completed { request_id });
        }
        Err(error) => terminal_for_error(&emitter, &error),
    }
}

impl Turn {
    /// Le pregunta cuál toca y, si es alguna, la usa ya. Que la pregunta salga mal no
    /// es un fallo del turno: sigue como si no se hubiera hecho.
    async fn begin(&mut self, ask: Option<AskFirst>) -> Result<(), EngineError> {
        let Some(ask) = ask else {
            return Ok(());
        };
        let mut options = ask.options.clone();
        options.push(ask.none.to_string());
        let mut body = self.body();
        if let Some(body) = body.as_object_mut() {
            if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
                messages.push(json!({ "role": "user", "content": ask.question }));
            }
            // Con las mismas herramientas que después, para que el motor aproveche lo
            // leído: sin ellas releía 935 tokens; con ellas, 1.
            use_no_tools(body);
            body.insert("max_tokens".into(), MAX_FIRST_TOKENS.into());
            body.insert(
                "response_format".into(),
                json!({
                    "type": "json_schema",
                    "json_schema": {
                        "name": "decision",
                        "strict": true,
                        "schema": {
                            "type": "object",
                            "properties": { "elegida": { "type": "string", "enum": options } },
                            "required": ["elegida"],
                            "additionalProperties": false,
                        },
                    },
                }),
            );
        }
        let answer = match self.ask_quietly(&body).await {
            Ok(answer) => answer,
            Err(EngineError::Cancelled) => return Err(EngineError::Cancelled),
            Err(_) => return Ok(()),
        };
        let chosen = serde_json::from_str::<Value>(&answer.text)
            .ok()
            .and_then(|answer| Some(answer.get("elegida")?.as_str()?.to_string()))
            .filter(|chosen| ask.options.contains(chosen));
        let Some(chosen) = chosen else {
            return Ok(());
        };
        self.use_tools(Round {
            calls: vec![Call {
                id: String::new(),
                name: ask.tool.to_string(),
                arguments: json!({ ask.argument: chosen }).to_string(),
            }],
            ..Round::default()
        })
        .await
    }

    /// Una petición cuya respuesta no es para el usuario. Lo que escribe cuenta en
    /// las cifras: también ha tardado.
    async fn ask_quietly(&mut self, body: &Value) -> Result<compact::Aside, EngineError> {
        let mut stream = self
            .client
            .stream_payload(self.port, body, Arc::clone(&self.cancel))
            .await?;
        let mut answer = compact::Aside::default();
        while let Some(event) = stream.next().await? {
            match event {
                ChatStreamEvent::Delta {
                    content,
                    reasoning_content,
                } => {
                    answer.add(content, reasoning_content);
                }
                ChatStreamEvent::Reading { processed, total } => {
                    self.emitter.content(InferenceEventDto::Reading {
                        request_id: self.emitter.request_id.clone(),
                        index: self.index.next(),
                        processed,
                        total,
                    });
                }
                ChatStreamEvent::Metrics { usage, timings }
                | ChatStreamEvent::Finish { usage, timings, .. } => self.add_up(usage, timings),
                ChatStreamEvent::Meta { .. } | ChatStreamEvent::ToolCalls { .. } => {}
            }
        }
        Ok(answer)
    }

    async fn answer(&mut self) -> Result<(), EngineError> {
        loop {
            let limit = context_window::fits(self.context);
            self.make_room(limit).await?;
            let round = self.ask().await?;
            // Se ha quedado sin sitio pensando, sin llegar a decir nada: con más, una vez más.
            let out_of_room = round.finish.as_deref() == Some("length")
                && round.text.trim().is_empty()
                && round.calls.is_empty();
            if out_of_room && !self.squeezed {
                self.squeezed = true;
                self.thought |= !round.reasoning.is_empty();
                if self.make_room(limit / 2).await? {
                    continue;
                }
            }
            if round.calls.is_empty() || self.halt.is_some() {
                let ended_well = self.halt.is_none() && round.finish.as_deref() == Some("stop");
                if ended_well && let Some(reminder) = self.reminder() {
                    self.go_on(round, reminder);
                    continue;
                }
                if ended_well {
                    self.wrap_up().await;
                }
                self.finish(round.finish);
                return Ok(());
            }
            self.wrote |= !round.text.is_empty();
            self.thought |= !round.reasoning.is_empty();
            self.use_tools(round).await?;
        }
    }

    /// Lo que le queda por hacer, si no se le ha recordado ya nada.
    fn reminder(&mut self) -> Option<&'static str> {
        let reminder = self.ending.remind.as_ref().and_then(|remind| remind())?;
        self.ending.remind = None;
        Some(reminder)
    }

    /// Quería acabar, y sigue: lo que diga ahora va detrás, en el mismo mensaje.
    fn go_on(&mut self, round: Round, reminder: &'static str) {
        self.wrote |= !round.text.is_empty();
        self.thought |= !round.reasoning.is_empty();
        let mut asked = json!({ "role": "assistant", "content": round.text });
        if !round.reasoning.is_empty() {
            asked["reasoning_content"] = round.reasoning.into();
        }
        self.exchanges.push(Exchange {
            asked,
            results: Vec::new(),
            reminder: Some(reminder.into()),
            notes: false,
        });
    }

    /// El cuerpo de la siguiente petición: la conversación y, detrás, lo que el
    /// modelo ha pedido en este turno y lo que se le ha contestado.
    fn body(&self) -> Value {
        self.body_with(self.exchanges.len())
    }

    /// Solo con los primeros `count` intercambios.
    fn body_with(&self, count: usize) -> Value {
        let mut body = self
            .request
            .payload_with(self.request.messages.iter(), true);
        if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
            for exchange in &self.exchanges[..count] {
                messages.push(exchange.asked.clone());
                messages.extend(exchange.results.iter().map(|result| {
                    json!({
                        "role": "tool",
                        "tool_call_id": result.call_id,
                        "content": result.text,
                    })
                }));
                let reminder = exchange.reminder.as_deref();
                messages.extend(reminder.map(|text| json!({ "role": "user", "content": text })));
            }
        }
        if let Some(body) = body.as_object_mut() {
            match &self.first {
                Some(first) if self.exchanges.is_empty() && self.halt.is_none() => {
                    body.extend(first.clone());
                }
                _ => body.extend(self.fields.clone()),
            }
            if self.halt.is_some() {
                use_no_tools(body);
            }
            // Señal de vida: leer un proyecto puede llevar más de un minuto. La dan los tres
            // motores, como llama.cpp.
            body.insert("return_progress".into(), Value::Bool(true));
        }
        body
    }

    async fn ask(&mut self) -> Result<Round, EngineError> {
        let mut stream = self
            .client
            .stream_payload(self.port, &self.body(), Arc::clone(&self.cancel))
            .await?;
        let mut round = Round::default();
        let mut shown = Instant::now();
        while let Some(event) = stream.next().await? {
            note(self.watch.as_deref(), &event);
            match event {
                ChatStreamEvent::Meta { .. } if self.introduced => {}
                ChatStreamEvent::Meta { .. } => {
                    self.introduced = true;
                    emit_stream_event(&self.emitter, &mut self.index, event);
                }
                ChatStreamEvent::Delta {
                    content,
                    reasoning_content,
                } => {
                    // Lo que escribe entre paso y paso va en su propio párrafo.
                    let apart = |piece: Option<String>, said: &mut String, before: bool| {
                        let piece = piece.filter(|text| !text.is_empty())?;
                        let first = said.is_empty();
                        said.push_str(&piece);
                        Some(if first && before {
                            format!("\n\n{piece}")
                        } else {
                            piece
                        })
                    };
                    let mut event = ChatStreamEvent::Delta {
                        content: apart(content, &mut round.text, self.wrote),
                        reasoning_content: apart(
                            reasoning_content,
                            &mut round.reasoning,
                            self.thought,
                        ),
                    };
                    let fits = self.room.fit(&mut event);
                    emit_stream_event(&self.emitter, &mut self.index, event);
                    if !fits {
                        // Al soltar el flujo se cierra la conexión, y el motor para. Lo que
                        // fuera a pedir ya no se mira: no habría dónde guardar qué dice.
                        round.calls.clear();
                        round.finish = Some(TOO_LONG.to_string());
                        return Ok(round);
                    }
                }
                ChatStreamEvent::ToolCalls { pieces } => {
                    for piece in pieces {
                        join(&mut round.calls, piece);
                    }
                    if shown.elapsed() >= SHOW_EVERY
                        && let Some(call) = round.calls.last()
                    {
                        self.show_writing(call);
                        shown = Instant::now();
                    }
                }
                ChatStreamEvent::Reading { processed, total } => {
                    self.emitter.content(InferenceEventDto::Reading {
                        request_id: self.emitter.request_id.clone(),
                        index: self.index.next(),
                        processed,
                        total,
                    });
                }
                ChatStreamEvent::Metrics { usage, timings } => self.add_up(usage, timings),
                ChatStreamEvent::Finish {
                    finish_reason,
                    usage,
                    timings,
                } => {
                    round.finish = finish_reason;
                    self.add_up(usage, timings);
                }
            }
        }
        Ok(round)
    }

    fn add_up(&mut self, usage: Option<ChatUsage>, timings: Option<ChatTimings>) {
        if let Some(usage) = usage {
            self.completion_tokens += usage.completion_tokens;
            self.last_usage = Some(usage);
        }
        if let Some(timings) = timings {
            self.prompt_ms += timings.prompt_ms.unwrap_or(0.0);
            self.predicted_ms += timings.predicted_ms.unwrap_or(0.0);
        }
    }

    /// El final de la respuesta: por qué ha acabado y sus cifras. Lo escrito es la
    /// suma de todas las peticiones; el contexto ocupado, el de la última.
    fn finish(&mut self, reason: Option<String>) {
        let request_id = self.emitter.request_id.clone();
        let reason = match (reason, self.halt) {
            (Some(reason), _) if reason == "length" || reason == TOO_LONG => reason,
            (_, Some(halt)) => halt.code().to_string(),
            (Some(reason), None) => reason,
            (None, None) => "stop".to_string(),
        };
        self.emitter.content(InferenceEventDto::Finish {
            request_id: request_id.clone(),
            index: self.index.next(),
            reason,
        });
        let usage = self.last_usage.as_ref().map(|last| ChatUsageDto {
            prompt_tokens: last.prompt_tokens,
            completion_tokens: self.completion_tokens,
            total_tokens: last.total_tokens,
        });
        let written = self.completion_tokens as f64;
        let timings = (self.predicted_ms > 0.0 && written > 0.0).then(|| ChatTimings {
            prompt_ms: Some(self.prompt_ms),
            prompt_per_second: None,
            prompt_per_token_ms: None,
            predicted_ms: Some(self.predicted_ms),
            predicted_per_second: Some(written * 1_000.0 / self.predicted_ms),
            predicted_per_token_ms: Some(self.predicted_ms / written),
        });
        if usage.is_some() || timings.is_some() {
            self.emitter.content(InferenceEventDto::Metrics {
                request_id,
                index: self.index.next(),
                usage,
                timings,
            });
        }
    }

    /// Lo que queda por hacer al acabar bien ([`After`]).
    async fn wrap_up(&mut self) {
        let Some(after) = self.ending.after.take() else {
            return;
        };
        if self.cancel.load(Ordering::Relaxed) {
            return;
        }
        let changes = tauri::async_runtime::spawn_blocking(move || after()).await;
        for change in changes.unwrap_or_default() {
            self.emitter.content(InferenceEventDto::Change {
                request_id: self.emitter.request_id.clone(),
                index: self.index.next(),
                change,
            });
        }
    }

    /// Guarda un paso fuera del hilo de los eventos: SQLite toca el disco.
    async fn save(&self, step: &Step) {
        let (record, step) = (Arc::clone(&self.record), step.clone());
        let _ = tauri::async_runtime::spawn_blocking(move || record(&step)).await;
    }

    /// Enseña lo que va escribiendo para una herramienta. Un archivo entero puede
    /// llevar minutos, y sin esto parecería parado.
    fn show_writing(&mut self, call: &Call) {
        let Some((tool, field)) = self
            .tools
            .iter()
            .find(|tool| tool.name == call.name)
            .and_then(|tool| Some((tool.name.to_string(), tool.writes?)))
        else {
            return;
        };
        let text = so_far(&call.arguments, field).unwrap_or_default();
        let path = so_far(&call.arguments, "path").map(Value::String);
        self.emitter.content(InferenceEventDto::Writing {
            request_id: self.emitter.request_id.clone(),
            index: self.index.next(),
            tool,
            target: Aim::shown(path.as_ref()),
            lines: text.matches('\n').count() as u64 + u64::from(!text.is_empty()),
            tail: tail(&text),
        });
    }

    fn show(&mut self, step: &Step) {
        self.emitter.content(InferenceEventDto::Step {
            request_id: self.emitter.request_id.clone(),
            index: self.index.next(),
            step: step.clone(),
        });
    }

    async fn use_tools(&mut self, round: Round) -> Result<(), EngineError> {
        // Se le ha acabado el sitio mientras escribía los datos de la última.
        let cut = round.finish.as_deref() == Some("length");
        let mut calls = round.calls;
        let last = calls.len().saturating_sub(1);
        for (at, call) in calls.iter_mut().enumerate() {
            if call.id.is_empty() {
                call.id = format!("paso-{}-{at}", self.steps + 1);
            }
        }
        let mut results = Vec::new();
        let mut asked = Vec::new();
        let mut instructed = false;
        for (at, call) in calls.iter().enumerate() {
            // Lo que pida de más en la misma respuesta ni se mira.
            if self.halt.is_some() {
                break;
            }
            let (arguments, result, adds) = self.use_tool(call, cut && at == last).await?;
            if let Some(more) = adds {
                self.instruct(&more);
                instructed = true;
            }
            asked.push(json!({
                "id": call.id,
                "type": "function",
                "function": { "name": call.name, "arguments": arguments },
            }));
            results.push(result);
        }
        // Dentro de una pregunta, el modelo recupera lo que iba pensando; entre
        // preguntas no viaja (decisión 93). Si acaba de recibir instrucciones nuevas,
        // tampoco: era un plan sin ellas, y lo seguía. Cumplía 11 de 32 reglas; así,
        // 31 (2026-12-23).
        let mut message = json!({
            "role": "assistant",
            "content": if round.text.is_empty() { Value::Null } else { round.text.into() },
            "tool_calls": asked,
        });
        if !round.reasoning.is_empty() && !instructed {
            message["reasoning_content"] = round.reasoning.into();
        }
        self.exchanges.push(Exchange {
            asked: message,
            results,
            reminder: None,
            notes: false,
        });
        Ok(())
    }

    /// Ejecuta lo que ha pedido, si se puede. Devuelve también los datos de la
    /// petición como tienen que volver al modelo, siempre un JSON que se lea, y lo que
    /// haya que añadir a las instrucciones.
    async fn use_tool(
        &mut self,
        call: &Call,
        cut: bool,
    ) -> Result<(String, ToolResult, Option<String>), EngineError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(EngineError::Cancelled);
        }
        self.steps += 1;
        let arguments = if call.arguments.trim().is_empty() {
            Some(Value::Object(Map::new()))
        } else {
            serde_json::from_str::<Value>(&call.arguments)
                .ok()
                .filter(Value::is_object)
        };
        let written = arguments
            .as_ref()
            .map_or_else(|| "{}".to_string(), Value::to_string);
        let this = (call.name.clone(), written.clone());
        self.same = if self.last_call.as_ref() == Some(&this) {
            self.same + 1
        } else {
            1
        };
        self.last_call = Some(this);

        let tool = self.tools.iter().find(|tool| tool.name == call.name);
        let aim = match (tool, &arguments) {
            (Some(tool), Some(arguments)) => (tool.aim)(arguments),
            _ => Aim::default(),
        };
        let mut step = Step {
            position: self.steps,
            source: tool.map_or("unknown", |tool| tool.source).to_string(),
            tool: tool
                .and_then(|tool| tool.label.clone())
                .or_else(|| {
                    let name = call.name.chars().take(MAX_NAME_CHARS).collect();
                    Aim::shown(Some(&Value::String(name)))
                })
                .unwrap_or_default(),
            target: aim.target,
            query: aim.query,
            status: StepStatus::Running,
            error: None,
            first_line: None,
            last_line: None,
            total: None,
            cut: false,
            elapsed_ms: None,
            dropped: false,
            // De las de ForJalAI ya se guarda lo que importa. De una aplicación, todo lo que
            // se le envía.
            arguments: tool
                .filter(|tool| tool.source == APP)
                .map(|_| written.clone()),
            decision: None,
            reads: None,
        };
        let refused = |code: &'static str, text: String| ToolOutcome {
            text: format!("Error: {text}"),
            brief: format!("«{}»: no se pudo", call.name),
            end: StepEnd {
                error: Some(code),
                ..StepEnd::default()
            },
            changes: Vec::new(),
            adds: None,
            reads: None,
        };
        let outcome = if self.same >= MAX_SAME {
            self.halt = Some(Halt::Same);
            Err(refused(
                "repeated",
                "ya has pedido exactamente eso varias veces seguidas.".to_string(),
            ))
        } else {
            match (tool, arguments) {
                (None, _) => {
                    let names: Vec<&str> =
                        self.tools.iter().map(|tool| tool.name.as_ref()).collect();
                    Err(refused(
                        "unknownTool",
                        format!(
                            "no existe la herramienta «{}». Hay estas: {}.",
                            call.name,
                            names.join(", ")
                        ),
                    ))
                }
                (tool, None) if cut => {
                    self.cuts += 1;
                    if self.cuts >= MAX_CUTS {
                        self.halt = Some(Halt::Room);
                    }
                    // No estaba escribiendo un archivo.
                    if tool.is_some_and(|tool| tool.writes.is_none()) {
                        return self
                            .refuse(
                                call,
                                written,
                                step,
                                refused(
                                    "cutShort",
                                    "se ha cortado: no te cabe tanto de una vez. Pide algo más \
                                     corto."
                                        .to_string(),
                                ),
                            )
                            .await;
                    }
                    step.target =
                        Aim::shown(so_far(&call.arguments, "path").map(Value::String).as_ref());
                    Err(refused(
                        "cutShort",
                        "se ha cortado: no te cabe tanto de una vez. Propón algo más corto. Un \
                         archivo largo, por partes: primero propose_file con el principio, y \
                         después propose_change para ir añadiendo el resto detrás de su última \
                         línea."
                            .to_string(),
                    ))
                }
                (_, None) => Err(refused(
                    "badArguments",
                    "los datos de la herramienta no son un JSON válido.".to_string(),
                )),
                (Some(tool), Some(arguments)) => Ok((Arc::clone(tool), arguments)),
            }
        };
        let outcome = match outcome {
            Ok((tool, arguments)) => match self.leave(&tool, &arguments, &mut step).await? {
                true => {
                    step.status = StepStatus::Running;
                    self.show(&step);
                    self.run_tool(tool, arguments, &mut step).await
                }
                false => {
                    self.denied += 1;
                    if self.denied >= MAX_DENIED {
                        self.halt = Some(Halt::Denied);
                    }
                    let brief = format!("{}: el usuario dijo que no", tool.name);
                    let outcome = ToolOutcome {
                        text: DENIED.to_string(),
                        brief,
                        ..refused("denied", String::new())
                    };
                    return self.refuse(call, written, step, outcome).await;
                }
            },
            Err(outcome) => return self.refuse(call, written, step, outcome).await,
        };
        self.settle(call, written, step, outcome)
    }

    /// Un paso que no llega a hacerse: se guarda con su motivo.
    async fn refuse(
        &mut self,
        call: &Call,
        written: String,
        mut step: Step,
        outcome: ToolOutcome,
    ) -> Result<(String, ToolResult, Option<String>), EngineError> {
        close(&mut step, &outcome.end, false, 0);
        self.save(&step).await;
        self.settle(call, written, step, outcome)
    }

    /// Pregunta al usuario si la herramienta lo pide, y espera lo que haga falta.
    /// `false` = ha dicho que no.
    async fn leave(
        &mut self,
        tool: &Arc<Tool>,
        arguments: &Value,
        step: &mut Step,
    ) -> Result<bool, EngineError> {
        if tool.asks.is_none() {
            return Ok(true);
        }
        // Mirar lo que ya permitió toca el disco.
        let (asked, data) = (Arc::clone(tool), arguments.clone());
        let leave = tauri::async_runtime::spawn_blocking(move || {
            asked.asks.as_ref().map(|asks| asks(&data))
        });
        let question = match leave.await {
            Ok(Some(Leave::Ask(question))) => question,
            Ok(Some(Leave::Given)) => {
                step.decision = Some("before".to_string());
                return Ok(true);
            }
            // Sin poder preguntar, no se hace.
            Ok(None) | Err(_) => return Ok(false),
        };
        step.status = StepStatus::Waiting;
        self.show(step);
        self.emitter.content(InferenceEventDto::Permission {
            request_id: self.emitter.request_id.clone(),
            index: self.index.next(),
            permission: question.shown,
        });
        // Al detener, este turno se corta en el acto: el paso lo guarda quien espera.
        let (cancel, record) = (Arc::clone(&self.cancel), Arc::clone(&self.record));
        let ticket = question.ticket;
        let mut stopped = step.clone();
        let reply = tauri::async_runtime::spawn_blocking(move || {
            let reply = ticket.wait(&cancel);
            if reply.is_none() {
                stopped.status = StepStatus::Cancelled;
                record(&stopped);
            }
            reply
        });
        let Ok(Some(reply)) = reply.await else {
            return Err(EngineError::Cancelled);
        };
        let (allowed, code) = match reply {
            Reply::Once => (true, "once"),
            Reply::Conversation => (true, "conversation"),
            Reply::No => (false, "no"),
        };
        step.decision = Some(code.to_string());
        Ok(allowed)
    }

    /// Enseña cómo ha acabado un paso y prepara lo que lee el modelo.
    fn settle(
        &mut self,
        call: &Call,
        written: String,
        step: Step,
        outcome: ToolOutcome,
    ) -> Result<(String, ToolResult, Option<String>), EngineError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(EngineError::Cancelled);
        }
        let shown = Step {
            reads: outcome.reads,
            ..step.clone()
        };
        self.show(&shown);
        for change in outcome.changes {
            self.emitter.content(InferenceEventDto::Change {
                request_id: self.emitter.request_id.clone(),
                index: self.index.next(),
                change,
            });
        }

        self.errors = match outcome.end.error {
            // El modelo no se ha equivocado.
            Some("denied") => self.errors,
            Some(_) => self.errors + 1,
            None => 0,
        };
        if self.halt.is_none() && self.errors >= MAX_ERRORS {
            self.halt = Some(Halt::Errors);
        }
        if self.halt.is_none() && self.steps >= max_steps(self.context) {
            self.halt = Some(Halt::Steps);
        }
        let mut text = outcome.text;
        if self.halt.is_some() {
            text.push_str(
                "\n(No puedes usar más herramientas en esta pregunta: contesta con lo que ya \
                 sabes y di qué te ha faltado por mirar.)",
            );
        }
        Ok((
            written,
            ToolResult {
                call_id: call.id.clone(),
                text,
                brief: outcome.brief,
                step,
            },
            outcome.adds,
        ))
    }

    /// Añade algo al final de las instrucciones. Lo de antes no cambia, y se quedan así:
    /// en la pregunta siguiente empiezan igual (T9, fase 1b).
    fn instruct(&mut self, more: &str) {
        match self.request.messages.first_mut() {
            Some(first) if first.role == ChatRole::System => {
                first.content = format!("{}\n\n{more}", first.content);
            }
            _ => self
                .request
                .messages
                .insert(0, ChatMessage::new(ChatRole::System, more.to_string())),
        }
    }

    /// Fuera del hilo de los eventos. Si se detiene, este turno se corta en el
    /// acto y la herramienta acaba en cuanto lo ve; por eso es ella quien guarda
    /// su paso.
    async fn run_tool(
        &mut self,
        tool: Arc<Tool>,
        arguments: Value,
        step: &mut Step,
    ) -> ToolOutcome {
        let (cancel, record) = (Arc::clone(&self.cancel), Arc::clone(&self.record));
        let mut running = step.clone();
        let progress = tool.progress.clone();
        let mut work = tauri::async_runtime::spawn_blocking(move || {
            let started = Instant::now();
            let outcome = (tool.run)(&arguments, &cancel);
            let elapsed = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
            close(
                &mut running,
                &outcome.end,
                cancel.load(Ordering::Relaxed),
                elapsed,
            );
            record(&running);
            (outcome, running)
        });
        // Preparar los paquetes de un proyecto puede llevar medio minuto: se cuenta cómo va.
        let mut told = None;
        let done = loop {
            let Some(progress) = &progress else {
                break work.await;
            };
            let mut tick = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(SHOW_EVERY));
            let first = std::future::poll_fn(|context| {
                if let Poll::Ready(done) = Pin::new(&mut work).poll(context) {
                    return Poll::Ready(Some(done));
                }
                Pin::new(&mut tick).poll(context).map(|_| None)
            });
            if let Some(done) = first.await {
                break done;
            }
            let now = progress.now();
            if now != told {
                told = now;
                self.emitter.content(InferenceEventDto::Working {
                    request_id: self.emitter.request_id.clone(),
                    index: self.index.next(),
                    working: now.map(|(stage, done, total)| WorkingDto { stage, done, total }),
                });
            }
        };
        match done {
            Ok((outcome, done)) => {
                *step = done;
                outcome
            }
            // La herramienta ha fallado por dentro: es un error como otro.
            Err(_) => {
                let outcome = ToolOutcome {
                    text: "Error: la herramienta ha fallado.".to_string(),
                    brief: "un paso que falló".to_string(),
                    end: StepEnd {
                        error: Some("internal"),
                        ..StepEnd::default()
                    },
                    changes: Vec::new(),
                    adds: None,
                    reads: None,
                };
                close(step, &outcome.end, false, 0);
                self.save(step).await;
                outcome
            }
        }
    }

    async fn used(&self) -> u64 {
        let body = self.body();
        if let Some(counter) = self.counter
            && let Ok(tokens) = counter.count(&LocalHttpClient::new(), &body).await
        {
            return tokens;
        }
        // Estimación prudente: tres caracteres por token.
        body.to_string().chars().count() as u64 / 3
    }

    /// Hace sitio antes de cada petición, para que ocupe como mucho `limit`. Va de lo que
    /// menos falta hace a lo que más, y para en cuanto cabe:
    ///
    /// 1. lo que iba pensando en los pasos anteriores, si es mucho. Con «Piensa: a fondo» puede
    ///    ser más que lo leído, y no se quitaba: la petición acababa por no caber (2026-12-25).
    ///    Si es poco se queda: es donde va diciendo lo que encuentra;
    /// 2. lo más antiguo que ha leído, pero antes toma apuntes ([`Self::take_notes`]). Sin ellos,
    ///    con diez archivos que no caben a la vez, gpt-oss contestaba solo sobre los dos últimos;
    ///    si no le salen, se queda en una línea ([`Self::drop_results`]);
    /// 3. los turnos anteriores de la conversación, que se resumen.
    ///
    /// Devuelve si ha quitado algo.
    async fn make_room(&mut self, limit: u64) -> Result<bool, EngineError> {
        let mut used = self.used().await;
        if used <= limit {
            return Ok(false);
        }
        let before = used;
        // Se quita de golpe hasta aquí: el motor vuelve a leer desde lo primero que cambia, y
        // quitar algo en cada paso le obligaría a releerlo todo cada vez.
        let goal = limit * 2 / 3;
        if self.thoughts() > limit / 3 && self.forget_thoughts() {
            used = self.used().await;
        }
        if used > limit && self.has_read() && self.take_notes(goal).await? {
            used = self.used().await;
        }
        if used > limit && self.forget_thoughts() {
            used = self.used().await;
        }
        if used > limit {
            used = self.drop_results(used, goal).await;
        }
        if used > limit && self.sum_up().await? {
            used = self.used().await;
        }
        if used > limit {
            self.shorten_last(used, limit).await;
            used = self.used().await;
        }
        Ok(used < before)
    }

    /// Lo que ocupa lo que iba pensando en todos los pasos menos el último, en tokens.
    fn thoughts(&self) -> u64 {
        let older = self.exchanges.split_last().map_or(&[][..], |(_, all)| all);
        let letters = older
            .iter()
            .filter_map(|exchange| exchange.asked["reasoning_content"].as_str());
        letters.map(|text| text.chars().count() as u64).sum::<u64>() / 3
    }

    /// Quita lo que iba pensando en todos los pasos menos el último.
    fn forget_thoughts(&mut self) -> bool {
        let Some((_, older)) = self.exchanges.split_last_mut() else {
            return false;
        };
        let mut any = false;
        for exchange in older {
            let asked = exchange.asked.as_object_mut();
            any |= asked.is_some_and(|asked| asked.remove("reasoning_content").is_some());
        }
        any
    }

    /// ¿Hay algo leído, antes del último paso, que siga delante?
    fn has_read(&self) -> bool {
        let older = self
            .exchanges
            .split_last()
            .map_or(&[][..], |(_, older)| older);
        older
            .iter()
            .flat_map(|exchange| &exchange.results)
            .map(|result| &result.step)
            .any(|step| !step.dropped && step.error.is_none() && !step.tool.starts_with("propose_"))
    }

    /// Apunta lo que ha averiguado, y suelta lo más antiguo que ha leído hasta llegar a `goal`.
    /// Que no le salga no es un fallo: se quita como lo demás.
    async fn take_notes(&mut self, goal: u64) -> Result<bool, EngineError> {
        // Sin lo último, que es lo que no cabe.
        let last = self.exchanges.len() - 1;
        let before = self.exchanges.first().filter(|first| first.notes);
        let before = before.and_then(|first| Some(first.asked["content"].as_str()?.to_string()));
        let mut body = self.body_with(last);
        if let Some(body) = body.as_object_mut() {
            if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
                messages.push(compact::asks_for_notes(before.is_some()));
            }
            use_no_tools(body);
            body.insert(
                "max_tokens".into(),
                (compact::room_for(self.context) * 3 / 2).into(),
            );
            body.insert("reasoning_effort".into(), Thinking::Off.effort().into());
        }
        self.tell_summarizing(true);
        let notes = self.ask_quietly(&body).await;
        self.tell_summarizing(false);
        let notes = match notes.map(|answer| answer.notes()) {
            Ok(Some(notes)) => notes,
            Err(EngineError::Cancelled) => return Err(EngineError::Cancelled),
            _ => return Ok(false),
        };
        // Los de antes se quedan. Al sustituirlos por los nuevos se perdía lo que decían:
        // «ya lo tengo de Ávila y de Soria», y ni rastro del dato (2026-12-25).
        let mut notes = match before {
            Some(before) => {
                self.exchanges.remove(0);
                format!("{before}\n\n{notes}")
            }
            None => notes,
        };
        self.exchanges.insert(
            0,
            Exchange {
                asked: json!({ "role": "assistant", "content": notes }),
                results: Vec::new(),
                reminder: Some(self.past.told().into()),
                notes: true,
            },
        );
        while self.exchanges.len() > 2 && self.used().await > goal {
            let gone = self.exchanges.remove(1);
            // Lo que pensó en ese paso va detrás: a menudo ya decía lo que había encontrado.
            let thought = gone.asked["reasoning_content"].as_str();
            if let Some(thought) = thought.filter(|text| text.trim().len() >= MIN_FINDING) {
                notes.push_str("\n\n");
                notes.push_str(thought.trim());
                let kept = compact::last_of(&notes, self.context);
                self.exchanges[0].asked["content"] = kept.into();
            }
            for result in gone.results {
                let mut step = result.step;
                self.past.add(&step);
                if !step.dropped {
                    step.dropped = true;
                    self.save(&step).await;
                    self.show(&step);
                }
            }
            self.exchanges[0].reminder = Some(self.past.told().into());
        }
        Ok(true)
    }

    fn tell_summarizing(&mut self, on: bool) {
        self.emitter.content(InferenceEventDto::Working {
            request_id: self.emitter.request_id.clone(),
            index: self.index.next(),
            working: on.then_some(WorkingDto {
                stage: Stage::Summarizing,
                done: 0,
                total: 0,
            }),
        });
    }

    /// Resume los turnos anteriores a la pregunta. No hay, o no se puede: `false`.
    async fn sum_up(&mut self) -> Result<bool, EngineError> {
        let messages = &mut self.request.messages;
        let (first, last) = (context_window::first_turn(messages), messages.len() - 1);
        let Some(recall) = self.recall.as_mut().filter(|_| last > first) else {
            return Ok(false);
        };
        let Some(upto) = recall.ids.get(last - 1).cloned().flatten() else {
            return Ok(false);
        };
        let left = Left {
            messages: messages.drain(first..last).collect(),
            upto,
            before: None,
        };
        recall.ids.drain(first..last);
        let job = compact::Job {
            left,
            scribe: compact::Scribe {
                context: self.context,
                fields: self.fields.clone(),
                save: Arc::clone(&recall.save),
            },
        };
        let mut line = compact::Line {
            client: &self.client,
            emitter: &self.emitter,
            index: &mut self.index,
            port: self.port,
            cancel: &self.cancel,
        };
        job.run(&mut line, &mut self.request).await?;
        Ok(true)
    }

    /// Los resultados más antiguos se quedan en una línea, hasta llegar a `goal`. El último,
    /// no. Devuelve lo que queda.
    async fn drop_results(&mut self, mut used: u64, goal: u64) -> u64 {
        let places: Vec<(usize, usize)> = self
            .exchanges
            .iter()
            .enumerate()
            .flat_map(|(at, exchange)| (0..exchange.results.len()).map(move |n| (at, n)))
            .collect();
        let Some((_, older)) = places.split_last() else {
            return used;
        };
        for &(at, n) in older {
            if used <= goal {
                break;
            }
            if self.exchanges[at].results[n].step.dropped {
                continue;
            }
            let brief = self.exchanges[at].results[n].brief.clone();
            self.drop_result(
                at,
                n,
                format!("({brief}. Ya no cabe: vuelve a pedirlo si hace falta)"),
            )
            .await;
            used = self.used().await;
        }
        used
    }

    /// Ni solo cabe lo último que ha leído: se quita, y se le dice cuánto puede pedir.
    async fn shorten_last(&mut self, used: u64, limit: u64) {
        let Some(at) = self
            .exchanges
            .iter()
            .rposition(|exchange| !exchange.results.is_empty())
        else {
            return;
        };
        let n = self.exchanges[at].results.len() - 1;
        if self.exchanges[at].results[n].step.dropped {
            return;
        }
        let step = &self.exchanges[at].results[n].step;
        let lines = match (step.first_line, step.last_line) {
            (Some(first), Some(end)) => u64::try_from(end - first + 1).unwrap_or(0),
            _ => 0,
        };
        self.drop_result(
            at,
            n,
            "Error: el resultado no cabe en lo que puedes leer de una vez.".to_string(),
        )
        .await;
        let without = self.used().await;
        let fit =
            lines * limit.saturating_sub(without) * 3 / 4 / used.saturating_sub(without).max(1);
        let advice = if fit >= 10 {
            format!(" Pide como mucho {fit} líneas.")
        } else {
            " Pide algo más concreto, o contesta con lo que ya sabes.".to_string()
        };
        self.exchanges[at].results[n].text.push_str(&advice);
    }

    async fn drop_result(&mut self, at: usize, n: usize, text: String) {
        let Exchange { asked, results, .. } = &mut self.exchanges[at];
        let result = &mut results[n];
        result.text = text;
        result.step.dropped = true;
        let in_project = result.step.source == PROJECT;
        forget(
            &mut asked["tool_calls"][n]["function"]["arguments"],
            in_project,
        );
        let step = result.step.clone();
        self.save(&step).await;
        self.show(&step);
    }
}

/// Quita de una petición ya hecha los textos largos, que también ocupan. Los que
/// propuso para un archivo los puede leer en él, que ya sale con sus cambios.
fn forget(arguments: &mut Value, in_project: bool) {
    let note = if in_project {
        "(ya propuesto: léelo con read_lines si te hace falta)"
    } else {
        "(un texto largo, que ya se envió)"
    };
    let Some(Value::Object(mut data)) = arguments
        .as_str()
        .and_then(|text| serde_json::from_str(text).ok())
    else {
        return;
    };
    let mut long = false;
    for value in data.values_mut() {
        if value.as_str().is_some_and(|text| text.len() > LONG_TEXT) {
            *value = note.into();
            long = true;
        }
    }
    if long {
        *arguments = Value::Object(data).to_string().into();
    }
}

/// Cierra un paso con lo que ha dado su herramienta.
fn close(step: &mut Step, end: &StepEnd, cancelled: bool, elapsed_ms: i64) {
    step.status = if cancelled {
        StepStatus::Cancelled
    } else if end.error.is_some() {
        StepStatus::Failed
    } else {
        StepStatus::Done
    };
    step.error = end.error.map(str::to_string);
    step.first_line = end.first_line;
    step.last_line = end.last_line;
    step.total = end.total;
    step.cut = end.cut;
    step.elapsed_ms = Some(elapsed_ms);
}

#[cfg(test)]
pub(super) mod tests;
