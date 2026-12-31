use super::super::client::tests::reader;
use super::super::tables::sheets;
use super::*;
use crate::documents::{Cell, Column, ColumnKind, Format, Table};

fn document(name: &str, unit: Unit, parts: &[&str]) -> Document {
    Document {
        name: name.to_string(),
        parts: parts.iter().map(|part| part.to_string()).collect(),
        ..Document::new(Format::Pdf, unit)
    }
}

fn sales() -> Document {
    let column = |title: &str, kind| Column {
        title: title.to_string(),
        kind,
    };
    let row = |zone: &str, much: f64| vec![Cell::Text(zone.to_string()), Cell::Number(much)];
    let table = Table {
        name: "Ventas".to_string(),
        columns: vec![
            column("Zona", ColumnKind::Text),
            column("Importe", ColumnKind::Decimal),
        ],
        rows: vec![row("Norte", 10.1), row("Sur", 20.2), row("Norte", 0.3)],
        numbers: vec![2, 3, 4],
        ..Table::default()
    };
    Document {
        name: "ventas.xlsx".to_string(),
        tables: vec![table],
        ..Document::new(Format::Sheet, Unit::Part)
    }
}

fn desk(documents: Vec<Document>, most: usize) -> Desk {
    Desk {
        reader: reader(),
        sheets: sheets(documents.iter()),
        texts: documents
            .into_iter()
            .filter(|document| !document.parts.is_empty())
            .map(Arc::new)
            .collect(),
        most,
    }
}

struct Kit(Vec<Tool>);

impl Kit {
    fn of(documents: Vec<Document>) -> Self {
        Self(tools(desk(documents, 3_000)))
    }

    fn names(&self) -> Vec<&str> {
        self.0.iter().map(|tool| tool.name.as_ref()).collect()
    }

    fn get(&self, name: &str) -> &Tool {
        self.0.iter().find(|tool| tool.name == name).unwrap()
    }

    fn run(&self, name: &str, args: Value) -> ToolOutcome {
        (self.get(name).run)(&args, &AtomicBool::new(false))
    }
}

const PAGES: [&str; 5] = [
    "Contrato de alquiler",
    "La fianza es de dos meses",
    "El plazo es de cinco años",
    "Los gastos los paga el inquilino",
    "Firmado en Vigo",
];

#[test]
fn solo_se_ofrecen_las_que_hacen_falta() {
    let text = || document("contrato.pdf", Unit::Page, &PAGES);
    assert_eq!(Kit::of(vec![text()]).names(), ["buscar", "leer_paginas"]);
    assert_eq!(Kit::of(vec![sales()]).names(), ["consultar_tabla"]);
    let all = Kit::of(vec![text(), sales()]);
    assert_eq!(all.names(), ["buscar", "leer_paginas", "consultar_tabla"]);
    // Con un solo archivo no se le pide cuál.
    let fields = |kit: &Kit| kit.get("leer_paginas").definition["function"]["parameters"].clone();
    assert_eq!(fields(&all)["required"], json!(["desde"]));
    assert!(fields(&all)["properties"].get("archivo").is_none());
    let two = Kit::of(vec![text(), document("otro.pdf", Unit::Page, &["x"])]);
    assert_eq!(fields(&two)["required"], json!(["archivo", "desde"]));
}

#[test]
fn busca_y_dice_en_que_pagina() {
    let kit = Kit::of(vec![document("contrato.pdf", Unit::Page, &PAGES)]);
    let found = kit.run("buscar", json!({ "palabras": "fianza meses" }));
    assert_eq!(
        found.text,
        "Las que más hablan de eso, de 1.\n[pág. 2] …La fianza es de dos meses…"
    );
    assert_eq!((found.end.total, found.end.error), (Some(1), None));
    let none = kit.run("buscar", json!({ "palabras": "teletrabajo" }));
    assert_eq!(
        none.text,
        "No sale. No sale en ninguna parte: teletrabajo. Si ya has probado con otras palabras, di \
         que el documento no lo pone."
    );
    assert_eq!(none.end.total, Some(0));
    let aim = (kit.get("buscar").aim)(&json!({ "palabras": "fianza" }));
    assert_eq!(aim.target.as_deref(), Some("contrato.pdf"));
    assert_eq!(aim.query.as_deref(), Some("fianza"));
    // En una lectura, qué se lee: páginas, diapositivas o partes.
    let aim = (kit.get("leer_paginas").aim)(&json!({ "archivo": "otro", "desde": 1 }));
    assert_eq!(aim.target.as_deref(), Some("contrato.pdf"));
    assert_eq!(aim.query.as_deref(), Some("page"));
    assert_eq!(kit.run("buscar", json!({})).end.error, Some("badArguments"));
}

