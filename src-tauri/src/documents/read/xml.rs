//! Lo que hace falta para leer el XML de Office y de OpenDocument.
//!
//! Los nombres se miran sin su prefijo (`w:p` es `p`): cada programa pone el que quiere.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::documents::Problem;

/// Más anidado que esto no hay ningún documento de verdad.
const MAX_DEPTH: usize = 2_000;

/// Una etiqueta que se abre.
pub(super) struct Tag<'a> {
    start: &'a BytesStart<'a>,
}

impl Tag<'_> {
    pub(super) fn name(&self) -> &str {
        self.start.local_name().into_inner()
    }

    /// Con su prefijo, para cuando la misma palabra es dos cosas.
    pub(super) fn is_in(&self, prefix: &str) -> bool {
        let before = self.start.name().prefix();
        before.is_some_and(|before| before.into_inner() == prefix)
    }

    /// Un dato suyo, también sin prefijo.
    pub(super) fn get(&self, key: &str) -> Option<String> {
        let mut all = self.start.attributes();
        let all = all.with_checks(false).flatten();
        let mut found = all.filter(|one| one.key.local_name().into_inner() == key);
        let value = found.next()?;
        Some(unescape(&value.value))
    }

    /// El `r:id`, que lleva a otra pieza: el `id` a secas es otra cosa.
    pub(super) fn link(&self) -> Option<String> {
        let mut all = self.start.attributes();
        let mut all = all.with_checks(false).flatten();
        let found =
            all.find(|one| one.key.prefix().is_some() && one.key.local_name().into_inner() == "id");
        found.map(|one| unescape(&one.value))
    }

    pub(super) fn number<T: std::str::FromStr>(&self, key: &str) -> Option<T> {
        self.get(key)?.trim().parse().ok()
    }
}

/// Las letras escritas como `&amp;` o `&#233;`.
pub(super) fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';');
        match end.and_then(|(end, _)| Some((end, letter(&rest[1..end])?))) {
            Some((end, letter)) => {
                out.push(letter);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// La letra de `amp`, `#233` o `#xE9`.
pub(super) fn letter(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let code = name.strip_prefix('#')?;
            let code = match code.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => code.parse().ok()?,
            };
            char::from_u32(code).filter(|letter| !letter.is_control() || *letter == '\n')?
        }
    })
}

/// Lo que se encuentra al recorrerlo.
pub(super) enum Step<'a> {
    /// Y si se cierra ella misma.
    Open(Tag<'a>, bool),
    Close(&'a str),
    Text(&'a str),
}

/// Recorre un XML de principio a fin. Las entidades propias no se resuelven: con ellas un archivo
/// pequeño puede ocupar toda la memoria.
pub(super) fn walk(
    xml: &[u8],
    visit: &mut dyn FnMut(Step<'_>) -> Result<(), Problem>,
) -> Result<(), Problem> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().check_end_names = false;
    let mut buffer = Vec::new();
    let mut depth = 0usize;
    loop {
        buffer.clear();
        let event = reader.read_event_into(&mut buffer);
        match event.map_err(|_| Problem::Damaged)? {
            Event::Start(start) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(Problem::Damaged);
                }
                visit(Step::Open(Tag { start: &start }, false))?;
            }
            Event::Empty(start) => visit(Step::Open(Tag { start: &start }, true))?,
            Event::End(end) => {
                depth = depth.saturating_sub(1);
                visit(Step::Close(end.local_name().into_inner()))?;
            }
            Event::Text(text) => visit(Step::Text(&text))?,
            Event::CData(text) => visit(Step::Text(&text))?,
            Event::GeneralRef(name) => {
                if let Some(letter) = letter(&name) {
                    visit(Step::Text(letter.encode_utf8(&mut [0; 4])))?;
                }
            }
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// Solo las etiquetas que se abren.
pub(super) fn each(xml: &[u8], visit: &mut dyn FnMut(&Tag<'_>)) -> Result<(), Problem> {
    walk(xml, &mut |step| {
        if let Step::Open(tag, _) = step {
            visit(&tag);
        }
        Ok(())
    })
}
