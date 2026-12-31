//! Comparar dos textos línea a línea (T8, fase 3a).
//!
//! Hace falta para dos cosas: enseñar qué cambia en un archivo, y escribirlo sin
//! tocar los saltos de línea de lo que no cambia. El modelo solo ve y escribe
//! `\n`; el archivo puede llevar `\r\n`, o los dos mezclados.
//!
//! El algoritmo es el de Myers (1986), el de `git diff`. Con dos textos muy
//! distintos no se busca lo que tengan en común: se da el trozo entero por
//! cambiado, que también es cierto.

use std::collections::HashMap;
use std::ops::Range;

/// Diferencias que se buscan, como mucho. Con más, casi nada es igual.
const MAX_EDITS: usize = 1_000;
/// Líneas iguales que se enseñan alrededor de un cambio.
const CONTEXT: usize = 3;

/// Una línea y cómo acaba: `\n`, `\r\n`, o nada si es la última y no lo lleva.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Line<'a> {
    text: &'a str,
    end: &'a str,
}

fn split(text: &str) -> Vec<Line<'_>> {
    text.split_inclusive('\n')
        .map(|line| {
            let body = line.strip_suffix('\n').unwrap_or(line);
            let body = if body.len() < line.len() {
                body.strip_suffix('\r').unwrap_or(body)
            } else {
                body
            };
            Line {
                text: body,
                end: &line[body.len()..],
            }
        })
        .collect()
}

/// El texto como lo ve el modelo: con `\n` y nada más.
pub(crate) fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Unas líneas de antes que dejan su sitio a unas de ahora.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    old: Range<usize>,
    new: Range<usize>,
}

/// Lo que cambia de un texto a otro. Entre un cambio y el siguiente, las líneas
/// son las mismas; que acaben en `\n` o en `\r\n` no cuenta, que a la última le
/// falte el salto, sí.
fn changes<'a>(old: &[Line<'a>], new: &[Line<'a>]) -> Vec<Change> {
    let same = |a: &Line, b: &Line| a.text == b.text && a.end.is_empty() == b.end.is_empty();
    let start = old
        .iter()
        .zip(new)
        .take_while(|(old, new)| same(old, new))
        .count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(old, new)| same(old, new))
        .count();
    let (old_end, new_end) = (old.len() - end, new.len() - end);

    let mut known = HashMap::new();
    let a = numbers(&old[start..old_end], &mut known);
    let b = numbers(&new[start..new_end], &mut known);

    let mut found = Vec::new();
    let (mut from_old, mut from_new) = (0, 0);
    let mut add = |old: Range<usize>, new: Range<usize>| {
        if !old.is_empty() || !new.is_empty() {
            found.push(Change {
                old: old.start + start..old.end + start,
                new: new.start + start..new.end + start,
            });
        }
    };
    for (in_old, in_new) in common(&a, &b).unwrap_or_default() {
        add(from_old..in_old, from_new..in_new);
        (from_old, from_new) = (in_old + 1, in_new + 1);
    }
    add(from_old..a.len(), from_new..b.len());
    found
}

/// Cada línea distinta, un número: compararlos es mucho más barato.
fn numbers<'a>(lines: &[Line<'a>], known: &mut HashMap<(&'a str, bool), u32>) -> Vec<u32> {
    lines
        .iter()
        .map(|line| {
            let next = known.len() as u32;
            *known
                .entry((line.text, line.end.is_empty()))
                .or_insert(next)
        })
        .collect()
}

