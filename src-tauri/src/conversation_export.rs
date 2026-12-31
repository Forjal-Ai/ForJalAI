//! «Guardar conversación…» (T8, fase 1b): una conversación en un archivo
//! Markdown, sin el razonamiento de los modelos.
//!
//! Rust la lee de la base, redacta el archivo y lo escribe donde se elija en
//! el diálogo nativo, como el CSV de Rendimiento; la interfaz solo pone los
//! textos en su idioma.
//!
//! Un mensaje no puede estropear lo que viene detrás: una respuesta detenida a
//! mitad de un bloque de código lo deja abierto, y en Markdown un bloque
//! abierto se traga el resto del archivo. Si algo ha quedado abierto se lo
//! preguntamos a un lector de Markdown (`pulldown-cmark`), no a reglas propias.
//!
//! Los cambios que propuso el modelo en un proyecto (T8, fase 3) van detrás de su
//! respuesta, con las líneas que cambian y qué se hizo con ellos. Las habilidades que
//! se cargaron para contestar y las aplicaciones que se usaron (T9), delante: solo sus
//! nombres, nunca lo que se les envió.
//!
//! Las imágenes de las preguntas (T13) van en una carpeta al lado del documento, que las enseña en su
//! sitio.

// La ventana experimental no registra la orden que lo usa.
#![cfg_attr(feature = "experimental-ipc", allow(dead_code))]

use std::path::Path;

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag};
use serde::Deserialize;

use crate::apps::turn::used;
use crate::engines::store::is_reserved_name;
use crate::projects::diff::Hunk;
use crate::skills::turn::loads;
use crate::storage::{
    AttachmentKind, ChangeState, ConversationWithMessages, MessageRecord, MessageRole,
    MessageStatus, StorageState, StoredChange, StoredStep,
};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Largo del nombre propuesto, sin la extensión.
const MAX_NAME_CHARS: usize = 80;

/// Lo que cierra un bloque de HTML que no termina en una línea en blanco
/// (CommonMark §4.6).
const HTML_CLOSERS: [&str; 8] = [
    "-->",
    "?>",
    "]]>",
    ">",
    "</script>",
    "</pre>",
    "</style>",
    "</textarea>",
];

/// Qué conversación y con qué textos.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequestDto {
    pub conversation_id: String,
    pub dialog_title: String,
    pub file_type: String,
    /// Nombre del archivo si del título no sale ninguno.
    pub untitled: String,
    pub texts: ExportTextsDto,
}

/// Textos del archivo, en el idioma de la interfaz.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportTextsDto {
    /// Seguido de la fecha.
    pub started: String,
    /// Seguido de la fecha.
    pub saved: String,
    pub instructions: String,
    pub you: String,
    pub answer: String,
    /// Seguido del modelo.
    pub answer_from: String,
    pub stopped: String,
    pub failed: String,
    pub writing: String,
    pub cut: String,
    pub cut_long: String,
    /// Seguido del archivo.
    pub change_in: String,
    pub change_proposed: String,
    pub change_applied: String,
    pub change_rejected: String,
    pub change_undone: String,
    /// Seguido de sus nombres.
    pub skills: String,
    /// Seguido de sus nombres, cada una con sus herramientas.
    pub apps: String,
    /// Seguido de sus nombres (T13).
    pub files: String,
    /// Con esto acaba el nombre de la carpeta de las imágenes.
    pub pictures: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ExportFile {
    pub name: String,
    pub text: String,
    /// Las que hay que dejar en la carpeta: cuál es, y con qué nombre.
    pictures: Vec<(String, String)>,
    /// Con qué acaba el nombre de esa carpeta.
    folder: String,
}

/// En el texto, donde irá el nombre de la carpeta: no se sabe hasta que se elige dónde guardarlo.
const FOLDER: &str = "\u{1}carpeta\u{1}";

/// Lee la conversación y redacta su archivo, sin escribir nada. `is_kept`: si está esa imagen.
pub fn prepare(
    storage: &StorageState,
    request: &ExportRequestDto,
    is_kept: &dyn Fn(&str) -> bool,
) -> Result<ExportFile, UiText> {
    let conversation = storage
        .conversation_get(&request.conversation_id)
        .map_err(|error| unavailable(&error.code))?
        .ok_or_else(|| unavailable("conversationNotFound"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64);
    let local = |ms| storage.local_time(ms).unwrap_or_default();
    let pictures = pictures_of(&conversation, is_kept);
    Ok(ExportFile {
        name: file_name(&conversation.conversation.title, &request.untitled),
        text: compose(
            &conversation,
            &pictures,
            &local(now),
            &local,
            &request.texts,
        ),
        pictures,
        folder: request.texts.pictures.clone(),
    })
}

/// Las imágenes de lo que se ve, una vez cada una, y el nombre que llevarán.
fn pictures_of(
    conversation: &ConversationWithMessages,
    is_kept: &dyn Fn(&str) -> bool,
) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for message in &conversation.messages {
        for file in conversation
            .attachments
            .get(&message.id)
            .into_iter()
            .flatten()
        {
            let is_new = file.kind == AttachmentKind::Image
                && found.iter().all(|(id, _)| *id != file.id)
                && is_kept(&file.id);
            if is_new {
                let ending = if file.format == "jpeg" { "jpg" } else { "png" };
                found.push((file.id.clone(), format!("{}.{ending}", found.len() + 1)));
            }
        }
    }
    found
}

