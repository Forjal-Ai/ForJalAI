//! De letras sueltas en una página a un texto que se puede leer: líneas, columnas y tablas.
//!
//! Un PDF no guarda el texto, sino dónde va cada letra, y en el orden que le vino bien al programa
//! que lo hizo. Aquí se junta lo que está a la misma altura, se parte la página por donde no hay
//! nada y se reconocen las tablas por sus columnas. Una tabla sale como `| a | b |`, una fila por
//! línea: es lo que mejor entiende un modelo.

/// Una letra, o una palabra si la ha leído Windows de una imagen, ya en su sitio de la página.
#[derive(Debug, Clone)]
pub(super) struct Letter {
    pub text: String,
    pub x0: f64,
    pub x1: f64,
    /// La altura de la línea en la que se apoya; crece hacia abajo.
    pub y: f64,
    /// Su propio centro. En una imagen no siempre es el de su línea.
    pub middle: f64,
    /// Lo que mide de alto su letra.
    pub size: f64,
    /// Hacia dónde va escrita, en grados: 0 = como siempre.
    pub angle: i32,
}

/// Lo seguido de una línea, sin huecos grandes.
#[derive(Debug, Clone)]
struct Piece {
    text: String,
    x0: f64,
    x1: f64,
    y: f64,
    size: f64,
}

/// Franja vertical por la que no pasa nada.
type Gutter = (f64, f64);

/// Más divisiones que estas no las tiene una página de verdad.
const MAX_CUTS: usize = 12;
/// Un hueco así de ancho, en alturas de letra, ya no es de la misma frase.
const APART: f64 = 1.1;
/// Y desde este hay un espacio, aunque no esté escrito.
const SPACE: f64 = 0.16;

/// El texto de una página, en su orden.
pub(super) fn layout(letters: Vec<Letter>) -> String {
    let mut out = String::new();
    for group in by_angle(letters) {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        cut(pieces(group), &mut out, 0);
    }
    let end = out.trim_end().len();
    out.truncate(end);
    out
}

