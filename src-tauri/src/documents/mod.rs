//! Leer archivos de trabajo (T13): PDF, Word, Excel, PowerPoint, OpenDocument, CSV y ZIP.
//!
//! Un documento puede venir de cualquiera, y abrirlo es entender un formato complicado. Por eso lo
//! abre **otro proceso** ([`helper`]), encerrado en un contenedor de Windows sin Internet ni
//! carpetas y con topes de memoria y de tiempo ([`client`]). Si un archivo lo tumba, ForJalAI sigue:
//! en la versión final un fallo cierra el programa entero (`panic = "abort"`).
//!
//! De cada archivo se queda **lo que se ha leído** ([`Reading`]), nunca el archivo. Las macros no
//! se ejecutan y los enlaces no se abren: solo se saca el texto y las celdas.

use serde::{Deserialize, Serialize};

#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

pub(crate) mod client;
pub(crate) mod helper;
pub(crate) mod library;
pub(crate) mod picture;
mod plain;
pub(crate) mod read;
mod search;
pub(crate) mod shelf;
mod tables;
pub(crate) mod tools;
pub(crate) mod turn;

/// Lo que puede pesar un archivo.
pub(crate) const MAX_FILE_BYTES: usize = 100 * 1024 * 1024;
/// Páginas de un documento. Lo que pase de aquí no se lee, y se dice.
pub(crate) const MAX_PAGES: usize = 2_000;
/// Texto de un archivo, con todo lo que lleve dentro.
pub(crate) const MAX_TEXT_BYTES: usize = 24 * 1024 * 1024;
/// Celdas con algo escrito, también entre todas sus hojas.
pub(crate) const MAX_CELLS: usize = 3_000_000;
/// Columnas de una tabla: SQLite admite 2.000, y ningún modelo entiende tantas.
pub(crate) const MAX_COLUMNS: usize = 200;

/// Lo que se ha leído de un archivo. Un `.zip` da varios documentos.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Reading {
    pub documents: Vec<Document>,
    /// Lo que iba dentro de un `.zip` y no se ha leído.
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Document {
    /// Su nombre, o su ruta dentro del `.zip`.
    pub name: String,
    pub format: Format,
    pub unit: Unit,
    /// El texto, por páginas, diapositivas o trozos.
    pub parts: Vec<String>,
    /// En un archivo de texto, la línea en la que empieza cada trozo.
    pub lines: Vec<u32>,
    pub tables: Vec<Table>,
    /// Páginas leídas de una imagen: puede haber fallado alguna palabra.
    pub scanned: u32,
    /// Páginas en las que hay una imagen que no se ha podido leer.
    pub unread: u32,
    /// Era demasiado largo y falta el final.
    pub cut: bool,
}

impl Document {
    pub(crate) fn new(format: Format, unit: Unit) -> Self {
        Self {
            name: String::new(),
            format,
            unit,
            parts: Vec::new(),
            lines: Vec::new(),
            tables: Vec::new(),
            scanned: 0,
            unread: 0,
            cut: false,
        }
    }

    /// Cuánto hay escrito, para saber si le cabe a un modelo.
    pub(crate) fn letters(&self) -> usize {
        let parts = self.parts.iter().map(|part| part.chars().count());
        let rows = self.tables.iter().flat_map(|table| &table.rows);
        // Cada celda lleva su separación.
        let rows = rows.map(|row| {
            2 + row
                .iter()
                .map(|cell| cell.to_string().chars().count() + 3)
                .sum::<usize>()
        });
        parts.chain(rows).sum()
    }

    /// No hay ni una letra ni una celda.
    pub(crate) fn is_empty(&self) -> bool {
        self.tables.iter().all(|table| table.rows.is_empty())
            && self.parts.iter().all(|part| part.trim().is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Format {
    Pdf,
    Word,
    Sheet,
    Slides,
    Text,
}

/// En qué se divide un documento, para poder decir dónde está algo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Unit {
    Page,
    Slide,
    /// Un Word sin páginas apuntadas, o un texto: trozos parecidos.
    Part,
}

impl Unit {
    /// Como viaja a la interfaz.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Slide => "slide",
            Self::Part => "part",
        }
    }
}

/// Una hoja de cálculo, o un `.csv`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Table {
    /// El de la hoja.
    pub name: String,
    /// Lo que hay escrito encima de la tabla.
    pub title: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
    /// El número de cada fila en el archivo, para poder decir dónde está.
    pub numbers: Vec<u32>,
    /// Las filas de totales, aparte: dentro de la tabla se sumarían dos veces.
    pub totals: Vec<Vec<Cell>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Column {
    /// Como está escrito en el archivo; vacío si la tabla no tiene encabezados.
    pub title: String,
    pub kind: ColumnKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ColumnKind {
    Integer,
    Decimal,
    /// Texto `AAAA-MM-DD`, con la hora detrás si la hay.
    Date,
    Text,
}

/// Lo que hay en una celda. En JSON, `null`, un número o un texto.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Cell {
    #[default]
    Empty,
    Number(f64),
    Text(String),
}

impl Cell {
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }
}

impl std::fmt::Display for Cell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => Ok(()),
            Self::Number(number) => write!(f, "{number}"),
            Self::Text(text) => f.write_str(text),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Skipped {
    pub name: String,
    pub why: Problem,
}

/// Por qué no se ha podido leer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Problem {
    /// No es de los que se saben leer.
    Unknown,
    Password,
    /// De Word 95 o anterior.
    TooOld,
    Damaged,
    /// Se ha leído, y dentro no hay ni texto ni tablas.
    Empty,
    /// Es una imagen, y este Windows no tiene con qué leerla.
    NoReader,
    TooBig,
    /// Un `.zip` dentro de otro.
    Nested,
    /// Una imagen dentro de un `.zip`: se ve adjuntándola aparte.
    Picture,
    TooSlow,
    Stopped,
    /// No se ha podido arrancar el lector.
    NotStarted,
}

impl Problem {
    /// Cómo se le cuenta al usuario.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Unknown => "attachment.problem.unknown",
            Self::Password => "attachment.problem.password",
            Self::TooOld => "attachment.problem.tooOld",
            Self::Damaged => "attachment.problem.damaged",
            Self::Empty => "attachment.problem.empty",
            Self::NoReader => "attachment.problem.noReader",
            Self::TooBig => "attachment.problem.tooBig",
            Self::Nested => "attachment.problem.nested",
            Self::Picture => "attachment.problem.picture",
            Self::TooSlow => "attachment.problem.tooSlow",
            Self::Stopped => "attachment.problem.stopped",
            Self::NotStarted => "attachment.problem.notStarted",
        }
    }
}

#[cfg(test)]
const fn named(code: &'static str) -> UiCode {
    UiCode::new(code, &[("name", ParamKind::Text)])
}

/// Códigos de este módulo ([`crate::ui_text`]).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    named("attachment.problem.unknown"),
    named("attachment.problem.password"),
    named("attachment.problem.tooOld"),
    named("attachment.problem.damaged"),
    named("attachment.problem.empty"),
    named("attachment.problem.noReader"),
    named("attachment.problem.tooBig"),
    named("attachment.problem.nested"),
    named("attachment.problem.picture"),
    named("attachment.problem.tooSlow"),
    named("attachment.problem.stopped"),
    named("attachment.problem.notStarted"),
    named("attachment.problem.notSaved"),
];
