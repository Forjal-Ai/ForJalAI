//! Una página web con tablas dentro. Muchos bancos y programas de gestión la mandan con el nombre de
//! un Excel (`.xls`), y Excel la abre sin decir nada.

use super::table::{Row, tables};
use super::xml::unescape;
use crate::documents::{Cell, Table};

/// Las letras que en una página se pueden escribir por su nombre, y no son las del XML.
const NAMED: [(&str, char); 36] = [
    ("aacute", 'á'),
    ("eacute", 'é'),
    ("iacute", 'í'),
    ("oacute", 'ó'),
    ("uacute", 'ú'),
    ("Aacute", 'Á'),
    ("Eacute", 'É'),
    ("Iacute", 'Í'),
    ("Oacute", 'Ó'),
    ("Uacute", 'Ú'),
    ("ntilde", 'ñ'),
    ("Ntilde", 'Ñ'),
    ("uuml", 'ü'),
    ("Uuml", 'Ü'),
    ("ccedil", 'ç'),
    ("Ccedil", 'Ç'),
    ("agrave", 'à'),
    ("egrave", 'è'),
    ("ograve", 'ò'),
    ("igrave", 'ì'),
    ("ugrave", 'ù'),
    ("acirc", 'â'),
    ("ecirc", 'ê'),
    ("ocirc", 'ô'),
    ("atilde", 'ã'),
    ("otilde", 'õ'),
    ("auml", 'ä'),
    ("ouml", 'ö'),
    ("euro", '€'),
    ("pound", '£'),
    ("ordm", 'º'),
    ("ordf", 'ª'),
    ("deg", '°'),
    ("middot", '·'),
    ("iquest", '¿'),
    ("ndash", '–'),
];

fn letters(text: &str) -> String {
    let mut text = unescape(text);
    if text.contains('&') {
        for (name, letter) in NAMED {
            text = text.replace(&format!("&{name};"), &letter.to_string());
        }
    }
    text
}

/// ¿Lo parece?
pub(super) fn is_web(text: &str) -> bool {
    let start: String = text.chars().take(4_000).collect::<String>().to_lowercase();
    start.contains("<table") || start.contains("<html")
}

/// Sus tablas. Las etiquetas pueden estar mal cerradas: no se lee como XML.
pub(super) fn read(name: &str, text: &str) -> Vec<Table> {
    let mut rows: Vec<Row> = Vec::new();
    let mut cells: Vec<Cell> = Vec::new();
    let mut now: Option<String> = None;
    let mut number = 0;
    let mut hidden = false;
    let mut rest = text;
    let end_cell = |now: &mut Option<String>, cells: &mut Vec<Cell>| {
        if let Some(text) = now.take() {
            let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
            cells.push(if words.is_empty() {
                Cell::Empty
            } else {
                Cell::Text(words)
            });
        }
    };
    while let Some(at) = rest.find('<') {
        if let Some(cell) = now.as_mut().filter(|_| !hidden) {
            cell.push_str(&letters(&rest[..at]));
        }
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        let Some((tag, after)) = rest.split_once('>') else {
            break;
        };
        rest = after;
        let name = tag
            .split(|c: char| c.is_whitespace())
            .next()
            .unwrap_or_default();
        match name.trim_end_matches('/').to_lowercase().as_str() {
            "td" | "th" => {
                end_cell(&mut now, &mut cells);
                now = Some(String::new());
            }
            "/td" | "/th" => end_cell(&mut now, &mut cells),
            "tr" | "/tr" | "/table" => {
                end_cell(&mut now, &mut cells);
                if !cells.is_empty() {
                    number += 1;
                    rows.push(Row {
                        number,
                        cells: std::mem::take(&mut cells),
                    });
                }
                // Entre dos tablas queda un hueco, para no juntarlas.
                number += u32::from(name.eq_ignore_ascii_case("/table"));
            }
            "br" | "p" | "/p" | "div" | "/div" => {
                if let Some(cell) = now.as_mut() {
                    cell.push(' ');
                }
            }
            "script" | "style" => hidden = true,
            "/script" | "/style" => hidden = false,
            _ => {}
        }
    }
    tables(name, rows, None)
}
