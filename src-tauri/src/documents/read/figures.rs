//! Entender las cifras y las fechas que vienen escritas como texto.
//!
//! En un `.csv` todo es texto, y muchos programas exportan a Excel los importes también como texto.
//! «1.234,56» y «1,234.56» son lo mismo escrito en dos países, y «1.234» puede ser cualquiera de los
//! dos. Se decide mirando la columna entera; si no hay forma de saberlo, se queda como texto, que es
//! mejor que sumar mal.

use crate::documents::Cell;

/// Cómo escribe los números quien hizo el archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    /// 1.234,56 y 31/12/2026.
    Comma,
    /// 1,234.56
    Point,
}

/// Lo que se escribe cuando no hay dato.
const NOTHING: [&str; 14] = [
    "-",
    "–",
    "—",
    "n/a",
    "n/d",
    "s/d",
    "nd",
    "na",
    "#n/a",
    "#n/d",
    "#¡div/0!",
    "#div/0!",
    "null",
    "nan",
];
/// Con más cifras, un número no se guarda exacto: es un código, una cuenta o una tarjeta.
const MAX_DIGITS: usize = 15;

fn is_nothing(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    text.is_empty() || NOTHING.contains(&text.as_str())
}

/// Un número escrito, sin su moneda.
struct Written {
    negative: bool,
    /// Solo cifras, puntos y comas.
    body: String,
    mark: Option<char>,
}

fn strip(text: &str) -> Option<Written> {
    let mut mark = None;
    let mut negative = false;
    let mut body = String::new();
    let text = text.trim().replace("EUR", "€").replace("USD", "$");
    let inner = text
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix(')'));
    negative |= inner.is_some();
    for letter in inner.unwrap_or(&text).chars() {
        match letter {
            '0'..='9' | '.' | ',' => body.push(letter),
            '-' | '\u{2212}' if body.is_empty() && !negative => negative = true,
            '+' if body.is_empty() => {}
            // «1.234,56-», como lo sacan algunos programas de contabilidad.
            '-' if !negative => negative = true,
            '€' | '$' | '£' | '%' if mark.is_none() => mark = Some(letter),
            ' ' | '\u{a0}' | '\u{202f}' | '\'' => {}
            _ => return None,
        }
    }
    let digits = body.chars().filter(char::is_ascii_digit).count();
    (digits > 0 && digits <= MAX_DIGITS).then_some(Written {
        negative,
        body,
        mark,
    })
}

/// Lo que dice un número sobre cómo se escriben en ese archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clue {
    Sure(Style),
    /// «1.234»: mil doscientos treinta y cuatro, o uno y pico.
    Doubt,
    Whole,
}

fn clue(body: &str) -> Option<Clue> {
    let (points, commas) = (body.matches('.').count(), body.matches(',').count());
    let groups = |mark: char, body: &str| {
        let mut parts = body.split(mark);
        let first = parts.next().unwrap_or_default();
        (1..=3).contains(&first.len()) && parts.all(|part| part.len() == 3)
    };
    let sure = |style: Style, fine: bool| fine.then_some(Clue::Sure(style));
    match (points, commas) {
        // «007» es un código.
        (0, 0) if body.len() > 1 && body.starts_with('0') => None,
        (0, 0) => Some(Clue::Whole),
        (1, 0) | (0, 1) => {
            let mark = if points == 1 { '.' } else { ',' };
            let (before, after) = body.split_once(mark)?;
            if after.is_empty() || (before.len() > 1 && before.starts_with('0')) {
                return None;
            }
            let could_be_thousands =
                after.len() == 3 && (1..=3).contains(&before.len()) && before != "0";
            Some(match (could_be_thousands, mark) {
                (true, _) => Clue::Doubt,
                (false, '.') => Clue::Sure(Style::Point),
                (false, _) => Clue::Sure(Style::Comma),
            })
        }
        (_, 0) => sure(Style::Comma, groups('.', body)),
        (0, _) => sure(Style::Point, groups(',', body)),
        _ => {
            let (decimal, thousand, style) = if body.rfind(',') > body.rfind('.') {
                (',', '.', Style::Comma)
            } else {
                ('.', ',', Style::Point)
            };
            let (before, after) = body.rsplit_once(decimal)?;
            let fine = !before.contains(decimal) && !after.contains(thousand) && !after.is_empty();
            sure(style, fine && groups(thousand, before))
        }
    }
}

