//! Las cuentas de una tabla, hechas por SQLite y no por el modelo.
//!
//! Medido el 2026-12-27 con un Excel de 1.200 filas: leyendo la tabla, gpt-oss y Ornith no acertaban
//! ninguna de tres cuentas; pidiéndolas así, las diez. La orden la escribe un modelo, quizá porque se
//! lo ha pedido un archivo: por eso corre también en el proceso encerrado ([`super::helper`]), sobre
//! una copia en memoria que se tira al acabar.

use std::collections::HashSet;

use rusqlite::functions::FunctionFlags;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, params_from_iter};
use serde::{Deserialize, Serialize};

use super::plain::{plain, plain_letter};
use super::{Cell, ColumnKind, Document, Table};

/// Filas que se le devuelven. Con más, que pida menos.
const MAX_ROWS: usize = 40;
/// Y las que se cuentan, para decirle cuántas había.
const MAX_COUNTED: usize = 200_000;
/// Letras de una celda.
const MAX_CELL: usize = 300;
/// Una columna con tan pocos valores distintos se enseña entera.
const FEW_VALUES: usize = 12;
const MAX_VALUE: usize = 40;

/// La columna que dice en qué fila del archivo está cada cosa.
const ROW: &str = "fila";

/// Una tabla con los nombres con los que se pide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Sheet {
    pub name: String,
    pub columns: Vec<String>,
    pub table: Table,
}

/// Lo que da una consulta.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Answer {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// Todas las que hay, aunque no se den todas.
    pub total: usize,
}

/// Palabras que SQLite no deja usar como nombre sin comillas.
const RESERVED: [&str; 62] = [
    "add",
    "all",
    "alter",
    "and",
    "as",
    "autoincrement",
    "between",
    "case",
    "check",
    "collate",
    "commit",
    "constraint",
    "create",
    "cross",
    "default",
    "deferrable",
    "delete",
    "distinct",
    "drop",
    "else",
    "escape",
    "except",
    "exists",
    "foreign",
    "from",
    "full",
    "group",
    "having",
    "in",
    "index",
    "inner",
    "insert",
    "intersect",
    "into",
    "is",
    "isnull",
    "join",
    "left",
    "limit",
    "natural",
    "not",
    "notnull",
    "null",
    "on",
    "or",
    "order",
    "outer",
    "primary",
    "references",
    "returning",
    "right",
    "select",
    "set",
    "table",
    "then",
    "to",
    "transaction",
    "union",
    "unique",
    "update",
    "values",
    "where",
];

/// Un nombre que se puede escribir en una orden sin comillas: «Importe total (€)» es `Importe_total`.
fn simple(text: &str, otherwise: &str) -> String {
    let mut name = String::new();
    for letter in text.chars() {
        if letter.is_alphanumeric() {
            name.push(letter);
        } else if !name.is_empty() && !name.ends_with('_') {
            name.push('_');
        }
    }
    let name: String = name.trim_end_matches('_').chars().take(48).collect();
    let name = name.trim_end_matches('_');
    if name.is_empty() {
        return otherwise.to_string();
    }
    let is_reserved = RESERVED.contains(&name.to_lowercase().as_str());
    if is_reserved || name.starts_with(|c: char| c.is_numeric()) {
        return format!("_{name}");
    }
    name.to_string()
}

/// SQLite no distingue mayúsculas en los nombres: «Zona» y «ZONA» serían la misma.
fn unique(name: String, taken: &mut HashSet<String>) -> String {
    let mut own = name.clone();
    let mut next = 2;
    while !taken.insert(own.to_lowercase()) {
        own = format!("{name}_{next}");
        next += 1;
    }
    own
}

/// Los nombres que ponen los programas cuando nadie ha puesto uno.
fn is_nameless(sheet: &str) -> bool {
    let sheet = plain(sheet);
    let sheet = sheet.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    matches!(
        sheet,
        "hoja" | "sheet" | "feuil" | "tabelle" | "foglio" | "folha" | "planilha" | ""
    )
}

/// Las tablas de varios documentos, cada una con su nombre.
pub(super) fn sheets<'a>(documents: impl Iterator<Item = &'a Document>) -> Vec<Sheet> {
    let mut taken = HashSet::new();
    let mut sheets = Vec::new();
    for document in documents {
        let file = document.name.rsplit('/').next().unwrap_or(&document.name);
        let file = file.rsplit_once('.').map_or(file, |(name, _)| name);
        for table in &document.tables {
            let name = if is_nameless(&table.name) {
                file
            } else {
                &table.name
            };
            let mut own = HashSet::from([ROW.to_string()]);
            let columns = table
                .columns
                .iter()
                .map(|column| unique(simple(&column.title, "columna"), &mut own));
            sheets.push(Sheet {
                name: unique(simple(name, "tabla"), &mut taken),
                columns: columns.collect(),
                table: table.clone(),
            });
        }
    }
    sheets
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Un número, sin las cifras que solo son ruido.
pub(super) fn written(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        return format!("{number:.0}");
    }
    number.to_string()
}

