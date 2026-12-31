use super::super::client::tests::reader;
use super::*;
use crate::documents::{Cell, Column, ColumnKind, Format, Problem, Skipped, Table, Unit};

fn text(name: &str, parts: &[&str]) -> Document {
    Document {
        name: name.to_string(),
        parts: parts.iter().map(|part| part.to_string()).collect(),
        ..Document::new(Format::Pdf, Unit::Page)
    }
}

fn table(name: &str, rows: usize) -> Document {
    let table = Table {
        name: "Hoja1".to_string(),
        columns: vec![Column {
            title: "N".to_string(),
            kind: ColumnKind::Integer,
        }],
        rows: (0..rows).map(|at| vec![Cell::Number(at as f64)]).collect(),
        numbers: (0..rows as u32).map(|at| at + 2).collect(),
        ..Table::default()
    };
    Document {
        name: name.to_string(),
        tables: vec![table],
        ..Document::new(Format::Sheet, Unit::Part)
    }
}

fn file(document: Document) -> Files {
    let name = document.name.clone();
    let reading = Reading {
        documents: vec![document],
        skipped: Vec::new(),
    };
    vec![(name, Some(Arc::new(reading)))]
}

fn names(added: &Added) -> Vec<&str> {
    added.tools.iter().map(|tool| tool.name.as_ref()).collect()
}

const CONTEXT: Option<u64> = Some(8_192);

#[test]
fn lo_corto_va_entero_y_con_sus_paginas() {
    let questions = [
        file(text("contrato.pdf", &["Uno", "Dos "])),
        file(text("nota.pdf", &["Solo una"])),
    ];
    let added = prepare(&questions, CONTEXT, true, &reader());
    assert_eq!(
        added.before,
        [
            "Archivo adjunto: contrato.pdf (2 páginas).\n[pág. 1]\nUno\n[pág. 2]\nDos",
            "Archivo adjunto: nota.pdf (1 página).\nSolo una"
        ]
    );
    // Aunque quepan, se pueden volver a leer: quizá la pregunta ya no viaje.
    assert_eq!(names(&added), ["buscar", "leer_paginas"]);
    assert_eq!(added.system, FILES);
}

#[test]
fn lo_largo_se_busca_y_no_cambia_lo_de_antes() {
    let page = "palabra ".repeat(300);
    let pages = vec![page.as_str(); 20];
    let short = file(text("corto.pdf", &["Hola"]));
    let long = file(text("largo.pdf", &pages));
    let one = prepare(std::slice::from_ref(&short), CONTEXT, true, &reader());
    let two = prepare(&[short, long], CONTEXT, true, &reader());
    // Adjuntar otro no cambia lo que ya se mandó.
    assert_eq!(one.before[0], two.before[0]);
    let said = &two.before[1];
    assert!(
        said.starts_with("Archivo adjunto: largo.pdf (20 páginas).\nNo cabe entero:"),
        "{said}"
    );
    assert!(said.chars().count() < 600, "{said}");
    assert_eq!(two.system, format!("{FILES}{LONG}"));
}

#[test]
fn sin_herramientas_solo_lee_lo_que_le_cabe_y_se_dice() {
    let page = "palabra ".repeat(300);
    let pages = vec![page.as_str(); 20];
    let added = prepare(
        &[file(text("largo.pdf", &pages))],
        CONTEXT,
        false,
        &reader(),
    );
    assert!(added.tools.is_empty());
    assert!(added.before[0].ends_with("(Aquí se corta: no cabe más.)"));
    // Ni un tercio del contexto se queda sin usar, ni se pasa de la mitad.
    let letters = added.before[0].chars().count() as u64;
    let context = 8_192 * LETTERS_PER_TOKEN;
    assert!((context / 3..context / 2).contains(&letters), "{letters}");
    assert_eq!(added.system, FILES);
    // Una tabla que cabe, entera; y una que no, se dice.
    let small = prepare(&[file(table("a.xlsx", 5))], CONTEXT, false, &reader());
    assert!(small.before[0].contains("Entera:"));
    let big = prepare(&[file(table("a.xlsx", 5_000))], CONTEXT, false, &reader());
    assert!(
        big.before[0].contains("(Aquí se corta: no cabe más.)"),
        "{}",
        big.before[0]
    );
    let letters = big.before[0].chars().count() as u64;
    assert!((context / 3..context / 2).contains(&letters), "{letters}");
}

