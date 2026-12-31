//! El texto de una imagen adjunta (T13): una captura, o la foto de un papel. Es lo que se le puede dar
//! a un modelo que no ve. Lo lee Windows ([`super::ocr`]), como una página escaneada.
//!
//! La imagen llega ya abierta, en grises: aquí no se descomprime nada.

use super::commas::{is_cut, restored};
use super::layout::layout;
use super::ocr::{Eye, Picture};
use super::pdf::{Look, read_at};
use crate::documents::{Document, Format, Problem, Unit};

/// Cómo se mira una captura. Con letra tan pequeña, el lector de Windows se come las comas, pero no
/// las mismas cada vez: cinco lecturas, tres de ellas con más contraste, y vale lo que más se repita.
/// Medido el 2026-12-29 con dos tandas de 16 capturas de letras y tamaños distintos, la segunda sin
/// haberla visto antes: exactas, el 93 % de las celdas y el 92 % de los importes. Con tres lecturas sin
/// contraste eran el 86 y el 75.
const SCREEN: [Look; 5] = [
    Look::bold(1.5),
    Look::plain(2.0),
    Look::bold(2.5),
    Look::plain(1.25),
    Look::bold(2.0),
];
/// Y una foto. El contraste resalta el grano y las sombras, y se lee peor.
const PAPER: [Look; 3] = [Look::plain(1.25), Look::plain(1.5), Look::plain(1.0)];
/// Con las letras más altas que esto, en puntos, agrandarla solo cuesta tiempo.
const TALL: f64 = 30.0;
/// Lo más ancha o alta que se pinta.
const LONGEST: f64 = 6_000.0;

/// `gray`: un byte por punto, por filas.
pub(super) fn read(width: usize, height: usize, gray: Vec<u8>) -> Result<Document, Problem> {
    read_with(Eye::open(), width, height, gray)
}

fn read_with(
    eye: Option<Eye>,
    width: usize,
    height: usize,
    gray: Vec<u8>,
) -> Result<Document, Problem> {
    if width == 0 || height == 0 || width.checked_mul(height) != Some(gray.len()) {
        return Err(Problem::Damaged);
    }
    let eye = eye.ok_or(Problem::NoReader)?;
    let picture = Picture {
        width,
        height,
        gray,
    };
    let size = (width as f64, height as f64);
    let fit = LONGEST / size.0.max(size.1);
    let mut looks = if picture.is_screen() {
        SCREEN.to_vec()
    } else {
        PAPER.to_vec()
    };
    for look in &mut looks {
        look.scale = look.scale.min(fit);
    }
    let paint = |look: Look| {
        let seen = picture.scaled(look.scale);
        let seen = if look.bold { seen.bold() } else { seen };
        eye.fits(seen.width, seen.height).then_some(seen)
    };
    let mut words = read_at(size, &looks, TALL, &eye, &paint).ok_or(Problem::Empty)?;
    if picture.is_screen() {
        let clear = picture.scaled(1.0).bold();
        for word in &mut words {
            if let Some(text) = restored(&clear, word) {
                word.text = text;
            }
        }
        // Mejor que se vea que falta algo que dar por buena media cifra.
        let cut: Vec<usize> = (0..words.len())
            .filter(|&at| is_cut(&clear, &words, at))
            .collect();
        for at in cut {
            words[at].text.push('…');
        }
    }
    let mut document = Document::new(Format::Text, Unit::Part);
    document.scanned = 1;
    document.parts.push(layout(words));
    Ok(document)
}

#[cfg(test)]
pub(super) mod tests {
    use hayro::RenderCache;
    use hayro::hayro_syntax::Pdf;

    use super::super::pdf::paint;
    use super::super::tests::pdf;
    use super::*;

    /// Una página pintada, como si fuera una captura.
    pub(in super::super) fn shot(lines: &[(&str, f64, f64, f64)], scale: f64) -> Picture {
        let file = Pdf::new(pdf(&[lines])).expect("la página");
        let eye = Eye::open().expect("Windows sabe leer");
        paint(&file.pages()[0], &RenderCache::new(), scale, &eye).expect("pintada")
    }

