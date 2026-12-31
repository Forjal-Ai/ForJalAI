//! Las comas que se come el lector de Windows.
//!
//! En una captura de pantalla, la coma de «2534,39» son cuatro puntos, uno encima de otro, y el lector
//! no la ve: el importe sale cien veces mayor. En la imagen sí está: es lo único de una cifra que solo
//! tiene algo abajo, y con hueco a los dos lados.

use super::layout::Letter;
use super::ocr::{Picture, TALLER};

/// Más oscuro que esto es letra. La imagen llega con el fondo blanco ([`Picture::bold`]).
const INK: u8 = 150;

/// Lo que hay seguido, sin una columna en blanco por medio.
struct Run {
    from: usize,
    to: usize,
    /// Desde dónde y hasta dónde va, de arriba abajo.
    top: usize,
    bottom: usize,
    /// Tiene algo arriba: es una cifra, o varias que se tocan.
    is_digit: bool,
}

/// Los trozos de esa palabra, de izquierda a derecha, mirando `more` puntos más allá de sus lados.
fn runs(picture: &Picture, word: &Letter, tall: f64, more: f64) -> Vec<Run> {
    let row = |y: f64| (y.max(0.0) as usize).min(picture.height);
    let column = |x: f64| (x.max(0.0) as usize).min(picture.width);
    let columns = column(word.x0 - more)..column((word.x1 + more).ceil());
    let rows = row(word.middle - 0.7 * tall)..row(word.middle + 0.95 * tall);
    let is_ink = |x: usize, y: usize| picture.gray[y * picture.width + x] < INK;
    let mut found: Vec<Run> = Vec::new();
    for x in columns {
        let mut ink = rows.clone().filter(|&y| is_ink(x, y));
        let Some(top) = ink.next() else { continue };
        let bottom = ink.next_back().unwrap_or(top);
        match found.last_mut() {
            Some(run) if run.to == x => {
                run.to = x + 1;
                run.top = run.top.min(top);
                run.bottom = run.bottom.max(bottom);
            }
            _ => found.push(Run {
                from: x,
                to: x + 1,
                top,
                bottom,
                is_digit: false,
            }),
        }
    }
    // Lo que miden las cifras se mira en ellas: el lector cuenta también lo que baja la coma.
    let top = found.iter().map(|run| run.top).min().unwrap_or(0);
    let high = found.iter().filter(|run| run.top <= top + 2);
    let base = high.map(|run| run.bottom).min().unwrap_or(top);
    for run in &mut found {
        run.is_digit = (run.top - top) as f64 <= 0.6 * (base - top) as f64;
    }
    found
}

/// Un número escrito como se escriben: miles de tres en tres, y como mucho una coma de decimales.
fn is_written_well(text: &str) -> bool {
    let signs: Vec<char> = text.chars().filter(|c| !c.is_ascii_digit()).collect();
    let groups: Vec<usize> = text.split(['.', ',']).map(str::len).collect();
    let (Some(last), Some(inside)) = (signs.last(), groups.get(1..groups.len() - 1)) else {
        return false;
    };
    let decimals = groups[groups.len() - 1];
    let has_thousands = signs.len() > 1;
    let is_even = signs[..signs.len() - 1]
        .iter()
        .all(|sign| *sign == signs[0]);
    groups[0] > 0
        && (1..=3).contains(&decimals)
        && inside.iter().all(|&long| long == 3)
        && (!has_thousands || groups[0] < 4)
        && is_even
        && (!has_thousands || *last != signs[0] || decimals == 3)
}

