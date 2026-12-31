//! Los documentos que hay en un proyecto de Programar, como texto (T13): así el modelo busca y lee en
//! un PDF o en un Excel con las mismas herramientas con las que mira el código.
//!
//! Abrir uno cuesta centésimas, pero si está escaneado son segundos. Lo leído se queda a mano por lo
//! que lleva dentro el archivo: mientras no cambie, no se abre otra vez.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sha2::{Digest as _, Sha256};

use super::client::Reader;
use super::tools::place;
use super::{Format, Problem, Reading, Table};

/// Los que se tienen a mano, y lo que ocupan entre todos.
const MAX_KEPT: usize = 200;
const MAX_KEPT_BYTES: usize = 64 * 1024 * 1024;

/// Cómo acaban los que se leen así. Un `.csv` es texto y ya se lee tal cual; un `.zip` se abre como
/// proyecto.
const ENDINGS: [&str; 27] = [
    "pdf", "doc", "docx", "docm", "dot", "dotx", "dotm", "odt", "rtf", "xls", "xlsx", "xlsm",
    "xlsb", "xlt", "xltx", "xltm", "ods", "ppt", "pptx", "pptm", "pps", "ppsx", "ppsm", "pot",
    "potx", "potm", "odp",
];

pub(crate) fn is_document(name: &str) -> bool {
    let ending = name
        .rsplit_once('.')
        .map(|(_, ending)| ending.to_lowercase());
    ending.is_some_and(|ending| ENDINGS.contains(&ending.as_str()))
}

/// Un documento escrito como un archivo de texto.
#[derive(Debug, PartialEq)]
pub(crate) struct Written {
    pub text: String,
    /// Se llama como un documento, pero es un texto sin más.
    pub is_plain: bool,
    /// En qué línea, desde 0, empieza cada página, y cómo se llama.
    places: Vec<(usize, String)>,
    lines: usize,
}

impl Written {
    fn of(reading: &Reading) -> Self {
        let mut own = Self {
            text: String::new(),
            is_plain: matches!(&reading.documents[..], [only] if only.format == Format::Text),
            places: Vec::new(),
            lines: 0,
        };
        let several = reading.documents.len() > 1;
        for document in &reading.documents {
            if several {
                own.mark(&document.name);
            }
            for (at, part) in document.parts.iter().enumerate() {
                if document.parts.len() > 1 {
                    own.mark(&place(document, at));
                }
                own.add(part.trim_end());
            }
            for table in &document.tables {
                own.table(table);
            }
        }
        own
    }

    fn add(&mut self, text: &str) {
        self.text.push_str(text);
        self.text.push('\n');
        self.lines += text.matches('\n').count() + 1;
    }

    /// Un cartel en su propia línea.
    fn mark(&mut self, name: &str) {
        self.places.push((self.lines, name.to_string()));
        self.add(&format!("[{name}]"));
    }

    fn table(&mut self, table: &Table) {
        let title = match table.title.as_str() {
            "" => String::new(),
            title => format!(": {title}"),
        };
        self.mark(&format!("hoja {}{title}", table.name));
        let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
        self.add(&line(
            table
                .columns
                .iter()
                .map(|column| column.title.clone())
                .collect(),
        ));
        for row in table.rows.iter().chain(&table.totals) {
            self.add(&line(row.iter().map(ToString::to_string).collect()));
        }
    }

    /// En qué página está una línea, desde 0.
    pub(crate) fn place(&self, line: usize) -> Option<&str> {
        let after = self.places.partition_point(|(start, _)| *start <= line);
        Some(self.places.get(after.checked_sub(1)?)?.1.as_str())
    }
}

type Known = Result<Arc<Written>, Problem>;

pub(crate) struct Library {
    reader: Reader,
    /// Por la huella de lo que lleva dentro el archivo; lo último, al final.
    kept: Mutex<Vec<([u8; 32], Known)>>,
}

