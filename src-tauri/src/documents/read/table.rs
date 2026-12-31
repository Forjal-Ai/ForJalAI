//! De las celdas de una hoja a una tabla en la que se puede contar.
//!
//! Una hoja de verdad lleva un título encima, filas en blanco, el encabezado en la tercera línea y
//! una de totales al final. Aquí se separa cada cosa: a la tabla van solo los datos, con el nombre de
//! sus columnas. Los totales van aparte: dentro, cualquier suma saldría doble.

use super::figures::{Style, is_date, understand};
use crate::documents::{Cell, Column, ColumnKind, MAX_COLUMNS, Table};

/// Filas en las que se busca el encabezado.
const LOOK_FOR_HEAD: usize = 8;
/// Las que se miran debajo, para ver cómo es la tabla.
const LOOK_BELOW: usize = 20;
/// Lo que se guarda de lo que hay escrito encima.
const MAX_TITLE: usize = 300;

/// Una fila con algo escrito, y su número en el archivo.
pub(super) struct Row {
    pub number: u32,
    pub cells: Vec<Cell>,
}

impl Row {
    fn filled(&self) -> usize {
        self.cells.iter().filter(|cell| !cell.is_empty()).count()
    }

    fn texts(&self) -> impl Iterator<Item = &str> {
        self.cells.iter().filter_map(|cell| match cell {
            Cell::Text(text) => Some(text.trim()),
            _ => None,
        })
    }
}

/// Las tablas de una hoja: una por bloque con su propio encabezado.
pub(super) fn tables(name: &str, rows: Vec<Row>, hint: Option<Style>) -> Vec<Table> {
    let mut tables: Vec<Table> = Vec::new();
    let mut notes: Vec<Row> = Vec::new();
    for block in blocks(rows) {
        let head = head_of(&block);
        // Datos que siguen tras una línea en blanco: son de la tabla de antes.
        if head.is_none()
            && let Some(last) = tables.last_mut()
            && block
                .iter()
                .all(|row| row.cells.len() <= last.columns.len() + 1)
            && block.iter().map(Row::filled).max() > Some(1)
        {
            push(last, block);
            continue;
        }
        // Una o dos líneas de texto sueltas dicen de qué es lo que viene detrás.
        let is_note = block
            .iter()
            .all(|row| row.filled() == 1 && row.texts().count() == 1);
        if head.is_none() && is_note && block.len() <= 3 {
            notes.extend(block);
            continue;
        }
        let mut table = Table {
            name: match tables.len() {
                0 => name.to_string(),
                before => format!("{name} {}", before + 1),
            },
            ..Table::default()
        };
        for text in std::mem::take(&mut notes).iter().flat_map(Row::texts) {
            add_line(&mut table.title, text);
        }
        fill(&mut table, block, head);
        tables.push(table);
    }
    match tables.last_mut() {
        Some(last) => {
            for text in notes.iter().flat_map(Row::texts) {
                add_line(&mut last.title, text);
            }
        }
        // No hay más que eso: es lo que dice la hoja.
        None if !notes.is_empty() => {
            let mut table = Table {
                name: name.to_string(),
                ..Table::default()
            };
            fill(&mut table, notes, None);
            tables.push(table);
        }
        None => {}
    }
    for table in &mut tables {
        finish(table, hint);
    }
    tables
}

fn add_line(out: &mut String, text: &str) {
    if out.chars().count() + text.chars().count() < MAX_TITLE && !text.is_empty() {
        if !out.is_empty() {
            out.push_str(" · ");
        }
        out.push_str(text);
    }
}

/// Parte las filas por las líneas en blanco.
fn blocks(rows: Vec<Row>) -> Vec<Vec<Row>> {
    let mut blocks: Vec<Vec<Row>> = Vec::new();
    for row in rows.into_iter().filter(|row| row.filled() > 0) {
        let follows = blocks.last().and_then(|block| block.last());
        let is_next = follows.is_some_and(|last| row.number <= last.number + 1);
        match blocks.last_mut() {
            Some(block) if is_next => block.push(row),
            _ => blocks.push(vec![row]),
        }
    }
    blocks
}

fn median(mut values: Vec<usize>) -> usize {
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}