/// Escribe el documento en `path` y, si lleva imágenes, su carpeta al lado. Nunca encima de otra.
pub fn write(
    path: &Path,
    file: &ExportFile,
    picture: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(), UiText> {
    let put = || -> std::io::Result<()> {
        if file.pictures.is_empty() {
            return std::fs::write(path, &file.text);
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let base = format!("{stem} - {}", file.folder);
        let mut tries = 1;
        let folder = loop {
            let name = match tries {
                1 => base.clone(),
                next => format!("{base} ({next})"),
            };
            match std::fs::create_dir(path.with_file_name(&name)) {
                Ok(()) => break name,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && tries < 100 => {
                    tries += 1;
                }
                Err(error) => return Err(error),
            }
        };
        for (id, name) in &file.pictures {
            let bytes = picture(id).unwrap_or_default();
            std::fs::write(path.with_file_name(&folder).join(name), bytes)?;
        }
        std::fs::write(path, file.text.replace(FOLDER, &folder))
    };
    put().map_err(|error| UiText::new("conversation.export.write").text("error", error.to_string()))
}

pub fn unavailable(code: &str) -> UiText {
    UiText::new("conversation.export.storage").text("code", code)
}

pub fn failed(error: impl std::fmt::Display) -> UiText {
    UiText::new("conversation.export.failed").text("error", error.to_string())
}

fn compose(
    conversation: &ConversationWithMessages,
    pictures: &[(String, String)],
    now: &str,
    local: &dyn Fn(i64) -> String,
    texts: &ExportTextsDto,
) -> String {
    let record = &conversation.conversation;
    let mut parts = vec![
        format!("# {}", heading(&record.title)),
        format!(
            "{} {} · {} {now}",
            texts.started,
            local(record.created_at_ms),
            texts.saved
        ),
    ];
    if let Some(instructions) = record
        .system_prompt
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        parts.push(format!("## {}", texts.instructions));
        parts.push(closed(instructions));
    }
    for message in &conversation.messages {
        parts.push(format!(
            "## {} · {}",
            author(message, texts),
            local(message.created_at_ms)
        ));
        if let Some(mark) = mark(message, texts) {
            parts.push(format!("> {mark}"));
        }
        let steps = conversation.steps.get(&message.id);
        let steps = steps.map(Vec::as_slice).unwrap_or_default();
        let skills: Vec<String> = steps.iter().filter_map(loads).map(heading).collect();
        if !skills.is_empty() {
            parts.push(format!("{} {}", texts.skills, skills.join(", ")));
        }
        let apps = apps_used(steps);
        if !apps.is_empty() {
            parts.push(format!("{} {}", texts.apps, apps.join(", ")));
        }
        // Un texto o un código van dentro del mensaje, cada uno con su nombre. De los demás no se
        // guarda el archivo: solo cuál era.
        let own = conversation.attachments.get(&message.id);
        let (mut files, mut shown) = (Vec::new(), Vec::new());
        for file in own.into_iter().flatten() {
            let name = heading(&file.name);
            match pictures.iter().find(|(id, _)| *id == file.id) {
                Some((_, picture)) => shown.push(format!("![{name}](<{FOLDER}/{picture}>)")),
                None => files.push(name),
            }
        }
        if !files.is_empty() {
            parts.push(format!("{} {}", texts.files, files.join(", ")));
        }
        parts.extend(shown);
        if !message.content.trim().is_empty() {
            parts.push(closed(&message.content));
        }
        for change in conversation.changes.get(&message.id).into_iter().flatten() {
            parts.push(change_text(change, texts));
        }
    }
    parts.join("\n\n") + "\n"
}

/// Las aplicaciones de una respuesta, cada una con las herramientas que se usaron.
fn apps_used(steps: &[StoredStep]) -> Vec<String> {
    let mut apps: Vec<(&str, Vec<String>)> = Vec::new();
    for (app, tool) in steps.iter().filter_map(used) {
        let at = apps.iter().position(|(name, _)| *name == app);
        let at = at.unwrap_or_else(|| {
            apps.push((app, Vec::new()));
            apps.len() - 1
        });
        let tool = heading(tool);
        if !apps[at].1.contains(&tool) {
            apps[at].1.push(tool);
        }
    }
    let named =
        |(app, tools): &(&str, Vec<String>)| format!("{} ({})", heading(app), tools.join(", "));
    apps.iter().map(named).collect()
}

/// Un cambio, como lo escribiría `git diff`.
fn change_text(change: &StoredChange, texts: &ExportTextsDto) -> String {
    let state = match change.state {
        ChangeState::Proposed => &texts.change_proposed,
        ChangeState::Applied => &texts.change_applied,
        ChangeState::Rejected => &texts.change_rejected,
        ChangeState::Undone => &texts.change_undone,
    };
    let hunks: Vec<Hunk> = serde_json::from_value(change.hunks.clone()).unwrap_or_default();
    let mut body = String::new();
    for hunk in &hunks {
        body.push_str(&format!("@@ -{} +{} @@\n", hunk.old_start, hunk.new_start));
        for line in &hunk.lines {
            body.push_str(line);
            body.push('\n');
        }
    }
    // Una valla más larga que cualquiera que haya dentro.
    let longest = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!(
        "**{} {}** · {state}\n\n{fence}diff\n{body}{fence}",
        texts.change_in,
        heading(&change.path)
    )
}

fn author(message: &MessageRecord, texts: &ExportTextsDto) -> String {
    match (message.role, message.model_id.as_deref()) {
        (MessageRole::User, _) => texts.you.clone(),
        (MessageRole::Assistant, Some(model)) => {
            format!("{} {}", texts.answer_from, heading(model))
        }
        (MessageRole::Assistant, None) => texts.answer.clone(),
    }
}

/// La marca de una respuesta que no llegó a su final.
fn mark<'a>(message: &MessageRecord, texts: &'a ExportTextsDto) -> Option<&'a str> {
    match message.status? {
        MessageStatus::Completed => match message.finish_reason.as_deref()? {
            "length" => Some(&texts.cut),
            "tooLong" => Some(&texts.cut_long),
            _ => None,
        },
        MessageStatus::Cancelled => Some(&texts.stopped),
        MessageStatus::Failed | MessageStatus::Disconnected => Some(&texts.failed),
        MessageStatus::Submitting | MessageStatus::Streaming | MessageStatus::Cancelling => {
            Some(&texts.writing)
        }
    }
}

