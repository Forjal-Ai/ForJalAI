//! `.rtf`: texto con órdenes que empiezan por una barra. Lo guardan WordPad y muchos programas.

use super::flow::{PART, grid, split};
use crate::documents::{Document, Format, Problem, Unit};

/// Grupos que no son texto del documento.
const NOT_TEXT: [&str; 18] = [
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "object",
    "header",
    "headerl",
    "headerr",
    "headerf",
    "footer",
    "footerl",
    "footerr",
    "footerf",
    "listtable",
    "listoverridetable",
    "generator",
    "fldinst",
];
const MAX_NESTED: usize = 1_000;

#[derive(Clone)]
struct Group {
    skip: bool,
    /// Letras que hay detrás de cada una en Unicode, para programas viejos.
    after: usize,
    hidden: bool,
}

struct Reader {
    groups: Vec<Group>,
    now: Group,
    encoding: &'static encoding_rs::Encoding,
    /// Letras en la codificación antigua, que pueden ir de dos en dos.
    old: Vec<u8>,
    to_skip: usize,
    /// La primera mitad de una letra que en Unicode son dos.
    half: Option<u16>,
    line: String,
    cells: Vec<String>,
    rows: Vec<Vec<String>>,
    out: String,
    pages: Vec<String>,
}

pub(super) fn read(bytes: &[u8]) -> Result<Document, Problem> {
    let mut reader = Reader {
        groups: Vec::new(),
        now: Group {
            skip: false,
            after: 1,
            hidden: false,
        },
        encoding: encoding_rs::WINDOWS_1252,
        old: Vec::new(),
        to_skip: 0,
        half: None,
        line: String::new(),
        cells: Vec::new(),
        rows: Vec::new(),
        out: String::new(),
        pages: Vec::new(),
    };
    reader.all(bytes)?;
    let (pages, last) = (reader.pages, reader.out);
    let unit = if pages.is_empty() {
        Unit::Part
    } else {
        Unit::Page
    };
    let mut document = Document::new(Format::Word, unit);
    document.parts = if pages.is_empty() {
        split(&last)
    } else {
        pages.into_iter().chain([last]).collect()
    };
    Ok(document)
}

impl Reader {
    fn all(&mut self, bytes: &[u8]) -> Result<(), Problem> {
        let mut at = 0;
        while let Some(&byte) = bytes.get(at) {
            at += 1;
            match byte {
                b'{' => {
                    self.flush();
                    if self.groups.len() >= MAX_NESTED {
                        return Err(Problem::Damaged);
                    }
                    self.groups.push(self.now.clone());
                }
                b'}' => {
                    self.flush();
                    match self.groups.pop() {
                        Some(before) => self.now = before,
                        None => break,
                    }
                }
                b'\\' => at = self.order(bytes, at),
                b'\r' | b'\n' => {}
                byte => self.byte(byte),
            }
        }
        self.flush();
        self.end_line();
        self.end_table();
        Ok(())
    }

    fn byte(&mut self, byte: u8) {
        if self.to_skip > 0 {
            self.to_skip -= 1;
        } else if !self.now.skip && !self.now.hidden {
            self.old.push(byte);
        }
    }

    fn flush(&mut self) {
        if !self.old.is_empty() {
            let text = self.encoding.decode_without_bom_handling(&self.old).0;
            self.line.push_str(&text);
            self.old.clear();
        }
        self.to_skip = 0;
    }

    fn text(&mut self, text: &str) {
        self.flush();
        if !self.now.skip && !self.now.hidden {
            self.line.push_str(text);
        }
    }