fn short(text: &str) -> String {
    let flat = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "/");
    if flat.chars().count() <= MAX_CELL {
        return flat;
    }
    let start: String = flat.chars().take(MAX_CELL).collect();
    format!("{start}…")
}

fn cell_text(cell: &Cell) -> String {
    match cell {
        Cell::Empty => String::new(),
        Cell::Number(number) => written(*number),
        Cell::Text(text) => short(text),
    }
}

fn line(cells: &[String]) -> String {
    format!("| {} |", cells.join(" | "))
}

/// Unas filas como las lee mejor un modelo.
fn grid(columns: &[String], rows: impl Iterator<Item = Vec<String>>) -> String {
    let mut out = line(columns);
    for row in rows {
        out.push('\n');
        out.push_str(&line(&row));
    }
    out
}

impl Sheet {
    /// Los valores distintos de una columna, si son pocos y cortos.
    fn values(&self, at: usize) -> Option<Vec<&str>> {
        let mut seen: Vec<&str> = Vec::new();
        for row in &self.table.rows {
            match row.get(at) {
                Some(Cell::Text(text)) if !seen.contains(&text.as_str()) => {
                    if seen.len() == FEW_VALUES || text.chars().count() > MAX_VALUE {
                        return None;
                    }
                    seen.push(text);
                }
                _ => {}
            }
        }
        seen.sort_unstable();
        (!seen.is_empty() && seen.len() < self.table.rows.len()).then_some(seen)
    }

    /// Cómo es cada columna.
    fn describe_columns(&self) -> String {
        let columns = self.columns.iter().zip(&self.table.columns).enumerate();
        let mut all = vec![format!("{ROW} (en qué fila del archivo está)")];
        for (at, (name, column)) in columns {
            let kind = match column.kind {
                ColumnKind::Integer => "entero".to_string(),
                ColumnKind::Decimal => "número".to_string(),
                ColumnKind::Date => "fecha, texto AAAA-MM-DD".to_string(),
                ColumnKind::Text => match self.values(at) {
                    Some(values) => format!("texto: {}", values.join(", ")),
                    None => "texto".to_string(),
                },
            };
            // El nombre de verdad, si se ha tenido que cambiar.
            let title = if column.title == *name {
                String::new()
            } else {
                format!("«{}», ", short(&column.title))
            };
            let blanks = self.table.rows.iter().any(|row| row[at].is_empty());
            let blanks = if blanks { ", puede faltar (NULL)" } else { "" };
            all.push(format!("{name} ({title}{kind}{blanks})"));
        }
        all.join("; ")
    }

    fn rows(&self) -> impl Iterator<Item = Vec<String>> + '_ {
        let numbers = self.table.numbers.iter().map(u32::to_string);
        let rows = self.table.rows.iter().zip(numbers);
        rows.map(|(row, number)| {
            let cells = row.iter().map(cell_text);
            [number].into_iter().chain(cells).collect()
        })
    }

    /// Las primeras filas que caben en `most` letras, con los nombres de las columnas.
    fn fitting(&self, most: usize) -> usize {
        let mut left = most.saturating_sub(line(&self.names()).chars().count());
        let mut fit = 0;
        for row in self.rows() {
            let long = line(&row).chars().count() + 1;
            if long > left {
                break;
            }
            left -= long;
            fit += 1;
        }
        fit
    }

    fn names(&self) -> Vec<String> {
        [ROW.to_string()]
            .into_iter()
            .chain(self.columns.clone())
            .collect()
    }

    /// Lo que se le cuenta de la tabla, con unas `most` letras de filas. Quien puede hacerle
    /// preguntas solo ve entera una pequeña; quien no puede, todas las filas que le quepan.
    pub(super) fn describe(&self, most: usize, can_ask: bool) -> String {
        const FIRST: usize = 3;
        const FEW: usize = 60;
        let table = &self.table;
        let mut out = format!("Tabla {} ({} filas)", self.name, table.rows.len());
        if !table.title.is_empty() {
            out.push_str(&format!(", con este título: «{}»", short(&table.title)));
        }
        out.push_str(&format!(".\nColumnas: {}.\n", self.describe_columns()));
        let count = table.rows.len();
        let fit = if can_ask && count > FEW {
            0
        } else {
            self.fitting(most)
        };
        let (head, shown, end) = match (fit == count, can_ask) {
            (true, _) => ("Entera".to_string(), count, ""),
            (false, true) => ("Las primeras filas".to_string(), FIRST, ""),
            (false, false) => {
                let shown = fit.max(FIRST);
                (
                    format!("Las primeras {shown} filas"),
                    shown,
                    "(Aquí se corta: no cabe más.)\n",
                )
            }
        };
        let rows = grid(&self.names(), self.rows().take(shown));
        out.push_str(&format!("{head}:\n{rows}\n{end}"));
        if !table.totals.is_empty() {
            out.push_str("Filas de totales del archivo, que no están en la tabla:\n");
            for row in table.totals.iter().take(20) {
                let cells: Vec<String> = row.iter().map(cell_text).collect();
                out.push_str(&format!("| {} |\n", cells.join(" | ")));
            }
        }
        out
    }

    /// Decimales de los números de la tabla: los de una cuenta con ellos no son más exactos.
    fn decimals(&self) -> usize {
        let cells = self.table.rows.iter().take(2_000).flatten();
        let decimals = cells.map(|cell| match cell {
            Cell::Number(number) if number.fract() != 0.0 => {
                let text = number.to_string();
                text.split_once('.').map_or(0, |(_, after)| after.len())
            }
            _ => 0,
        });
        decimals.max().unwrap_or(0).min(6)
    }
}

