//! Pruebas de los lectores. Cada una fabrica su archivo: así se ve qué se está leyendo.

use std::io::{Cursor, Write as _};

use super::*;
use crate::documents::{Cell, ColumnKind};

fn quiet(_: u32, _: u32) {}

fn opened(name: &str, bytes: &[u8]) -> Result<Reading, Problem> {
    read(name, bytes.to_vec(), &quiet)
}

fn only(name: &str, bytes: &[u8]) -> Document {
    let mut reading = opened(name, bytes).unwrap_or_else(|why| panic!("{name}: {why:?}"));
    assert_eq!(reading.documents.len(), 1);
    reading.documents.remove(0)
}

pub(crate) fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Un PDF con esos textos, cada uno en su sitio (en puntos, desde abajo a la izquierda).
pub(crate) fn pdf(pages: &[&[(&str, f64, f64, f64)]]) -> Vec<u8> {
    let page = |texts: &&[(&str, f64, f64, f64)]| {
        let text = |(text, x, y, size): &(&str, f64, f64, f64)| {
            format!("BT /F {size} Tf {x} {y} Td ({text}) Tj ET\n")
        };
        texts.iter().map(text).collect()
    };
    drawn(&pages.iter().map(page).collect::<Vec<String>>())
}

/// El mismo, con lo que se pinta en cada página.
pub(super) fn drawn(pages: &[String]) -> Vec<u8> {
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        String::new(),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_string(),
    ];
    let mut kids = Vec::new();
    for content in pages {
        objects.push(format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F 3 0 R>>>>\
             /Contents {} 0 R>>",
            objects.len() + 2
        ));
        kids.push(format!("{} 0 R", objects.len()));
        objects.push(format!(
            "<</Length {}>>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    objects[1] = format!(
        "<</Type/Pages/Count {}/Kids[{}]>>",
        kids.len(),
        kids.join(" ")
    );
    let mut out = String::from("%PDF-1.4\n");
    let mut places = Vec::new();
    for (at, object) in objects.iter().enumerate() {
        places.push(out.len());
        out += &format!("{} 0 obj\n{object}\nendobj\n", at + 1);
    }
    let start = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for place in places {
        out += &format!("{place:010} 00000 n \n");
    }
    out += &format!(
        "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF",
        objects.len() + 1
    );
    out.into_bytes()
}

const W: &str = r#"xmlns:w="w" xmlns:r="r""#;

fn paragraph(text: &str, how: &str) -> String {
    format!("<w:p><w:pPr>{how}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn numbered(list: u8, level: u8) -> String {
    format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{list}"/></w:numPr>"#)
}

fn docx(body: &str, more: &[(&str, &str)]) -> Vec<u8> {
    let main = format!("<w:document {W}><w:body>{body}</w:body></w:document>");
    let mut files: Vec<(&str, &[u8])> = vec![("word/document.xml", main.as_bytes())];
    files.extend(more.iter().map(|(name, xml)| (*name, xml.as_bytes())));
    zipped(&files)
}

const NUMBERING: &str = r#"<w:numbering xmlns:w="w">
<w:abstractNum w:abstractNumId="0">
 <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
 <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2."/></w:lvl>
 <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%3)"/></w:lvl>
</w:abstractNum>
<w:abstractNum w:abstractNumId="1">
 <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="·"/></w:lvl>
</w:abstractNum>
<w:abstractNum w:abstractNumId="2">
 <w:lvl w:ilvl="0"><w:start w:val="4"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="Anexo %1."/></w:lvl>
</w:abstractNum>
<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
<w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>
<w:num w:numId="3"><w:abstractNumId w:val="2"/></w:num>
<w:num w:numId="4"><w:abstractNumId w:val="0"/>
 <w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>
</w:numbering>"#;