#[test]
fn las_tablas_se_llaman_igual_en_lo_que_lee_y_en_la_herramienta() {
    let questions = [
        file(table("ventas.xlsx", 100)),
        file(table("ventas.xlsx", 3)),
    ];
    let added = prepare(&questions, CONTEXT, true, &reader());
    assert_eq!(names(&added), ["consultar_tabla"]);
    assert_eq!(added.system, format!("{FILES}{TABLES}"));
    assert!(
        added.before[0].contains("Tabla ventas (100 filas)"),
        "{}",
        added.before[0]
    );
    // El segundo se llama distinto: si no, no se sabría de cuál se habla.
    let second = &added.before[1];
    assert!(
        second.starts_with("Archivo adjunto: ventas (2).xlsx."),
        "{second}"
    );
    let own = second
        .split("Tabla ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap();
    let run = |sql: &str| {
        let args = serde_json::json!({ "sql": sql });
        (added.tools[0].run)(&args, &std::sync::atomic::AtomicBool::new(false)).text
    };
    assert_eq!(
        run(&format!("SELECT COUNT(*) AS n FROM {own}")),
        "| n |\n| 3 |"
    );
    assert_eq!(run("SELECT COUNT(*) AS n FROM ventas"), "| n |\n| 100 |");
}

#[test]
fn un_zip_dice_lo_que_lleva_y_lo_que_no_se_ha_leido() {
    let reading = Reading {
        documents: vec![text("a/uno.pdf", &["Uno"]), table("dos.csv", 2)],
        skipped: vec![Skipped {
            name: "foto.png".to_string(),
            why: Problem::Unknown,
        }],
    };
    let files = vec![("todo.zip".to_string(), Some(Arc::new(reading)))];
    let added = prepare(&[files], CONTEXT, true, &reader());
    let said = &added.before[0];
    assert!(
        said.starts_with("Archivo adjunto: todo.zip, con 2 archivos leídos.\n\n"),
        "{said}"
    );
    assert!(said.contains("Dentro: a/uno.pdf (1 página).\nUno\n\nDentro: dos.csv.\nTabla dos"));
    assert!(said.ends_with("Sin leer: foto.png."), "{said}");
}

#[test]
fn se_dice_lo_que_puede_estar_mal() {
    let cut = "A una cifra acabada en «…» le falta un trozo.";
    let said = |part: &str| {
        let mut photo = text("captura.png", &[part]);
        photo.scanned = 1;
        let added = prepare(&[file(photo)], Some(32_768), true, &reader());
        added.before.concat()
    };
    assert!(said("| 83683 | 251… € |").contains(cut));
    assert!(said("| 83683 | 5.444,… |").contains(cut));
    assert!(!said("Sigue leyendo…").contains(cut));
    let mut scanned = text("foto.pdf", &["Total 12"]);
    (scanned.scanned, scanned.unread, scanned.cut) = (1, 2, true);
    let gone = ("perdido.pdf".to_string(), None);
    let mut files = file(scanned);
    files.push(gone);
    let added = prepare(&[files], CONTEXT, true, &reader());
    let said = &added.before[0];
    for wanted in [
        "Leído de una imagen: puede haber alguna palabra o alguna cifra mal leída.",
        "En 2 páginas hay una imagen que no se ha podido leer.",
        "falta el final",
        "Archivo adjunto: perdido.pdf. Ya no se puede leer.",
    ] {
        assert!(said.contains(wanted), "{wanted}: {said}");
    }
}
