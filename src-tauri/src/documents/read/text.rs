//! Un texto corriente, en trozos que dicen en qué línea empiezan.

use super::flow::PART;
use crate::documents::{Document, Format, Unit};

/// Una línea así de larga se parte: hay datos guardados en una sola.
const MAX_LINE: usize = 2_000;

pub(super) fn read(text: &str) -> Document {
    let mut document = Document::new(Format::Text, Unit::Part);
    let mut size = 0;
    for (at, line) in text.lines().enumerate() {
        let letters: Vec<char> = line.chars().collect();
        // Una línea vacía también cuenta.
        let pieces = letters
            .chunks(MAX_LINE)
            .map(|piece| piece.iter().collect::<String>());
        for piece in pieces.chain(letters.is_empty().then(String::new)) {
            let long = piece.chars().count() + 1;
            if document.parts.is_empty() || (size > 0 && size + long > PART) {
                document.parts.push(String::new());
                document.lines.push(at as u32 + 1);
                size = 0;
            }
            if let Some(part) = document.parts.last_mut() {
                part.push_str(&piece);
                part.push('\n');
            }
            size += long;
        }
    }
    document
}
