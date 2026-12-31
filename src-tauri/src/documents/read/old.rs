//! Los formatos de antes de 2007: `.doc` y `.ppt`. El `.xls` va con las demás hojas.
//!
//! Son un archivo con carpetas por dentro (`cfb`), y el texto está en registros binarios. Todo lo que
//! dicen sobre dónde está algo se comprueba: aquí es donde más mienten los archivos dañados.

use std::io::{Cursor, Read as _};

use cfb::CompoundFile;

use super::flow::split;
use crate::documents::{Document, Format, Problem, Unit};

type File = CompoundFile<Cursor<Vec<u8>>>;

const MAX_STREAM: u64 = 256 * 1024 * 1024;

fn stream(file: &mut File, name: &str) -> Result<Vec<u8>, Problem> {
    let stream = file.open_stream(name).map_err(|_| Problem::Damaged)?;
    let mut bytes = Vec::new();
    stream
        .take(MAX_STREAM)
        .read_to_end(&mut bytes)
        .map_err(|_| Problem::Damaged)?;
    Ok(bytes)
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, Problem> {
    let pair = bytes
        .get(at..at.saturating_add(2))
        .ok_or(Problem::Damaged)?;
    Ok(u16::from_le_bytes([pair[0], pair[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<usize, Problem> {
    let four = bytes
        .get(at..at.saturating_add(4))
        .ok_or(Problem::Damaged)?;
    Ok(u32::from_le_bytes([four[0], four[1], four[2], four[3]]) as usize)
}

fn piece(bytes: &[u8], from: usize, size: usize) -> Result<&[u8], Problem> {
    let to = from.checked_add(size).ok_or(Problem::Damaged)?;
    bytes.get(from..to).ok_or(Problem::Damaged)
}

fn utf16(bytes: &[u8]) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let units = pairs.iter().map(|pair| u16::from_le_bytes(*pair));
    char::decode_utf16(units)
        .map(|letter| letter.unwrap_or('\u{fffd}'))
        .collect()
}

fn ansi(bytes: &[u8]) -> String {
    encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned()
}

/// `.doc`: el texto va a trozos, y una tabla dice dónde está cada uno.
pub(super) fn word(file: &mut File) -> Result<Document, Problem> {
    let main = stream(file, "/WordDocument")?;
    // Hasta Word 95 el archivo es otro.
    if u16_at(&main, 2)? <= 105 {
        return Err(Problem::TooOld);
    }
    let flags = u16_at(&main, 10)?;
    if flags & 0x0100 != 0 {
        return Err(Problem::Password);
    }
    let table = stream(
        file,
        if flags & 0x0200 != 0 {
            "/1Table"
        } else {
            "/0Table"
        },
    )?;
    let index = piece(&table, u32_at(&main, 0x01A2)?, u32_at(&main, 0x01A6)?)?;
    let mut at = 0;
    while index.get(at) == Some(&1) {
        at += 3 + usize::from(u16_at(index, at + 1)?);
    }
    if index.get(at) != Some(&2) {
        return Err(Problem::Damaged);
    }
    let pieces = piece(index, at + 5, u32_at(index, at + 1)?)?;
    let count = pieces.len().saturating_sub(4) / 12;
    // Solo el cuerpo: detrás van las notas, los encabezados y los comentarios.
    let mut left = u32_at(&main, 0x4C)?;
    let mut raw = String::new();
    for at in 0..count {
        let size = u32_at(pieces, at * 4 + 4)?.saturating_sub(u32_at(pieces, at * 4)?);
        let size = size.min(left);
        left -= size;
        if size == 0 {
            continue;
        }
        let place = u32_at(pieces, (count + 1) * 4 + at * 8 + 2)?;
        if place & 0x4000_0000 != 0 {
            raw.push_str(&ansi(piece(&main, (place & 0x3FFF_FFFF) / 2, size)?));
        } else {
            raw.push_str(&utf16(piece(&main, place, size.saturating_mul(2))?));
        }
    }
    let mut document = Document::new(Format::Word, Unit::Part);
    document.parts = split(&clean(&raw));
    Ok(document)
}

/// Quita los códigos de los campos y pone las celdas en su fila.
fn clean(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    // Un campo lleva su código y, detrás, lo que se ve. Puede haber uno dentro de otro.
    let mut fields: Vec<bool> = Vec::new();
    let mut after_cell = false;
    for letter in raw.chars() {
        let is_cell = letter == '\u{7}';
        match letter {
            '\u{13}' => fields.push(true),
            '\u{14}' => {
                if let Some(in_code) = fields.last_mut() {
                    *in_code = false;
                }
            }
            '\u{15}' => {
                fields.pop();
            }
            _ if fields.contains(&true) => {}
            // El último de una fila va detrás del de su última celda.
            '\u{7}' if after_cell => out.push('\n'),
            '\u{7}' => out.push_str(" | "),
            '\r' | '\u{b}' | '\u{c}' => out.push('\n'),
            '\u{1e}' => out.push('-'),
            '\t' => out.push('\t'),
            letter if letter.is_control() => {}
            letter => out.push(letter),
        }
        after_cell = is_cell && !after_cell;
    }
    out
}

/// Los registros de un `.ppt` que hacen falta.
mod record {
    pub const SLIDE: u16 = 1006;
    pub const NOTES: u16 = 1008;
    pub const SLIDE_START: u16 = 1011;
    pub const MASTER: u16 = 1016;
    pub const HANDOUT: u16 = 4041;
    pub const TEXT_WIDE: u16 = 4000;
    pub const TEXT: u16 = 4008;
    pub const SLIDES_TEXT: u16 = 4080;
}

/// Carpetas dentro de carpetas en un `.ppt`.
const MAX_NESTED: usize = 64;

#[derive(Default)]
struct Slides {
    /// Lo escrito en los huecos de cada diapositiva: título y puntos.
    outline: Vec<String>,
    /// Lo escrito en cuadros sueltos.
    boxes: Vec<String>,
    notes: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Other,
    Outline,
    Box,
    Notes,
}

/// `.ppt`: el texto de sus diapositivas, sin el del patrón, que se repetiría en todas.
pub(super) fn slides(file: &mut File) -> Result<Document, Problem> {
    let bytes = stream(file, "/PowerPoint Document")?;
    let mut found = Slides::default();
    walk(&bytes, Place::Other, 0, &mut found)?;
    let mut document = Document::new(Format::Slides, Unit::Slide);
    let same = found.outline.len() == found.boxes.len();
    document.parts = if found.outline.is_empty() {
        found.boxes
    } else if same {
        let both = found.outline.into_iter().zip(found.boxes);
        both.map(|(outline, boxes)| outline + &boxes).collect()
    } else {
        found.outline.into_iter().chain(found.boxes).collect()
    };
    let notes = found.notes.concat();
    if let Some(last) = document
        .parts
        .last_mut()
        .filter(|_| !notes.trim().is_empty())
    {
        last.push_str(&format!("\nNotas:\n{notes}"));
    }
    Ok(document)
}

fn walk(bytes: &[u8], place: Place, depth: usize, found: &mut Slides) -> Result<(), Problem> {
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let head = u16_at(bytes, at)?;
        let kind = u16_at(bytes, at + 2)?;
        let end = (at + 8)
            .saturating_add(u32_at(bytes, at + 4)?)
            .min(bytes.len());
        let inside = &bytes[at + 8..end];
        at = end;
        if head & 0xF == 0xF {
            let place = match kind {
                record::MASTER | record::HANDOUT => continue,
                // 0 = las diapositivas; 1 = los patrones; 2 = las notas.
                record::SLIDES_TEXT if head >> 4 != 0 => continue,
                record::SLIDES_TEXT => Place::Outline,
                record::SLIDE => {
                    found.boxes.push(String::new());
                    Place::Box
                }
                record::NOTES => {
                    found.notes.push(String::new());
                    Place::Notes
                }
                _ => place,
            };
            if depth < MAX_NESTED {
                walk(inside, place, depth + 1, found)?;
            }
            continue;
        }
        let text = match kind {
            record::SLIDE_START if place == Place::Outline => {
                found.outline.push(String::new());
                continue;
            }
            record::TEXT_WIDE => utf16(inside),
            record::TEXT => ansi(inside),
            _ => continue,
        };
        let list = match place {
            Place::Outline => &mut found.outline,
            Place::Box => &mut found.boxes,
            Place::Notes => &mut found.notes,
            Place::Other => continue,
        };
        // Un asterisco solo es el hueco del número de página.
        let text = text.replace(['\r', '\u{b}'], "\n");
        if let Some(slide) = list.last_mut().filter(|_| text.trim() != "*") {
            slide.push_str(text.trim_end());
            slide.push('\n');
        }
    }
    Ok(())
}
