//! Un texto sin mayúsculas ni tildes, para comparar como lo haría una persona: «Íñigo» e «inigo» son
//! el mismo.

/// La letra sin tilde y en minúscula. De una sale siempre una: así las posiciones no cambian.
pub(super) fn plain_letter(letter: char) -> char {
    match letter {
        'a'..='z' | '0'..='9' | ' ' => letter,
        'A'..='Z' => letter.to_ascii_lowercase(),
        'à'..='å' | 'À'..='Å' | 'ā' | 'Ā' | 'ă' | 'Ă' | 'ą' | 'Ą' => 'a',
        'ç' | 'Ç' | 'ć' | 'Ć' | 'č' | 'Č' => 'c',
        'ď' | 'Ď' | 'đ' | 'Đ' => 'd',
        'è'..='ë' | 'È'..='Ë' | 'ē' | 'Ē' | 'ę' | 'Ę' | 'ě' | 'Ě' => 'e',
        'ğ' | 'Ğ' => 'g',
        'ì'..='ï' | 'Ì'..='Ï' | 'ī' | 'Ī' | 'ı' | 'İ' => 'i',
        'ł' | 'Ł' => 'l',
        'ñ' | 'Ñ' | 'ń' | 'Ń' | 'ň' | 'Ň' => 'n',
        'ò'..='ö' | 'Ò'..='Ö' | 'ø' | 'Ø' | 'ō' | 'Ō' | 'ő' | 'Ő' => 'o',
        'ř' | 'Ř' => 'r',
        'ś' | 'Ś' | 'š' | 'Š' | 'ş' | 'Ş' => 's',
        'ť' | 'Ť' => 't',
        'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'Ū' | 'ů' | 'Ů' | 'ű' | 'Ű' => 'u',
        'ý' | 'Ý' | 'ÿ' | 'Ÿ' => 'y',
        'ź' | 'Ź' | 'ż' | 'Ż' | 'ž' | 'Ž' => 'z',
        letter => letter.to_lowercase().next().unwrap_or(letter),
    }
}

pub(super) fn plain(text: &str) -> String {
    text.chars().map(plain_letter).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_tildes_ni_mayusculas_y_del_mismo_largo() {
        for (text, wanted) in [
            ("ÍÑIGO Peña", "inigo pena"),
            ("Canción 12 €", "cancion 12 €"),
            ("Łódź", "lodz"),
            ("İstanbul", "istanbul"),
            ("ΑΘΗΝΑ", "αθηνα"),
        ] {
            assert_eq!(plain(text), wanted);
            assert_eq!(plain(text).chars().count(), text.chars().count());
        }
    }
}
