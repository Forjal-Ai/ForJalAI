//! Lo que escribe un programa: qué se guarda y cómo se le enseña al modelo (T10, fase 1).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use super::bench::Bench;
use crate::apps::turn::visible;

/// De lo que escribe se guardan el principio y el final, que es donde van los fallos.
pub(super) const KEPT_START: usize = 16 * 1024;
pub(super) const KEPT_END: usize = 64 * 1024;

/// Lo que va escribiendo: el principio, el final y cuánto ha sido.
#[derive(Clone, Default)]
pub(super) struct Said {
    kept: Arc<Mutex<(Vec<u8>, VecDeque<u8>)>>,
    total: Arc<AtomicU64>,
}

impl Said {
    /// Devuelve cuánto lleva escrito.
    pub(super) fn push(&self, bytes: &[u8]) -> u64 {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let (start, end) = &mut *kept;
        let room = KEPT_START.saturating_sub(start.len()).min(bytes.len());
        start.extend_from_slice(&bytes[..room]);
        end.extend(&bytes[room..]);
        let extra = end.len().saturating_sub(KEPT_END);
        end.drain(..extra);
        self.total.fetch_add(bytes.len() as u64, Ordering::Relaxed) + bytes.len() as u64
    }

    /// Todo lo guardado, y si falta algo en medio.
    pub(super) fn text(&self) -> (String, bool) {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let (start, end) = &*kept;
        let whole = (start.len() + end.len()) as u64 == self.total.load(Ordering::Relaxed);
        let mut bytes = start.clone();
        if !whole {
            bytes.extend_from_slice("\n(…)\n".as_bytes());
        }
        bytes.extend(end);
        (String::from_utf8_lossy(&bytes).into_owned(), !whole)
    }
}

/// Lo que ha escrito, como lo vería una persona: sin colores ni caracteres que no se ven, y
/// con las rutas del proyecto en vez de las de la copia (`at`, como la ve el programa). La
/// carpeta del usuario tampoco sale: el modelo no la ve nunca.
pub(super) fn tidy(text: &str, at: &Path, bench: &Bench) -> String {
    let mut text = without_colours(text).replace("\r\n", "\n");
    for project in [Some(at), Some(&bench.project()), bench.yours.as_deref()]
        .into_iter()
        .flatten()
    {
        let project = project.to_string_lossy().into_owned();
        let slashed = project.replace('\\', "/");
        for place in [
            format!("file:///{slashed}/"),
            format!(r"\\?\{project}\"),
            format!(r"{project}\"),
            format!("{slashed}/"),
            project.replace('\\', r"\\") + r"\\",
        ] {
            text = text.replace(&place, "");
        }
        text = text.replace(&project, ".").replace(&slashed, ".");
    }
    visible(&text)
}

/// Quita las órdenes de terminal (`ESC [ … m`).
pub(super) fn without_colours(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1B}' {
            plain.push(c);
        } else if chars.next_if_eq(&'[').is_some() {
            while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {}
        }
    }
    plain
}

/// El principio y el final de un texto que no cabe, por líneas enteras. Lo que importa de un
/// fallo suele estar al final.
pub(super) fn squeezed(text: &str, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text.to_string(), false);
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let fit = |lines: &mut dyn Iterator<Item = &&str>, room: usize| {
        let mut used = 0;
        lines
            .take_while(|line| {
                used += line.len() + 1;
                used <= room
            })
            .count()
    };
    let start = fit(&mut lines.iter(), max / 4);
    let end = fit(&mut lines[start..].iter().rev(), max - max / 4);
    let missing = lines.len() - start - end;
    if end == 0 {
        // Una sola línea enorme.
        let mut from = text.len() - max;
        while !text.is_char_boundary(from) {
            from += 1;
        }
        return (format!("(…){}", &text[from..]), true);
    }
    let mut kept: Vec<String> = lines[..start].iter().map(ToString::to_string).collect();
    kept.push(format!("(… {missing} líneas más …)"));
    kept.extend(lines[lines.len() - end..].iter().map(ToString::to_string));
    (kept.join("\n"), true)
}