/// La cifra, con los puntos y las comas que se ven en la imagen. `None` = como estaba.
pub(super) fn restored(picture: &Picture, word: &Letter) -> Option<String> {
    // El signo del euro pegado al final cuenta como una cifra más.
    let (number, is_money) = match word.text.strip_suffix('€') {
        Some(number) => (number, true),
        None => (word.text.as_str(), false),
    };
    let mut digits: Vec<char> = number.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 2 || !is_number(number) {
        return None;
    }
    let written = number.chars().count() - digits.len();
    if is_money {
        digits.push('€');
    }
    let tall = word.size / TALLER;
    let mut runs = runs(picture, word, tall, 1.0);
    // Lo que haya antes o después de las cifras no es suyo.
    while runs.last().is_some_and(|run| !run.is_digit) {
        runs.pop();
    }
    let start = runs.iter().position(|run| run.is_digit)?;
    let runs = &runs[start..];
    let known = digits.len();
    let signs = runs.iter().filter(|run| !run.is_digit).count();
    if signs == 0 || signs < written {
        return None;
    }
    // Lo que ocupa cada cifra, y medio más cada signo.
    let from = runs[0].from as f64;
    let wide = (runs[runs.len() - 1].to as f64 - from) / (known as f64 + 0.5 * signs as f64);
    if !(0.35 * tall..1.1 * tall).contains(&wide) {
        return None;
    }
    let is_apart = runs.len() - signs == known;
    let base = runs
        .iter()
        .filter(|run| run.is_digit)
        .map(|run| run.bottom)
        .min()?;
    let mut text = String::new();
    let (mut done, mut passed, mut seen) = (0, 0, 0);
    for run in runs {
        if run.is_digit {
            passed += 1;
            continue;
        }
        let before = if is_apart {
            passed
        } else {
            let middle = (run.from + run.to) as f64 / 2.0 - from;
            let before = middle / wide - 0.5 * (f64::from(seen) + 0.5);
            if (before - before.round()).abs() > 0.35 {
                return None;
            }
            before.round() as usize
        };
        text.extend(digits.get(done..before)?);
        // La coma baja más que las cifras.
        text.push(if run.bottom > base { ',' } else { '.' });
        done = before;
        seen += 1;
    }
    text.extend(&digits[done..]);
    let is_good = is_written_well(text.trim_end_matches('€')) && text != word.text;
    is_good.then_some(text)
}

fn is_number(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
}

/// ¿Le falta un trozo a la cifra? «251 €» de «2517,14 €»: en la imagen hay más cifras de las que ha
/// leído. `at`: cuál es, entre todas las palabras de la página.
pub(super) fn is_cut(picture: &Picture, words: &[Letter], at: usize) -> bool {
    let word = &words[at];
    let count = |text: &str| text.chars().filter(|c| !matches!(c, '.' | ',')).count();
    if count(&word.text) == 0 || !is_number(word.text.trim_end_matches('€')) {
        return false;
    }
    let tall = word.size / TALLER;
    let beside = |from: f64, to: f64| {
        words.iter().enumerate().find(move |(other, one)| {
            *other != at
                && (one.middle - word.middle).abs() < 0.6 * tall
                && one.x1 > from
                && one.x0 < to
        })
    };
    // El signo del euro, si va aparte: a veces es él quien tapa lo que falta.
    let money = beside(word.x1, word.x1 + 0.8 * tall).filter(|(_, one)| one.text == "€");
    let (end, known) = match money {
        Some((_, sign)) => (sign.x1, count(&word.text) + 1),
        None => (word.x1, count(&word.text)),
    };
    let look = |x0: f64, x1: f64| {
        let place = Letter {
            x0,
            x1,
            ..word.clone()
        };
        runs(picture, &place, tall, 0.0)
    };
    if look(word.x0, end).iter().filter(|run| run.is_digit).count() > known {
        return true;
    }
    // Uno solo puede ser el signo del euro, que no lo ha leído.
    let mut reached = end;
    let after = look(end, end + 2.5 * tall).into_iter().take_while(|run| {
        let (from, to) = (run.from as f64, run.to as f64);
        let is_next = from - reached <= 0.6 * tall && beside(from, to).is_none();
        reached = to;
        is_next
    });
    after.count() > 1
}

#[cfg(test)]
mod tests {
    use super::super::photo::tests::shot;
    use super::*;

    /// Esa cifra en una captura, y dónde está, como si el lector hubiera leído `read`.
    fn seen(written: &str, read: &str, scale: f64) -> (Picture, Letter) {
        let picture = shot(&[(written, 60.0, 700.0, 10.0)], scale).bold();
        let ink: Vec<(usize, usize)> = (0..picture.gray.len())
            .filter(|&at| picture.gray[at] < INK)
            .map(|at| (at % picture.width, at / picture.width))
            .collect();
        let edge = |all: Vec<usize>| {
            let (from, to) = (all.iter().min().unwrap(), all.iter().max().unwrap());
            (*from as f64, *to as f64 + 1.0)
        };
        let (x0, x1) = edge(ink.iter().map(|(x, _)| *x).collect());
        let (top, _) = edge(ink.iter().map(|(_, y)| *y).collect());
        // De alto, lo que miden sus cifras.
        let tall = 0.72 * 10.0 * scale;
        let word = Letter {
            text: read.to_string(),
            x0,
            x1,
            y: top + tall,
            middle: top + tall / 2.0,
            size: tall * TALLER,
            angle: 0,
        };
        (picture, word)
    }