/// Las líneas que siguen estando, por su sitio en cada texto; `None` si hay más de
/// [`MAX_EDITS`] diferencias.
fn common(a: &[u32], b: &[u32]) -> Option<Vec<(usize, usize)>> {
    if a.is_empty() || b.is_empty() {
        return Some(Vec::new());
    }
    let (n, m) = (a.len() as i32, b.len() as i32);
    let max = (a.len() + b.len()).min(MAX_EDITS) as i32;
    let at = |k: i32| (k + max + 1) as usize;
    let mut reach = vec![0_i32; 2 * max as usize + 3];
    // Cómo estaba `reach` antes de cada vuelta, solo la parte que se usó.
    let mut before: Vec<Vec<i32>> = Vec::new();
    for d in 0..=max {
        before.push(reach[at(-d - 1)..=at(d + 1)].to_vec());
        for k in (-d..=d).step_by(2) {
            let down = k == -d || (k != d && reach[at(k - 1)] < reach[at(k + 1)]);
            let mut x = if down {
                reach[at(k + 1)]
            } else {
                reach[at(k - 1)] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            reach[at(k)] = x;
            if x >= n && y >= m {
                return Some(walk_back(&before, n, m));
            }
        }
    }
    None
}

/// El camino que ha llegado al final, desandado.
fn walk_back(before: &[Vec<i32>], n: i32, m: i32) -> Vec<(usize, usize)> {
    let (mut x, mut y) = (n, m);
    let mut pairs = Vec::new();
    for (d, reach) in before.iter().enumerate().rev() {
        let d = d as i32;
        let at = |k: i32| (k + d + 1) as usize;
        let k = x - y;
        let down = k == -d || (k != d && reach[at(k - 1)] < reach[at(k + 1)]);
        let previous = if down { k + 1 } else { k - 1 };
        let from = reach[at(previous)];
        while x > from && y > from - previous {
            x -= 1;
            y -= 1;
            pairs.push((x as usize, y as usize));
        }
        if d > 0 {
            (x, y) = (from, from - previous);
        }
    }
    pairs.reverse();
    pairs
}

/// El texto nuevo como hay que escribirlo. Lo que no cambia queda idéntico, y las
/// líneas nuevas acaban como las de su alrededor.
pub(crate) fn restore(before: &str, after: &str) -> String {
    let (old, new) = (split(before), split(after));
    let mut text = String::with_capacity(after.len() + after.len() / 16);
    let keep = |text: &mut String, lines: &[Line]| {
        for line in lines {
            text.push_str(line.text);
            text.push_str(line.end);
        }
    };
    let mut from = 0;
    for change in changes(&old, &new) {
        keep(&mut text, &old[from..change.old.start]);
        from = change.old.end;
        // La línea a la que sustituye; si no hay, la de encima; si no, la de debajo.
        let above = old[..change.old.end]
            .iter()
            .rev()
            .chain(&old[change.old.end..])
            .map(|line| line.end)
            .find(|end| !end.is_empty())
            .unwrap_or("\n");
        for (at, line) in new[change.new.clone()].iter().enumerate() {
            text.push_str(line.text);
            if !line.end.is_empty() {
                let own = old[change.old.clone()].get(at).map(|line| line.end);
                text.push_str(own.filter(|end| !end.is_empty()).unwrap_or(above));
            }
        }
    }
    keep(&mut text, &old[from..]);
    text
}

/// Un trozo que cambia, con unas líneas alrededor, para enseñarlo.
///
/// Cada línea lleva delante lo que le pasa, como en `git diff`: un espacio si
/// sigue igual, `-` si se quita, `+` si se pone, y `\` si la de encima se queda
/// sin salto de línea al final.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Hunk {
    /// Número de su primera línea, antes y después. Empiezan en 1.
    pub old_start: usize,
    pub new_start: usize,
    pub lines: Vec<String>,
}

/// Lo que cambia entre dos textos, y cuántas líneas se ponen y se quitan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Diff {
    pub hunks: Vec<Hunk>,
    pub added: usize,
    pub removed: usize,
}

pub(crate) fn diff(before: &str, after: &str) -> Diff {
    let (old, new) = (split(before), split(after));
    let changes = changes(&old, &new);
    let mut result = Diff::default();
    let push = |lines: &mut Vec<String>, mark: char, line: &Line| {
        lines.push(format!("{mark}{}", line.text));
        if line.end.is_empty() {
            lines.push("\\".to_string());
        }
    };
    let mut at = 0;
    while at < changes.len() {
        // Los que están cerca van juntos: sus alrededores se tocarían.
        let mut last = at;
        while last + 1 < changes.len()
            && changes[last + 1].old.start - changes[last].old.end <= 2 * CONTEXT
        {
            last += 1;
        }
        let first = &changes[at];
        let lead = first.old.start.min(CONTEXT);
        let mut lines = Vec::new();
        let mut from = first.old.start - lead;
        for change in &changes[at..=last] {
            for line in &old[from..change.old.start] {
                push(&mut lines, ' ', line);
            }
            for line in &old[change.old.clone()] {
                push(&mut lines, '-', line);
            }
            for line in &new[change.new.clone()] {
                push(&mut lines, '+', line);
            }
            result.removed += change.old.len();
            result.added += change.new.len();
            from = change.old.end;
        }
        for line in &old[from..(from + CONTEXT).min(old.len())] {
            push(&mut lines, ' ', line);
        }
        result.hunks.push(Hunk {
            old_start: first.old.start - lead + 1,
            new_start: first.new.start - lead + 1,
            lines,
        });
        at = last + 1;
    }
    result
}

#[cfg(test)]
pub(crate) mod tests;