    /// Una orden: `\par`, `\'e1`, `\u8364?`. Devuelve dónde acaba.
    fn order(&mut self, bytes: &[u8], at: usize) -> usize {
        let Some(&first) = bytes.get(at) else {
            return at;
        };
        if !first.is_ascii_alphabetic() {
            match first {
                b'\'' => {
                    let hex = bytes.get(at + 1..at + 3).and_then(|two| {
                        u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok()
                    });
                    if let Some(byte) = hex {
                        self.byte(byte);
                    }
                    return at + 3;
                }
                b'*' => self.now.skip = true,
                b'~' => self.text(" "),
                b'_' => self.text("-"),
                b'\r' | b'\n' => self.end_line(),
                b'\\' | b'{' | b'}' => self.byte(first),
                _ => {}
            }
            return at + 1;
        }
        let rest = &bytes[at..];
        let letters = rest
            .iter()
            .take_while(|byte| byte.is_ascii_alphabetic())
            .count();
        let name = std::str::from_utf8(&rest[..letters]).unwrap_or_default();
        let mut end = letters;
        let sign = rest.get(end) == Some(&b'-');
        end += usize::from(sign);
        let digits = rest[end..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let digits = digits.min(10);
        let number = std::str::from_utf8(&rest[end..end + digits])
            .ok()
            .and_then(|digits| digits.parse::<i64>().ok())
            .map(|number| if sign { -number } else { number });
        end += digits;
        // El espacio de detrás es parte de la orden.
        end += usize::from(rest.get(end) == Some(&b' '));
        // Datos sin más: no hay que mirar lo que llevan.
        if name == "bin" {
            let size = number
                .and_then(|size| usize::try_from(size).ok())
                .unwrap_or(0);
            return (at + end).saturating_add(size).min(bytes.len());
        }
        self.word(name, number);
        at + end
    }

    fn word(&mut self, name: &str, number: Option<i64>) {
        match name {
            "u" => {
                self.flush();
                let code = number.unwrap_or(0).rem_euclid(65_536) as u16;
                self.unicode(code);
                self.to_skip = self.now.after;
            }
            "uc" => self.now.after = number.unwrap_or(1).clamp(0, 16) as usize,
            "ansicpg" => {
                let page = number
                    .and_then(|page| u16::try_from(page).ok())
                    .unwrap_or(1252);
                self.encoding = by_code_page(page);
            }
            "v" => self.now.hidden = number != Some(0),
            "par" | "line" | "sect" => {
                self.flush();
                if !self.now.skip {
                    self.end_line();
                }
            }
            "page" => {
                self.flush();
                if !self.now.skip {
                    self.end_line();
                    self.end_table();
                    self.pages.push(std::mem::take(&mut self.out));
                }
            }
            "tab" => self.text("\t"),
            "cell" | "nestcell" => {
                self.flush();
                let cell = std::mem::take(&mut self.line);
                self.cells.push(cell.trim().to_string());
            }
            "row" | "nestrow" => {
                self.flush();
                self.line.clear();
                self.rows.push(std::mem::take(&mut self.cells));
            }
            "emdash" => self.text("—"),
            "endash" => self.text("–"),
            "bullet" => self.text("•"),
            "lquote" => self.text("‘"),
            "rquote" => self.text("’"),
            "ldblquote" => self.text("“"),
            "rdblquote" => self.text("”"),
            name if NOT_TEXT.contains(&name) => {
                self.flush();
                self.now.skip = true;
            }
            _ => {}
        }
    }

    fn unicode(&mut self, code: u16) {
        if self.now.skip || self.now.hidden {
            return;
        }
        match (self.half.take(), code) {
            (_, 0xD800..=0xDBFF) => self.half = Some(code),
            (Some(high), 0xDC00..=0xDFFF) => {
                let both = char::decode_utf16([high, code]).next();
                self.line
                    .push(both.and_then(Result::ok).unwrap_or('\u{fffd}'));
            }
            (_, code) => self.line.extend(char::from_u32(u32::from(code))),
        }
    }

    fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        // Dentro de una celda puede haber varios párrafos.
        if !self.cells.is_empty() {
            self.line = format!("{} ", line.trim_end());
            return;
        }
        if !line.trim().is_empty() {
            self.end_table();
            self.out.push_str(line.trim_end());
            self.out.push('\n');
        }
        // Un archivo enorme no se queda entero en una tabla abierta.
        if self.rows.len() > PART {
            self.end_table();
        }
    }

    fn end_table(&mut self) {
        if !self.rows.is_empty() {
            let rows = std::mem::take(&mut self.rows);
            self.out.push_str(&grid(&rows));
        }
    }
}

fn by_code_page(page: u16) -> &'static encoding_rs::Encoding {
    match page {
        874 => encoding_rs::WINDOWS_874,
        932 => encoding_rs::SHIFT_JIS,
        936 => encoding_rs::GBK,
        949 => encoding_rs::EUC_KR,
        950 => encoding_rs::BIG5,
        1250 => encoding_rs::WINDOWS_1250,
        1251 => encoding_rs::WINDOWS_1251,
        1253 => encoding_rs::WINDOWS_1253,
        1254 => encoding_rs::WINDOWS_1254,
        1255 => encoding_rs::WINDOWS_1255,
        1256 => encoding_rs::WINDOWS_1256,
        1257 => encoding_rs::WINDOWS_1257,
        1258 => encoding_rs::WINDOWS_1258,
        10000 => encoding_rs::MACINTOSH,
        65001 => encoding_rs::UTF_8,
        _ => encoding_rs::WINDOWS_1252,
    }
}
