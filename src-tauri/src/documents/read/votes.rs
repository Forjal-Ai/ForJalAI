//! Varias lecturas de la misma página, y lo que dicen la mayoría.
//!
//! Windows no dice cuándo duda: devuelve «10» por «lo» o un 3 por un 8 tan tranquilo. Pero al pintar
//! la página a otro tamaño se equivoca en otras palabras. Se junta lo que cada lectura ha visto en el
//! mismo sitio y se elige lo que más se repita, si lo dicen al menos dos.

use std::cmp::Reverse;

use super::layout::Letter;

/// Lo que ha visto cada lectura en un mismo sitio, de izquierda a derecha.
struct Spot {
    seen: Vec<Vec<Letter>>,
}

/// ¿Están las dos en el mismo sitio?
fn is_same_place(one: &Letter, other: &Letter) -> bool {
    let shared = one.x1.min(other.x1) - one.x0.max(other.x0);
    let small = (one.x1 - one.x0).min(other.x1 - other.x0).max(0.01);
    shared > 0.35 * small && (one.middle - other.middle).abs() < 0.4 * one.size.min(other.size)
}

/// Junta las lecturas por sitios. Una palabra puede tocar a dos de otra lectura, que la ha partido.
fn spots(reads: Vec<Vec<Letter>>) -> Vec<Spot> {
    let count = reads.len();
    let mut spots: Vec<Spot> = Vec::new();
    for (which, words) in reads.into_iter().enumerate() {
        for word in words {
            let mut home: Option<usize> = None;
            let mut at = 0;
            while at < spots.len() {
                let touches = spots[at].seen.iter().enumerate().any(|(other, seen)| {
                    other != which && seen.iter().any(|known| is_same_place(known, &word))
                });
                match (touches, home) {
                    (true, None) => {
                        home = Some(at);
                        at += 1;
                    }
                    // Toca a dos: son el mismo sitio.
                    (true, Some(home)) => {
                        let other = spots.remove(at);
                        for (mine, theirs) in spots[home].seen.iter_mut().zip(other.seen) {
                            mine.extend(theirs);
                        }
                    }
                    (false, _) => at += 1,
                }
            }
            let home = home.unwrap_or_else(|| {
                spots.push(Spot {
                    seen: vec![Vec::new(); count],
                });
                spots.len() - 1
            });
            spots[home].seen[which].push(word);
        }
    }
    for spot in &mut spots {
        for words in &mut spot.seen {
            words.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        }
    }
    spots
}

fn joined(words: &[Letter], between: &str) -> String {
    let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
    texts.join(between)
}

impl Spot {
    /// Lo que se queda. La primera lectura es la que más acierta sola: en caso de duda, ella.
    fn elected(self) -> Vec<Letter> {
        let votes: Vec<usize> = (0..self.seen.len())
            .filter(|&at| !self.seen[at].is_empty())
            .collect();
        for between in [" ", ""] {
            let texts: Vec<String> = votes
                .iter()
                .map(|&at| joined(&self.seen[at], between))
                .collect();
            let agreed = |text: &String| texts.iter().filter(|other| *other == text).count();
            // Entre las que dicen lo mismo, la que no ha partido la palabra. Y a empate de votos, lo que
            // haya dicho antes una.
            let best = votes
                .iter()
                .zip(&texts)
                .enumerate()
                .filter(|(_, (_, text))| agreed(text) > 1)
                .min_by_key(|(order, (at, text))| {
                    let said = texts.iter().position(|other| other == *text);
                    (Reverse(agreed(text)), said, self.seen[**at].len(), *order)
                });
            if let Some((_, (&at, _))) = best {
                return self.seen.into_iter().nth(at).unwrap_or_default();
            }
        }
        // Lo que solo ha visto una puede ser una mancha.
        if let [only] = votes[..] {
            let words = self.seen.into_iter().nth(only).unwrap_or_default();
            let text = joined(&words, "");
            let letters = text.chars().filter(|c| c.is_alphanumeric()).count();
            return if letters * 2 > text.chars().count() {
                words
            } else {
                Vec::new()
            };
        }
        let voted = self.letter_by_letter(&votes);
        let mut seen = self.seen.into_iter();
        let mut first = votes
            .first()
            .and_then(|&at| seen.nth(at))
            .unwrap_or_default();
        if let (Some(text), [word]) = (voted, &mut first[..]) {
            word.text = text;
        }
        first
    }

