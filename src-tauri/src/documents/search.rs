//! Buscar en un documento que no le cabe entero al modelo.
//!
//! Se busca por raíces y no hace falta que estén todas las palabras: el modelo pregunta «vacaciones
//! mínimas al año» y el texto dice «vacaciones anuales retribuidas». Medido el 2026-12-27 con las 98
//! páginas del Estatuto de los Trabajadores: exigiendo todas las palabras, gpt-oss acertaba 7 de 9
//! preguntas; así, las 9, y también Ornith.

use super::plain::{plain, plain_letter};

/// Páginas que se enseñan, y lo que se copia de cada una.
const MAX_FOUND: usize = 6;
const SNIPPET: usize = 300;
/// Lo que se puede leer de un vistazo: ahí es donde deben estar juntas las palabras.
const WINDOW: usize = 260;
/// Lo que manda ese trozo, frente a lo que sale en la página entera.
const CLOSE_WEIGHT: f64 = 1.6;
/// De BM25: a la décima vez que sale una palabra ya no dice nada nuevo, y una página larga no gana
/// solo por serlo.
const REPEATED: f64 = 1.2;
const BY_LENGTH: f64 = 0.75;

/// Palabras que están en todas partes.
const EMPTY: [&str; 62] = [
    "para",
    "como",
    "cual",
    "cuales",
    "cuanto",
    "cuanta",
    "cuantos",
    "cuantas",
    "donde",
    "cuando",
    "desde",
    "hasta",
    "entre",
    "sobre",
    "este",
    "esta",
    "estos",
    "estas",
    "los",
    "las",
    "del",
    "que",
    "con",
    "por",
    "una",
    "uno",
    "unos",
    "unas",
    "sus",
    "son",
    "hay",
    "mas",
    "sin",
    "the",
    "and",
    "for",
    "are",
    "was",
    "what",
    "which",
    "when",
    "where",
    "how",
    "many",
    "much",
    "from",
    "with",
    "that",
    "this",
    "does",
    "document",
    "documento",
    "archivo",
    "pagina",
    "paginas",
    "dice",
    "pone",
    "habla",
    "acerca",
    "trata",
    "about",
    "has",
];

/// Un trozo de un documento, y cómo decir dónde está.
pub(super) struct Part<'a> {
    pub place: String,
    pub text: &'a str,
}

/// Dónde se habla de algo.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Found {
    pub places: Vec<(String, String)>,
    /// En cuántas partes sale alguna de las palabras.
    pub total: usize,
    /// Las que no salen en ninguna.
    pub absent: Vec<String>,
}

struct Word {
    written: String,
    root: Vec<char>,
}

fn words(question: &str) -> Vec<Word> {
    let mut all: Vec<Word> = Vec::new();
    for word in question.split(|c: char| !c.is_alphanumeric()) {
        let own = plain(word);
        let size = own.chars().count();
        // Un número corto sí dice algo: el artículo 38.
        let is_number = own.chars().any(|c| c.is_ascii_digit());
        if (size < 3 && !is_number) || EMPTY.contains(&own.as_str()) {
            continue;
        }
        let kept = if is_number {
            size
        } else {
            size.saturating_sub(3).max(4)
        };
        let root: Vec<char> = own.chars().take(kept).collect();
        if all.iter().all(|known| known.root != root) {
            all.push(Word {
                written: word.to_string(),
                root,
            });
        }
    }
    all
}

/// Dónde empieza una palabra con esa raíz. Un número tiene que estar entero.
fn places_of(root: &[char], text: &[char]) -> Vec<usize> {
    let is_number = root.iter().any(char::is_ascii_digit);
    let mut found = Vec::new();
    for at in 0..text.len().saturating_sub(root.len().saturating_sub(1)) {
        if text[at..].starts_with(root)
            && (at == 0 || !text[at - 1].is_alphanumeric())
            && (!is_number
                || !text
                    .get(at + root.len())
                    .is_some_and(|c| c.is_alphanumeric()))
        {
            found.push(at);
        }
    }
    found
}