/// Dónde está el encabezado: la primera fila de textos distintos, tan ancha como la tabla, con datos
/// debajo.
fn head_of(block: &[Row]) -> Option<usize> {
    let last = block.len().checked_sub(1)?;
    (0..last.min(LOOK_FOR_HEAD)).find(|&at| {
        let row = &block[at];
        let below = &block[at + 1..block.len().min(at + 1 + LOOK_BELOW)];
        let usual = median(below.iter().map(Row::filled).collect());
        let wide = row.filled() * 10 >= usual * 6 && (row.filled() > 1 || usual <= 1);
        // Un año también puede ser el nombre de una columna.
        let is_name = |cell: &Cell| match cell {
            Cell::Empty => true,
            Cell::Number(year) => (1900.0..2101.0).contains(year) && year.fract() == 0.0,
            Cell::Text(text) => text.chars().count() <= 120 && !is_date(text),
        };
        let words: Vec<&str> = row.texts().filter(|text| !text.is_empty()).collect();
        let has_words = words
            .iter()
            .any(|text| text.chars().any(char::is_alphabetic));
        if !wide || !has_words || !row.cells.iter().all(is_name) {
            return false;
        }
        // Un nombre de columna no vuelve a salir debajo de sí mismo.
        let again = below.iter().any(|other| {
            let same = |(at, cell): (usize, &Cell)| {
                matches!(cell, Cell::Text(text) if !text.trim().is_empty())
                    && other.cells.get(at) == Some(cell)
            };
            row.cells.iter().enumerate().any(same)
        });
        !again
    })
}

fn fill(table: &mut Table, block: Vec<Row>, head: Option<usize>) {
    let width = block.iter().map(|row| row.cells.len()).max().unwrap_or(0);
    let width = width.min(MAX_COLUMNS);
    let mut names = vec![String::new(); width];
    let mut above: Vec<String> = Vec::new();
    let mut rest = block;
    if let Some(head) = head {
        let data = rest.split_off(head + 1);
        let before = std::mem::replace(&mut rest, data);
        for (at, row) in before.iter().enumerate() {
            let text = |cell: &Cell| {
                cell.to_string()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let texts: Vec<String> = row.cells.iter().take(width).map(text).collect();
            if at == head {
                for (name, text) in names.iter_mut().zip(texts) {
                    *name = text;
                }
            } else {
                for text in &texts {
                    add_line(&mut table.title, text);
                }
                above = texts;
            }
        }
        group(&mut names, &above);
    }
    table.columns = names
        .into_iter()
        .map(|title| Column {
            title,
            kind: ColumnKind::Text,
        })
        .collect();
    push(table, rest);
}

/// Dos filas de encabezado: «2025» encima de «T1, T2…». Con un nombre repetido se le pone delante el
/// de arriba, que vale hasta el siguiente.
fn group(names: &mut [String], above: &[String]) {
    let repeated = names
        .iter()
        .enumerate()
        .any(|(at, name)| !name.is_empty() && names.iter().skip(at + 1).any(|other| other == name));
    if !repeated || above.iter().filter(|text| !text.is_empty()).count() < 2 {
        return;
    }
    let mut now = "";
    for (at, name) in names.iter_mut().enumerate() {
        if let Some(text) = above.get(at).filter(|text| !text.is_empty()) {
            now = text;
        }
        if !now.is_empty() && !name.is_empty() {
            *name = format!("{now} {name}");
        }
    }
}

fn push(table: &mut Table, rows: Vec<Row>) {
    let width = table.columns.len();
    for row in rows {
        let mut cells = row.cells;
        cells.resize(width, Cell::Empty);
        table.rows.push(cells);
        table.numbers.push(row.number);
    }
}

/// Entiende las cifras de cada columna, aparta los totales y quita las columnas vacías.
fn finish(table: &mut Table, hint: Option<Style>) {
    take_totals(table);
    let width = table.columns.len();
    for at in 0..width {
        let mut column: Vec<&mut Cell> = table
            .rows
            .iter_mut()
            .filter_map(|row| row.get_mut(at))
            .collect();
        let mark = understand(&mut column, hint).and_then(|found| found.mark);
        let title = &mut table.columns[at].title;
        if let Some(mark) = mark.filter(|mark| !title.contains(*mark) && !title.is_empty()) {
            title.push_str(&format!(" ({mark})"));
        }
    }
    take_last_sum(table);
    let is_used = |at: usize| table.rows.iter().any(|row| !row[at].is_empty());
    let used: Vec<bool> = (0..width).map(is_used).collect();
    // Sin nombre, la letra que tiene en Excel.
    for (at, column) in table.columns.iter_mut().enumerate() {
        if used[at] && column.title.is_empty() {
            column.title = letters(at);
        }
    }
    // Una columna con nombre y sin datos dice algo: que está vacía.
    let kept: Vec<bool> = (0..width)
        .map(|at| used[at] || !table.columns[at].title.is_empty())
        .collect();
    let keep = |cells: &mut Vec<Cell>| {
        let mut at = 0;
        cells.retain(|_| {
            at += 1;
            kept.get(at - 1).copied().unwrap_or(false)
        });
    };
    let all = table.rows.iter_mut().chain(&mut table.totals);
    all.for_each(keep);
    let mut at = 0;
    table.columns.retain(|_| {
        at += 1;
        kept[at - 1]
    });
    for at in 0..table.columns.len() {
        table.columns[at].kind = kind_of(table.rows.iter().map(|row| &row[at]));
    }
}

/// A, B… Z, AA, AB.
fn letters(at: usize) -> String {
    let own = char::from(b'A' + (at % 26) as u8);
    match at / 26 {
        0 => own.to_string(),
        before => letters(before - 1) + &own.to_string(),
    }
}

fn kind_of<'a>(cells: impl Iterator<Item = &'a Cell>) -> ColumnKind {
    let (mut whole, mut decimal, mut dates, mut texts) = (0, 0, 0, 0);
    for cell in cells {
        match cell {
            Cell::Empty => {}
            Cell::Number(number) if number.fract() == 0.0 && number.abs() < 9e15 => whole += 1,
            Cell::Number(_) => decimal += 1,
            Cell::Text(text) if is_date(text) => dates += 1,
            Cell::Text(_) => texts += 1,
        }
    }
    match (whole, decimal, dates, texts) {
        (1.., 0, 0, 0) => ColumnKind::Integer,
        (_, 1.., 0, 0) => ColumnKind::Decimal,
        (0, 0, 1.., 0) => ColumnKind::Date,
        _ => ColumnKind::Text,
    }
}