#[test]
fn con_varios_archivos_dice_en_cual() {
    let kit = Kit::of(vec![
        document("carpeta/uno.pdf", Unit::Page, &["El plazo es de un año"]),
        document(
            "dos.pptx",
            Unit::Slide,
            &["Nada", "El plazo es de dos años"],
        ),
    ]);
    let found = kit.run("buscar", json!({ "palabras": "plazo" }));
    for wanted in ["[carpeta/uno.pdf, pág. 1] …", "[dos.pptx, diapositiva 2] …"] {
        assert!(found.text.contains(wanted), "{}", found.text);
    }
    let one = kit.run(
        "buscar",
        json!({ "palabras": "plazo", "archivo": "dos.pptx" }),
    );
    assert!(!one.text.contains("uno.pdf"), "{}", one.text);
    // Sin la carpeta y en mayúsculas también se entiende.
    let read = kit.run("leer_paginas", json!({ "archivo": "UNO.pdf", "desde": 1 }));
    assert_eq!(read.text, "[pág. 1]\nEl plazo es de un año\n");
    for args in [
        json!({ "desde": 1 }),
        json!({ "archivo": "tres.pdf", "desde": 1 }),
    ] {
        let wrong = kit.run("leer_paginas", args);
        assert_eq!(wrong.end.error, Some("notFound"));
        assert!(
            wrong.text.contains("carpeta/uno.pdf, dos.pptx"),
            "{}",
            wrong.text
        );
    }
}

#[test]
fn lee_hasta_tres_paginas_y_dice_por_donde_seguir() {
    let kit = Kit::of(vec![document("contrato.pdf", Unit::Page, &PAGES)]);
    let read = kit.run("leer_paginas", json!({ "desde": 2, "hasta": 5 }));
    assert_eq!(
        read.text,
        "[pág. 2]\nLa fianza es de dos meses\n[pág. 3]\nEl plazo es de cinco años\n[pág. 4]\n\
         Los gastos los paga el inquilino\n(hasta aquí de una vez; sigue desde la 5)"
    );
    let end = &read.end;
    assert_eq!(
        (end.first_line, end.last_line, end.total),
        (Some(2), Some(4), Some(5))
    );
    assert!(end.cut);
    // Como los escriben algunos modelos.
    let odd = kit.run("leer_paginas", json!({ "desde": "5", "hasta": 1.0 }));
    assert_eq!(odd.text, "[pág. 5]\nFirmado en Vigo\n");
    assert_eq!(kit.run("leer_paginas", json!({})).end.first_line, Some(1));
    let far = kit.run("leer_paginas", json!({ "desde": 9 }));
    assert_eq!(far.text, "Error: contrato.pdf solo tiene 5 páginas.");
}

#[test]
fn lo_que_no_le_cabe_se_corta_y_se_dice() {
    let long = "ñ".repeat(2_000);
    let pages = [long.as_str(), long.as_str()];
    let kit = Kit(tools(desk(
        vec![document("a.pdf", Unit::Page, &pages)],
        2_500,
    )));
    let two = kit.run("leer_paginas", json!({ "desde": 1, "hasta": 2 }));
    assert_eq!(two.end.last_line, Some(1));
    assert!(two.text.ends_with("sigue desde la 2)"), "{}", two.text);
    let kit = Kit(tools(desk(
        vec![document("a.pdf", Unit::Page, &pages)],
        500,
    )));
    let one = kit.run("leer_paginas", json!({ "desde": 2 }));
    assert!(
        one.text.contains("cortado: no te cabe entera"),
        "{}",
        one.text
    );
    assert!(one.end.cut);
}

#[test]
fn las_cuentas_las_hace_el_proceso_encerrado() {
    let kit = Kit::of(vec![sales()]);
    let sql = "SELECT Zona, SUM(Importe) AS total FROM Ventas GROUP BY Zona ORDER BY total DESC";
    let sum = kit.run("consultar_tabla", json!({ "sql": sql }));
    assert_eq!(
        sum.text,
        "| Zona | total |\n| Sur | 20.2 |\n| Norte | 10.4 |"
    );
    assert_eq!((sum.end.total, sum.end.error), (Some(2), None));
    let wrong = kit.run(
        "consultar_tabla",
        json!({ "sql": "SELECT nada FROM Ventas" }),
    );
    assert_eq!(wrong.end.error, Some("badQuery"));
    assert!(
        wrong.text.contains("Tabla Ventas: fila, Zona, Importe."),
        "{}",
        wrong.text
    );
    let stopped = (kit.get("consultar_tabla").run)(&json!({ "sql": sql }), &AtomicBool::new(true));
    assert_eq!(stopped.end.error, Some("stopped"));
}
