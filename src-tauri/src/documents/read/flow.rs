//! El texto corrido de Word, PowerPoint y OpenDocument: párrafos, títulos, listas y tablas.
//!
//! Los tres guardan lo mismo con otros nombres (`w:p`, `a:p`, `text:p`), así que se recorren igual.
//! Un título sale con almohadillas y una tabla, como `| a | b |`.

use std::collections::HashMap;

use super::numbering::Numbering;
use super::xml::{Step, Tag, walk};
use crate::documents::Problem;

/// Lo que mide un trozo de un documento sin páginas apuntadas, en letras.
pub(super) const PART: usize = 3_000;
/// Celdas repetidas de una fila de OpenDocument, y espacios seguidos.
const MAX_REPEAT: usize = 64;

/// Lo que hace falta saber de fuera del texto.
#[derive(Default)]
pub(super) struct Styles {
    /// Qué estilos son títulos, y de qué nivel.
    pub heads: HashMap<String, usize>,
    pub numbering: Numbering,
}

/// Un documento que se va llenando, por páginas si el archivo dice dónde acaban.
#[derive(Default)]
pub(super) struct Pages {
    pub parts: Vec<String>,
    now: String,
    /// Hay al menos un salto de página.
    pub real: bool,
}

impl Pages {
    fn line(&mut self, text: &str) {
        self.now.push_str(text);
        self.now.push('\n');
    }

    fn new_page(&mut self) {
        self.real = true;
        self.parts.push(std::mem::take(&mut self.now));
    }

    /// Las páginas; o, si no las hay, trozos parecidos que acaban donde acaba un párrafo.
    pub(super) fn done(mut self) -> (Vec<String>, bool) {
        self.parts.push(self.now);
        if self.real {
            return (self.parts, true);
        }
        (split(&self.parts.concat()), false)
    }

    /// Todo seguido, sin mirar las páginas.
    pub(super) fn whole(mut self) -> String {
        self.parts.push(self.now);
        self.parts.concat()
    }
}

/// Parte un texto largo en trozos de unas [`PART`] letras. Mejor antes de un título.
pub(super) fn split(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut size = 0;
    for line in text.split_inclusive('\n') {
        let long = line.chars().count();
        let is_head = line.starts_with('#');
        let full = size + long > PART || (is_head && size > PART / 2);
        if full && size > 0 {
            parts.push(String::new());
            size = 0;
        }
        if let Some(last) = parts.last_mut() {
            last.push_str(line);
        }
        size += long;
    }
    parts
}

/// Un párrafo a medio leer. Hay párrafos dentro de otros: los de un cuadro de texto.
#[derive(Default)]
struct Paragraph {
    text: String,
    head: usize,
    item: bool,
    /// De qué lista es, y a qué altura.
    list: Option<String>,
    level: Option<usize>,
    style: Option<String>,
    new_page: bool,
}

struct Reader<'a> {
    styles: &'a mut Styles,
    pages: Pages,
    open: Vec<Paragraph>,
    /// Lo que va delante del siguiente párrafo: el número de una nota, quién comenta.
    before: String,
    /// Etiquetas sin cerrar de algo que no se lee.
    skip: usize,
    in_text: usize,
    /// Tablas abiertas. Una dentro de otra se aplana.
    tables: usize,
    rows: Vec<Vec<String>>,
    cells: Vec<String>,
    repeat: usize,
    /// Dentro de una nota de OpenDocument, que va en mitad del párrafo.
    note: usize,
    /// La forma de la diapositiva es su título.
    title: bool,
    /// Es la fecha, el pie o el número: lo mismo en todas.
    furniture: bool,
    /// Diapositivas empezadas, en OpenDocument.
    slides: usize,
}

/// Lee un XML y lo añade a las páginas.
pub(super) fn flow(xml: &[u8], styles: &mut Styles) -> Result<Pages, Problem> {
    let mut reader = Reader {
        styles,
        pages: Pages::default(),
        open: Vec::new(),
        before: String::new(),
        skip: 0,
        in_text: 0,
        tables: 0,
        rows: Vec::new(),
        cells: Vec::new(),
        repeat: 1,
        note: 0,
        title: false,
        furniture: false,
        slides: 0,
    };
    walk(xml, &mut |step| {
        match step {
            Step::Open(tag, closed) => reader.open(&tag, closed),
            Step::Close(name) => reader.close(name),
            Step::Text(text) if reader.skip == 0 && reader.in_text > 0 => reader.write(text),
            Step::Text(_) => {}
        }
        Ok(())
    })?;
    while !reader.open.is_empty() {
        reader.end_paragraph();
    }
    Ok(reader.pages)
}