impl Library {
    pub(crate) fn new(reader: Reader) -> Self {
        Self {
            reader,
            kept: Mutex::default(),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Vec<([u8; 32], Known)>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lo que hay escrito en un documento.
    pub(crate) fn written(&self, name: &str, bytes: &[u8], cancel: &AtomicBool) -> Known {
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let known = self.kept().iter().find(|(own, _)| *own == digest).cloned();
        if let Some((_, known)) = known {
            return known;
        }
        let read = self.reader.read(name, bytes, &|_, _| {}, cancel);
        let read = read.map(|reading| Arc::new(Written::of(&reading)));
        // Lo que depende del momento, se vuelve a probar.
        if !matches!(
            read,
            Err(Problem::Stopped | Problem::NotStarted | Problem::TooSlow)
        ) {
            let mut kept = self.kept();
            kept.push((digest, read.clone()));
            let size = |known: &Known| known.as_ref().map_or(0, |own| own.text.len());
            let mut all: usize = kept.iter().map(|(_, known)| size(known)).sum();
            while kept.len() > MAX_KEPT || (all > MAX_KEPT_BYTES && kept.len() > 1) {
                all -= size(&kept.remove(0).1);
            }
        }
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::client::tests::reader;
    use crate::documents::read::tests::pdf;
    use crate::documents::{Cell, Column, ColumnKind, Document, Unit};

    static GO: AtomicBool = AtomicBool::new(false);

    fn page(text: &str) -> Vec<u8> {
        pdf(&[&[(text, 72.0, 700.0, 12.0)]])
    }

    #[test]
    fn se_sabe_por_su_nombre() {
        for name in [
            "a.pdf",
            "papeles/Nómina.PDF",
            "x.docx",
            "v.xls",
            "p.odp",
            "n.rtf",
        ] {
            assert!(is_document(name), "{name}");
        }
        for name in [
            "a.ts",
            "pdf",
            "datos.csv",
            "a.pdf.txt",
            "z.zip",
            "foto.png",
            "",
        ] {
            assert!(!is_document(name), "{name}");
        }
    }

    #[test]
    fn se_escribe_por_lineas_y_se_sabe_en_que_pagina_esta_cada_una() {
        let book = Document {
            name: "a.pdf".to_string(),
            parts: vec!["Uno\nDos\n".to_string(), String::new(), "Tres".to_string()],
            ..Document::new(Format::Pdf, Unit::Page)
        };
        let own = Written::of(&Reading {
            documents: vec![book],
            skipped: Vec::new(),
        });
        assert_eq!(own.text, "[pág. 1]\nUno\nDos\n[pág. 2]\n\n[pág. 3]\nTres\n");
        let places: Vec<_> = (0..7).map(|line| own.place(line).unwrap()).collect();
        assert_eq!(places[..3], ["pág. 1"; 3]);
        assert_eq!(places[3..], ["pág. 2", "pág. 2", "pág. 3", "pág. 3"]);
        // Con una sola página no hace falta decirlo.
        let single = Document {
            parts: vec!["Hola".to_string()],
            ..Document::new(Format::Word, Unit::Part)
        };
        let own = Written::of(&Reading {
            documents: vec![single],
            skipped: Vec::new(),
        });
        assert_eq!((own.text.as_str(), own.place(0)), ("Hola\n", None));
    }

    #[test]
    fn una_hoja_va_fila_a_fila_con_sus_totales() {
        let column = |title: &str| Column {
            title: title.to_string(),
            kind: ColumnKind::Text,
        };
        let book = Document {
            tables: vec![Table {
                name: "Enero".to_string(),
                title: "Ventas".to_string(),
                columns: vec![column("Quién"), column("Cuánto")],
                rows: vec![vec![Cell::Text("Ana".to_string()), Cell::Number(10.5)]],
                numbers: vec![2],
                totals: vec![vec![Cell::Text("Total".to_string()), Cell::Number(10.5)]],
            }],
            ..Document::new(Format::Sheet, Unit::Part)
        };
        let own = Written::of(&Reading {
            documents: vec![book],
            skipped: Vec::new(),
        });
        assert_eq!(
            own.text,
            "[hoja Enero: Ventas]\n| Quién | Cuánto |\n| Ana | 10.5 |\n| Total | 10.5 |\n"
        );
        assert_eq!(own.place(2), Some("hoja Enero: Ventas"));
    }

    #[test]
    fn mientras_no_cambia_no_se_abre_otra_vez() {
        let library = Library::new(reader());
        let first = page("El plazo es de un mes");
        let one = library.written("a.pdf", &first, &GO).unwrap();
        assert!(one.text.contains("El plazo es de un mes"), "{}", one.text);
        // El mismo, aunque se llame de otra manera: ni se arranca el lector.
        let again = library
            .written("b.pdf", &first, &AtomicBool::new(true))
            .unwrap();
        assert!(Arc::ptr_eq(&one, &again));
        let other = library
            .written("a.pdf", &page("Ahora es de dos"), &GO)
            .unwrap();
        assert!(other.text.contains("Ahora es de dos"), "{}", other.text);
        // Uno que no se puede leer se recuerda; uno que se ha parado, no.
        assert_eq!(
            library.written("c.pdf", b"%PDF-1.7 roto", &GO),
            Err(Problem::Damaged)
        );
        assert_eq!(library.kept().len(), 3);
        let stopped = library.written("d.pdf", &page("Otro"), &AtomicBool::new(true));
        assert_eq!(stopped, Err(Problem::Stopped));
        assert_eq!(library.kept().len(), 3);
        assert!(library.written("d.pdf", &page("Otro"), &GO).is_ok());
    }

    #[test]
    fn no_se_guarda_mas_de_la_cuenta() {
        let library = Library::new(reader());
        let big = || {
            Ok(Arc::new(Written {
                text: "x".repeat(MAX_KEPT_BYTES / 2),
                is_plain: false,
                places: Vec::new(),
                lines: 1,
            }))
        };
        library.kept().extend([([1; 32], big()), ([2; 32], big())]);
        library.written("a.pdf", &page("Uno"), &GO).unwrap();
        let left: Vec<u8> = library.kept().iter().map(|(digest, _)| digest[0]).collect();
        assert_eq!(left.len(), 2, "{left:?}");
        assert_eq!(left[0], 2);
        library
            .kept()
            .extend((0..MAX_KEPT).map(|_| ([3; 32], Err(Problem::Damaged))));
        library.written("a.pdf", &page("Dos"), &GO).unwrap();
        assert_eq!(library.kept().len(), MAX_KEPT);
    }
}
