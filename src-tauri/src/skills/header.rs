//! La cabecera de un `SKILL.md`: nombre, descripción y poco más (T9, fase 1a).
//!
//! Es YAML, pero aquí solo hace falta una parte: claves de primer nivel con un texto
//! simple, entre comillas, de bloque (`|` y `>`) o en varias líneas. Un lector
//! completo rechazaría justo los fallos que la guía oficial pide perdonar, como
//! unos dos puntos sin comillas: «description: Úsala cuando: …». Este lee el mismo
//! nombre y la misma descripción que uno completo en las 269 publicadas que se
//! miraron (2026-12-23).

use std::collections::BTreeMap;

/// Lo que dice la cabecera, y lo que viene detrás.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Header {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Lo que necesita, según quien la escribió: un programa, Internet…
    pub compatibility: Option<String>,
    /// Pide permiso para usar herramientas. Aquí no vale de nada, y se dice.
    pub asks_tools: bool,
    /// Las instrucciones.
    pub body: String,
}

/// `None` si no empieza por una cabecera entre dos líneas `---`.
pub(crate) fn read(text: &str) -> Option<Header> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let text = text.replace("\r\n", "\n");
    let mut lines = text.split_inclusive('\n');
    let is_mark = |line: &str| line.trim_end() == "---";
    let first = lines.next().filter(|line| is_mark(line))?;
    let start = first.len();
    let mut end = start;
    let mark = loop {
        let line = lines.next()?;
        if is_mark(line) {
            break line;
        }
        end += line.len();
    };
    let mut fields = fields(&text[start..end]);
    let mut take = |name: &str| fields.remove(name).filter(|value| !value.is_empty());
    Some(Header {
        name: take("name"),
        description: take("description"),
        compatibility: take("compatibility"),
        asks_tools: take("allowed-tools").is_some(),
        body: text[end + mark.len()..].trim().to_string(),
    })
}

fn is_indented(line: &str) -> bool {
    line.starts_with([' ', '\t'])
}

/// Las claves de primer nivel. Lo que no se entiende se salta.
fn fields(header: &str) -> BTreeMap<String, String> {
    let lines: Vec<&str> = header.lines().collect();
    let mut fields = BTreeMap::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        at += 1;
        let Some((key, value)) = key_of(line) else {
            continue;
        };
        // Lo que cuelga de esa clave: líneas con sangría, o vacías entre ellas.
        let from = at;
        while at < lines.len() && (is_indented(lines[at]) || lines[at].trim().is_empty()) {
            at += 1;
        }
        let mut below = &lines[from..at];
        while let Some((last, rest)) = below.split_last() {
            if !last.trim().is_empty() {
                break;
            }
            below = rest;
        }
        fields.insert(key.to_string(), value_of(value, below));
    }
    fields
}

/// `clave: valor`. Detrás de los dos puntos va un espacio, o nada.
fn key_of(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim_end();
    let valid = key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    (valid && (value.is_empty() || is_indented(value))).then(|| (key, value.trim()))
}

fn value_of(value: &str, below: &[&str]) -> String {
    if let Some(folded) = block_mark(value) {
        return block(below, folded);
    }
    if let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        return quoted(value, quote, below).unwrap_or_else(|| value.to_string());
    }
    let mut text = without_comment(value).to_string();
    for line in below {
        push_folded(&mut text, without_comment(line).trim());
    }
    text.trim().to_string()
}

/// ¿Es `|` o `>`, con lo que admite detrás? `Some(true)` si junta las líneas.
fn block_mark(value: &str) -> Option<bool> {
    let bare = without_comment(value).trim();
    let folded = match bare.chars().next()? {
        '|' => false,
        '>' => true,
        _ => return None,
    };
    bare[1..]
        .chars()
        .all(|c| matches!(c, '+' | '-' | '1'..='9'))
        .then_some(folded)
}

fn block(below: &[&str], folded: bool) -> String {
    let indent = below
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    let mut text = String::new();
    for line in below {
        let line = line.get(indent..).unwrap_or_default();
        if folded {
            push_folded(&mut text, line);
        } else {
            text.push_str(line);
            text.push('\n');
        }
    }
    text.trim().to_string()
}

/// Una línea más de un párrafo: seguida, y una vacía es un salto.
fn push_folded(text: &mut String, line: &str) {
    if line.trim().is_empty() {
        text.push('\n');
        return;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push(' ');
    }
    text.push_str(line);
}

/// Lo que va detrás de un ` #` es un comentario.
fn without_comment(line: &str) -> &str {
    let at = line
        .match_indices('#')
        .map(|(at, _)| at)
        .find(|&at| at == 0 || line[..at].ends_with([' ', '\t']));
    at.map_or(line, |at| &line[..at])
}

/// Un texto entre comillas, quizá en varias líneas; `None` si no se cierran.
fn quoted(value: &str, quote: char, below: &[&str]) -> Option<String> {
    let mut source = value[1..].to_string();
    for line in below {
        if closes(&source, quote).is_some() {
            break;
        }
        push_folded(&mut source, line.trim());
    }
    let body = &source[..closes(&source, quote)?];
    if quote == '\'' {
        return Some(body.replace("''", "'"));
    }
    let mut text = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => {}
            Some(kind @ ('x' | 'u')) => {
                let digits = if kind == 'x' { 2 } else { 4 };
                let hex: String = chars.by_ref().take(digits).collect();
                let code = u32::from_str_radix(&hex, 16).ok();
                text.extend(code.and_then(char::from_u32));
            }
            other => text.extend(other),
        }
    }
    Some(text)
}

/// Dónde se cierran las comillas.
fn closes(source: &str, quote: char) -> Option<usize> {
    let mut chars = source.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c == '\\' && quote == '"' {
            chars.next();
        } else if c == quote {
            if quote == '\'' && chars.peek().is_some_and(|(_, next)| *next == '\'') {
                chars.next();
            } else {
                return Some(at);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