/// ¿Dice que es un total?
fn is_total(row: &[Cell]) -> bool {
    let first = row.iter().find_map(|cell| match cell {
        Cell::Text(text) if !text.trim().is_empty() => Some(text.trim().to_lowercase()),
        _ => None,
    });
    let first = first.unwrap_or_default();
    let word = first
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    let says = matches!(
        word,
        "total" | "totales" | "totals" | "subtotal" | "suma" | "sumas" | "sum"
    ) || first.starts_with("grand total");
    says && row.iter().any(|cell| match cell {
        Cell::Number(_) => true,
        Cell::Text(text) => text.chars().any(|c| c.is_ascii_digit()),
        Cell::Empty => false,
    })
}

/// Aparta las filas de totales. Si son muchas no lo son: hay quien vende «Total Care».
fn take_totals(table: &mut Table) {
    let marked = table.rows.iter().filter(|row| is_total(row)).count();
    if marked > 0 && marked * 4 <= table.rows.len() {
        let mut numbers = std::mem::take(&mut table.numbers).into_iter();
        let (mut rows, mut kept) = (Vec::new(), Vec::new());
        for row in std::mem::take(&mut table.rows) {
            let number = numbers.next().unwrap_or(0);
            if is_total(&row) {
                table.totals.push(row);
            } else {
                rows.push(row);
                kept.push(number);
            }
        }
        (table.rows, table.numbers) = (rows, kept);
    }
}

/// La última fila, si no dice nada pero es la suma de lo de arriba.
fn take_last_sum(table: &mut Table) {
    if let Some((last, above)) = table.rows.split_last()
        && above.len() > 2
        && is_sum_of(last, above)
    {
        table.totals.extend(table.rows.pop());
        table.numbers.pop();
    }
}

fn is_sum_of(last: &[Cell], above: &[Vec<Cell>]) -> bool {
    let filled = |row: &[Cell]| row.iter().filter(|cell| !cell.is_empty()).count();
    let usual = median(above.iter().map(|row| filled(row)).collect());
    let mut sums = 0;
    for (at, cell) in last.iter().enumerate() {
        let value = match cell {
            Cell::Empty => continue,
            Cell::Number(value) => *value,
            Cell::Text(_) => return false,
        };
        let sum: f64 = above
            .iter()
            .filter_map(|row| match row.get(at) {
                Some(Cell::Number(number)) => Some(*number),
                _ => None,
            })
            .sum();
        if value == 0.0 || (sum - value).abs() > 0.011_f64.max(value.abs() * 1e-9) {
            return false;
        }
        sums += 1;
    }
    sums > 0 && filled(last) < usual
}