/// Como lo compara SQLite, pero sin distinguir tildes ni mayúsculas.
fn is_like(pattern: &[char], text: &[char]) -> bool {
    // Hasta dónde se había llegado al último `%`, para volver a probar desde ahí.
    let (mut at, mut on, mut back) = (0, 0, None);
    while on < text.len() {
        match pattern.get(at) {
            Some('%') => {
                back = Some((at + 1, on));
                at += 1;
            }
            Some(letter) if *letter == '_' || *letter == text[on] => {
                at += 1;
                on += 1;
            }
            _ => match back {
                Some((after, from)) => {
                    back = Some((after, from + 1));
                    (at, on) = (after, from + 1);
                }
                None => return false,
            },
        }
    }
    pattern[at..].iter().all(|letter| *letter == '%')
}

fn folded(value: ValueRef<'_>) -> Option<Vec<char>> {
    let text = match value {
        ValueRef::Null => return None,
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => number.to_string(),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => String::from_utf8_lossy(bytes).into(),
    };
    Some(text.chars().map(plain_letter).collect())
}

fn loaded(sheets: &[Sheet]) -> rusqlite::Result<Connection> {
    let conn = Connection::open_in_memory()?;
    // `LIKE` sin tildes: el usuario pregunta por «inigo» y en la tabla pone «Íñigo».
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    conn.create_scalar_function("like", 2, flags, |values| {
        let (pattern, text) = (folded(values.get_raw(0)), folded(values.get_raw(1)));
        Ok(pattern
            .zip(text)
            .map(|(pattern, text)| is_like(&pattern, &text)))
    })?;
    let tx = conn.unchecked_transaction()?;
    for sheet in sheets {
        let columns: Vec<String> = sheet
            .columns
            .iter()
            .zip(&sheet.table.columns)
            .map(|(name, column)| {
                // Sin tipo en las de texto: si hay números mezclados, siguen siéndolo.
                let kind = match column.kind {
                    ColumnKind::Integer => " INTEGER",
                    ColumnKind::Decimal => " REAL",
                    ColumnKind::Date => " TEXT",
                    ColumnKind::Text => "",
                };
                format!("{}{kind}", quoted(name))
            })
            .collect();
        let name = quoted(&sheet.name);
        let columns = [format!("{ROW} INTEGER")].into_iter().chain(columns);
        let columns = columns.collect::<Vec<_>>().join(", ");
        tx.execute_batch(&format!("CREATE TABLE {name} ({columns})"))?;
        let marks = vec!["?"; sheet.columns.len() + 1].join(", ");
        let mut insert = tx.prepare(&format!("INSERT INTO {name} VALUES ({marks})"))?;
        for (row, number) in sheet.table.rows.iter().zip(&sheet.table.numbers) {
            let cells = row.iter().map(|cell| match cell {
                Cell::Empty => Value::Null,
                Cell::Number(number) if number.fract() == 0.0 && number.abs() < 9e15 => {
                    Value::Integer(*number as i64)
                }
                Cell::Number(number) => Value::Real(*number),
                Cell::Text(text) => Value::Text(text.clone()),
            });
            insert.execute(params_from_iter(
                [Value::Integer(i64::from(*number))]
                    .into_iter()
                    .chain(cells),
            ))?;
        }
    }
    tx.commit()?;
    conn.pragma_update(None, "query_only", "ON")?;
    Ok(conn)
}

