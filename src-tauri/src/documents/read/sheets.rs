//! Hojas de cálculo: Excel de todas las épocas, OpenDocument y `.csv`.
//!
//! Se leen los resultados que guardó quien hizo la hoja: las fórmulas no se calculan aquí. Las fechas
//! salen como `AAAA-MM-DD`, que es como se ordenan solas.

use std::io::Cursor;

use calamine::{Data, Ods, Reader as _, SheetType, SheetVisible, Sheets, Xls, Xlsb, Xlsx};

use super::figures::{Style, style_in};
use super::table::{Row, tables};
use crate::documents::{Cell, Document, Format, MAX_CELLS, Problem, Table, Unit};

/// Una hoja con más huecos que estos no está llena: tiene algo perdido muy lejos.
const MAX_AREA: usize = 20_000_000;

/// De qué clase es, visto por dentro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Book {
    /// De antes de 2007.
    Old,
    New,
    /// `.xlsb`: el de siempre, en binario.
    Binary,
    /// De LibreOffice.
    Open,
}

fn open(bytes: Vec<u8>, kind: Book) -> Result<Sheets<Cursor<Vec<u8>>>, calamine::Error> {
    let file = Cursor::new(bytes);
    Ok(match kind {
        Book::Old => Sheets::Xls(Xls::new(file)?),
        Book::New => Sheets::Xlsx(Xlsx::new(file)?),
        Book::Binary => Sheets::Xlsb(Xlsb::new(file)?),
        Book::Open => Sheets::Ods(Ods::new(file)?),
    })
}

pub(super) fn book(bytes: Vec<u8>, kind: Book) -> Result<Document, Problem> {
    let mut book = open(bytes, kind).map_err(|error| problem(&error))?;
    let sheets: Vec<(String, bool)> = book
        .sheets_metadata()
        .iter()
        .filter(|sheet| sheet.typ == SheetType::WorkSheet)
        .map(|sheet| (sheet.name.clone(), sheet.visible != SheetVisible::Visible))
        .collect();
    let mut document = Document::new(Format::Sheet, Unit::Part);
    let (mut left, mut broken) = (MAX_CELLS, 0);
    for (name, hidden) in &sheets {
        let Ok(range) = book.worksheet_range(name) else {
            broken += 1;
            continue;
        };
        let (height, width) = range.get_size();
        if height.saturating_mul(width) > MAX_AREA {
            return Err(Problem::TooBig);
        }
        let (top, before) = range.start().unwrap_or((0, 0));
        let mut rows = Vec::new();
        for (at, cells) in range.rows().enumerate() {
            let filled = cells
                .iter()
                .filter(|cell| !matches!(cell, Data::Empty))
                .count();
            if filled == 0 {
                continue;
            }
            if filled > left {
                document.cut = true;
                break;
            }
            left -= filled;
            let blanks = std::iter::repeat_n(Cell::Empty, before as usize);
            rows.push(Row {
                number: top + at as u32 + 1,
                cells: blanks.chain(cells.iter().map(cell)).collect(),
            });
        }
        let mut found = tables(name, rows, None);
        if *hidden {
            for table in &mut found {
                table.title = format!("Hoja oculta. {}", table.title)
                    .trim_end()
                    .to_string();
            }
        }
        document.tables.extend(found);
    }
    // Ninguna se ha podido leer.
    if broken > 0 && broken == sheets.len() {
        return Err(Problem::Damaged);
    }
    Ok(document)
}

fn problem(error: &calamine::Error) -> Problem {
    if error.to_string().to_lowercase().contains("password") {
        Problem::Password
    } else {
        Problem::Damaged
    }
}

fn cell(data: &Data) -> Cell {
    match data {
        Data::Empty => Cell::Empty,
        Data::String(text) => words(text),
        Data::Float(number) => number_cell(*number),
        Data::Int(number) => Cell::Number(*number as f64),
        Data::Bool(true) => Cell::Text("VERDADERO".to_string()),
        Data::Bool(false) => Cell::Text("FALSO".to_string()),
        Data::DateTime(date) if date.is_datetime() => {
            let (year, month, day, hour, minute, second, _) = date.to_ymd_hms_milli();
            let mut text = format!("{year:04}-{month:02}-{day:02}");
            // Solo la hora: Excel la guarda como un trozo del día cero.
            if date.as_f64() < 1.0 {
                text.clear();
            }
            if (hour, minute, second) != (0, 0, 0) {
                text.push_str(&format!(" {hour:02}:{minute:02}"));
                if second != 0 {
                    text.push_str(&format!(":{second:02}"));
                }
            }
            words(&text)
        }
        // Una duración: horas y minutos, aunque pasen de un día.
        Data::DateTime(time) => {
            let seconds = (time.as_f64() * 86_400.0).round() as i64;
            let (hours, rest) = (seconds / 3_600, (seconds % 3_600).abs());
            Cell::Text(format!("{hours}:{:02}:{:02}", rest / 60, rest % 60))
        }
        Data::DateTimeIso(text) | Data::DurationIso(text) => words(&text.replace('T', " ")),
        // «#N/A» y los demás errores: ahí no hay dato.
        Data::Error(_) => Cell::Empty,
    }
}

