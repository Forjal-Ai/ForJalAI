//! Qué parte de una conversación viaja al modelo cuando ya no cabe entera (T8,
//! fase 1a; decisión 119).
//!
//! Se cuenta en tokens, justo antes de enviar y en un solo sitio. Los cuenta el
//! motor, con el mismo cuerpo que la petición: con llama.cpp 1.2.0 tarda 45 ms
//! con 68.000 tokens y 0,26 s con 350.000 (medido el 2026-12-22); con Strata, 20 ms con 39.000.
//! Si no los cuenta, se estiman, y se dice.
//!
//! Se quitan turnos enteros, los más antiguos primero, y varios de golpe. El
//! motor solo se ahorra releer lo que empieza igual que la vez anterior: quitar
//! un par por pregunta le obligaría a leerlo todo cada vez (con Qwen3.8 27B, 15
//! segundos en vez de 1,6).
//!
//! El corte no se guarda: sale de cuánto le sobra a la conversación, a saltos de
//! un tercio de lo que cabe. Por eso es el mismo tras reiniciar y no se mueve
//! hasta que vuelve a llenarse.
//!
//! Lo que se quita no se pierde: antes de contestar, el modelo lo resume, y desde entonces
//! lee el resumen en su lugar ([`super::chat_ipc::compact`]; T10, fase 2).

use std::borrow::Cow;

use serde::Serialize;
use serde_json::{Value, json};

use super::chat::{ChatMessage, ChatRequest, ChatRole};
use super::chat_ipc::compact::{covering, put_in_front};
use super::error::EngineError;
use super::http::LocalHttpClient;
use crate::storage::StoredSummary;

/// Cuenta los tokens de una petición de chat sin contestarla.
const COUNT_PATH: &str = "/v1/chat/completions/input_tokens";
/// Strata y Basalt no tienen esa, pero sí la de Anthropic, que cuenta un texto.
const TEXT_COUNT_PATH: &str = "/v1/messages/count_tokens";
/// Lo que añade la plantilla alrededor de cada mensaje, con lo que la cuenta de un texto se
/// queda siempre por encima: medido con Strata, entre un 1 y un 5 %.
const PER_MESSAGE: u64 = 8;

/// Parte del contexto que se deja para la respuesta, pensamiento incluido.
const ANSWER_SHARE: u64 = 4;
/// Y su máximo: con contextos grandes, una cuarta parte sería de más.
const MAX_ANSWER_ROOM: u64 = 4_096;
/// Con menos sitio que esta parte para contestar, la pregunta no cabe.
const MIN_ANSWER_SHARE: u64 = 16;
/// Estimación prudente de caracteres por token, la misma que la de los adjuntos
/// (`attachments.ts`).
const CHARS_PER_TOKEN: usize = 3;

/// Lo que lleva la petición aparte de los mensajes, y qué parte del contexto puede
/// ocupar la conversación (T8, fase 2b).
#[derive(Debug, Clone, Default)]
pub(crate) struct Room {
    /// Campos que también ocupan: las herramientas.
    pub fields: serde_json::Map<String, Value>,
    /// Lo que se deja libre para lo que lean las herramientas, en tokens. Nunca más
    /// de la mitad de lo que cabe.
    pub spare: u64,
    /// Lo que ocupará el resumen de lo que se quite (T10, fase 2).
    pub summary: u64,
}

/// Lo que se ha quitado de una petición y hay que resumir (T10, fase 2).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Left {
    /// Por orden. El primero lleva delante el resumen que hubiera.
    pub messages: Vec<ChatMessage>,
    /// El último de ellos.
    pub upto: String,
    /// El resumen que hubiera.
    pub before: Option<String>,
}

/// Quien cuenta los tokens: el motor en marcha.
///
/// Estimarlos no basta: con una lista llena de cifras salían un 30 % menos de los que eran, y
/// la petición podía no caber (Strata, 2026-12-25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Counter {
    pub port: u16,
    /// Solo sabe contar un texto, no una petición.
    pub text_only: bool,
}

impl Counter {
    /// El del motor que lanzó ese perfil.
    pub(crate) fn at(port: u16, profile_id: &str) -> Self {
        Self {
            port,
            text_only: !super::llama::owns(profile_id),
        }
    }