/// Un título pesa más, y una línea del índice («Vacaciones ..... 41»), menos: dice dónde está, no qué.
fn weight_of_line(text: &[char], at: usize) -> f64 {
    let start = text[..at]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |line| line + 1);
    let end = text[at..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(text.len(), |line| at + line);
    let line: String = text[start..end.min(start + 300)].iter().collect();
    let line = line.trim_start();
    if line.contains("....") || line.contains(". . .") {
        return 0.4;
    }
    let named = [
        "articulo",
        "seccion",
        "capitulo",
        "titulo",
        "disposicion",
        "clausula",
        "anexo",
    ];
    let is_title = line.starts_with('#')
        || named.iter().any(|name| line.starts_with(name))
        || line.split_once(['.', ')']).is_some_and(|(before, _)| {
            !before.is_empty() && before.len() <= 3 && before.bytes().all(|c| c.is_ascii_digit())
        });
    if is_title { 1.5 } else { 1.0 }
}

/// El trozo en el que están más juntas las palabras que más dicen: cuánto pesa y dónde empieza.
fn best_window(places: &[Vec<usize>], rarity: &[f64], text: &[char]) -> (f64, usize) {
    let mut all: Vec<(usize, usize)> = places
        .iter()
        .enumerate()
        .flat_map(|(word, places)| places.iter().map(move |place| (*place, word)))
        .collect();
    all.sort_unstable();
    let mut best = (0.0, 0);
    let mut inside = vec![0usize; rarity.len()];
    let (mut weight, mut end) = (0.0, 0);
    for (at, (place, word)) in all.iter().enumerate() {
        while let Some((next, other)) = all.get(end).filter(|(next, _)| next - place < WINDOW) {
            let _ = next;
            if inside[*other] == 0 {
                weight += rarity[*other];
            }
            inside[*other] += 1;
            end += 1;
        }
        // Solo se mira la línea de los que pueden ganar: es lo que más cuesta.
        if weight * 1.5 > best.0 {
            let own = weight * weight_of_line(text, *place);
            if own > best.0 {
                best = (own, *place);
            }
        }
        debug_assert!(end > at);
        inside[*word] -= 1;
        if inside[*word] == 0 {
            weight -= rarity[*word];
        }
    }
    best
}

