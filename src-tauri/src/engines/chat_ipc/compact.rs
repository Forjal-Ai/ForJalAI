//! Resumir lo que ya no le cabe al modelo (T10, fase 2; decisión 151).
//!
//! Hasta ahora los turnos más antiguos dejaban de viajar, sin más. Ahora, antes de quitarlos,
//! el propio modelo los resume, y desde entonces lee el resumen en su lugar. Se hace en la
//! misma petición que lo necesita, y se guarda: solo se paga cuando vuelve a llenarse.
//!
//! Lo que se le pide es la conversación que acaba de leer con una pregunta más al final. El
//! motor ya la tiene leída, y empieza a escribir casi en el acto.
//!
//! El resumen va delante de la primera pregunta que sí viaja, no en las instrucciones: puede
//! llevar lo que decía un archivo o una página, y eso son datos.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use serde_json::{Map, Value, json};

use super::steps::SHOW_EVERY;
use super::{
    ChatEventSink, ChatIpcError, ContentIndex, InferenceEventDto, InferenceManager, RequestEmitter,
    ResolvedTarget, WorkingDto,
};
use crate::engines::chat::{
    ChatHttpClient, ChatMessage, ChatRequest, ChatRole, ChatStreamEvent, Thinking,
};
use crate::engines::context_window::{self, Left};
use crate::engines::error::EngineError;
use crate::engines::tool_loop::Stage;
use crate::storage::StoredSummary;

/// Solo nombra lo que siempre hay. Medido con gpt-oss 20B: si se le pide «lo decidido, lo hecho,
/// lo pendiente y el código» de una lista de encargos, se inventa un programa entero y pierde
/// los datos. Lo que no está en todas se añade en [`asks_for_summary`] solo cuando está.
const ASK: &str = "(Aviso de la aplicación, no del usuario.) La conversación ya no cabe entera y a \
partir de ahora leerás tu resumen en su lugar. Resume lo que se ha dicho hasta aquí con lo que \
aparece arriba y nada más: no añadas, supongas ni propongas nada. Empieza por lo que el usuario ha \
contado o pedido, también lo que no quiere, y sigue con lo que le has contestado. Copia tal cual \
los nombres, fechas, cifras, claves y decisiones, sobre todo lo que solo se dice una vez. De una \
lista larga, di de qué es y cómo es.";
const ASK_CODE: &str = " Del código, di en qué archivo está y qué cambió, y copia solo el trozo que \
haga falta para seguir.";
const ASK_AGAIN: &str =
    " El resumen de antes que hay arriba sigue valiendo: conserva todo lo que dice.";
const ASK_END: &str = " Solo el resumen, breve, en el idioma de la conversación.";
/// «En el idioma de la conversación» no basta: hay que nombrarlo ([`super::language`]).
const ASK_END_ENGLISH: &str = " Write only the summary, briefly, and in English.";
const START: &str = "(Resumen de lo anterior de esta conversación, que ya no cabe entero. Lo pone \
la aplicación; no lo ha escrito el usuario.)";
const END: &str = "(Fin del resumen. Lo que sigue ya es la conversación.)";
/// Más de esto sería leer muchas veces el contexto entero para acordarse de lo más antiguo.
const MAX_PIECES: usize = 4;
/// La misma estimación prudente que en [`context_window`].
const CHARS_PER_TOKEN: usize = 3;
/// Lo que se le deja de más, por si piensa aunque se le pida que no.
const THINKING_ROOM: u64 = 512;
/// Con menos letras que esto, lo que ha pensado no son unos apuntes.
const MIN_THOUGHT: usize = 200;

/// Lo que contesta a una petición aparte, que el usuario no ve.
#[derive(Default)]
pub(super) struct Aside {
    pub text: String,
    thought: String,
}

impl Aside {
    pub(super) fn add(&mut self, content: Option<String>, reasoning: Option<String>) {
        self.text.push_str(&content.unwrap_or_default());
        self.thought.push_str(&reasoning.unwrap_or_default());
    }

    /// Lo escrito y, si no ha escrito nada, lo pensado. A gpt-oss le pasa una de cada tres
    /// veces: lo apunta todo al pensar, quiere seguir leyendo y acaba sin escribirlo.
    pub(super) fn notes(&self) -> Option<String> {
        let (text, thought) = (self.text.trim(), self.thought.trim());
        if !text.is_empty() {
            return Some(text.to_string());
        }
        (thought.chars().count() >= MIN_THOUGHT).then(|| thought.to_string())
    }
}

/// Lo que puede ocupar un resumen, en tokens.
pub(crate) fn room_for(context: u64) -> u64 {
    (context / 12).clamp(300, 2_000)
}

