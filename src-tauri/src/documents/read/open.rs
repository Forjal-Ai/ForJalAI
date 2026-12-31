//! OpenDocument, el formato de LibreOffice: textos (`.odt`) y presentaciones (`.odp`). Las hojas
//! (`.ods`) van con las de Excel.

use super::flow::{Styles, flow};
use super::package::Package;
use super::xml::each;
use crate::documents::{Document, Format, Problem, Unit};

/// Lo que dice ser, y si va con contraseña.
pub(super) fn kind(package: &mut Package) -> Result<Option<String>, Problem> {
    let Some(kind) = package.part("mimetype")? else {
        return Ok(None);
    };
    let kind = String::from_utf8_lossy(&kind).trim().to_string();
    if !kind.contains("opendocument") {
        return Ok(None);
    }
    let mut locked = false;
    if let Some(xml) = package.part("META-INF/manifest.xml")? {
        each(&xml, &mut |tag| locked |= tag.name() == "encryption-data")?;
    }
    if locked {
        return Err(Problem::Password);
    }
    Ok(Some(kind))
}

pub(super) fn read(package: &mut Package, kind: &str) -> Result<Document, Problem> {
    let xml = package.part("content.xml")?.ok_or(Problem::Damaged)?;
    let (parts, real) = flow(&xml, &mut Styles::default())?.done();
    let slides = kind.contains("presentation");
    let (format, unit) = match (slides, real) {
        (true, _) => (Format::Slides, Unit::Slide),
        (false, true) => (Format::Word, Unit::Page),
        (false, false) => (Format::Word, Unit::Part),
    };
    let mut document = Document::new(format, unit);
    document.parts = parts;
    Ok(document)
}