    #[test]
    fn lee_el_texto_de_una_captura_por_su_orden() {
        let lines = [
            ("Factura 2026-0381", 60.0, 700.0, 16.0),
            ("Cliente: Talleres Ortuza", 60.0, 660.0, 12.0),
            ("TOTAL: 212,90 EUR", 60.0, 620.0, 12.0),
        ];
        let seen = shot(&lines, 1.0);
        let document = read(seen.width, seen.height, seen.gray).expect("tiene texto");
        assert_eq!(
            document.parts,
            ["Factura 2026-0381\nCliente: Talleres Ortuza\nTOTAL: 212,90 EUR"]
        );
        assert_eq!((document.format, document.scanned), (Format::Text, 1));
    }

    #[test]
    fn una_tabla_de_letra_pequena_sale_con_sus_filas_y_sus_comas() {
        let rows = [
            ("48213", "Gloria Herrero", "677 783 146", "2.534,39"),
            ("85777", "Nuria Navarro", "641 890 142", "1.542,98"),
            ("30986", "Aitor Fuentes", "630 988 693", "263,70"),
            ("64743", "Sara Montero", "672 979 358", "8.187,06"),
            ("56042", "Carlos Llorente", "693 700 497", "773,11"),
        ];
        let mut lines = Vec::new();
        for (at, (number, name, phone, amount)) in rows.iter().enumerate() {
            let y = 700.0 - 18.0 * at as f64;
            lines.extend(
                [
                    (*number, 40.0),
                    (*name, 150.0),
                    (*phone, 330.0),
                    (*amount, 480.0),
                ]
                .map(|(text, x)| (text, x, y, 10.0)),
            );
        }
        // La letra de un programa corriente: 13 puntos.
        let seen = shot(&lines, 1.3);
        assert!(seen.is_screen());
        let document = read(seen.width, seen.height, seen.gray).expect("tiene texto");
        let wanted = rows.map(|(a, b, c, d)| format!("| {a} | {b} | {c} | {d} |"));
        // Algún espacio entre cifras se pierde: las celdas, enteras y en su fila.
        let tight = |text: &str| text.replace(' ', "");
        assert_eq!(tight(&document.parts[0]), tight(&wanted.join("\n")));
    }

    /// «2534,39 €» tal como lo pinta Windows en la pantalla, con letra de 13 puntos.
    const AMOUNT: [&str; 13] = [
        " ####    #####     ####        ##       ####      ###",
        "#   ##   #        #   ##       ##      #   ##    #   #      ###",
        "     #   #             #      # #           #   #     #    #",
        "     #   #             #     #  #           #   #     #   #",
        "     #   ####         #     ##  #          #    #     #   ######",
        "    #        #     ###     ##   #       ###      #   ##   #",
        "   #          #       ##   #    #          ##     ### #   #####",
        " ##           #        #  ########          #         #   #",
        "##            #        #        #           #        #    #",
        "#        #   #    #   ##        #   #  #   ##       ##     #",
        "######   ####     ####          #   #  ####      ####       ###",
        "                                   #",
        "                                   #",
    ];

    #[test]
    fn una_coma_de_cuatro_puntos_no_se_pierde() {
        let (width, height) = (240, 60);
        let mut gray = vec![244; width * height];
        for (y, row) in AMOUNT.iter().enumerate() {
            for (x, _) in row.char_indices().filter(|(_, dot)| *dot == '#') {
                gray[(y + 22) * width + x + 40] = 35;
            }
        }
        let document = read(width, height, gray).expect("tiene texto");
        let text = document.parts[0].replace(' ', "");
        assert!(text.starts_with("2534,39"), "{text}");
    }

    #[test]
    fn sin_el_lector_de_windows_no_se_dice_que_la_imagen_este_vacia() {
        let seen = shot(&[("Factura 2026-0381", 60.0, 700.0, 16.0)], 1.0);
        let read = read_with(None, seen.width, seen.height, seen.gray);
        assert_eq!(read, Err(Problem::NoReader));
    }

    #[test]
    fn lo_que_no_mide_lo_que_dice_no_se_lee() {
        for (width, height, bytes) in [(0, 10, 0), (10, 10, 99), (10, 10, 101), (usize::MAX, 2, 8)]
        {
            let read = read(width, height, vec![255; bytes]);
            assert_eq!(read, Err(Problem::Damaged), "{width}x{height}");
        }
        // Una en blanco no tiene nada escrito.
        let blank = read(200, 100, vec![255; 20_000]).expect("se puede mirar");
        assert!(blank.is_empty(), "{:?}", blank.parts);
    }
}
