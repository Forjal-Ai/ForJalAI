//! De los bytes de un archivo a su texto, y al revés (T8, fases 2 y 3).

/// Los caracteres de Windows-1252 entre 0x80 y 0x9F; el resto coincide con
/// Unicode.
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
];

/// Cómo está escrito un archivo. Al cambiarlo se escribe igual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    Utf8,
    /// Con la marca que ponen algunos programas de Windows al principio.
    Utf8Mark,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

/// El texto y cómo estaba escrito. `None` si no es texto: una imagen, un programa…
pub(crate) fn read(bytes: &[u8]) -> Option<(String, Encoding)> {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        let text = std::str::from_utf8(rest).ok()?;
        return Some((text.to_string(), Encoding::Utf8Mark));
    }
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|pair| unit([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).ok()
    };
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return Some((utf16(rest, u16::from_le_bytes)?, Encoding::Utf16Le));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return Some((utf16(rest, u16::from_be_bytes)?, Encoding::Utf16Be));
    }
    if bytes.contains(&0) {
        return None;
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Some((text.to_string(), Encoding::Utf8));
    }
    // Ni UTF-8 ni texto: los controles delatan a un binario sin ceros.
    let odd = bytes
        .iter()
        .filter(|byte| matches!(**byte, 0x01..=0x08 | 0x0E..=0x1A | 0x1C..=0x1F))
        .count();
    if odd * 100 > bytes.len() {
        return None;
    }
    let text = bytes
        .iter()
        .map(|&byte| match byte {
            0x80..=0x9F => WINDOWS_1252[usize::from(byte - 0x80)],
            _ => char::from(byte),
        })
        .collect();
    Some((text, Encoding::Windows1252))
}

/// El texto en esa codificación; `None` si lleva algo que en ella no se puede
/// escribir.
pub(crate) fn encode(text: &str, encoding: Encoding) -> Option<Vec<u8>> {
    let utf16 = |mark: [u8; 2], bytes: fn(u16) -> [u8; 2]| {
        let units = text.encode_utf16().flat_map(bytes);
        Some(mark.into_iter().chain(units).collect())
    };
    match encoding {
        Encoding::Utf8 => Some(text.as_bytes().to_vec()),
        Encoding::Utf8Mark => Some([b"\xEF\xBB\xBF", text.as_bytes()].concat()),
        Encoding::Utf16Le => utf16([0xFF, 0xFE], u16::to_le_bytes),
        Encoding::Utf16Be => utf16([0xFE, 0xFF], u16::to_be_bytes),
        Encoding::Windows1252 => text
            .chars()
            .map(|c| match u32::from(c) {
                code @ (0..=0x7F | 0xA0..=0xFF) => u8::try_from(code).ok(),
                _ => WINDOWS_1252
                    .iter()
                    .position(|known| *known == c)
                    .map(|at| 0x80 + at as u8),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(bytes: &[u8]) -> Option<String> {
        read(bytes).map(|(text, _)| text)
    }

    #[test]
    fn lee_las_codificaciones_de_un_proyecto_de_windows() {
        assert_eq!(decode("canción €".as_bytes()).unwrap(), "canción €");
        assert_eq!(decode(b"\xEF\xBB\xBFhola").unwrap(), "hola");
        assert_eq!(decode(b"\xFF\xFEh\0\xF1\0").unwrap(), "hñ");
        assert_eq!(decode(b"\xFE\xFF\0h\0\xF1").unwrap(), "hñ");
        assert_eq!(decode(b"canci\xF3n \x80").unwrap(), "canción €");
        assert_eq!(decode(b"").unwrap(), "");
    }

    #[test]
    fn un_binario_no_es_texto() {
        assert_eq!(decode(b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR"), None);
        assert_eq!(decode(b"\xFF\xD8\x01\x02\x03\x04\xE1\x05"), None);
    }

    #[test]
    fn lo_leido_se_vuelve_a_escribir_igual() {
        let every_byte: Vec<u8> = (0x20..=0xFF).collect();
        for bytes in [
            &b"hola"[..],
            "canción €".as_bytes(),
            b"\xEF\xBB\xBFhola",
            b"\xFF\xFEh\0\xF1\0",
            b"\xFE\xFF\0h\0\xF1",
            &every_byte,
            b"",
        ] {
            let (text, encoding) = read(bytes).unwrap();
            assert_eq!(encode(&text, encoding).unwrap(), bytes, "{encoding:?}");
        }
    }

    #[test]
    fn lo_que_no_cabe_en_la_codificacion_no_se_escribe() {
        assert_eq!(encode("canción →", Encoding::Windows1252), None);
        assert_eq!(encode("mal \u{85}", Encoding::Windows1252), None);
        assert_eq!(encode("ñ€", Encoding::Windows1252).unwrap(), b"\xF1\x80");
        assert!(encode("canción → 🍅", Encoding::Utf16Le).is_some());
    }
}