    #[test]
    fn vuelven_los_signos_que_se_ven_en_la_imagen() {
        for written in [
            "2534,39",
            "1694,42",
            "3,5",
            "263,70",
            "1.234.567,89",
            "8.187,06",
            "1.000",
            "11,11",
            "12.5",
            "0,75",
            "71.111,17",
        ] {
            let bare: String = written.chars().filter(char::is_ascii_digit).collect();
            for scale in [1.3, 1.6, 2.4] {
                let (picture, word) = seen(written, &bare, scale);
                assert_eq!(
                    restored(&picture, &word).as_deref(),
                    Some(written),
                    "{scale}"
                );
            }
        }
        // Y el que se ha confundido.
        let (picture, word) = seen("2.534,39", "2.534.39", 1.6);
        assert_eq!(restored(&picture, &word).as_deref(), Some("2.534,39"));
    }

    #[test]
    fn lo_que_no_los_lleva_se_queda_como_estaba() {
        for (written, read) in [
            ("83683", "83683"),
            ("2026", "2026"),
            ("2534,39", "2534,39"),
            // Le falta una cifra: no se sabe cuál.
            ("2534,39", "25"),
            ("1.2.0", "120"),
            ("12,34", "I2,34"),
            ("7,", "7"),
        ] {
            let (picture, word) = seen(written, read, 1.6);
            assert_eq!(restored(&picture, &word), None, "{written}");
        }
    }

    #[test]
    fn con_el_euro_pegado_tambien() {
        // El de la imagen lo hace una C, que mide lo mismo.
        let (picture, word) = seen("6.884,60C", "6.88460€", 1.6);
        assert_eq!(restored(&picture, &word).as_deref(), Some("6.884,60€"));
    }

    #[test]
    fn se_nota_que_a_una_cifra_le_falta_un_trozo() {
        let (picture, whole) = seen("2517,14", "2517,14", 1.6);
        let cut = |x0: f64, x1: f64, text: &str| Letter {
            text: text.to_string(),
            x0,
            x1,
            ..whole.clone()
        };
        let share = |part: f64| whole.x0 + part * (whole.x1 - whole.x0);
        let is_cut = |words: &[Letter]| super::is_cut(&picture, words, 0);
        assert!(!is_cut(std::slice::from_ref(&whole)));
        // Siguen detrás.
        assert!(is_cut(&[cut(whole.x0, share(0.6), "2517")]));
        assert!(is_cut(&[cut(whole.x0, share(0.45), "251")]));
        // Uno solo puede ser el signo del euro.
        assert!(!is_cut(&[cut(whole.x0, share(0.85), "2517,1")]));
        // El signo del euro tapa lo que falta.
        let (start, sign) = (
            cut(whole.x0, share(0.45), "251"),
            cut(share(0.46), whole.x1, "€"),
        );
        assert!(is_cut(&[start.clone(), sign]));
        // Lo ha leído aparte: no falta nada.
        let rest = cut(share(0.62), whole.x1, ",14");
        assert!(!is_cut(&[cut(whole.x0, share(0.6), "2517"), rest]));
        // Y lo que no es una cifra no se mira.
        assert!(!is_cut(&[cut(whole.x0, share(0.6), "Zsl7")]));
    }

    #[test]
    fn asi_se_escriben_los_numeros() {
        for good in [
            "2534,39",
            "1.234",
            "1.234,5",
            "1,234,567.89",
            "0,125",
            "12.345.678",
        ] {
            assert!(is_written_well(good), "{good}");
        }
        for bad in [
            "1234",
            "1.2.0",
            "12345.678,9",
            "1.23,45",
            "1,2345",
            "1.234,567,8",
            ",5",
            "5,",
        ] {
            assert!(!is_written_well(bad), "{bad}");
        }
    }
}