    pub(crate) fn of(target: &super::chat_ipc::ResolvedTarget) -> Self {
        Self::at(target.port, &target.profile_id)
    }

    /// Cuenta lo que ocupa una petición entera.
    pub(crate) async fn count(
        self,
        http: &LocalHttpClient,
        body: &Value,
    ) -> Result<u64, EngineError> {
        let (path, asked, more) = if self.text_only {
            let (text, messages) = as_text(body);
            let message = json!({ "role": "user", "content": text });
            let asked = json!({ "model": body["model"], "messages": [message] });
            (TEXT_COUNT_PATH, Cow::Owned(asked), messages * PER_MESSAGE)
        } else {
            (COUNT_PATH, Cow::Borrowed(body), 0)
        };
        let response = http.post_json(self.port, path, &asked).await?;
        let tokens = response.json.get("input_tokens").and_then(Value::as_u64);
        Ok(tokens.ok_or(EngineError::BadStructure)? + more)
    }
}

/// Todo lo que lee el modelo de una petición, seguido, y cuántos mensajes lleva.
fn as_text(body: &Value) -> (String, u64) {
    let messages = body["messages"].as_array().map_or(&[][..], Vec::as_slice);
    let mut parts: Vec<Cow<'_, str>> = Vec::new();
    for message in messages {
        for key in ["reasoning_content", "content"] {
            parts.extend(message[key].as_str().map(Cow::Borrowed));
        }
        parts.extend(message.get("tool_calls").map(|it| it.to_string().into()));
    }
    parts.extend(body.get("tools").map(|it| it.to_string().into()));
    (parts.join("\n"), messages.len() as u64)
}

/// Lo que puede ocupar una petición, dejando sitio para la respuesta.
pub(crate) fn fits(context: u64) -> u64 {
    context - (context / ANSWER_SHARE).min(MAX_ANSWER_ROOM)
}

/// Lo que se ha enviado de una conversación.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextReport {
    /// Mensajes anteriores que no han viajado. Siempre son los primeros.
    pub omitted: usize,
    /// El primero que sí ha viajado, si falta alguno y la interfaz dijo cuál es.
    pub first_read_id: Option<String>,
    pub input_tokens: u64,
    pub context_tokens: u64,
    /// Contados por el motor; si no, estimados.
    pub exact: bool,
}

/// Deja en la petición lo que cabe en un contexto de `context` tokens. `ids`
/// son los identificadores de sus mensajes, en el mismo orden. Sin `counter`, los tokens se
/// estiman.
///
/// La pregunta actual y las instrucciones no se tocan nunca: si no caben ellas
/// solas, es un error.
pub(crate) async fn fit(
    request: &mut ChatRequest,
    ids: &[Option<String>],
    context: u64,
    counter: Option<Counter>,
) -> Result<ContextReport, EngineError> {
    let fitted = fit_in(request, ids, context, counter, &Room::default(), &[]).await;
    fitted.map(|(report, _)| report)
}

/// [`fit`], contando lo que lleva la petición además de los mensajes. Lo que ya está resumido
/// (`memory`) no viaja: va su resumen. Devuelve también lo que ha tenido que quitar.
pub(crate) async fn fit_in(
    request: &mut ChatRequest,
    ids: &[Option<String>],
    context: u64,
    counter: Option<Counter>,
    room: &Room,
    memory: &[StoredSummary],
) -> Result<(ContextReport, Option<Left>), EngineError> {
    let mut ids = ids.to_vec();
    let first = first_turn(&request.messages);
    let mut before = None;
    let mut remembered = 0;
    if ids.len() == request.messages.len()
        && let Some((end, text)) = covering(&ids, memory).filter(|(end, _)| *end > first)
    {
        request.messages.drain(first..end);
        ids.drain(first..end);
        remembered = end - first;
        put_in_front(&mut request.messages[first], text);
        before = Some(text.to_string());
    }
    let starts = turn_starts(&request.messages);
    let http = LocalHttpClient::new();
    let mut measure = Measure {
        request,
        starts: &starts,
        room,
        engine: counter.map(|counter| (&http, counter)),
    };
    let mut found = plan(&measure, context).await;
    if found.is_err() && measure.engine.is_some() {
        // Un motor que no cuenta, o una plantilla que no se deja: se estima.
        measure.engine = None;
        found = plan(&measure, context).await;
    }
    let exact = measure.engine.is_some();
    let (dropped, tokens) = found?;
    // Una estimación no basta para negarse: lo dirá el motor.
    if exact && tokens > context - context / MIN_ANSWER_SHARE {
        return Err(EngineError::QuestionTooLong {
            tokens,
            limit: context,
        });
    }

    let cut = starts[0]..starts[dropped];
    let omitted = remembered + cut.len();
    let report = ContextReport {
        omitted,
        first_read_id: ids.get(cut.end).cloned().flatten().filter(|_| omitted > 0),
        input_tokens: tokens,
        context_tokens: context,
        exact,
    };
    let last = cut.end.checked_sub(1).filter(|_| dropped > 0);
    let upto = last.and_then(|last| ids.get(last).cloned().flatten());
    let messages: Vec<ChatMessage> = request.messages.drain(cut).collect();
    let left = upto.map(|upto| Left {
        messages,
        upto,
        before,
    });
    Ok((report, left))
}