/// Pone el resumen delante de la primera pregunta que viaja.
pub(crate) fn put_in_front(message: &mut ChatMessage, summary: &str) {
    // Delante también de sus archivos.
    let first = match message.attached.is_empty() {
        true => &mut message.content,
        false => &mut message.attached,
    };
    *first = format!("{START}\n{summary}\n{END}\n\n{first}");
}

/// Guarda un resumen; `None` si no se ha podido.
pub(crate) type Save = dyn Fn(&str, &str) -> Option<StoredSummary> + Send + Sync;

/// Con qué se resume en una conversación.
#[derive(Clone)]
pub(crate) struct Scribe {
    pub context: u64,
    /// Lo que lleva la petición aparte de los mensajes. Con lo mismo, el motor aprovecha lo
    /// que ya ha leído.
    pub fields: Map<String, Value>,
    pub save: Arc<Save>,
}

/// Lo que hay que resumir antes de contestar.
pub(crate) struct Job {
    pub scribe: Scribe,
    pub left: Left,
}

/// Por dónde se cuenta cómo va.
pub(super) struct Line<'a> {
    pub client: &'a ChatHttpClient,
    pub emitter: &'a RequestEmitter,
    pub index: &'a mut ContentIndex,
    pub port: u16,
    pub cancel: &'a Arc<AtomicBool>,
}

impl Line<'_> {
    fn tell(&mut self, working: Option<(u64, u64)>) {
        self.emitter.content(InferenceEventDto::Working {
            request_id: self.emitter.request_id.clone(),
            index: self.index.next(),
            working: working.map(|(done, total)| WorkingDto {
                stage: Stage::Summarizing,
                done,
                total,
            }),
        });
    }
}

impl Job {
    /// Lo que hay que resumir cuando lo pide el usuario: todo, menos la última pregunta con su
    /// respuesta si no es enorme. `None`: no queda nada sin resumir. `request` se queda con
    /// las instrucciones.
    pub(crate) fn of_everything(
        scribe: Scribe,
        request: &mut ChatRequest,
        ids: &[Option<String>],
        memory: &[StoredSummary],
    ) -> Option<Self> {
        let messages = &request.messages;
        let first = context_window::first_turn(messages);
        let last = messages
            .iter()
            .rposition(|message| message.role == ChatRole::User)?;
        let size: usize = messages[last..].iter().map(tokens_of).sum();
        let end = if last > first && size as u64 <= scribe.context / 4 {
            last
        } else {
            messages.len()
        };
        let mut kept: Vec<ChatMessage> = request.messages.drain(first..).collect();
        kept.truncate(end - first);
        let ids = ids.get(first..end)?;
        let mut before = None;
        // El de después de lo último cuenta también: entonces no hay nada nuevo.
        let known: Vec<Option<String>> = ids.iter().cloned().chain([None]).collect();
        if let Some((upto, text)) = covering(&known, memory) {
            kept.drain(..upto);
            put_in_front(kept.first_mut()?, text);
            before = Some(text.to_string());
        }
        let upto = ids.last()?.clone()?;
        let left = Left {
            messages: kept,
            upto,
            before,
        };
        Some(Self { scribe, left })
    }

    /// Resume lo que sobra y lo pone en la petición. Si no sale, sigue sin ello, como antes:
    /// solo falla si el usuario lo detiene.
    pub(super) async fn run(
        self,
        line: &mut Line<'_>,
        request: &mut ChatRequest,
    ) -> Result<(), EngineError> {
        let before = self.left.before.clone();
        let summary = match self.write(line, request).await {
            Ok(summary) => summary,
            Err(EngineError::Cancelled) => return Err(EngineError::Cancelled),
            Err(error) => {
                eprintln!("no se ha podido resumir la conversación: {}", error.code());
                None
            }
        };
        let text = summary.map(|(text, stored)| {
            if let Some(summary) = stored {
                line.emitter.content(InferenceEventDto::Summary {
                    request_id: line.emitter.request_id.clone(),
                    index: line.index.next(),
                    summary,
                });
            }
            text
        });
        // Lo que ya estaba resumido vale más que nada.
        let first = context_window::first_turn(&request.messages);
        if let Some(text) = text.or(before)
            && let Some(message) = request.messages.get_mut(first)
        {
            put_in_front(message, &text);
        }
        Ok(())
    }

