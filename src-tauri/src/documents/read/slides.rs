//! PowerPoint: `.pptx` y sus parientes. Una parte por diapositiva, en el orden en que se ven, con
//! las notas de quien la presenta.

use super::flow::{Styles, flow};
use super::package::Package;
use super::xml::each;
use crate::documents::{Document, Format, MAX_PAGES, Problem, Unit};

pub(super) fn read(package: &mut Package) -> Result<Document, Problem> {
    let mut document = Document::new(Format::Slides, Unit::Slide);
    let slides = in_order(package)?;
    document.cut = slides.len() > MAX_PAGES;
    let mut styles = Styles::default();
    for name in slides.iter().take(MAX_PAGES) {
        let Some(xml) = package.part(name)? else {
            continue;
        };
        let mut hidden = false;
        each(&xml, &mut |tag| {
            hidden |= tag.name() == "sld" && tag.get("show").as_deref() == Some("0");
        })?;
        let mut text = String::new();
        if hidden {
            text.push_str("(Diapositiva oculta)\n");
        }
        text.push_str(&flow(&xml, &mut styles)?.whole());
        let links = package.links(name)?;
        // Primero lo que se ve, y lo que dice quien la presenta, al final.
        for (kind, before) in [("/diagramData", ""), ("/notesSlide", "\nNotas: ")] {
            for link in links.iter().filter(|link| link.kind.ends_with(kind)) {
                let Some(xml) = package.part(&link.target)? else {
                    continue;
                };
                let more = flow(&xml, &mut styles)?.whole();
                if !more.trim().is_empty() {
                    text.push_str(before);
                    text.push_str(&more);
                }
            }
        }
        document.parts.push(text);
    }
    Ok(document)
}

/// El orden lo dice la presentación; el número del archivo es solo cuándo se creó cada una.
fn in_order(package: &mut Package) -> Result<Vec<String>, Problem> {
    let mut ids = Vec::new();
    if let Some(xml) = package.part("ppt/presentation.xml")? {
        each(&xml, &mut |tag| {
            if tag.name() == "sldId" {
                ids.extend(tag.link());
            }
        })?;
    }
    let links = package.links("ppt/presentation.xml")?;
    let named = ids
        .iter()
        .filter_map(|id| links.iter().find(|link| link.id == *id))
        .map(|link| link.target.clone());
    let named: Vec<String> = named.filter(|name| package.has(name)).collect();
    if !named.is_empty() {
        return Ok(named);
    }
    let mut found: Vec<String> = package
        .names
        .iter()
        .filter(|name| {
            let name = name.to_ascii_lowercase();
            name.starts_with("ppt/slides/slide") && name.ends_with(".xml")
        })
        .cloned()
        .collect();
    let number = |name: &str| {
        let digits: String = name.chars().filter(char::is_ascii_digit).collect();
        digits.parse::<u64>().unwrap_or(0)
    };
    found.sort_by_key(|name| number(name));
    Ok(found)
}