#[test]
fn las_clausulas_de_un_word_llevan_su_numero() {
    let styles = format!(
        r#"<w:styles {W}>
        <w:style w:styleId="Ttulo1"><w:name w:val="heading 1"/><w:pPr>{}<w:outlineLvl w:val="0"/></w:pPr></w:style>
        <w:style w:styleId="Mio"><w:name w:val="Mío"/><w:basedOn w:val="Ttulo1"/></w:style>
        <w:style w:styleId="Puesto"><w:name w:val="Title"/></w:style></w:styles>"#,
        numbered(1, 0)
    );
    let body = [
        paragraph("Contrato", r#"<w:pStyle w:val="Puesto"/>"#),
        paragraph("Objeto", r#"<w:pStyle w:val="Ttulo1"/>"#),
        paragraph("La nave.", &numbered(1, 1)),
        paragraph("Sus llaves.", &numbered(1, 1)),
        paragraph("Precio", r#"<w:pStyle w:val="Mio"/>"#),
        paragraph("Mil euros.", &numbered(1, 1)),
        paragraph("Al mes.", &numbered(1, 2)),
        paragraph("Por adelantado.", &numbered(1, 2)),
        paragraph("Plano", &numbered(3, 0)),
        paragraph("Suelta", &numbered(2, 0)),
        paragraph("Otra vez", &numbered(4, 0)),
        paragraph("Sin número", &numbered(0, 0)),
    ]
    .concat();
    let more = [
        ("word/numbering.xml", NUMBERING),
        ("word/styles.xml", &styles),
    ];
    let document = only("contrato.docx", &docx(&body, &more));
    assert_eq!((document.format, document.unit), (Format::Word, Unit::Part));
    let lines: Vec<&str> = document.parts[0]
        .lines()
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(
        lines,
        [
            "# Contrato",
            "# 1. Objeto",
            "1.1. La nave.",
            "1.2. Sus llaves.",
            "# 2. Precio",
            "2.1. Mil euros.",
            "a) Al mes.",
            "b) Por adelantado.",
            "Anexo IV. Plano",
            "- Suelta",
            "1. Otra vez",
            "- Sin número",
        ]
    );
}

#[test]
fn de_un_word_se_lee_lo_que_se_ve_y_no_lo_borrado() {
    let body = format!(
        "{}<w:p><w:r><w:t>La fianza</w:t></w:r><w:r><w:footnoteReference w:id=\"2\"/></w:r>\
         <w:del><w:r><w:delText>borrado</w:delText></w:r></w:del>\
         <w:r><w:instrText>PAGE</w:instrText></w:r></w:p>\
         <w:tbl><w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr>\
         <w:tr><w:tc>{}{}</w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl>\
         <w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>\
         <w:p><w:r><w:t>Antes</w:t></w:r><mc:AlternateContent xmlns:mc=\"m\"><mc:Choice>\
         <w:txbxContent>{}</w:txbxContent></mc:Choice><mc:Fallback>{}</mc:Fallback>\
         </mc:AlternateContent><w:r><w:t> y después &amp; ya</w:t></w:r></w:p>",
        paragraph("Uno", ""),
        paragraph("Mes", ""),
        paragraph("Importe | bruto", ""),
        paragraph("Enero", ""),
        paragraph("y febrero", ""),
        paragraph("En el cuadro", ""),
        paragraph("En el cuadro, repetido", ""),
    );
    let notes = format!(
        "<w:footnotes {W}><w:footnote w:type=\"separator\" w:id=\"0\">{}</w:footnote>\
         <w:footnote w:id=\"2\">{}</w:footnote></w:footnotes>",
        paragraph("raya", ""),
        paragraph("En mano.", "")
    );
    let comments = format!(
        "<w:comments {W}><w:comment w:author=\"Ana\">{}</w:comment></w:comments>",
        paragraph("¿Seguro?", "")
    );
    let header = format!("<w:hdr {W}>{}</w:hdr>", paragraph("Referencia ALQ-118", ""));
    let footer = format!("<w:ftr {W}>{}</w:ftr>", paragraph("Página 1", ""));
    let more = [
        ("word/footnotes.xml", notes.as_str()),
        ("word/comments.xml", &comments),
        ("word/header1.xml", &header),
        ("word/footer1.xml", &footer),
        ("word/vbaProject.bin", "Sub AutoOpen()"),
    ];
    let document = only("a.docm", &docx(&body, &more));
    // Con un salto de página escrito, las partes son sus páginas.
    assert_eq!((document.unit, document.parts.len()), (Unit::Page, 2));
    let (first, second) = (&document.parts[0], &document.parts[1]);
    assert!(first.contains("La fianza[nota 2]\n"), "{first}");
    assert!(
        first.contains("| Mes | Importe / bruto |\n| Enero y febrero |  |\n"),
        "{first}"
    );
    assert!(
        second.starts_with("En el cuadro\nAntes y después & ya\n"),
        "{second}"
    );
    assert!(second.contains("[nota 2] En mano."), "{second}");
    assert!(second.contains("Comentario de Ana: ¿Seguro?"), "{second}");
    assert!(second.contains("Referencia ALQ-118"), "{second}");
    let all = document.parts.concat();
    for hidden in [
        "borrado",
        "PAGE",
        "raya",
        "repetido",
        "Página 1",
        "AutoOpen",
    ] {
        assert!(!all.contains(hidden), "{hidden}: {all}");
    }
}

fn slide(shapes: &[(&str, &str)], more: &str) -> String {
    let shapes: String = shapes
        .iter()
        .map(|(kind, text)| {
            format!(
                "<p:sp><p:nvPr><p:ph type=\"{kind}\"/></p:nvPr><p:txBody><a:p><a:r><a:t>{text}\
                 </a:t></a:r></a:p></p:txBody></p:sp>"
            )
        })
        .collect();
    format!("<p:sld xmlns:p=\"p\" xmlns:a=\"a\" {more}>{shapes}</p:sld>")
}

#[test]
fn las_diapositivas_van_en_el_orden_en_que_se_ven() {
    let link = |id: &str, kind: &str, target: &str| {
        format!("<Relationship Id=\"{id}\" Type=\"http://x/{kind}\" Target=\"{target}\"/>")
    };
    let order = "<p:presentation xmlns:p=\"p\" xmlns:r=\"r\"><p:sldIdLst>\
                 <p:sldId id=\"256\" r:id=\"rId7\"/><p:sldId id=\"257\" r:id=\"rId3\"/>\
                 </p:sldIdLst></p:presentation>";
    let links = format!(
        "<Relationships>{}{}</Relationships>",
        link("rId3", "slide", "slides/slide1.xml"),
        link("rId7", "slide", "/ppt/slides/slide2.xml")
    );
    let own = format!(
        "<Relationships>{}</Relationships>",
        link("rId1", "notesSlide", "../notesSlides/notesSlide1.xml")
    );
    let document = only(
        "plan.pptx",
        &zipped(&[
            ("ppt/presentation.xml", order.as_bytes()),
            ("ppt/_rels/presentation.xml.rels", links.as_bytes()),
            (
                "ppt/slides/slide1.xml",
                slide(&[("title", "Gastos"), ("body", "Luz"), ("sldNum", "2")], "").as_bytes(),
            ),
            (
                "ppt/slides/slide2.xml",
                slide(&[("ctrTitle", "Plan")], "show=\"0\"").as_bytes(),
            ),
            ("ppt/slides/_rels/slide1.xml.rels", own.as_bytes()),
            (
                "ppt/notesSlides/notesSlide1.xml",
                slide(&[("body", "Sube"), ("sldNum", "2")], "").as_bytes(),
            ),
        ]),
    );
    assert_eq!(
        (document.format, document.unit),
        (Format::Slides, Unit::Slide)
    );
    assert_eq!(
        document.parts,
        [
            "(Diapositiva oculta)\n\n# Plan\n",
            "\n# Gastos\nLuz\n\nNotas: Sube\n"
        ]
    );
}

#[test]
fn un_texto_de_libreoffice() {
    let content = "<office:document-content xmlns:office=\"o\" xmlns:text=\"t\" \
        xmlns:table=\"b\"><text:h text:outline-level=\"2\">Carta</text:h>\
        <text:p>La<text:s text:c=\"2\"/>derrama<text:note><text:note-citation>1\
        </text:note-citation><text:note-body><text:p>Sin IVA.</text:p></text:note-body>\
        </text:note>.</text:p><text:list><text:list-item><text:p>Tejado</text:p>\
        </text:list-item></text:list><table:table><table:table-row><table:table-cell>\
        <text:p>A</text:p></table:table-cell><table:table-cell \
        table:number-columns-repeated=\"900\"/></table:table-row></table:table>\
        <office:annotation><text:p>oculto</text:p></office:annotation>\
        </office:document-content>";
    let kind = b"application/vnd.oasis.opendocument.text";
    let file = [("mimetype", &kind[..]), ("content.xml", content.as_bytes())];
    let document = only("carta.odt", &zipped(&file));
    assert_eq!(
        document.parts,
        ["\n## Carta\nLa  derrama (nota: Sin IVA.).\n- Tejado\n\n| A |\n\n"]
    );
    let manifest = b"<manifest:manifest><manifest:encryption-data/></manifest:manifest>";
    let locked = [file[0], file[1], ("META-INF/manifest.xml", &manifest[..])];
    assert_eq!(
        opened("carta.odt", &zipped(&locked)),
        Err(Problem::Password)
    );
}

#[test]
fn un_rtf_con_acentos_tabla_y_paginas() {
    let text = "{\\rtf1\\ansi\\ansicpg1252{\\fonttbl{\\f0 Arial;}}{\\info{\\title No}}\\uc1 \
                Reuni\\'f3n: 3.400 \\u8364? y \\{m\\'e1s\\}\\par \
                {\\field{\\*\\fldinst HYPERLINK}{\\fldrslt enlace}}\\par \
                \\trowd\\intbl Tarea\\cell Qui\\'e9n\\cell\\row\\pard Fin\\page Dos\\par}";
    let document = only("nota.rtf", text.as_bytes());
    assert_eq!(document.unit, Unit::Page);
    assert_eq!(
        document.parts,
        [
            "Reunión: 3.400 € y {más}\nenlace\n\n| Tarea | Quién |\n\nFin\n",
            "Dos\n"
        ]
    );
}

/// Un `.doc` mínimo: el texto en dos trozos, uno en cada codificación.
fn doc(version: u16, flags: u16) -> Vec<u8> {
    let (ansi, wide) = (
        b"Pago \x80\r\x13 HYPERLINK \x14aqu\xED\x15\rA\x07B\x07\x07",
        "Año 2026 ✓\r",
    );
    let mut main = vec![0u8; 0x400];
    main[2..4].copy_from_slice(&version.to_le_bytes());
    main[10..12].copy_from_slice(&(flags | 0x0200).to_le_bytes());
    let units: Vec<u8> = wide.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let (first, second) = (ansi.len() as u32, wide.encode_utf16().count() as u32);
    main[0x4C..0x50].copy_from_slice(&(first + second).to_le_bytes());
    let start = main.len() as u32;
    main.extend_from_slice(ansi);
    main.resize(main.len().next_multiple_of(2), 0);
    let next = main.len() as u32;
    main.extend_from_slice(&units);
    let mut pieces = Vec::new();
    for place in [0, first, first + second] {
        pieces.extend_from_slice(&place.to_le_bytes());
    }
    for place in [0x4000_0000 | (start * 2), next] {
        pieces.extend_from_slice(&[0, 0]);
        pieces.extend_from_slice(&place.to_le_bytes());
        pieces.extend_from_slice(&[0, 0]);
    }
    let mut table = vec![1, 2, 0, 9, 9, 2];
    table.extend_from_slice(&(pieces.len() as u32).to_le_bytes());
    table.extend_from_slice(&pieces);
    main[0x1A6..0x1AA].copy_from_slice(&(table.len() as u32).to_le_bytes());
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    for (name, bytes) in [("/WordDocument", main), ("/1Table", table)] {
        file.create_stream(name).unwrap().write_all(&bytes).unwrap();
    }
    file.flush().unwrap();
    file.into_inner().into_inner()
}

#[test]
fn un_word_de_antes_de_2007() {
    let document = only("viejo.doc", &doc(193, 0));
    assert_eq!(document.parts, ["Pago €\naquí\nA | B | \nAño 2026 ✓\n"]);
    assert_eq!(opened("viejo.doc", &doc(101, 0)), Err(Problem::TooOld));
    assert_eq!(
        opened("viejo.doc", &doc(193, 0x0100)),
        Err(Problem::Password)
    );
}

#[test]
fn un_powerpoint_de_antes_de_2007_sin_lo_del_patron() {
    let atom = |kind: u16, bytes: &[u8]| {
        let head = [0u16.to_le_bytes(), kind.to_le_bytes()].concat();
        [
            head,
            (bytes.len() as u32).to_le_bytes().to_vec(),
            bytes.to_vec(),
        ]
        .concat()
    };
    let folder = |which: u16, kind: u16, inside: &[Vec<u8>]| {
        let inside = inside.concat();
        let head = [(which << 4 | 0xF).to_le_bytes(), kind.to_le_bytes()].concat();
        [head, (inside.len() as u32).to_le_bytes().to_vec(), inside].concat()
    };
    let bytes = [
        folder(0, 1016, &[atom(4008, b"Haga clic para cambiar")]),
        folder(1, 4080, &[atom(4008, b"Tampoco esto")]),
        folder(
            0,
            4080,
            &[
                atom(1011, &[0; 20]),
                atom(4008, b"T\xEDtulo\rPunto"),
                atom(1011, &[0; 20]),
                atom(4008, b"Dos"),
            ],
        ),
        folder(0, 1006, &[atom(4008, b"Suelto"), atom(4008, b"*")]),
        folder(0, 1006, &[]),
        folder(0, 1008, &[atom(4008, b"Decirlo")]),
    ]
    .concat();
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    let mut stream = file.create_stream("/PowerPoint Document").unwrap();
    stream.write_all(&bytes).unwrap();
    drop(stream);
    file.flush().unwrap();
    let document = only("viejo.ppt", &file.into_inner().into_inner());
    assert_eq!(
        document.parts,
        ["Título\nPunto\nSuelto\n", "Dos\n\nNotas:\nDecirlo\n"]
    );
}

fn number(value: f64) -> Cell {
    Cell::Number(value)
}

fn words(text: &str) -> Cell {
    Cell::Text(text.to_string())
}

#[test]
fn un_csv_espanol_con_titulo_y_total() {
    let text = "Informe\r\n\r\nFecha;Código;Artículo;Importe\r\n\
                05/01/2026;0012;\"Guantes; \"\"M\"\"\";1.234,56 €\r\n\
                17/01/2026;0340;Casco;-89,90 €\r\n\
                28/02/2026;0012;Botas;n/d\r\n\
                03/03/2026;0012;Cinta;12,00 €\r\n\
                Total;;;1.156,66 €\r\n";
    // Como lo guarda Excel: en Windows-1252.
    let bytes: Vec<u8> = text
        .chars()
        .map(|c| if c == '€' { 0x80 } else { c as u8 })
        .collect();
    let document = only("ventas.csv", &bytes);
    assert_eq!(document.format, Format::Sheet);
    let [table] = &document.tables[..] else {
        panic!("{:?}", document.tables)
    };
    assert_eq!(
        (table.name.as_str(), table.title.as_str()),
        ("ventas", "Informe")
    );
    let columns: Vec<(&str, ColumnKind)> = table
        .columns
        .iter()
        .map(|column| (column.title.as_str(), column.kind))
        .collect();
    assert_eq!(
        columns,
        [
            ("Fecha", ColumnKind::Date),
            // Con ceros delante es un código, no un número.
            ("Código", ColumnKind::Text),
            ("Artículo", ColumnKind::Text),
            ("Importe (€)", ColumnKind::Decimal),
        ]
    );
    assert_eq!(
        table.rows[0],
        [
            words("2026-01-05"),
            words("0012"),
            words("Guantes; \"M\""),
            number(1234.56)
        ]
    );
    assert_eq!(table.rows[1][3], number(-89.9));
    assert_eq!(table.rows[2][3], Cell::Empty);
    // La fila del archivo, contando el título y la línea en blanco.
    assert_eq!(table.numbers, [4, 5, 6, 7]);
    assert_eq!(table.totals.len(), 1);
    assert_eq!(table.totals[0][3], words("1.156,66 €"));
}

#[test]
fn lo_que_puede_ser_dos_cosas_se_queda_como_texto() {
    let rows = |text: &str| only("a.csv", text.as_bytes()).tables.remove(0).rows;
    // Con punto y coma, el ordenador escribe los decimales con coma: 1.234 son mil y pico.
    assert_eq!(rows("A;B\nx;1.234\n")[0][1], number(1234.0));
    assert_eq!(rows("A,B\nx,1.234\n")[0][1], number(1.234));
    let mut table = only("a.tsv", b"A\tB\nx\t1.234\ny\t2.500\n")
        .tables
        .remove(0);
    assert_eq!(table.rows.remove(0)[1], words("1.234"));
    // Marzo o abril: con una fecha que lo aclare, sí.
    let english = "Day,X\n03/04/2026,1.5\n";
    assert_eq!(rows(english)[0][0], words("03/04/2026"));
    let clear = "Day,X\n03/04/2026,1.5\n12/25/2026,1.5\n";
    assert_eq!(rows(clear)[0][0], words("2026-03-04"));
    // Dos monedas en la misma columna no se suman.
    assert_eq!(rows("A;B\nx;1 €\ny;1 $\n")[0][1], words("1 €"));
    // Una cuenta de banco no es un número.
    let account = "A;B\nx;12345678901234567890\n";
    assert_eq!(rows(account)[0][1], words("12345678901234567890"));
}

fn cell_xml(place: &str, value: &str) -> String {
    match value.parse::<f64>() {
        Ok(_) => format!("<c r=\"{place}\"><v>{value}</v></c>"),
        Err(_) => format!("<c r=\"{place}\" t=\"inlineStr\"><is><t>{value}</t></is></c>"),
    }
}

/// Un Excel con una hoja, a partir de sus filas. Una celda vacía no se escribe.
fn xlsx(rows: &[&[&str]]) -> Vec<u8> {
    let mut data = String::new();
    for (at, row) in rows.iter().enumerate() {
        let cells: String = row
            .iter()
            .enumerate()
            .filter(|(_, value)| !value.is_empty())
            .map(|(column, value)| {
                let letter = char::from(b'A' + column as u8);
                cell_xml(&format!("{letter}{}", at + 1), value)
            })
            .collect();
        data += &format!("<row r=\"{}\">{cells}</row>", at + 1);
    }
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let sheet = format!("<worksheet xmlns=\"{main}\"><sheetData>{data}</sheetData></worksheet>");
    let book = format!(
        "<workbook xmlns=\"{main}\" xmlns:r=\"{office}\"><sheets>\
         <sheet name=\"Hoja1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
    );
    let links = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{office}/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
         </Relationships>"
    );
    let root = links
        .replace("/worksheet\"", "/officeDocument\"")
        .replace("worksheets/sheet1.xml", "xl/workbook.xml");
    zipped(&[
        ("_rels/.rels", root.as_bytes()),
        ("xl/workbook.xml", book.as_bytes()),
        ("xl/_rels/workbook.xml.rels", links.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
    ])
}

#[test]
fn un_excel_con_dos_tablas_y_una_suma_sin_nombre() {
    let bytes = xlsx(&[
        &["Ventas de enero"],
        &[],
        &["Zona", "Uds", "", "Importe"],
        &["Norte", "2", "", "10.5"],
        &["Sur", "3", "", "0.30000000000000004"],
        &["Este", "4", "", "20"],
        &["", "9", "", "30.8"],
        &[],
        &["Vendedor", "Zona"],
        &["Ana", "Norte"],
        &["Luis", "Sur"],
    ]);
    let tables = only("libro.xlsx", &bytes).tables;
    assert_eq!(tables.len(), 2);
    let (sales, people) = (&tables[0], &tables[1]);
    assert_eq!(
        (sales.name.as_str(), sales.title.as_str()),
        ("Hoja1", "Ventas de enero")
    );
    let titles = |table: &crate::documents::Table| -> Vec<String> {
        table
            .columns
            .iter()
            .map(|column| column.title.clone())
            .collect()
    };
    // La columna vacía no está, y los números salen con las cifras de Excel.
    assert_eq!(titles(sales), ["Zona", "Uds", "Importe"]);
    assert_eq!(sales.rows[1], [words("Sur"), number(3.0), number(0.3)]);
    assert_eq!(sales.numbers, [4, 5, 6]);
    assert_eq!(sales.columns[1].kind, ColumnKind::Integer);
    // La última fila es la suma de las de arriba, aunque no lo diga.
    assert_eq!(sales.totals, [vec![Cell::Empty, number(9.0), number(30.8)]]);
    assert_eq!(people.name, "Hoja1 2");
    assert_eq!(
        (titles(people), people.rows.len()),
        (vec!["Vendedor".into(), "Zona".into()], 2)
    );
}

#[test]
fn encabezados_raros_de_un_excel() {
    let titles = |rows: &[&[&str]]| -> Vec<String> {
        let mut document = only("a.xlsx", &xlsx(rows));
        let columns = document.tables.remove(0).columns;
        columns.into_iter().map(|column| column.title).collect()
    };
    // Dos filas: el año encima de los trimestres.
    let years = titles(&[
        &["", "2025", "", "2026"],
        &["Zona", "T1", "T2", "T1"],
        &["Norte", "1", "2", "3"],
    ]);
    assert_eq!(years, ["Zona", "2025 T1", "2025 T2", "2026 T1"]);
    // Sin encabezado, la letra de Excel.
    assert_eq!(titles(&[&["1", "", "2"], &["3", "", "4"]]), ["A", "C"]);
    // Los años también son nombres.
    assert_eq!(
        titles(&[&["Zona", "2025", "2026"], &["Sur", "7", "8"]]),
        ["Zona", "2025", "2026"]
    );
    // Una hoja con solo unas palabras dice eso.
    let alone = only("a.xlsx", &xlsx(&[&["Pendiente"]]));
    assert_eq!(alone.tables[0].rows, [[words("Pendiente")]]);
}

#[test]
fn las_filas_de_total_no_son_datos_salvo_que_haya_muchas() {
    let bytes = xlsx(&[
        &["Zona", "Uds"],
        &["Norte", "1"],
        &["Sur", "2"],
        &["Subtotal", "3"],
        &["Este", "4"],
        &["Oeste", "8"],
        &["Centro", "9"],
        &["Islas", "9"],
        &["TOTAL GENERAL", "36"],
    ]);
    let table = only("a.xlsx", &bytes).tables.remove(0);
    assert_eq!((table.rows.len(), table.totals.len()), (6, 2));
    assert_eq!(table.numbers, [2, 3, 5, 6, 7, 8]);
    let names = xlsx(&[
        &["Producto", "Uds"],
        &["Total Care", "1"],
        &["Total Clean", "2"],
        &["Jabón", "4"],
    ]);
    let table = only("a.xlsx", &names).tables.remove(0);
    assert_eq!((table.rows.len(), table.totals.len()), (3, 0));
}

#[test]
fn una_pagina_web_con_nombre_de_excel() {
    let text = "<html><style>td{a:b}</style><table><tr><td>Cuenta&nbsp;1</td></tr></table>\
                <table><tr><th>Fecha<th>Concepto<th>Importe\
                <tr><td>01/02/2026<td>N&oacute;mina<td>1.850,00\
                <tr><td>15/02/2026<td>Luz &amp; gas<td>-84,20</table></html>";
    let table = only("movimientos.xls", text.as_bytes()).tables.remove(0);
    assert_eq!(
        (table.name.as_str(), table.title.as_str()),
        ("movimientos", "Cuenta 1")
    );
    assert_eq!(
        table.rows,
        [
            [words("2026-02-01"), words("Nómina"), number(1850.0)],
            [words("2026-02-15"), words("Luz & gas"), number(-84.2)]
        ]
    );
}

#[test]
fn un_texto_largo_va_por_trozos_que_dicen_su_linea() {
    let text: String = (1..=300)
        .map(|at| format!("línea {at} con algo escrito\n"))
        .collect();
    let document = only("registro.log", text.as_bytes());
    assert_eq!((document.format, document.unit), (Format::Text, Unit::Part));
    assert_eq!(document.parts.len(), document.lines.len());
    for (part, line) in document.parts.iter().zip(&document.lines) {
        assert!(
            part.starts_with(&format!("línea {line} ")),
            "{line}: {part}"
        );
        assert!(part.chars().count() <= super::flow::PART);
    }
    assert_eq!(document.parts.concat(), text);
}

#[test]
fn un_pdf_a_dos_columnas_se_lee_primero_una_y_luego_la_otra() {
    let left: Vec<String> = (1..=8)
        .map(|at| format!("izquierda {at} con un texto que llena la columna"))
        .collect();
    let right: Vec<String> = (1..=8)
        .map(|at| format!("derecha {at} con otro texto igual de largo aqui"))
        .collect();
    let mut texts = vec![("Titulo de la hoja", 60.0, 780.0, 18.0)];
    for at in 0..8 {
        let y = 700.0 - 14.0 * at as f64;
        // Primero la derecha: el orden del archivo da igual.
        texts.push((&right[at], 320.0, y, 10.0));
        texts.push((&left[at], 60.0, y, 10.0));
    }
    let document = only("hoja.pdf", &pdf(&[&texts]));
    assert_eq!((document.format, document.unit), (Format::Pdf, Unit::Page));
    let wanted: Vec<String> = [
        vec!["Titulo de la hoja".to_string(), String::new()],
        left,
        right,
    ]
    .concat();
    assert_eq!(document.parts[0].lines().collect::<Vec<_>>(), wanted);
}

#[test]
fn una_tabla_de_un_pdf_sale_con_cada_celda_en_su_columna() {
    let mut texts = vec![("Concepto", 60.0, 700.0, 10.0), ("Uds", 250.0, 700.0, 10.0)];
    texts.push(("Importe", 330.0, 700.0, 10.0));
    let rows = [
        ("Tornillo M8", "12", "3,40"),
        ("Tuerca", "", "0,80"),
        ("Broca", "1", "21,00"),
    ];
    for (at, (name, count, price)) in rows.iter().enumerate() {
        let y = 684.0 - 16.0 * at as f64;
        texts.push((name, 60.0, y, 10.0));
        if !count.is_empty() {
            texts.push((count, 256.0, y, 10.0));
        }
        texts.push((price, 335.0, y, 10.0));
    }
    let document = only("factura.pdf", &pdf(&[&texts]));
    assert_eq!(
        document.parts[0],
        "| Concepto | Uds | Importe |\n| Tornillo M8 | 12 | 3,40 |\n| Tuerca |  | 0,80 |\n\
         | Broca | 1 | 21,00 |"
    );
}

#[test]
fn un_zip_se_lee_sin_abrir_lo_que_no_se_debe() {
    let inner = zipped(&[("a.txt", b"hola")]);
    let word = docx(&paragraph("Dentro", ""), &[]);
    let file = zipped(&[
        ("informes/contrato.docx", &word),
        ("datos.csv", b"A;B\n1;2\n"),
        ("foto.png", b"\x89PNG\r\n\x1a\n\0\0"),
        ("dentro.zip", &inner),
        ("vacio.txt", b"  "),
        ("__MACOSX/._x", b"x"),
        ("~$contrato.docx", b"x"),
        ("carpeta/", b""),
    ]);
    let calls = std::sync::Mutex::new(Vec::new());
    let tell = |done: u32, total: u32| calls.lock().unwrap().push((done, total));
    let reading = read("todo.zip", file, &tell).unwrap();
    let names: Vec<&str> = reading
        .documents
        .iter()
        .map(|it| it.name.as_str())
        .collect();
    assert_eq!(names, ["informes/contrato.docx", "datos.csv"]);
    // La tabla se llama como el archivo, no como el `.zip`.
    assert_eq!(reading.documents[1].tables[0].name, "datos");
    let skipped: Vec<(&str, Problem)> = reading
        .skipped
        .iter()
        .map(|it| (it.name.as_str(), it.why))
        .collect();
    assert_eq!(
        skipped,
        [
            ("foto.png", Problem::Picture),
            ("dentro.zip", Problem::Nested),
            ("vacio.txt", Problem::Empty),
        ]
    );
    assert_eq!(
        calls.into_inner().unwrap(),
        [(0, 5), (1, 5), (2, 5), (3, 5), (4, 5)]
    );
}

#[test]
fn un_escaneado_sin_el_lector_de_windows_no_esta_vacio() {
    let drawing = "0 0 m 50 50 l S\n".repeat(200);
    let blind = |pages: &[String]| pdf::read_with(drawn(pages), &quiet, &|| None);
    assert_eq!(blind(&[drawing.clone()]), Err(Problem::NoReader));
    // Con el lector se sabe que en ese dibujo no hay nada escrito.
    let seen = opened("dibujo.pdf", &drawn(&[drawing.clone()]));
    assert_eq!(seen, Err(Problem::Empty));
    // Si en otra página hay texto, vale, y se cuenta la que falta.
    let written = "BT /F 12 Tf 60 700 Td (Una carta corriente, con su texto) Tj ET\n";
    let half = blind(&[written.to_string(), drawing]).expect("tiene texto");
    assert_eq!((half.scanned, half.unread), (0, 1));
}

#[test]
fn cada_problema_se_dice_por_su_nombre() {
    let locked = {
        let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
        file.create_stream("/EncryptedPackage").unwrap();
        file.flush().unwrap();
        file.into_inner().into_inner()
    };
    for (name, bytes, why) in [
        ("cerrado.docx", locked, Problem::Password),
        (
            "foto.png",
            b"\x89PNG\r\n\x1a\n\0\0\0\x01".to_vec(),
            Problem::Unknown,
        ),
        (
            "roto.pdf",
            b"%PDF-1.7\nnada de nada".to_vec(),
            Problem::Damaged,
        ),
        ("roto.docx", b"PK\x03\x04roto".to_vec(), Problem::Damaged),
        ("otro.docx", zipped(&[("a.txt", b"hola")]), Problem::Damaged),
        ("vacio.txt", b" \n ".to_vec(), Problem::Empty),
        (
            "vacio.zip",
            zipped(&[("foto.png", b"\x89PNG\0")]),
            Problem::Empty,
        ),
        ("vacio.docx", docx("", &[]), Problem::Empty),
        ("vacio.pdf", pdf(&[&[]]), Problem::Empty),
    ] {
        assert_eq!(opened(name, &bytes), Err(why), "{name}");
    }
}

#[test]
fn una_pieza_que_crece_sin_parar_se_corta() {
    // 300 MB de ceros en 300 KB.
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("word/document.xml", options).unwrap();
    let zeros = vec![b' '; 1024 * 1024];
    for _ in 0..300 {
        zip.write_all(&zeros).unwrap();
    }
    let bomb = zip.finish().unwrap().into_inner();
    assert!(bomb.len() < 1024 * 1024);
    assert_eq!(opened("bomba.docx", &bomb), Err(Problem::TooBig));
}

#[test]
fn un_xml_enredado_no_tumba_el_lector() {
    let deep = "<w:p>".repeat(5_000);
    assert_eq!(opened("a.docx", &docx(&deep, &[])), Err(Problem::Damaged));
    // Las entidades propias no se resuelven: con ellas, un archivo pequeño llena la memoria.
    let laughs = format!(
        "<!DOCTYPE x [<!ENTITY a \"ja\"><!ENTITY b \"&a;&a;&a;\">]><w:document {W}>{}</w:document>",
        paragraph("ríe &b; fin", "")
    );
    let file = zipped(&[("word/document.xml", laughs.as_bytes())]);
    assert_eq!(only("a.docx", &file).parts, ["ríe  fin\n"]);
}

/// Bytes cambiados al azar, siempre los mismos, en un archivo de cada clase. Puede dar cualquier
/// respuesta, pero ninguna librería ni nada de ForJalAI puede caerse.
#[test]
fn ningun_archivo_roto_lo_tumba() {
    let texts = [("Uno", 60.0, 700.0, 10.0), ("Dos", 200.0, 700.0, 10.0)];
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("a.pdf", pdf(&[&texts])),
        (
            "a.docx",
            docx(
                &paragraph("Hola", &numbered(1, 1)),
                &[("word/numbering.xml", NUMBERING)],
            ),
        ),
        ("a.xlsx", xlsx(&[&["A", "B"], &["x", "1.5"], &["y", "2"]])),
        ("a.doc", doc(193, 0)),
        (
            "a.rtf",
            b"{\\rtf1\\ansi a\\'e1\\u8364?\\par\\trowd x\\cell\\row}".to_vec(),
        ),
        ("a.csv", b"A;B\n\"x\";1,5\ny;2\n".to_vec()),
        (
            "a.xls",
            b"<table><tr><td>A<td>B<tr><td>1<td>2</table>".to_vec(),
        ),
    ];
    let mut seed = 20_261_227u32;
    let mut next = move |most: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as usize % most.max(1)
    };
    for (name, bytes) in files {
        for _ in 0..400 {
            let mut broken = bytes.clone();
            for _ in 0..=next(6) {
                let at = next(broken.len());
                match next(3) {
                    0 => broken[at] = next(256) as u8,
                    1 => {
                        broken.remove(at);
                    }
                    _ => broken.truncate(at.max(8)),
                }
                if broken.len() < 8 {
                    break;
                }
            }
            let _ = opened(name, &broken);
        }
    }
}