fn words(text: &str) -> Cell {
    let text = text.trim();
    if text.is_empty() {
        Cell::Empty
    } else {
        Cell::Text(text.replace("\r\n", "\n"))
    }
}

/// Con las quince cifras que enseña Excel: 0,1 + 0,2 no es 0,30000000000000004.
fn number_cell(number: f64) -> Cell {
    if !number.is_finite() {
        return Cell::Empty;
    }
    if number.fract() == 0.0 {
        return Cell::Number(number);
    }
    Cell::Number(format!("{number:.14e}").parse().unwrap_or(number))
}

/// Con qué se separan las columnas de un `.csv`.
const MARKS: [char; 4] = [';', '\t', ',', '|'];

/// Un `.csv` o un `.tsv`, ya como texto.
pub(super) fn csv(name: &str, text: &str) -> Option<(Vec<Table>, bool)> {
    let mark = separator(text)?;
    let mut left = MAX_CELLS;
    let (mut rows, mut cut) = (Vec::new(), false);
    let mut number = 1;
    let mut rest = text;
    // Excel escribe a veces en la primera línea con qué ha separado.
    if let Some(after) = rest.strip_prefix("sep=") {
        rest = after.split_once('\n').map_or("", |(_, after)| after);
        number += 1;
    }
    while !rest.is_empty() {
        let (cells, used, lines) = record(rest, mark);
        rest = &rest[used..];
        let cells: Vec<Cell> = cells.iter().map(|cell| words(cell)).collect();
        let filled = cells.iter().filter(|cell| !cell.is_empty()).count();
        if filled > left {
            cut = true;
            break;
        }
        left -= filled;
        rows.push(Row { number, cells });
        number += lines;
    }
    let texts = rows.iter().take(2_000).flat_map(|row| {
        row.cells.iter().filter_map(|cell| match cell {
            Cell::Text(text) => Some(text.as_str()),
            _ => None,
        })
    });
    // Con punto y coma, el ordenador usaba la coma para los decimales.
    let hint = style_in(texts).or(match mark {
        ';' => Some(Style::Comma),
        ',' => Some(Style::Point),
        _ => None,
    });
    Some((tables(name, rows, hint), cut))
}

/// El signo que parte las primeras líneas en el mismo número de columnas.
fn separator(text: &str) -> Option<char> {
    if let Some(rest) = text.strip_prefix("sep=") {
        return rest.chars().next();
    }
    let count = |mark: char| {
        let (mut rest, mut widths) = (text, Vec::new());
        while !rest.is_empty() && widths.len() < 20 {
            let (cells, used, _) = record(rest, mark);
            rest = &rest[used..];
            if cells.len() > 1 || !cells[0].trim().is_empty() {
                widths.push(cells.len());
            }
        }
        let usual = widths.iter().copied().max_by_key(|width| {
            (
                widths.iter().filter(|other| *other == width).count(),
                *width,
            )
        });
        let usual = usual.unwrap_or(0);
        let same = widths.iter().filter(|width| **width == usual).count();
        (usual > 1).then_some((same * 100 / widths.len().max(1), usual))
    };
    let found = MARKS.iter().filter_map(|mark| Some((count(*mark)?, *mark)));
    // Entre dos que cuadran igual, el que da más columnas; y a la vez, el primero de la lista.
    let mut best: Option<((usize, usize), char)> = None;
    for (score, mark) in found {
        if best.is_none_or(|(known, _)| score > known) {
            best = Some((score, mark));
        }
    }
    // De una sola columna también es una tabla: una lista.
    Some(best.map_or(';', |(_, mark)| mark))
}

/// Una fila: sus celdas, cuántos bytes ocupa y cuántas líneas. Entre comillas puede haber de todo.
fn record(text: &str, mark: char) -> (Vec<String>, usize, u32) {
    let mut cells = vec![String::new()];
    let (mut quoted, mut lines) = (false, 1);
    let mut letters = text.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let Some(cell) = cells.last_mut() else { break };
        match letter {
            '"' if quoted && letters.peek().is_some_and(|(_, next)| *next == '"') => {
                cell.push('"');
                letters.next();
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\n' if !quoted => return (cells, at + 1, lines),
            '\r' if !quoted => {}
            letter if letter == mark && !quoted => cells.push(String::new()),
            letter => {
                lines += u32::from(letter == '\n');
                cell.push(letter);
            }
        }
    }
    (cells, text.len(), lines)
}
