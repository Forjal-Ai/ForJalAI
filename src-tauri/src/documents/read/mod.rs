//! Abrir un archivo y sacar lo que dice. **Todo esto corre dentro del encierro**
//! ([`super::helper`]): entiende formatos complicados de archivos que pueden venir de cualquiera.
//!
//! Se mira lo que lleva dentro, no cómo se llama: hay páginas web con el nombre de un Excel.

mod commas;
mod figures;
mod flow;
mod layout;
mod numbering;
mod ocr;
mod old;
mod open;
mod package;
mod pdf;
mod photo;
mod rtf;
mod sheets;
mod slides;
mod table;
mod text;
mod votes;
mod web;
mod word;
mod xml;

use std::io::Cursor;

use package::Package;
use sheets::Book;

use super::{Document, Format, MAX_TEXT_BYTES, Problem, Reading, Skipped, Unit};
use crate::projects::text as plain_text;

/// A quién se le cuenta cómo va: páginas o archivos leídos, y cuántos hay.
pub(crate) type Tell<'a> = dyn Fn(u32, u32) + Sync + 'a;

/// Archivos que se leen de un `.zip`. Los demás se dicen.
const MAX_IN_ZIP: usize = 200;
/// Lo que puede salir al descomprimirlo, y cada archivo.
const MAX_ZIP_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ZIP_FILE: u64 = 100 * 1024 * 1024;
/// Nombres que se guardan de lo que no se ha leído.
const MAX_SKIPPED: usize = 200;

/// Lo que llevan delante estos archivos.
const OLD_OFFICE: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";
const ZIP: [&[u8]; 3] = [b"PK\x03\x04", b"PK\x05\x06", b"PK\x07\x08"];

/// Cuánto texto se lleva leído de un archivo: hay un tope para todo.
#[derive(Default)]
struct Text {
    bytes: usize,
}

impl Text {
    /// `false` = ya no cabe más.
    fn push(&mut self, parts: &mut Vec<String>, part: String) -> bool {
        self.bytes += part.len();
        if self.bytes > MAX_TEXT_BYTES {
            return false;
        }
        parts.push(part);
        true
    }
}

/// Lee un archivo. Un `.zip` da un documento por cada uno que lleve dentro.
pub(crate) fn read(name: &str, bytes: Vec<u8>, tell: &Tell<'_>) -> Result<Reading, Problem> {
    if !is_zip(&bytes) {
        return Ok(alone(one(name, bytes, tell)?, name));
    }
    let mut package = Package::open(bytes)?;
    match office(&mut package, name)? {
        Some(document) => Ok(alone(checked(document)?, name)),
        None => pack(&mut package, tell),
    }
}

/// Lee el texto de una imagen, que llega en grises.
pub(crate) fn read_photo(
    name: &str,
    (width, height): (u32, u32),
    gray: Vec<u8>,
) -> Result<Reading, Problem> {
    let document = photo::read(width as usize, height as usize, gray)?;
    Ok(alone(checked(document)?, name))
}

fn alone(document: Document, name: &str) -> Reading {
    Reading {
        documents: vec![Document {
            name: name.to_string(),
            ..document
        }],
        skipped: Vec::new(),
    }
}

fn is_zip(bytes: &[u8]) -> bool {
    ZIP.iter().any(|mark| bytes.starts_with(mark))
}

fn extension(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let end = file.rsplit_once('.').map(|(_, end)| end.to_lowercase());
    end.unwrap_or_default()
}

/// Un archivo que no es un `.zip`.
fn one(name: &str, bytes: Vec<u8>, tell: &Tell<'_>) -> Result<Document, Problem> {
    let start = &bytes[..bytes.len().min(1_024)];
    let document = if start.windows(5).any(|five| five == b"%PDF-") {
        pdf::read(bytes, tell)?
    } else if bytes.starts_with(OLD_OFFICE) {
        old_office(bytes)?
    } else if bytes.starts_with(b"{\\rtf") {
        rtf::read(&bytes)?
    } else {
        written(name, &bytes)?
    };
    checked(document)
}

/// Lo que no lleva nada escrito no sirve, y una respuesta sobre él se la inventaría el modelo.
fn checked(mut document: Document) -> Result<Document, Problem> {
    if document.is_empty() {
        return Err(Problem::Empty);
    }
    let mut text = Text::default();
    let parts = std::mem::take(&mut document.parts);
    for part in parts {
        if !text.push(&mut document.parts, part) {
            document.cut = true;
            break;
        }
    }
    Ok(document)
}

/// Los de antes de 2007, y los nuevos con contraseña: van en el mismo envoltorio.
fn old_office(bytes: Vec<u8>) -> Result<Document, Problem> {
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| Problem::Damaged)?;
    if file.exists("/EncryptedPackage") {
        return Err(Problem::Password);
    }
    if file.exists("/WordDocument") {
        return old::word(&mut file);
    }
    if file.exists("/PowerPoint Document") {
        return old::slides(&mut file);
    }
    if file.exists("/Workbook") || file.exists("/Book") {
        return sheets::book(file.into_inner().into_inner(), Book::Old);
    }
    Err(Problem::Unknown)
}