fn value(written: &Written, style: Style) -> Option<f64> {
    let plain = match style {
        Style::Comma => written.body.replace('.', "").replace(',', "."),
        Style::Point => written.body.replace(',', ""),
    };
    let number: f64 = plain.parse().ok()?;
    Some(if written.negative { -number } else { number })
}

/// Lo que se ha entendido de una columna.
pub(super) struct Understood {
    /// La moneda o el signo que llevaban sus cifras.
    pub mark: Option<char>,
}

/// Si todo lo escrito en la columna son números, o fechas, los deja como tales. `hint` es cómo se
/// escriben en el resto del archivo.
pub(super) fn understand(column: &mut [&mut Cell], hint: Option<Style>) -> Option<Understood> {
    let texts: Vec<String> = column
        .iter()
        .filter_map(|cell| match &**cell {
            Cell::Text(text) if !is_nothing(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    let numbers = column.iter().any(|cell| matches!(cell, Cell::Number(_)));
    if texts.is_empty() {
        // Guiones y «n/d» entre números: son huecos, y como texto estropean las medias.
        if numbers {
            empty_nothings(column);
        }
        return None;
    }
    if !numbers && let Some(order) = date_order(&texts, hint) {
        for cell in column.iter_mut() {
            if let Cell::Text(text) = &**cell {
                **cell = date(text, order).map_or(Cell::Empty, Cell::Text);
            }
        }
        return None;
    }
    let written: Vec<Written> = texts
        .iter()
        .map(|text| strip(text))
        .collect::<Option<_>>()?;
    let clues: Vec<Clue> = written
        .iter()
        .map(|number| clue(&number.body))
        .collect::<Option<_>>()?;
    let style = style_of(&clues, hint)?;
    let mark = written.iter().find_map(|number| number.mark);
    // Con dos monedas distintas, sumar no tiene sentido.
    if written
        .iter()
        .any(|number| number.mark.is_some() && number.mark != mark)
    {
        return None;
    }
    let mut values = written.iter().map(|number| value(number, style));
    for cell in column.iter_mut() {
        if let Cell::Text(text) = &**cell {
            **cell = if is_nothing(text) {
                Cell::Empty
            } else {
                values.next().flatten().map_or(Cell::Empty, Cell::Number)
            };
        }
    }
    Some(Understood { mark })
}

fn empty_nothings(column: &mut [&mut Cell]) {
    for cell in column {
        if matches!(&**cell, Cell::Text(text) if is_nothing(text)) {
            **cell = Cell::Empty;
        }
    }
}

/// Cómo están escritos esos números; `None` = no se puede saber, o hay de los dos.
fn style_of(clues: &[Clue], hint: Option<Style>) -> Option<Style> {
    let has = |wanted: Clue| clues.contains(&wanted);
    match (has(Clue::Sure(Style::Comma)), has(Clue::Sure(Style::Point))) {
        (true, true) => None,
        (true, false) => Some(Style::Comma),
        (false, true) => Some(Style::Point),
        (false, false) if has(Clue::Doubt) => hint,
        (false, false) => Some(Style::Point),
    }
}

/// Cómo se escriben los números en un archivo entero, si alguno lo deja claro.
pub(super) fn style_in<'a>(texts: impl Iterator<Item = &'a str>) -> Option<Style> {
    let clues: Vec<Clue> = texts
        .filter_map(|text| clue(&strip(text)?.body))
        .filter(|clue| matches!(clue, Clue::Sure(_)))
        .collect();
    style_of(&clues, None).filter(|_| !clues.is_empty())
}

/// Qué va primero en una fecha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    Year,
    Day,
    Month,
}

/// Los tres números de una fecha y, si la hay, su hora.
fn split_date(text: &str) -> Option<([u32; 3], Option<String>)> {
    let text = text.trim();
    let (day, hour) = match text.split_once([' ', 'T']) {
        Some((day, hour)) => (day, Some(clock(hour.trim())?)),
        None => (text, None),
    };
    let mark = day.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(mark, '/' | '-' | '.') {
        return None;
    }
    let mut parts = day.split(mark);
    let mut next = || -> Option<u32> {
        let part = parts.next()?;
        let fine = matches!(part.len(), 1 | 2 | 4) && part.bytes().all(|b| b.is_ascii_digit());
        fine.then(|| part.parse().ok())?
    };
    let numbers = [next()?, next()?, next()?];
    parts.next().is_none().then_some((numbers, hour))
}

/// «9:05», «09:05:30» o «09:05:30.000Z», como `09:05` o `09:05:30`.
fn clock(text: &str) -> Option<String> {
    let text = text.split(['.', 'Z', '+']).next()?.trim();
    let numbers: Vec<u32> = text
        .split(':')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    match numbers[..] {
        [hour @ 0..24, minute @ 0..60] => Some(format!("{hour:02}:{minute:02}")),
        [hour @ 0..24, minute @ 0..60, 0] => Some(format!("{hour:02}:{minute:02}")),
        [hour @ 0..24, minute @ 0..60, second @ 0..60] => {
            Some(format!("{hour:02}:{minute:02}:{second:02}"))
        }
        _ => None,
    }
}

fn date_order(texts: &[String], hint: Option<Style>) -> Option<Order> {
    let all: Vec<[u32; 3]> = texts
        .iter()
        .map(|text| split_date(text).map(|(numbers, _)| numbers))
        .collect::<Option<_>>()?;
    let order = if all.iter().all(|date| date[0] > 31) {
        Order::Year
    } else {
        let day_first = all.iter().any(|date| date[0] > 12);
        let month_first = all.iter().any(|date| date[1] > 12);
        match (day_first, month_first) {
            (true, false) => Order::Day,
            (false, true) => Order::Month,
            (true, true) => return None,
            // «03/04/2026» puede ser marzo o abril.
            (false, false) if hint == Some(Style::Comma) => Order::Day,
            (false, false) => return None,
        }
    };
    texts
        .iter()
        .all(|text| date(text, order).is_some())
        .then_some(order)
}

fn date(text: &str, order: Order) -> Option<String> {
    let (numbers, hour) = split_date(text)?;
    let (year, month, day) = match (order, numbers) {
        (Order::Year, [year, month, day]) => (year, month, day),
        (Order::Day, [day, month, year]) => (year, month, day),
        (Order::Month, [month, day, year]) => (year, month, day),
    };
    let year = match year {
        0..70 => 2000 + year,
        70..100 => 1900 + year,
        year => year,
    };
    let fine = (1000..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in(month, year)).contains(&day);
    let hour = hour.map(|hour| format!(" {hour}")).unwrap_or_default();
    fine.then(|| format!("{year:04}-{month:02}-{day:02}{hour}"))
}

fn days_in(month: u32, year: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        _ => 31,
    }
}

/// ¿Es una fecha como las deja [`understand`]?
pub(super) fn is_date(text: &str) -> bool {
    let day = text.get(..10).unwrap_or_default();
    let marks = day.bytes().enumerate().all(|(at, byte)| match at {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    let rest = text.get(10..).unwrap_or_default();
    day.len() == 10 && marks && (rest.is_empty() || (rest.starts_with(' ') && rest.len() <= 9))
}