/// El primer mensaje que no son las instrucciones.
pub(crate) fn first_turn(messages: &[ChatMessage]) -> usize {
    usize::from(
        messages
            .first()
            .is_some_and(|message| message.role == ChatRole::System),
    )
}

/// Dónde empieza cada turno: una pregunta y todo lo que la sigue. El último es
/// la pregunta actual.
fn turn_starts(messages: &[ChatMessage]) -> Vec<usize> {
    let first = first_turn(messages);
    (first..messages.len())
        .filter(|&index| index == first || messages[index].role == ChatRole::User)
        .collect()
}

/// Lo que ocupa una petición sin sus primeros turnos.
struct Measure<'a> {
    request: &'a ChatRequest,
    /// Dónde empieza cada turno ([`turn_starts`]).
    starts: &'a [usize],
    room: &'a Room,
    /// El motor que cuenta. Sin él, se estima.
    engine: Option<(&'a LocalHttpClient, Counter)>,
}

impl Measure<'_> {
    /// Turnos que se pueden quitar: todos menos la pregunta actual.
    fn turns(&self) -> usize {
        self.starts.len() - 1
    }

    /// Tokens de la petición sin los `dropped` primeros turnos. Las
    /// instrucciones cuentan siempre.
    async fn without(&self, dropped: usize) -> Result<u64, EngineError> {
        let messages = &self.request.messages;
        let kept = messages[..self.starts[0]]
            .iter()
            .chain(&messages[self.starts[dropped]..]);
        let Some((http, counter)) = self.engine else {
            return Ok(kept
                .map(|message| message.about_tokens(CHARS_PER_TOKEN))
                .sum());
        };
        let mut body = self.request.payload_with(kept, false);
        if let Some(body) = body.as_object_mut() {
            body.extend(self.room.fields.clone());
        }
        counter.count(http, &body).await
    }
}

/// Cuántos turnos quitar y cuántos tokens quedan.
///
/// Se quita hasta un múltiplo de un tercio de lo que cabe: mientras lo que sobra
/// no pase de él, el principio de la petición es el mismo. Si para llegar habría
/// que llevarse un turno enorme (un archivo adjunto) y sin él ya cabe, se queda.
async fn plan(measure: &Measure<'_>, context: u64) -> Result<(usize, u64), EngineError> {
    let fits = fits(context);
    let fits = fits - measure.room.spare.min(fits / 2);
    let total = measure.without(0).await?;
    if total <= fits || measure.turns() == 0 {
        return Ok((0, total));
    }
    let need = total - fits + measure.room.summary;
    let step = (fits / 3).max(1);
    let goal = need.div_ceil(step) * step;
    let gone = |left: u64| total.saturating_sub(left);

    // El primer corte que llega a la meta, o quitarlo todo.
    let (mut low, mut high) = (1, measure.turns());
    while low < high {
        let middle = (low + high) / 2;
        if gone(measure.without(middle).await?) >= goal {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    let left = measure.without(low).await?;
    if gone(left) > goal + step {
        let before = measure.without(low - 1).await?;
        if gone(before) >= need {
            return Ok((low - 1, before));
        }
    }
    Ok((low, left))
}

#[cfg(test)]
mod tests;