/// Un `.zip` que es un documento; `None` si es un `.zip` sin más.
fn office(package: &mut Package, name: &str) -> Result<Option<Document>, Problem> {
    if package.has_folder("xl/") {
        let kind = match package.has("xl/workbook.bin") {
            true => Book::Binary,
            false => Book::New,
        };
        return sheets::book(package.bytes(), kind).map(Some);
    }
    if package.has_folder("word/") {
        return word::read(package).map(Some);
    }
    if package.has_folder("ppt/") {
        return slides::read(package).map(Some);
    }
    if let Some(kind) = open::kind(package)? {
        if kind.contains("spreadsheet") {
            return sheets::book(package.bytes(), Book::Open).map(Some);
        }
        return open::read(package, &kind).map(Some);
    }
    // Un «.docx» sin nada de lo que lleva un Word no es un `.zip` que él haya hecho.
    let claims = matches!(
        extension(name).as_str(),
        "docx" | "docm" | "xlsx" | "xlsm" | "xlsb" | "pptx" | "pptm" | "odt" | "ods" | "odp"
    );
    if claims {
        return Err(Problem::Damaged);
    }
    Ok(None)
}

/// Un texto, un `.csv`, o una página web que dice ser un Excel.
fn written(name: &str, bytes: &[u8]) -> Result<Document, Problem> {
    let (text, _) = plain_text::read(bytes).ok_or(Problem::Unknown)?;
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let kind = extension(name);
    let sheet = |tables, cut| {
        let mut document = Document::new(Format::Sheet, Unit::Part);
        document.tables = tables;
        document.cut = cut;
        document
    };
    let is_sheet = matches!(kind.as_str(), "xls" | "xlsx");
    if is_sheet && web::is_web(&text) {
        return Ok(sheet(web::read(&stem(name), &text), false));
    }
    if (is_sheet || matches!(kind.as_str(), "csv" | "tsv" | "tab"))
        && let Some((tables, cut)) = sheets::csv(&stem(name), &text)
    {
        return Ok(sheet(tables, cut));
    }
    Ok(text::read(&text))
}

/// Su nombre, sin carpeta ni terminación.
fn stem(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    stem.to_string()
}

/// Lo que guardan solos Windows, macOS y los programas, y nadie ha metido a propósito.
fn is_litter(name: &str) -> bool {
    let file = name.rsplit('/').next().unwrap_or(name).to_lowercase();
    name.starts_with("__MACOSX/")
        || file.starts_with("~$")
        || matches!(file.as_str(), ".ds_store" | "thumbs.db" | "desktop.ini")
}

/// Todo lo que se pueda leer de un `.zip`.
fn pack(package: &mut Package, tell: &Tell<'_>) -> Result<Reading, Problem> {
    let names: Vec<(usize, String)> = package
        .names
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, name)| !name.is_empty() && !name.ends_with('/') && !is_litter(name))
        .collect();
    let total = u32::try_from(names.len()).unwrap_or(u32::MAX);
    let mut reading = Reading::default();
    let (mut left, mut text) = (MAX_ZIP_BYTES, 0usize);
    for (done, (at, name)) in names.into_iter().enumerate() {
        tell(done as u32, total);
        let found = if reading.documents.len() >= MAX_IN_ZIP || text > MAX_TEXT_BYTES {
            Err(Problem::TooBig)
        } else {
            package.nth(at, MAX_ZIP_FILE.min(left)).and_then(|bytes| {
                left -= bytes.len() as u64;
                inside(&name, bytes)
            })
        };
        match found {
            Ok(document) => {
                text += document.parts.iter().map(String::len).sum::<usize>();
                reading.documents.push(Document { name, ..document });
            }
            // Con uno cerrado, lo están todos.
            Err(Problem::Password) if reading.documents.is_empty() && done == 0 => {
                return Err(Problem::Password);
            }
            Err(why) if reading.skipped.len() < MAX_SKIPPED => {
                reading.skipped.push(Skipped { name, why });
            }
            Err(_) => {}
        }
    }
    if reading.documents.is_empty() {
        return Err(Problem::Empty);
    }
    Ok(reading)
}

/// Las que sabe abrir la ventana si se adjuntan solas, y las fotos de los móviles.
fn is_picture(name: &str) -> bool {
    let ending = name
        .rsplit_once('.')
        .map(|(_, ending)| ending.to_lowercase());
    matches!(
        ending.as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "heic" | "tif" | "tiff")
    )
}

/// Un archivo de dentro. Un `.zip` dentro de otro no se abre: así empiezan los que quieren llenar la
/// memoria.
fn inside(name: &str, bytes: Vec<u8>) -> Result<Document, Problem> {
    let quiet = |_: u32, _: u32| {};
    if !is_zip(&bytes) {
        return one(name, bytes, &quiet).map_err(|problem| match problem {
            Problem::Unknown if is_picture(name) => Problem::Picture,
            other => other,
        });
    }
    let mut package = Package::open(bytes)?;
    let is_nested = name.to_lowercase().ends_with(".zip");
    let other = if is_nested {
        Problem::Nested
    } else {
        Problem::Unknown
    };
    checked(office(&mut package, name)?.ok_or(other)?)
}

#[cfg(test)]
pub(crate) mod tests;