    /// Cada una dice algo distinto, pero al menos tres del mismo largo que la primera: se vota cada
    /// letra.
    fn letter_by_letter(&self, votes: &[usize]) -> Option<String> {
        let mut texts: Vec<Vec<char>> = votes
            .iter()
            .map(|&at| joined(&self.seen[at], "").chars().collect())
            .collect();
        let long = texts.first()?.len();
        texts.retain(|text| text.len() == long);
        if texts.len() < 3 {
            return None;
        }
        let voted = (0..long).map(|at| {
            let times = |letter: char| texts.iter().filter(|text| text[at] == letter).count();
            // A igualdad de votos, la primera que lo diga.
            let letters = texts.iter().rev().map(|text| text[at]);
            letters.max_by_key(|&letter| times(letter)).unwrap_or(' ')
        });
        Some(voted.collect())
    }
}

/// Lo que dicen entre todas, y en cuántos sitios de cada cien no estaban de acuerdo las dos primeras.
pub(super) fn agree(reads: Vec<Vec<Letter>>) -> Vec<Letter> {
    spots(reads).into_iter().flat_map(Spot::elected).collect()
}

/// ¿Dicen lo mismo en todas partes? Entonces no hace falta preguntar a una tercera.
pub(super) fn is_unanimous(one: &[Letter], other: &[Letter]) -> bool {
    let spots = spots(vec![one.to_vec(), other.to_vec()]);
    let same = |spot: &Spot| joined(&spot.seen[0], " ") == joined(&spot.seen[1], " ");
    spots.iter().all(same)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f64, y: f64) -> Letter {
        Letter {
            text: text.to_string(),
            x0: x,
            x1: x + 5.0 * text.chars().count() as f64,
            y,
            middle: y - 3.0,
            size: 10.0,
            angle: 0,
        }
    }

    fn texts(mut words: Vec<Letter>) -> Vec<String> {
        words.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        words.into_iter().map(|word| word.text).collect()
    }

    #[test]
    fn vale_lo_que_dicen_dos() {
        let reads = |one: &str, two: &str, three: &str| {
            let read = |text: &str| vec![word(text, 0.0, 10.0)];
            texts(agree(vec![read(one), read(two), read(three)]))
        };
        assert_eq!(reads("10", "lo", "lo"), ["lo"]);
        assert_eq!(reads("lo", "10", "lo"), ["lo"]);
        // Cada una dice una cosa: se vota cada letra.
        assert_eq!(reads("1.834", "1.284", "1.235"), ["1.234"]);
        // Ni así: la primera es la que más acierta sola.
        assert_eq!(reads("uno", "dos o", "tres"), ["uno"]);
    }

    #[test]
    fn con_cinco_vale_lo_que_mas_se_repite() {
        let reads = |texts: [&str; 5]| {
            let read = |text: &str| vec![word(text, 0.0, 10.0)];
            let all = agree(texts.map(read).to_vec());
            all.into_iter().map(|word| word.text).collect::<String>()
        };
        // Tres contra dos, aunque los dos vayan delante.
        let wanted = "2534,39";
        assert_eq!(reads(["253439", "253439", wanted, wanted, wanted]), wanted);
        // Dos contra dos: lo que dijo antes una.
        assert_eq!(reads(["9", "12", "13", "13", "12"]), "12");
        // Cada una, una cosa: letra a letra, con las que miden lo mismo.
        assert_eq!(reads(["1.834", "1.284", "1.235", "12", "l.234"]), "1.234");
    }

    #[test]
    fn una_palabra_partida_por_una_se_queda_entera() {
        let split = vec![word("Di", 0.0, 10.0), word("sco", 10.5, 10.0)];
        let whole = vec![word("Disco", 0.0, 10.0)];
        let reads = vec![split.clone(), whole.clone(), whole.clone()];
        assert_eq!(texts(agree(reads)), ["Disco"]);
        // Aunque solo la vea entera una.
        assert_eq!(
            texts(agree(vec![split.clone(), whole, split])),
            ["Di", "sco"]
        );
    }

    #[test]
    fn lo_que_solo_ve_una_vale_si_son_letras() {
        let base = vec![word("Total", 0.0, 10.0)];
        let mut with_number = base.clone();
        with_number.push(word("7", 60.0, 10.0));
        let mut with_stain = base.clone();
        with_stain.push(word("~'", 90.0, 10.0));
        let reads = vec![base, with_number, with_stain];
        assert_eq!(texts(agree(reads)), ["Total", "7"]);
    }

    #[test]
    fn si_las_dos_primeras_coinciden_no_hace_falta_otra() {
        let one = vec![word("a", 0.0, 10.0), word("b", 30.0, 10.0)];
        let mut other = one.clone();
        assert!(is_unanimous(&one, &other));
        other[1].text = "8".to_string();
        assert!(!is_unanimous(&one, &other));
        other.pop();
        assert!(!is_unanimous(&one, &other));
    }

    #[test]
    fn dos_filas_seguidas_no_son_el_mismo_sitio() {
        let read = vec![word("12", 0.0, 10.0), word("13", 0.0, 21.0)];
        let all = agree(vec![read.clone(), read.clone(), read]);
        assert_eq!(all.len(), 2);
    }
}
