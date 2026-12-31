use super::*;
use crate::documents::{Column, Format, Unit};

fn text(text: &str) -> Cell {
    Cell::Text(text.to_string())
}

fn table(name: &str, columns: &[(&str, ColumnKind)], rows: Vec<Vec<Cell>>) -> Table {
    Table {
        name: name.to_string(),
        title: String::new(),
        columns: columns
            .iter()
            .map(|(title, kind)| Column {
                title: title.to_string(),
                kind: *kind,
            })
            .collect(),
        numbers: (0..rows.len() as u32).map(|at| at + 2).collect(),
        rows,
        totals: Vec::new(),
    }
}

fn document(name: &str, tables: Vec<Table>) -> Document {
    Document {
        name: name.to_string(),
        tables,
        ..Document::new(Format::Sheet, Unit::Part)
    }
}

/// Una tabla de ventas como la de verdad, pequeña.
fn sales() -> Vec<Sheet> {
    let columns = [
        ("Pedido", ColumnKind::Integer),
        ("Fecha", ColumnKind::Date),
        ("Vendedor", ColumnKind::Text),
        ("Importe total (€)", ColumnKind::Decimal),
    ];
    let row = |id: f64, day: &str, who: Cell, much: f64| {
        vec![Cell::Number(id), text(day), who, Cell::Number(much)]
    };
    let rows = vec![
        row(1.0, "2026-01-05", text("Íñigo"), 10.1),
        row(2.0, "2026-01-17", text("Marta"), 20.2),
        row(3.0, "2026-02-03", text("Íñigo"), 30.0),
        row(4.0, "2026-03-09", Cell::Empty, 0.1),
    ];
    let mut own = table("Hoja1", &columns, rows);
    own.title = "Ventas de 2026".to_string();
    own.totals = vec![vec![
        text("Total"),
        Cell::Empty,
        Cell::Empty,
        Cell::Number(60.4),
    ]];
    sheets([document("informes/ventas.xlsx", vec![own])].iter())
}

fn one(sql: &str) -> Cell {
    let answer = ask(&sales(), sql).unwrap();
    assert_eq!((answer.total, answer.rows[0].len()), (1, 1), "{sql}");
    answer.rows[0][0].clone()
}

#[test]
fn las_cuentas_son_exactas() {
    // Sumado con decimales de ordenador, 60.400000000000006.
    assert_eq!(
        one("SELECT SUM(Importe_total) FROM ventas"),
        Cell::Number(60.4)
    );
    assert_eq!(one("SELECT COUNT(*) FROM ventas;"), Cell::Number(4.0));
    assert_eq!(
        one("SELECT AVG(Importe_total) FROM ventas WHERE Vendedor = 'Íñigo'"),
        Cell::Number(20.05)
    );
    assert_eq!(
        one("select count(*) from Ventas where vendedor is null"),
        Cell::Number(1.0)
    );
    assert_eq!(
        one("SELECT strftime('%m', Fecha) FROM ventas ORDER BY Importe_total DESC LIMIT 1"),
        text("02")
    );
    // Un tanto por uno necesita más cifras que un importe.
    assert_eq!(one("SELECT 1.0 / 3"), Cell::Number(0.3333));
    // La fila del archivo.
    assert_eq!(
        one("SELECT fila FROM ventas WHERE Pedido = 3"),
        Cell::Number(4.0)
    );
}

#[test]
fn like_no_distingue_tildes_ni_mayusculas() {
    let count = |pattern: &str| {
        one(&format!(
            "SELECT COUNT(*) FROM ventas WHERE Vendedor LIKE '{pattern}'"
        ))
    };
    assert_eq!(count("inigo"), Cell::Number(2.0));
    assert_eq!(count("%MART%"), Cell::Number(1.0));
    assert_eq!(count("m_rta"), Cell::Number(1.0));
    assert_eq!(count("mart"), Cell::Number(0.0));
    for (pattern, word, wanted) in [
        ("%", "", true),
        ("", "", true),
        ("", "a", false),
        ("%a%b%", "xxaxxbxx", true),
        ("%a%b%", "xxbxxaxx", false),
        ("a%c", "abcabc", true),
        ("a%c", "abcab", false),
        ("_", "", false),
    ] {
        let (pattern, word): (Vec<char>, Vec<char>) =
            (pattern.chars().collect(), word.chars().collect());
        assert_eq!(is_like(&pattern, &word), wanted, "{pattern:?} {word:?}");
    }
}

#[test]
fn solo_se_puede_leer() {
    for sql in [
        "DELETE FROM ventas",
        "UPDATE ventas SET Pedido = 1",
        "DROP TABLE ventas",
        "ATTACH 'x.db' AS y",
        "PRAGMA database_list",
        "WITH x AS (SELECT 1) DELETE FROM ventas",
        "SELECT 1; DROP TABLE ventas",
        "",
        "; SELECT 1",
    ] {
        assert!(ask(&sales(), sql).is_err(), "{sql}");
    }
}

#[test]
fn un_error_dice_lo_que_hace_falta_para_corregirlo() {
    let sheets = sales();
    let why = ask(&sheets, "SELECT importe FROM ventas").unwrap_err();
    assert!(why.contains("no such column"), "{why}");
    assert_eq!(
        wrong("no such column: importe", &sheets),
        "Error: no such column: importe. Tabla ventas: fila, Pedido, Fecha, Vendedor, \
         Importe_total."
    );
}