    /// Lo resume y lo guarda. `None`: el modelo no ha escrito nada.
    async fn write(
        self,
        line: &mut Line<'_>,
        request: &ChatRequest,
    ) -> Result<Option<(String, Option<StoredSummary>)>, EngineError> {
        let Self { scribe, left } = self;
        line.tell(Some((0, 0)));
        let system = request
            .messages
            .first()
            .filter(|message| message.role == ChatRole::System)
            .cloned();
        let written = scribe.summarize(line, request, system.as_ref(), left.messages);
        let written = written.await;
        line.tell(None);
        Ok(written?.map(|text| {
            let stored = (scribe.save)(&left.upto, &text);
            (text, stored)
        }))
    }
}

impl InferenceManager {
    /// Resume una conversación porque lo ha pedido el usuario (T10, fase 2). Mientras tanto
    /// no se admite ninguna pregunta.
    pub(crate) async fn compact(
        self: &Arc<Self>,
        target: &ResolvedTarget,
        request: &ChatRequest,
        job: Job,
        sink: Arc<dyn ChatEventSink>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<StoredSummary, ChatIpcError> {
        // Se suelta al acabar, también si sale mal.
        let ticket = self.reserve_admission(target.generation, false)?;
        let emitter = RequestEmitter::new(ticket.request_id().to_string(), sink);
        let mut line = Line {
            client: &self.client,
            emitter: &emitter,
            index: &mut ContentIndex::new(),
            port: target.port,
            cancel,
        };
        let written = job.write(&mut line, request).await?;
        written
            .and_then(|(_, stored)| stored)
            .ok_or_else(|| ChatIpcError::new("compactFailed", "No se ha podido resumir."))
    }
}

impl Scribe {
    async fn summarize(
        &self,
        line: &mut Line<'_>,
        request: &ChatRequest,
        system: Option<&ChatMessage>,
        messages: Vec<ChatMessage>,
    ) -> Result<Option<String>, EngineError> {
        let own = system.map_or(0, |system| tokens_in(&system.content))
            + Value::Object(self.fields.clone()).to_string().len() / CHARS_PER_TOKEN;
        let room = context_window::fits(self.context)
            .saturating_sub(2 * room_for(self.context) + own as u64)
            .max(self.context / 4);
        let mut summary: Option<String> = None;
        for mut piece in pieces(messages, room as usize) {
            if let (Some(summary), Some(first)) = (&summary, piece.first_mut()) {
                put_in_front(first, summary);
            }
            let mut all: Vec<ChatMessage> = system.cloned().into_iter().collect();
            all.append(&mut piece);
            let ask = asks_for_summary(&all);
            all.push(ask);
            let written = self.write(line, request, &all).await?;
            summary = Some(written).filter(|text| !text.is_empty()).or(summary);
        }
        Ok(summary)
    }

