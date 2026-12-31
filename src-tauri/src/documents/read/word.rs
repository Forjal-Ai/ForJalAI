//! Word: `.docx`, `.docm` y sus plantillas. Las macros van en otra pieza que ni se abre.

use std::collections::{BTreeSet, HashMap};

use super::flow::{Styles, flow};
use super::package::Package;
use super::xml::{Step, walk};
use crate::documents::{Document, Format, Problem, Unit};

/// Lo que se enseña de los encabezados y los pies: suele ser una referencia o un membrete.
const MAX_EDGES: usize = 1_000;

pub(super) fn read(package: &mut Package) -> Result<Document, Problem> {
    let main = main_part(package)?;
    let mut styles = Styles::default();
    if let Some(xml) = package.part("word/numbering.xml")? {
        styles.numbering.read(&xml)?;
    }
    if let Some(xml) = package.part("word/styles.xml")? {
        read_styles(&xml, &mut styles)?;
    }
    let xml = package.part(&main)?.ok_or(Problem::Damaged)?;
    let (mut parts, real) = flow(&xml, &mut styles)?.done();
    let mut more = String::new();
    for (name, title) in [
        ("word/footnotes.xml", "Notas al pie"),
        ("word/endnotes.xml", "Notas al final"),
        ("word/comments.xml", "Comentarios"),
    ] {
        if let Some(xml) = package.part(name)? {
            add(&mut more, title, &flow(&xml, &mut styles)?.whole());
        }
    }
    add(
        &mut more,
        "Encabezados y pies de página",
        &edges(package, &mut styles)?,
    );
    if let Some(last) = parts.last_mut() {
        last.push_str(&more);
    }
    let unit = if real { Unit::Page } else { Unit::Part };
    let mut document = Document::new(Format::Word, unit);
    document.parts = parts;
    Ok(document)
}

fn add(out: &mut String, title: &str, text: &str) {
    if !text.trim().is_empty() {
        out.push_str(&format!("\n## {title}\n{}\n", text.trim()));
    }
}

/// Casi siempre `word/document.xml`; lo dice el propio archivo.
fn main_part(package: &mut Package) -> Result<String, Problem> {
    let links = package.links("")?;
    let main = links
        .into_iter()
        .find(|link| link.kind.ends_with("/officeDocument"));
    if let Some(link) = main.filter(|link| package.has(&link.target)) {
        return Ok(link.target);
    }
    let mut names = package.names.iter();
    let found = names.find(|name| {
        let name = name.to_ascii_lowercase();
        name.starts_with("word/document") && name.ends_with(".xml")
    });
    found.cloned().ok_or(Problem::Damaged)
}

/// El texto distinto que hay en los encabezados y en los pies.
fn edges(package: &mut Package, styles: &mut Styles) -> Result<String, Problem> {
    let names: Vec<String> = package
        .names
        .iter()
        .filter(|name| {
            let name = name.to_ascii_lowercase();
            (name.starts_with("word/header") || name.starts_with("word/footer"))
                && name.ends_with(".xml")
        })
        .cloned()
        .collect();
    let mut seen = BTreeSet::new();
    let mut out = String::new();
    for name in names {
        let Some(xml) = package.part(&name)? else {
            continue;
        };
        for line in flow(&xml, styles)?.whole().lines() {
            let line = line.trim();
            // «Página 3 de 12» y los adornos no dicen nada.
            let says = line.chars().filter(|c| c.is_alphabetic()).count() > 8;
            if says && out.len() + line.len() < MAX_EDGES && seen.insert(line.to_string()) {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

/// Qué estilos son títulos y cuáles van numerados. Vale para un Word en cualquier idioma: no se mira
/// cómo se llaman, sino lo que hacen.
fn read_styles(xml: &[u8], styles: &mut Styles) -> Result<(), Problem> {
    let mut now = String::new();
    let mut based: HashMap<String, String> = HashMap::new();
    walk(xml, &mut |step| {
        let Step::Open(tag, _) = step else {
            return Ok(());
        };
        match tag.name() {
            "style" => now = tag.get("styleId").unwrap_or_default(),
            "basedOn" => {
                if let Some(parent) = tag.get("val") {
                    based.insert(now.clone(), parent);
                }
            }
            "name"
                if tag
                    .get("val")
                    .is_some_and(|name| name.eq_ignore_ascii_case("title")) =>
            {
                styles.heads.insert(now.clone(), 1);
            }
            "outlineLvl" => {
                if let Some(level) = tag.number::<usize>("val").filter(|level| *level < 9) {
                    styles.heads.insert(now.clone(), level + 1);
                }
            }
            "numId" | "ilvl" => styles.numbering.style(&now, &tag),
            _ => {}
        }
        Ok(())
    })?;
    // Un estilo hecho a partir de otro es también un título, y de su misma lista.
    for style in based.keys() {
        let mut parent = based.get(style);
        for _ in 0..10 {
            let Some(name) = parent else { break };
            if let Some(level) = styles.heads.get(name).copied() {
                styles.heads.entry(style.clone()).or_insert(level);
            }
            styles.numbering.inherit(style, name);
            parent = based.get(name);
        }
    }
    Ok(())
}