#[test]
fn si_no_sale_nada_se_dice_que_valores_hay() {
    let sheets = sales();
    let sql = "SELECT * FROM ventas WHERE Vendedor = 'Iñigo Pérez'";
    let answer = ask(&sheets, sql).unwrap();
    let said = told(&answer, &sheets, sql);
    assert_eq!(said, "Sin resultados. En Vendedor hay: Marta, Íñigo.");
    let sql = "SELECT SUM(Importe_total) FROM ventas WHERE Vendedor = 'X'";
    let answer = ask(&sheets, sql).unwrap();
    assert!(told(&answer, &sheets, sql).starts_with("Sin resultados."));
    let sql = "SELECT Pedido, Vendedor FROM ventas WHERE Pedido < 3";
    assert_eq!(
        told(&ask(&sheets, sql).unwrap(), &sheets, sql),
        "| Pedido | Vendedor |\n| 1 | Íñigo |\n| 2 | Marta |"
    );
}

#[test]
fn de_muchas_filas_se_dan_las_primeras_y_se_dice() {
    let rows = (0..500)
        .map(|at| vec![Cell::Number(f64::from(at))])
        .collect();
    let own = table("Datos", &[("N", ColumnKind::Integer)], rows);
    let sheets = sheets([document("a.xlsx", vec![own])].iter());
    let answer = ask(&sheets, "SELECT N FROM Datos").unwrap();
    assert_eq!((answer.rows.len(), answer.total), (MAX_ROWS, 500));
    let said = told(&answer, &sheets, "");
    assert!(said.contains("(se enseñan 40 filas de 500;"), "{said}");
}

#[test]
fn cada_tabla_y_cada_columna_tiene_un_nombre_que_se_puede_escribir() {
    let columns = [
        ("Nº pedido", ColumnKind::Text),
        ("Order", ColumnKind::Text),
        ("2026", ColumnKind::Text),
        ("2026", ColumnKind::Text),
        ("Fila", ColumnKind::Text),
        ("€", ColumnKind::Text),
    ];
    let row = vec![text("x"); columns.len()];
    let documents = [
        document(
            "ventas 2026.xlsx",
            vec![
                table("Hoja1", &columns, vec![row]),
                table("Por zona", &[], Vec::new()),
            ],
        ),
        document(
            "otra/ventas 2026.csv",
            vec![table("Sheet 1", &[], Vec::new())],
        ),
    ];
    let sheets = sheets(documents.iter());
    let names: Vec<&str> = sheets.iter().map(|sheet| sheet.name.as_str()).collect();
    assert_eq!(names, ["ventas_2026", "Por_zona", "ventas_2026_2"]);
    let own = &sheets[0].columns;
    assert_eq!(
        own,
        &[
            "Nº_pedido",
            "_Order",
            "_2026",
            "_2026_2",
            "Fila_2",
            "columna"
        ]
    );
    let sql = format!("SELECT {} FROM ventas_2026", own.join(", "));
    assert_eq!(ask(&sheets, &sql).unwrap().total, 1);
}

#[test]
fn se_cuenta_la_tabla_entera_si_cabe_y_si_no_como_es() {
    let own = &sales()[0];
    let whole = own.describe(5_000, true);
    assert_eq!(
        whole,
        "Tabla ventas (4 filas), con este título: «Ventas de 2026».\n\
         Columnas: fila (en qué fila del archivo está); Pedido (entero); \
         Fecha (fecha, texto AAAA-MM-DD); Vendedor (texto: Marta, Íñigo, puede faltar (NULL)); \
         Importe_total («Importe total (€)», número).\n\
         Entera:\n\
         | fila | Pedido | Fecha | Vendedor | Importe_total |\n\
         | 2 | 1 | 2026-01-05 | Íñigo | 10.1 |\n\
         | 3 | 2 | 2026-01-17 | Marta | 20.2 |\n\
         | 4 | 3 | 2026-02-03 | Íñigo | 30 |\n\
         | 5 | 4 | 2026-03-09 |  | 0.1 |\n\
         Filas de totales del archivo, que no están en la tabla:\n\
         | Total |  |  | 60.4 |\n"
    );
    let brief = own.describe(100, true);
    assert!(brief.contains("Las primeras filas:\n| fila |"), "{brief}");
    assert!(!brief.contains("| 5 | 4 |"), "{brief}");
    // Quien no puede preguntar en ella ve lo que quepa, y que falta el resto.
    assert_eq!(own.describe(5_000, false), whole);
    let row = "| 2 | 1 | 2026-01-05 | Íñigo | 10.1 |\n".chars().count();
    let some = own.describe(48 + row * 3 + 10, false);
    assert!(some.contains("Las primeras 3 filas:\n| fila |"), "{some}");
    assert!(
        some.contains("| 4 | 3 | 2026-02-03 | Íñigo | 30 |\n(Aquí se corta:"),
        "{some}"
    );
}

#[test]
fn una_tabla_de_mas_de_sesenta_filas_se_pregunta_si_se_puede() {
    let rows = (1..=100)
        .map(|n| vec![Cell::Number(f64::from(n))])
        .collect();
    let own = table("Hoja1", &[("Pedido", ColumnKind::Integer)], rows);
    let own = &sheets([document("a.xlsx", vec![own])].iter())[0];
    assert!(own.describe(4_000, true).contains("Las primeras filas:"));
    let all = own.describe(4_000, false);
    assert!(
        all.contains("Entera:") && all.contains("| 101 | 100 |"),
        "{all}"
    );
}