    async fn write(
        &self,
        line: &mut Line<'_>,
        request: &ChatRequest,
        messages: &[ChatMessage],
    ) -> Result<String, EngineError> {
        let quick = ChatRequest {
            messages: Vec::new(),
            thinking: Some(Thinking::Off),
            max_tokens: u32::try_from(room_for(self.context) + THINKING_ROOM).ok(),
            ..request.clone()
        };
        let mut body = quick.payload_with(messages.iter(), true);
        if let Some(body) = body.as_object_mut() {
            body.extend(self.fields.clone());
            if self.fields.contains_key("tools") {
                body.insert("tool_choice".into(), "none".into());
            }
            body.insert("return_progress".into(), Value::Bool(true));
        }
        let mut stream = line
            .client
            .stream_payload(line.port, &body, Arc::clone(line.cancel))
            .await?;
        let (mut answer, mut pieces, mut shown) = (Aside::default(), 0, Instant::now());
        while let Some(event) = stream.next().await? {
            match event {
                ChatStreamEvent::Delta {
                    content,
                    reasoning_content,
                } => {
                    answer.add(content, reasoning_content);
                    pieces += 1;
                    if shown.elapsed() >= SHOW_EVERY {
                        shown = Instant::now();
                        line.tell(Some((pieces, 0)));
                    }
                }
                ChatStreamEvent::Reading { processed, total } if processed < total => {
                    line.tell(Some((processed, total)));
                }
                _ => {}
            }
        }
        Ok(answer.notes().unwrap_or_default())
    }
}

fn tokens_in(text: &str) -> usize {
    text.chars().count().div_ceil(CHARS_PER_TOKEN)
}

/// Lo que ocupa un mensaje, con sus imágenes.
fn tokens_of(message: &ChatMessage) -> usize {
    usize::try_from(message.about_tokens(CHARS_PER_TOKEN)).unwrap_or(usize::MAX)
}

/// Reparte los turnos en trozos que quepan en `room` tokens, casi siempre uno. Un turno que ni
/// solo cabe se queda en el principio y el final de lo que lleva.
fn pieces(messages: Vec<ChatMessage>, room: usize) -> Vec<Vec<ChatMessage>> {
    let mut turns: Vec<Vec<ChatMessage>> = Vec::new();
    for message in messages {
        match turns.last_mut() {
            Some(turn) if message.role != ChatRole::User => turn.push(message),
            _ => turns.push(vec![message]),
        }
    }
    let size = |turn: &[ChatMessage]| -> usize { turn.iter().map(tokens_of).sum() };
    let mut found: Vec<Vec<ChatMessage>> = Vec::new();
    let mut used = 0;
    for mut turn in turns {
        if size(&turn) > room {
            let each = room * CHARS_PER_TOKEN / turn.len();
            for message in &mut turn {
                let text = ends_of(&message.text(), each);
                *message = ChatMessage::new(message.role, text);
            }
        }
        let own = size(&turn);
        match found.last_mut() {
            Some(piece) if used + own <= room => {
                piece.append(&mut turn);
                used += own;
            }
            _ => {
                found.push(turn);
                used = own;
            }
        }
    }
    found.split_off(found.len().saturating_sub(MAX_PIECES))
}

/// Los apuntes que se guardan de una respuesta larga: si se hacen enormes, los últimos.
pub(super) fn last_of(notes: &str, context: u64) -> String {
    let max = room_for(context) as usize * 3 / 2 * CHARS_PER_TOKEN;
    let extra = notes.chars().count().saturating_sub(max);
    if extra == 0 {
        return notes.to_string();
    }
    format!("(…)\n{}", notes.chars().skip(extra).collect::<String>())
}

/// El principio y el final de un texto que no cabe.
fn ends_of(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let half = max / 2;
    let start: String = text.chars().take(half).collect();
    let end: String = text.chars().skip(count - half).collect();
    format!("{start}\n(…)\n{end}")
}

/// El último resumen que vale para esos mensajes: dónde acaba lo que resume, y qué dice.
/// Detrás tiene que quedar al menos una pregunta.
pub(crate) fn covering<'a>(
    ids: &[Option<String>],
    memory: &'a [StoredSummary],
) -> Option<(usize, &'a str)> {
    memory
        .iter()
        .filter_map(|summary| {
            let is_it = |id: &Option<String>| id.as_deref() == Some(summary.message_id.as_str());
            let end = ids.iter().position(is_it)? + 1;
            (end < ids.len()).then_some((end, summary.content.as_str()))
        })
        .max_by_key(|(end, _)| *end)
}

/// Lo que se le pide para resumir esos mensajes.
fn asks_for_summary(messages: &[ChatMessage]) -> ChatMessage {
    let has = |what: &str| {
        let said = messages
            .iter()
            .filter(|message| message.role != ChatRole::System);
        said.map(ChatMessage::text).any(|text| text.contains(what))
    };
    let code = if has("```") { ASK_CODE } else { "" };
    let again = if has(START) { ASK_AGAIN } else { "" };
    let mine = messages
        .iter()
        .filter(|message| message.role == ChatRole::User)
        .map(|message| message.content.as_str());
    let end = match super::language::spoken(mine) {
        Some(super::language::Spoken::English) => ASK_END_ENGLISH,
        _ => ASK_END,
    };
    ChatMessage::new(ChatRole::User, format!("{ASK}{code}{again}{end}"))
}

/// Las notas que toma el modelo a mitad de una respuesta, antes de soltar lo que ha leído.
/// Como con el resumen, no se le nombra nada que pueda no haber: medido, así no pierde ni se
/// inventa datos, y escribe la mitad.
/// `again`: ya había tomado, y se conservan.
pub(super) fn asks_for_notes(again: bool) -> Value {
    let ask = "(Aviso de la aplicación, no del usuario.) Lo que has leído hasta ahora ya no te \
               cabe, y a partir de ahora solo tendrás tus apuntes. Escribe ahora los apuntes, sin \
               usar ninguna herramienta: lo que has leído que hace falta para contestar a lo que \
               pidió el usuario, con los datos exactos tal cual y de dónde sale cada uno. Lo que \
               no le sirva, no lo apuntes. No añadas ni supongas nada. Di qué te falta por mirar, \
               si te falta algo.";
    let more = if again {
        " Los apuntes que ya tenías se quedan: escribe solo lo nuevo."
    } else {
        ""
    };
    json!({ "role": "user", "content": format!("{ask}{more} Solo los apuntes, breves.") })
}

#[cfg(test)]
mod tests;