/// Lo que se redondea un resultado: a los decimales de la tabla, dos como poco. Un tanto por uno
/// necesita más.
fn rounded(number: f64, decimals: usize) -> f64 {
    let decimals = if number.abs() < 1.0 {
        decimals.max(4)
    } else {
        decimals.max(2)
    };
    format!("{number:.decimals$}").parse().unwrap_or(number)
}

/// Hace la consulta. Si está mal, lo que dice SQLite, para que el modelo la corrija.
pub(super) fn ask(sheets: &[Sheet], sql: &str) -> Result<Answer, String> {
    let said = |error: rusqlite::Error| match error {
        rusqlite::Error::SqlInputError { msg, .. } => msg,
        rusqlite::Error::SqliteFailure(_, Some(why)) => why,
        other => other.to_string(),
    };
    let sql = sql.trim().trim_end_matches(';').trim();
    let first = sql
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    if !matches!(first.to_lowercase().as_str(), "select" | "with" | "values") {
        return Err("solo se admite una orden SELECT.".to_string());
    }
    let conn = loaded(sheets).map_err(said)?;
    let mut query = conn.prepare(sql).map_err(said)?;
    if !query.readonly() {
        return Err("solo se admite una orden SELECT.".to_string());
    }
    let decimals = sheets.iter().map(Sheet::decimals).max().unwrap_or(2);
    let mut answer = Answer {
        columns: query.column_names().map(str::to_string).collect(),
        ..Answer::default()
    };
    let mut rows = query.query([]).map_err(said)?;
    while let Some(row) = rows.next().map_err(said)? {
        answer.total += 1;
        if answer.total > MAX_COUNTED {
            break;
        }
        if answer.rows.len() == MAX_ROWS {
            continue;
        }
        let cells = (0..answer.columns.len()).map(|at| match row.get_ref(at) {
            Ok(ValueRef::Integer(number)) => Cell::Number(number as f64),
            Ok(ValueRef::Real(number)) => Cell::Number(rounded(number, decimals)),
            Ok(ValueRef::Text(text)) => Cell::Text(short(&String::from_utf8_lossy(text))),
            _ => Cell::Empty,
        });
        answer.rows.push(cells.collect());
    }
    Ok(answer)
}

/// Lo que lee el modelo de una consulta.
pub(super) fn told(answer: &Answer, sheets: &[Sheet], sql: &str) -> String {
    let is_blank = answer.rows.iter().flatten().all(Cell::is_empty);
    if answer.rows.is_empty() || (is_blank && answer.rows.len() == 1) {
        return format!("Sin resultados.{}", hints(sheets, sql));
    }
    let rows = answer
        .rows
        .iter()
        .map(|row| row.iter().map(cell_text).collect());
    let mut out = grid(&answer.columns, rows);
    if answer.total > answer.rows.len() {
        let count = match answer.total {
            MAX_COUNTED.. => format!("más de {MAX_COUNTED}"),
            total => total.to_string(),
        };
        out.push_str(&format!(
            "\n(se enseñan {} filas de {count}; si necesitas un total, pídelo con la herramienta)",
            answer.rows.len()
        ));
    }
    out
}

/// Con qué valores se puede buscar: lo normal, si no sale nada, es haberlo escrito de otra manera.
fn hints(sheets: &[Sheet], sql: &str) -> String {
    let asked = plain(sql);
    let mut out = String::new();
    for sheet in sheets
        .iter()
        .filter(|sheet| asked.contains(&plain(&sheet.name)))
    {
        for (at, name) in sheet.columns.iter().enumerate() {
            if asked.contains(&plain(name))
                && let Some(values) = sheet.values(at)
            {
                out.push_str(&format!(" En {name} hay: {}.", values.join(", ")));
            }
        }
    }
    out
}

/// Un error, con lo que le hace falta para corregirlo.
pub(super) fn wrong(why: &str, sheets: &[Sheet]) -> String {
    let mut out = format!("Error: {}", why.trim_end_matches('.'));
    for sheet in sheets.iter().take(8) {
        out.push_str(&format!(
            ". Tabla {}: {ROW}, {}",
            sheet.name,
            sheet.columns.join(", ")
        ));
    }
    out.push('.');
    out
}

#[cfg(test)]
mod tests;