/// Lo girado va aparte y se lee enderezado. Primero, la dirección en la que hay más letras.
fn by_angle(letters: Vec<Letter>) -> Vec<Vec<Letter>> {
    let mut groups: Vec<(i32, Vec<Letter>)> = Vec::new();
    for letter in letters {
        match groups.iter_mut().find(|(angle, _)| *angle == letter.angle) {
            Some((_, group)) => group.push(letter),
            None => groups.push((letter.angle, vec![letter])),
        }
    }
    groups.sort_by_key(|(_, group)| std::cmp::Reverse(group.len()));
    let straight = |(angle, mut group): (i32, Vec<Letter>)| {
        if angle != 0 {
            let (sin, cos) = f64::from(-angle).to_radians().sin_cos();
            for letter in &mut group {
                let wide = letter.x1 - letter.x0;
                let (x, y) = (letter.x0, letter.y);
                letter.x0 = x * cos - y * sin;
                letter.y = x * sin + y * cos;
                letter.x1 = letter.x0 + wide;
            }
        }
        group
    };
    groups.into_iter().map(straight).collect()
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

/// Junta las letras en líneas, y cada línea en trozos.
fn pieces(mut letters: Vec<Letter>) -> Vec<Piece> {
    letters.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
    let mut lines: Vec<Vec<Letter>> = Vec::new();
    for letter in letters {
        let same = lines.last().is_some_and(|line| {
            let (first, middle) = (&line[0], &line[line.len() / 2]);
            (letter.y - middle.y).abs() < 0.35 * letter.size.min(first.size).max(2.0)
        });
        match lines.last_mut() {
            Some(line) if same => line.push(letter),
            _ => lines.push(vec![letter]),
        }
    }
    raise(&mut lines);
    lines.into_iter().flat_map(join).collect()
}

/// Los números de las notas y los exponentes van un poco más altos o más bajos que su línea, y más
/// pequeños: vuelven a ella.
fn raise(lines: &mut Vec<Vec<Letter>>) {
    let facts = |line: &[Letter]| {
        let size = median(line.iter().map(|letter| letter.size).collect()).unwrap_or(0.0);
        (line[line.len() / 2].y, size)
    };
    let mut at = 0;
    while at < lines.len() {
        let (y, size) = facts(&lines[at]);
        let small = lines[at].len() <= 12;
        let near = |other: usize, lines: &[Vec<Letter>]| {
            let (their_y, their_size) = facts(&lines[other]);
            let fits = lines[at].iter().all(|letter| {
                let free = |other: &Letter| {
                    other.text.trim().is_empty()
                        || other.x1 <= letter.x0 + 0.2 * size
                        || other.x0 >= letter.x1 - 0.2 * size
                };
                let beside = |other: &Letter| {
                    !other.text.trim().is_empty() && (letter.x0 - other.x1).abs() < 0.6 * their_size
                };
                lines[other].iter().all(free) && lines[other].iter().any(beside)
            });
            size < 0.8 * their_size && (y - their_y).abs() < 0.62 * their_size && fits
        };
        let home = [at.checked_add(1), at.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter(|&other| small && other < lines.len())
            .find(|&other| near(other, lines));
        match home {
            Some(home) => {
                let own = std::mem::take(&mut lines[at]);
                lines[home].extend(own);
                lines.remove(at);
            }
            None => at += 1,
        }
    }
}

/// El hueco desde el que hay un espacio en esa línea. En un título con las letras separadas a
/// propósito, el hueco de siempre entre letras no es un espacio.
fn space_in(line: &[Letter]) -> f64 {
    let written: Vec<&Letter> = line
        .iter()
        .filter(|letter| !letter.text.trim().is_empty())
        .collect();
    // De una imagen llegan palabras enteras: entre ellas siempre hay un espacio.
    let is_single = |text: &str| {
        let mut letters = text.chars();
        letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none()
    };
    let letters = written
        .iter()
        .filter(|letter| is_single(&letter.text))
        .count();
    if written.len() < 6 || letters * 10 < written.len() * 8 {
        return SPACE;
    }
    let gaps = written.windows(2).filter_map(|pair| {
        let gap = (pair[1].x0 - pair[0].x1) / pair[0].size.max(pair[1].size);
        (gap < APART).then_some(gap)
    });
    SPACE + median(gaps.collect()).unwrap_or(0.0).max(0.0)
}

fn join(mut line: Vec<Letter>) -> Vec<Piece> {
    line.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let space = space_in(&line);
    let mut done: Vec<Piece> = Vec::new();
    let mut now: Option<Piece> = None;
    let mut last: Option<(String, f64)> = None;
    let mut blank_before = false;
    for letter in line {
        if letter.text.trim().is_empty() {
            blank_before = true;
            continue;
        }
        // La misma letra dos veces casi en el mismo sitio es una negrita de mentira.
        let twice = last.as_ref().is_some_and(|(text, x)| {
            *text == letter.text && (letter.x0 - x).abs() < 0.12 * letter.size
        });
        if twice {
            continue;
        }
        last = Some((letter.text.clone(), letter.x0));
        match now.as_mut() {
            Some(piece) if letter.x0 - piece.x1 < APART * piece.size.max(letter.size) => {
                let gap = (letter.x0 - piece.x1) / piece.size.min(letter.size);
                if (gap > space || (blank_before && gap > 0.05)) && !piece.text.ends_with(' ') {
                    piece.text.push(' ');
                }
                piece.text.push_str(&letter.text);
                piece.x1 = piece.x1.max(letter.x1);
                piece.size = piece.size.max(letter.size);
            }
            _ => {
                done.extend(now.take());
                now = Some(Piece {
                    text: letter.text,
                    x0: letter.x0,
                    x1: letter.x1,
                    y: letter.y,
                    size: letter.size,
                });
            }
        }
        blank_before = false;
    }
    done.extend(now);
    if done.iter().any(|piece| is_rightward(&piece.text)) {
        for piece in &mut done {
            piece.text = from_the_right(&piece.text);
        }
    }
    done
}

/// Hebreo, árabe y las demás que se escriben de derecha a izquierda.
fn is_from_right(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}')
}

fn is_rightward(text: &str) -> bool {
    let count = |from_right: bool| {
        let letters = text.chars().filter(|c| c.is_alphabetic());
        letters.filter(|c| is_from_right(*c) == from_right).count()
    };
    count(true) > count(false)
}

/// Las letras están ordenadas de izquierda a derecha y se leen al revés, menos las cifras y las
/// palabras de otros alfabetos.
fn from_the_right(text: &str) -> String {
    if !text.chars().any(is_from_right) {
        return text.to_string();
    }
    let mut runs: Vec<(bool, String)> = Vec::new();
    for c in text.chars() {
        let kept = c.is_alphanumeric() && !is_from_right(c);
        // Los signos de dentro de una cifra se quedan con ella.
        match runs.last_mut() {
            Some((before, run)) if *before == kept => run.push(c),
            _ => runs.push((kept, c.to_string())),
        }
    }
    let turned = runs.into_iter().rev().map(|(kept, run)| {
        if kept {
            run
        } else {
            run.chars().rev().collect()
        }
    });
    turned.collect()
}

/// Franjas verticales de al menos `least` por las que no pasa nada.
fn gutters(pieces: &[&Piece], least: f64) -> Vec<Gutter> {
    let mut spans: Vec<Gutter> = pieces.iter().map(|piece| (piece.x0, piece.x1)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut found = Vec::new();
    let mut end: Option<f64> = None;
    for (from, to) in spans {
        if let Some(end) = end
            && from - end >= least
        {
            found.push((end, from));
        }
        end = Some(end.map_or(to, |end| end.max(to)));
    }
    found
}

/// Las filas de la página, cada una de izquierda a derecha.
fn rows(pieces: &[Piece]) -> Vec<Vec<&Piece>> {
    let mut sorted: Vec<&Piece> = pieces.iter().collect();
    sorted.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
    let mut rows: Vec<Vec<&Piece>> = Vec::new();
    for piece in sorted {
        match rows.last_mut() {
            Some(row) if (piece.y - row[0].y).abs() < 0.4 * piece.size => row.push(piece),
            _ => rows.push(vec![piece]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    }
    rows
}

/// ¿Es una columna de texto seguido, y no media tabla? Sus líneas la llenan de letra: las filas de
/// una tabla llegan igual de lejos, pero son huecos.
fn is_prose(side: &[Piece]) -> bool {
    let (from, to) = side.iter().fold((f64::MAX, f64::MIN), |(from, to), piece| {
        (from.min(piece.x0), to.max(piece.x1))
    });
    let lines = rows(side);
    if lines.len() < 4 {
        return false;
    }
    let width = |row: &[&Piece]| row.iter().map(|piece| piece.x1 - piece.x0).sum::<f64>();
    let full = lines
        .iter()
        .filter(|row| width(row) > 0.72 * (to - from))
        .count();
    let letters: usize = side.iter().map(|piece| piece.text.chars().count()).sum();
    full * 2 >= lines.len() && letters / lines.len() >= 18
}

/// Parte la página por sus columnas de texto y por sus huecos, de lo mayor a lo menor.
fn cut(pieces: Vec<Piece>, out: &mut String, depth: usize) {
    let Some(size) = median(pieces.iter().map(|piece| piece.size).collect()) else {
        return;
    };
    if depth < MAX_CUTS {
        let all: Vec<&Piece> = pieces.iter().collect();
        for (from, to) in gutters(&all, 0.9 * size) {
            let middle = (from + to) / 2.0;
            let (left, right): (Vec<Piece>, Vec<Piece>) =
                pieces.iter().cloned().partition(|it| it.x1 <= middle);
            if is_prose(&left) && is_prose(&right) {
                cut(left, out, depth + 1);
                cut(right, out, depth + 1);
                return;
            }
        }
        if let Some(y) = widest_gap(&rows(&pieces), size) {
            let (up, down): (Vec<Piece>, Vec<Piece>) = pieces.into_iter().partition(|it| it.y < y);
            cut(up, out, depth + 1);
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            cut(down, out, depth + 1);
            return;
        }
    }
    write(&pieces, size, out);
}

/// Por dónde separar dos bloques: el mayor hueco entre líneas, si destaca.
fn widest_gap(lines: &[Vec<&Piece>], size: f64) -> Option<f64> {
    let gaps: Vec<(f64, f64)> = lines
        .windows(2)
        .map(|pair| (pair[0][0].y, pair[1][0].y - pair[0][0].y))
        .collect();
    let usual = median(gaps.iter().map(|(_, gap)| *gap).collect())?;
    let (y, gap) = gaps.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    (gap > 1.55 * usual.max(size)).then_some(y + gap * 0.5)
}

/// En qué columna de la tabla cae.
fn column_of(between: &[Gutter], piece: &Piece) -> usize {
    let before = between.iter().filter(|(_, to)| piece.x0 >= to - 0.5);
    before.count()
}

/// ¿Cabe en una sola columna?
fn fits_in_one(between: &[Gutter], piece: &Piece) -> bool {
    let next = between.get(column_of(between, piece));
    next.is_none_or(|(from, _)| piece.x1 <= from + 0.5)
}

/// Hasta qué fila llega la tabla que empieza en `start`, y sus columnas: dos filas seguidas o más
/// partidas por las mismas franjas.
fn table_at(lines: &[Vec<&Piece>], start: usize, size: f64) -> Option<(usize, Vec<Gutter>)> {
    if lines[start].len() < 2 {
        return None;
    }
    let mut inside: Vec<&Piece> = Vec::new();
    let mut found: Option<(usize, Vec<Gutter>)> = None;
    let mut split = 0;
    for (at, row) in lines.iter().enumerate().skip(start) {
        if let [alone] = row[..] {
            // Una fila de una sola celda, o la segunda línea de una celda larga.
            let (_, between) = found.as_ref()?;
            let more = lines[at..].iter().take(3).any(|row| row.len() > 1);
            if !more || !fits_in_one(between, alone) {
                break;
            }
            continue;
        }
        inside.extend(row);
        split += 1;
        let between = gutters(&inside, 0.45 * size);
        let least = found
            .as_ref()
            .map_or(1, |(_, known)| known.len().div_ceil(2));
        if between.len() < least {
            break;
        }
        found = Some((at + 1, between));
    }
    found.filter(|_| split >= 2)
}

fn write(pieces: &[Piece], size: f64, out: &mut String) {
    let lines = rows(pieces);
    let mut at = 0;
    while at < lines.len() {
        if let Some((end, between)) = table_at(&lines, at, size) {
            for row in &lines[at..end] {
                let mut cells = vec![String::new(); between.len() + 1];
                for piece in row {
                    let cell = &mut cells[column_of(&between, piece)];
                    if !cell.is_empty() {
                        cell.push(' ');
                    }
                    cell.push_str(&piece.text.replace('|', "/"));
                }
                out.push_str("| ");
                out.push_str(&cells.join(" | "));
                out.push_str(" |\n");
            }
            at = end;
            continue;
        }
        let texts: Vec<&str> = lines[at].iter().map(|piece| piece.text.as_str()).collect();
        let text = texts.join("   ");
        // Una palabra partida al final de la línea se vuelve a juntar.
        if text.starts_with(char::is_lowercase)
            && let Some(before) = out.strip_suffix("-\n")
            && before.ends_with(char::is_alphabetic)
        {
            out.truncate(before.len());
        }
        out.push_str(&text);
        out.push('\n');
        at += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un texto letra a letra, cada una de media altura de ancho.
    fn typed(text: &str, x: f64, y: f64, size: f64, apart: f64) -> Vec<Letter> {
        let step = size * (0.5 + apart);
        let letters = text.chars().enumerate();
        let letters = letters.map(|(at, letter)| {
            let x0 = x + step * at as f64;
            Letter {
                text: letter.to_string(),
                x0,
                x1: x0 + size * 0.5,
                y,
                middle: y,
                size,
                angle: 0,
            }
        });
        letters.collect()
    }

    #[test]
    fn una_tabla_ancha_no_se_parte_en_dos_columnas() {
        let row = |at: usize, cells: [&str; 6]| {
            let places = [0.0, 60.0, 190.0, 420.0, 520.0, 640.0].into_iter();
            places
                .zip(cells)
                .flat_map(|(x, cell)| typed(cell, x, 20.0 * at as f64, 10.0, 0.0))
                .collect::<Vec<Letter>>()
        };
        let cells = [
            [
                "10014",
                "Ramón Peñalver",
                "666 269 637",
                "Vigo",
                "07/03/2026",
                "2.517,14 €",
            ],
            [
                "50524",
                "Pilar Beltrán",
                "621 184 245",
                "Bilbao",
                "11/09/2026",
                "1.694,42 €",
            ],
            [
                "79254",
                "Begoña Peñalver",
                "675 761 751",
                "Bilbao",
                "01/06/2026",
                "3.987,50 €",
            ],
            [
                "35686",
                "Tomás Ordóñez",
                "669 268 669",
                "Cádiz",
                "23/08/2026",
                "2.110,33 €",
            ],
            [
                "75421",
                "Dolores Beltrán",
                "612 992 794",
                "Murcia",
                "14/03/2026",
                "3.404,18 €",
            ],
        ];
        let letters = cells
            .iter()
            .enumerate()
            .flat_map(|(at, cells)| row(at, *cells));
        let wanted = cells.map(|cells| format!("| {} |", cells.join(" | ")));
        assert_eq!(layout(letters.collect()), wanted.join("\n"));
    }

    #[test]
    fn los_espacios_escritos_y_los_que_no() {
        // Sin espacio escrito: solo un hueco entre las dos palabras.
        let mut gap = typed("dos", 0.0, 10.0, 10.0, 0.0);
        gap.extend(typed("palabras", 18.0, 10.0, 10.0, 0.0));
        assert_eq!(layout(gap), "dos palabras");
        // Con el espacio escrito, aunque sea muy estrecho.
        let mut tight = typed("dos", 0.0, 10.0, 10.0, 0.0);
        tight.push(Letter {
            text: " ".to_string(),
            ..tight[2].clone()
        });
        tight.extend(typed("palabras", 16.0, 10.0, 10.0, 0.0));
        assert_eq!(layout(tight), "dos palabras");
        // Un título con las letras separadas a propósito es una palabra.
        assert_eq!(layout(typed("CONTRATO", 0.0, 10.0, 10.0, 0.3)), "CONTRATO");
        // Unas cifras así de separadas no lo son: serán columnas.
        assert_eq!(
            layout(typed("12345678", 0.0, 10.0, 10.0, 0.3)),
            "1 2 3 4 5 6 7 8"
        );
        // La misma letra pintada dos veces es una negrita.
        let mut bold = typed("ojo", 0.0, 10.0, 10.0, 0.0);
        bold.extend(typed("ojo", 0.4, 10.0, 10.0, 0.0));
        assert_eq!(layout(bold), "ojo");
    }

    #[test]
    fn el_numero_de_una_nota_vuelve_a_su_linea() {
        let mut line = typed("fianza", 0.0, 100.0, 10.0, 0.0);
        line.extend(typed("1", 30.5, 96.0, 6.0, 0.0));
        line.extend(typed("de dos meses", 38.0, 100.0, 10.0, 0.0));
        assert_eq!(layout(line), "fianza1 de dos meses");
        // Pero una línea pequeña, debajo y aparte, sigue siendo otra línea.
        let mut apart = typed("fianza", 0.0, 100.0, 10.0, 0.0);
        apart.extend(typed("Página 1 de 3", 0.0, 112.0, 6.0, 0.0));
        assert_eq!(layout(apart), "fianza\nPágina 1 de 3");
    }

    #[test]
    fn lo_girado_se_lee_enderezado_y_aparte() {
        let mut page = typed("Texto normal", 0.0, 100.0, 10.0, 0.0);
        // De abajo arriba, en el margen.
        for (at, letter) in "COPIA".chars().enumerate() {
            page.push(Letter {
                text: letter.to_string(),
                x0: 300.0,
                x1: 305.0,
                y: 200.0 - 5.0 * at as f64,
                middle: 0.0,
                size: 10.0,
                angle: 270,
            });
        }
        assert_eq!(layout(page), "Texto normal\n\nCOPIA");
    }

    #[test]
    fn el_hebreo_se_lee_de_derecha_a_izquierda() {
        // Como quedan en la página: la primera letra, a la derecha. Las cifras no se dan la vuelta.
        assert_eq!(layout(typed("25 םולש", 0.0, 10.0, 10.0, 0.0)), "שלום 25");
        assert_eq!(layout(typed("Hotel 25", 0.0, 10.0, 10.0, 0.0)), "Hotel 25");
    }

    #[test]
    fn una_palabra_partida_se_junta() {
        let mut page = typed("la modifi-", 0.0, 100.0, 10.0, 0.0);
        page.extend(typed("cación", 0.0, 112.0, 10.0, 0.0));
        page.extend(typed("A-", 0.0, 124.0, 10.0, 0.0));
        page.extend(typed("Norte", 0.0, 136.0, 10.0, 0.0));
        assert_eq!(layout(page), "la modificación\nA-\nNorte");
    }
}