impl Reader<'_> {
    fn write(&mut self, text: &str) {
        if let Some(paragraph) = self.open.last_mut() {
            paragraph.text.push_str(text);
        }
    }

    fn open(&mut self, tag: &Tag<'_>, closed: bool) {
        if self.skip > 0 {
            self.skip += usize::from(!closed);
            return;
        }
        let name = tag.name();
        if !closed && is_not_text(tag) {
            self.skip = 1;
            return;
        }
        match name {
            "p" | "h" if !closed => {
                let mut paragraph = Paragraph::default();
                if name == "h" {
                    paragraph.head = tag.number("outline-level").unwrap_or(1);
                }
                if self.title {
                    paragraph.head = 1;
                }
                // En OpenDocument el texto va suelto dentro del párrafo.
                self.in_text += usize::from(tag.is_in("text"));
                paragraph.item = self.styles.numbering.in_item > 0;
                self.open.push(paragraph);
            }
            "t" if !closed => self.in_text += 1,
            "tab" => self.write("\t"),
            "br" | "cr" | "line-break" => {
                if tag.get("type").as_deref() == Some("page") {
                    self.new_page();
                } else {
                    let inside = self.tables > 0;
                    self.write(if inside { " " } else { "\n" });
                }
            }
            "lastRenderedPageBreak" | "soft-page-break" => self.new_page(),
            "noBreakHyphen" => self.write("-"),
            "s" if tag.is_in("text") => {
                let count = tag.number("c").unwrap_or(1usize).min(MAX_REPEAT);
                self.write(&" ".repeat(count));
            }
            "tbl" | "table" if !closed => {
                self.tables += 1;
                if self.tables == 1 {
                    self.rows.clear();
                }
            }
            "tr" | "table-row" if self.tables == 1 => self.cells.clear(),
            "tc" | "table-cell" | "covered-table-cell" if self.tables == 1 => {
                let times = tag.number("number-columns-repeated").unwrap_or(1usize);
                self.repeat = times.min(MAX_REPEAT);
                self.cells.push(String::new());
                if closed {
                    self.end_cell();
                }
            }
            "footnoteReference" | "endnoteReference" => {
                if let Some(id) = tag.get("id") {
                    self.write(&format!("[nota {id}]"));
                }
            }
            "footnote" | "endnote" if !closed => {
                if let Some(id) = tag.get("id") {
                    self.before = format!("[nota {id}] ");
                }
            }
            "comment" if !closed => {
                self.before = match tag.get("author").filter(|name| !name.trim().is_empty()) {
                    Some(author) => format!("Comentario de {author}: "),
                    None => "Comentario: ".to_string(),
                };
            }
            "note" if tag.is_in("text") && !closed => {
                self.note += 1;
            }
            "list-item" if !closed => self.styles.numbering.in_item += 1,
            // Una forma de una diapositiva empieza sin saber qué es.
            "sp" => (self.title, self.furniture) = (false, false),
            "ph" => {
                let kind = tag.get("type").unwrap_or_default();
                self.title = matches!(kind.as_str(), "title" | "ctrTitle");
                self.furniture = matches!(kind.as_str(), "sldNum" | "dt" | "ftr" | "hdr");
            }
            "page" if tag.is_in("draw") && !closed => {
                if self.slides > 0 {
                    self.pages.new_page();
                }
                self.pages.real = true;
                self.slides += 1;
            }
            "notes" if tag.is_in("presentation") => self.before = "Notas: ".to_string(),
            _ => self.style(tag),
        }
    }

    /// Cómo es el párrafo que se está leyendo.
    fn style(&mut self, tag: &Tag<'_>) {
        let Some(paragraph) = self.open.last_mut() else {
            return;
        };
        match tag.name() {
            "pStyle" => {
                let style = tag.get("val");
                if let Some(level) = style.as_ref().and_then(|name| self.styles.heads.get(name)) {
                    paragraph.head = *level;
                }
                paragraph.style = style;
            }
            "outlineLvl" => {
                if let Some(level) = tag.number::<usize>("val").filter(|level| *level < 9) {
                    paragraph.head = level + 1;
                }
            }
            "numPr" => paragraph.item = true,
            "numId" => paragraph.list = tag.get("val"),
            "ilvl" => paragraph.level = tag.number("val"),
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        match name {
            "p" | "h" => self.end_paragraph(),
            "t" => self.in_text = self.in_text.saturating_sub(1),
            "tc" | "table-cell" | "covered-table-cell" if self.tables == 1 => self.end_cell(),
            "tr" | "table-row" if self.tables == 1 => {
                while self.cells.len() > 1 && self.cells.last().is_some_and(String::is_empty) {
                    self.cells.pop();
                }
                self.rows.push(std::mem::take(&mut self.cells));
            }
            "tbl" | "table" if self.tables > 0 => {
                self.tables -= 1;
                if self.tables == 0 {
                    let rows = std::mem::take(&mut self.rows);
                    self.pages.now.push_str(&grid(&rows));
                }
            }
            "note" if self.note > 0 => self.note -= 1,
            "list-item" => {
                let inside = &mut self.styles.numbering.in_item;
                *inside = inside.saturating_sub(1);
            }
            _ => {}
        }
    }

    /// Una celda que se repite solo se copia si lleva algo: las hojas acaban en miles vacías.
    fn end_cell(&mut self) {
        let Some(cell) = self.cells.last().filter(|cell| !cell.is_empty()).cloned() else {
            return;
        };
        let more = std::mem::replace(&mut self.repeat, 1).saturating_sub(1);
        self.cells.extend(std::iter::repeat_n(cell, more));
    }

    fn new_page(&mut self) {
        // Dentro de una tabla no se parte: se vería a trozos.
        if self.tables > 0 {
            return;
        }
        match self.open.last_mut() {
            Some(paragraph) if paragraph.text.trim().is_empty() => paragraph.new_page = true,
            Some(paragraph) => {
                let text = std::mem::take(&mut paragraph.text);
                self.pages.line(text.trim_end());
                self.pages.new_page();
            }
            None => self.pages.new_page(),
        }
    }

    fn end_paragraph(&mut self) {
        let Some(paragraph) = self.open.pop() else {
            return;
        };
        if self.in_text > 0 {
            self.in_text -= 1;
        }
        let text = paragraph.text.trim_end();
        if paragraph.new_page {
            self.pages.new_page();
        }
        if text.trim().is_empty() || self.furniture {
            return;
        }
        if self.note > 0 && !self.open.is_empty() {
            let note = format!(" (nota: {})", text.trim());
            self.write(&note);
            return;
        }
        let label = self.styles.numbering.label(
            paragraph.style.as_deref(),
            paragraph.list.as_deref(),
            paragraph.level,
        );
        if self.tables > 0 {
            if let Some(cell) = self.cells.last_mut() {
                if !cell.is_empty() {
                    cell.push(' ');
                }
                if let Some(label) = label.filter(|label| label != "-") {
                    cell.push_str(&label);
                    cell.push(' ');
                }
                cell.push_str(text.trim());
            }
            return;
        }
        let mut line = String::new();
        if paragraph.head > 0 {
            line.push('\n');
            line.push_str(&"#".repeat(paragraph.head.min(6)));
            line.push(' ');
        }
        line.push_str(&std::mem::take(&mut self.before));
        match label {
            Some(label) if paragraph.head == 0 || label != "-" => {
                line.push_str(&label);
                line.push(' ');
            }
            None if paragraph.item && paragraph.head == 0 => line.push_str("- "),
            _ => {}
        }
        line.push_str(text);
        self.pages.line(&line);
    }
}

/// Lo que está en el archivo y no es texto del documento: lo borrado con el control de cambios, los
/// códigos de los campos, la copia para programas viejos y el número de cada diapositiva.
fn is_not_text(tag: &Tag<'_>) -> bool {
    match tag.name() {
        "del" | "moveFrom" | "instrText" | "delText" | "Fallback" | "tracked-changes"
        | "annotation" | "note-citation" | "sequence-decls" | "tab-stops" | "tabs" => true,
        "footnote" | "endnote" => {
            let kind = tag.get("type").unwrap_or_default();
            kind.ends_with("eparator") || kind == "continuationNotice"
        }
        _ => false,
    }
}

/// Una tabla, una fila por línea.
pub(super) fn grid(rows: &[Vec<String>]) -> String {
    let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = String::from("\n");
    for row in rows
        .iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
    {
        out.push('|');
        for at in 0..wide {
            out.push(' ');
            if let Some(cell) = row.get(at) {
                out.push_str(&cell.replace(['\n', '\r'], " ").replace('|', "/"));
            }
            out.push_str(" |");
        }
        out.push('\n');
    }
    out.push('\n');
    out
}