fn snippet(text: &str, at: usize) -> String {
    let start = at.saturating_sub(SNIPPET / 5);
    let piece: String = text.chars().skip(start).take(SNIPPET).collect();
    piece.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn search(question: &str, parts: &[Part<'_>]) -> Found {
    let words = words(question);
    if words.is_empty() || parts.is_empty() {
        return Found::default();
    }
    let texts: Vec<Vec<char>> = parts
        .iter()
        .map(|part| part.text.chars().map(plain_letter).collect())
        .collect();
    let places: Vec<Vec<Vec<usize>>> = texts
        .iter()
        .map(|text| {
            words
                .iter()
                .map(|word| places_of(&word.root, text))
                .collect()
        })
        .collect();
    let count = parts.len() as f64;
    let usual = texts.iter().map(Vec::len).sum::<usize>() as f64 / count;
    // Cuanto en menos partes sale una palabra, más dice.
    let rarity: Vec<f64> = (0..words.len())
        .map(|word| {
            let with = places
                .iter()
                .filter(|places| !places[word].is_empty())
                .count() as f64;
            if with == 0.0 {
                0.0
            } else {
                (1.0 + (count - with + 0.5) / (with + 0.5)).ln()
            }
        })
        .collect();
    let mut found: Vec<(f64, usize, usize)> = Vec::new();
    for (at, (text, places)) in texts.iter().zip(&places).enumerate() {
        let long = 1.0 - BY_LENGTH + BY_LENGTH * text.len() as f64 / usual.max(1.0);
        let score: f64 = places
            .iter()
            .zip(&rarity)
            .map(|(places, rarity)| {
                let times = places.len() as f64;
                rarity * times * (REPEATED + 1.0) / (times + REPEATED * long)
            })
            .sum();
        if score > 0.0 {
            let (close, place) = best_window(places, &rarity, text);
            found.push((score + CLOSE_WEIGHT * close, at, place));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let absent = words
        .iter()
        .zip(&rarity)
        .filter(|(_, rarity)| **rarity == 0.0);
    Found {
        total: found.len(),
        absent: absent.map(|(word, _)| word.written.clone()).collect(),
        places: found
            .iter()
            .take(MAX_FOUND)
            .map(|(_, at, place)| (parts[*at].place.clone(), snippet(parts[*at].text, *place)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searched(question: &str, pages: &[&str]) -> Found {
        let parts: Vec<Part<'_>> = pages
            .iter()
            .enumerate()
            .map(|(at, text)| Part {
                place: format!("pág. {}", at + 1),
                text,
            })
            .collect();
        search(question, &parts)
    }

    fn first(question: &str, pages: &[&str]) -> String {
        searched(question, pages).places.remove(0).0
    }

    #[test]
    fn encuentra_con_otras_palabras_y_sin_tildes() {
        let pages = [
            "El objeto del contrato es una nave industrial.",
            "Artículo 38. Vacaciones anuales. El periodo de vacaciones retribuidas no será inferior \
             a treinta días naturales.",
            "Las obras se harán en vacaciones del personal.",
        ];
        assert_eq!(
            first("¿Cuántas VACACIÓNES mínimas al año?", &pages),
            "pág. 2"
        );
        assert_eq!(first("articulo 38", &pages), "pág. 2");
        let found = searched("vacaciones y teletrabajo", &pages);
        assert_eq!(
            (found.total, found.absent),
            (2, vec!["teletrabajo".to_string()])
        );
    }

    #[test]
    fn el_indice_no_gana_a_la_pagina_que_lo_explica() {
        let index = "Índice\nVacaciones anuales ........ 41\nPermiso por matrimonio ....... 38";
        let real = "Artículo 37\nEl trabajador tendrá quince días naturales en caso de matrimonio, \
                    y ese permiso será retribuido.";
        assert_eq!(
            first("permiso por matrimonio", &[index, "nada", real]),
            "pág. 3"
        );
    }

    #[test]
    fn juntas_dicen_mas_que_repartidas() {
        let far = format!("fianza {} devolución", "relleno ".repeat(80));
        let near = "La devolución de la fianza será en treinta días.";
        assert_eq!(first("devolución fianza", &[&far, near]), "pág. 2");
    }

    #[test]
    fn un_numero_tiene_que_estar_entero() {
        let pages = ["El artículo 380 habla de otra cosa.", "Lo dice el 38."];
        assert_eq!(searched("38", &pages).places.len(), 1);
        assert_eq!(first("38", &pages), "pág. 2");
    }

    #[test]
    fn el_trozo_que_se_ensena_es_el_que_lo_dice() {
        let long = format!(
            "{}\nEl plazo es de diez días.\n{}",
            "uno ".repeat(500),
            "dos ".repeat(500)
        );
        let found = searched("plazo", &[&long]);
        assert!(
            found.places[0].1.contains("El plazo es de diez días."),
            "{found:?}"
        );
        assert!(found.places[0].1.chars().count() <= SNIPPET);
    }

    #[test]
    fn sin_nada_que_buscar_no_encuentra_nada() {
        assert_eq!(searched("¿cuál de los?", &["algo"]), Found::default());
        assert_eq!(searched("algo", &[]), Found::default());
        assert_eq!(searched("x", &["", "\n"]), Found::default());
        // Letras raras y textos vacíos, en cualquier sitio.
        for text in ["", "ñ", "İİİ", "a\u{300}b", "𝕏𝕐 zeta", "\n\n#"] {
            let _ = searched("zeta ñandú İstanbul 7", &[text, "zeta"]);
        }
    }
}
