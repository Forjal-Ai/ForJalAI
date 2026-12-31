//! Las imágenes adjuntas (T13). La ventana las abre, las endereza, las reduce y las escribe de nuevo:
//! así llegan sin la fecha ni el sitio en que se hicieron, y el motor nunca abre un archivo de otro.
//! Aquí solo se mira que sean lo que dicen ser, sin descomprimirlas.

/// Lo que puede pesar una, ya reducida. Una captura de pantalla completa ocupa menos de 1 MB.
pub(crate) const MAX_BYTES: usize = 12 * 1024 * 1024;
/// Y medir, por cada lado.
const MAX_SIDE: u32 = 8_192;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    /// `png` o `jpeg`.
    pub format: &'static str,
    pub width: u32,
    pub height: u32,
}

impl Look {
    pub(crate) fn mime(&self) -> String {
        format!("image/{}", self.format)
    }
}

/// Qué imagen es. `None` = no es ninguna que escriba la ventana, o está cortada.
pub(crate) fn look(bytes: &[u8]) -> Option<Look> {
    let (format, (width, height)) = if bytes.starts_with(PNG) {
        ("png", png_size(bytes)?)
    } else if bytes.starts_with(JPEG) {
        ("jpeg", jpeg_size(bytes)?)
    } else {
        return None;
    };
    let is_fair = |side: u32| (1..=MAX_SIDE).contains(&side);
    (bytes.len() <= MAX_BYTES && is_fair(width) && is_fair(height)).then_some(Look {
        format,
        width,
        height,
    })
}

fn number(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0, |all, byte| all << 8 | u32::from(*byte))
}

/// Van siempre en el primer bloque.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let head = bytes.get(8..24)?;
    (&head[4..8] == b"IHDR").then(|| (number(&head[8..12]), number(&head[12..16])))
}

/// En el bloque que dice cómo está escrita, que va detrás de otros.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        let head = bytes.get(at..at + 9)?;
        if head[0] != 0xFF {
            return None;
        }
        // Todos los `SOF`; los otros tres de esa fila son tablas.
        if matches!(head[1], 0xC0..=0xCF) && !matches!(head[1], 0xC4 | 0xC8 | 0xCC) {
            return Some((number(&head[7..9]), number(&head[5..7])));
        }
        at += 2 + number(&head[2..4]) as usize;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Una PNG que mide eso. Solo tiene el principio, que es lo que se mira.
    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = PNG.to_vec();
        bytes.extend([0, 0, 0, 13]);
        bytes.extend(b"IHDR");
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 2, 0, 0, 0]);
        bytes
    }

    fn jpeg(width: u16, height: u16, start: u8) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xC4, 0, 3, 9];
        bytes.extend([0xFF, start, 0, 11, 8]);
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes.extend([1, 1, 0x11, 0]);
        bytes
    }

    #[test]
    fn dice_que_es_y_cuanto_mide() {
        let seen = look(&png(1_920, 1_080)).expect("una PNG");
        assert_eq!(
            (seen.format, seen.width, seen.height),
            ("png", 1_920, 1_080)
        );
        assert_eq!(seen.mime(), "image/png");
        for start in [0xC0, 0xC2] {
            let seen = look(&jpeg(4_032, 3_024, start)).expect("una JPEG");
            assert_eq!(
                (seen.format, seen.width, seen.height),
                ("jpeg", 4_032, 3_024)
            );
        }
    }

    #[test]
    fn lo_que_no_ha_escrito_la_ventana_no_pasa() {
        let good = png(100, 100);
        let mut big = png(100, 100);
        big.resize(MAX_BYTES + 1, 0);
        for (what, bytes) in [
            ("vacía", Vec::new()),
            ("cortada", good[..20].to_vec()),
            ("sin su primer bloque", {
                let mut other = good.clone();
                other[12..16].copy_from_slice(b"tEXt");
                other
            }),
            ("de cero por cero", png(0, 100)),
            ("enorme", png(MAX_SIDE + 1, 10)),
            ("muy pesada", big),
            ("un GIF", b"GIF89a....................".to_vec()),
            (
                "un SVG",
                b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
            ),
            (
                "una JPEG sin medidas",
                vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xD9],
            ),
            (
                "una JPEG con basura",
                [JPEG, &[0xE0, 0, 4, 1, 2, 7, 7, 7, 7, 7, 7, 7, 7, 7]].concat(),
            ),
        ] {
            assert_eq!(look(&bytes), None, "{what}");
        }
    }
}