/// Un texto en una línea de título: tal cual si se lee igual, y si no, con sus
/// signos escapados.
fn heading(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let read: String = Parser::new(&format!("# {flat}"))
        .filter_map(|event| match event {
            Event::Text(text) => Some(text.into_string()),
            _ => None,
        })
        .collect();
    if read == flat {
        return flat;
    }
    let mut escaped = String::with_capacity(flat.len() * 2);
    for letter in flat.chars() {
        if letter.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(letter);
    }
    escaped
}

/// El mensaje tal cual, con lo que dejara abierto ya cerrado.
fn closed(text: &str) -> String {
    let text = text.trim_end();
    if ends_clean(text) {
        return text.to_string();
    }
    // La valla que cierra es la última que se abrió, con su misma sangría.
    let fences = text.lines().rev().filter_map(fence).take(8);
    for closer in fences.chain(HTML_CLOSERS.map(str::to_string)) {
        let whole = format!("{text}\n{closer}");
        if ends_clean(&whole) {
            return whole;
        }
    }
    // Siempre vale: nada de lo que hay dentro de una cita puede salir de ella.
    text.lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// La valla de una línea (```` ``` ```` o `~~~`), con su sangría.
fn fence(line: &str) -> Option<String> {
    let body = line.trim_start();
    let mark = body.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = body.chars().take_while(|c| *c == mark).count();
    (run >= 3).then(|| {
        format!(
            "{}{}",
            &line[..line.len() - body.len()],
            mark.to_string().repeat(run)
        )
    })
}

/// ¿Se lee como tal un título puesto detrás de este texto?
fn ends_clean(text: &str) -> bool {
    let mut probe = "fin".to_string();
    while text.contains(&probe) {
        probe.push('n');
    }
    let whole = format!("{text}\n\n# {probe}\n");
    let mut depth = 0_usize;
    let mut title = false;
    let mut found = false;
    for event in Parser::new(&whole) {
        match event {
            Event::Start(tag) => {
                title = depth == 0
                    && matches!(
                        tag,
                        Tag::Heading {
                            level: HeadingLevel::H1,
                            ..
                        }
                    );
                depth += 1;
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Text(text) if title && depth == 1 => found |= *text == *probe,
            _ => {}
        }
    }
    found
}

/// Un nombre de archivo que Windows admite, a partir del título.
fn file_name(title: &str, untitled: &str) -> String {
    let clean: String = title
        .chars()
        .map(|letter| match letter {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            // Sin su «?», que Windows no admite, se queda suelto.
            '¿' => ' ',
            // Cambian el sentido de lo que se lee: «gpj.exe» parecería «exe.jpg».
            '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => ' ',
            letter if letter.is_control() => ' ',
            letter => letter,
        })
        .collect();
    let words = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(MAX_NAME_CHARS).collect();
    let name = match short.trim_matches([' ', '.']) {
        "" => untitled,
        name => name,
    };
    let guard = if is_reserved_name(name) { "_" } else { "" };
    format!("{guard}{name}.md")
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("conversation.export.storage", &[("code", ParamKind::Text)]),
    UiCode::new("conversation.export.write", &[("error", ParamKind::Text)]),
    UiCode::new("conversation.export.failed", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests;
