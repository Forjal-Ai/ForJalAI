//! El lector de texto que trae Windows (`Windows.Media.Ocr`), para las páginas escaneadas.
//!
//! No descarga nada ni sale del equipo, y funciona dentro del encierro. Lee en los idiomas que
//! tenga puestos Windows. Medido el 2026-12-27: entre 0,1 y 0,25 segundos por página, con el 96 al
//! 99 % de las palabras exactas.

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

use super::layout::Letter;

/// Cuánto más mide una letra entera que lo que se ve de ella.
pub(super) const TALLER: f64 = 1.35;

/// Una página en grises: un byte por punto.
pub(super) struct Picture {
    pub width: usize,
    pub height: usize,
    pub gray: Vec<u8>,
}

impl Picture {
    /// Más grande o más pequeña. Cada punto nuevo sale de los cuatro que tiene alrededor; al reducir
    /// a menos de la mitad se perderían los trazos finos, así que se hace en varios pasos.
    pub(super) fn scaled(&self, scale: f64) -> Self {
        if scale < 0.5 {
            return self.scaled(0.5).scaled(scale * 2.0);
        }
        let side = |long: usize| ((long as f64 * scale).round() as usize).max(1);
        let (width, height) = (side(self.width), side(self.height));
        // De qué puntos sale cada uno, y cuánto del segundo.
        let sources = |long: usize, new: usize| -> Vec<(usize, usize, f32)> {
            let ratio = long as f32 / new as f32;
            (0..new)
                .map(|at| {
                    let from = ((at as f32 + 0.5) * ratio - 0.5).clamp(0.0, (long - 1) as f32);
                    let low = from as usize;
                    (low, (low + 1).min(long - 1), from - low as f32)
                })
                .collect()
        };
        let columns = sources(self.width, width);
        let mut gray = Vec::with_capacity(width * height);
        for (top, bottom, down) in sources(self.height, height) {
            let row = |at: usize| &self.gray[at * self.width..(at + 1) * self.width];
            let (top, bottom) = (row(top), row(bottom));
            gray.extend(columns.iter().map(|&(left, right, across)| {
                let mix = |row: &[u8]| {
                    f32::from(row[left]) * (1.0 - across) + f32::from(row[right]) * across
                };
                (mix(top) * (1.0 - down) + mix(bottom) * down).round() as u8
            }));
        }
        Self {
            width,
            height,
            gray,
        }
    }

    /// Cuántos puntos hay de cada gris.
    fn count(&self) -> [usize; 256] {
        let mut many = [0; 256];
        for &dot in &self.gray {
            many[usize::from(dot)] += 1;
        }
        many
    }

    /// ¿Es una captura de pantalla? Su fondo es todo del mismo color: más del 90 % de los puntos en las
    /// que se probaron. En la foto de un papel no llegaba al 10.
    pub(super) fn is_screen(&self) -> bool {
        let many = self.count();
        let ground = (0..many.len()).max_by_key(|&at| many[at]).unwrap_or(0);
        let near = ground.saturating_sub(2)..=(ground + 2).min(255);
        many[near].iter().sum::<usize>() * 2 > self.gray.len()
    }

    /// Con más contraste: el fondo, blanco, y la letra, negra, aunque fuera clara sobre oscuro.
    pub(super) fn bold(mut self) -> Self {
        let mut many = self.count();
        let half = self.gray.len() / 2;
        if many[..128].iter().sum::<usize>() > half {
            for dot in &mut self.gray {
                *dot = 255 - *dot;
            }
            many.reverse();
        }
        // El gris que tienen, por orden, tantos puntos.
        let reached = |mut left: usize| {
            let at = many.iter().position(|&count| {
                let is_here = count > left;
                left = left.saturating_sub(count);
                is_here
            });
            at.unwrap_or(255) as f32
        };
        let (dark, light) = (reached(self.gray.len() / 200), reached(half));
        if dark >= light {
            return self;
        }
        let shades: Vec<u8> = (0..256)
            .map(|dot| {
                let share = ((dot as f32 - dark) / (light - dark)).clamp(0.0, 1.0);
                (share.powf(1.8) * 255.0) as u8
            })
            .collect();
        for dot in &mut self.gray {
            *dot = shades[usize::from(*dot)];
        }
        self
    }

    /// Girada un cuarto de vuelta a la derecha.
    fn turned(&self) -> Self {
        let mut gray = Vec::with_capacity(self.gray.len());
        for x in 0..self.width {
            let column = (0..self.height).rev().map(|y| y * self.width + x);
            gray.extend(column.filter_map(|at| self.gray.get(at)));
        }
        Self {
            width: self.height,
            height: self.width,
            gray,
        }
    }
}

/// Lo leído en una imagen, y lo que mide de alto una palabra corriente, en puntos.
#[derive(Debug, Default)]
pub(super) struct Seen {
    pub words: Vec<Letter>,
    pub height: f64,
    /// Lo torcida que estaba, en grados. Las palabras vienen ya enderezadas.
    pub tilt: f64,
}

impl Seen {
    /// Palabras que parecen palabras: de una foto salen letras sueltas.
    pub(super) fn real_words(&self) -> usize {
        let real = |word: &&Letter| word.text.chars().filter(|c| c.is_alphanumeric()).count() > 2;
        self.words.iter().filter(real).count()
    }
}

pub(super) struct Eye {
    engine: OcrEngine,
    longest: usize,
    spanish: bool,
}

impl Eye {
    /// `None` = este Windows no tiene ningún idioma con el que leer.
    pub(super) fn open() -> Option<Self> {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
        let language = engine.RecognizerLanguage().and_then(|it| it.LanguageTag());
        Some(Self {
            spanish: language.is_ok_and(|tag| tag.to_string().starts_with("es")),
            engine,
            longest: OcrEngine::MaxImageDimension().ok()? as usize,
        })
    }

    /// Lo que Windows confunde siempre y no puede ser otra cosa.
    pub(super) fn mended(&self, word: &str) -> String {
        mended(word, self.spanish)
    }

    pub(super) fn fits(&self, width: usize, height: usize) -> bool {
        width.max(height) <= self.longest
    }

    /// Lee la imagen. Si no encuentra casi nada, prueba a girarla: un escáner deja a menudo las
    /// páginas de lado, y Windows solo endereza lo que está un poco torcido.
    pub(super) fn read(&self, picture: &Picture) -> Option<Seen> {
        const FEW: usize = 8;
        let mut best = self.look(picture)?;
        let mut turned = None;
        for _ in 0..3 {
            if best.real_words() >= FEW {
                break;
            }
            let next = turned.as_ref().unwrap_or(picture).turned();
            let seen = self.look(&next)?;
            if seen.real_words() > best.real_words() {
                best = seen;
            }
            turned = Some(next);
        }
        Some(best)
    }

    fn look(&self, picture: &Picture) -> Option<Seen> {
        let (width, height) = (
            i32::try_from(picture.width).ok()?,
            i32::try_from(picture.height).ok()?,
        );
        let see = || -> windows_core::Result<Seen> {
            let writer = DataWriter::new()?;
            writer.WriteBytes(&picture.gray)?;
            let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                &writer.DetachBuffer()?,
                BitmapPixelFormat::Gray8,
                width,
                height,
            )?;
            let found = self.engine.RecognizeAsync(&bitmap)?.join()?;
            let mut seen = Seen {
                // Si no la ha visto torcida, no dice nada.
                tilt: found
                    .TextAngle()
                    .and_then(|angle| angle.Value())
                    .unwrap_or(0.0),
                ..Seen::default()
            };
            let mut heights = Vec::new();
            for line in &found.Lines()? {
                let mut words = Vec::new();
                for word in &line.Words()? {
                    let area = word.BoundingRect()?;
                    let mut text = word.Text()?.to_string();
                    // Suelta detrás de una cifra, una É es el signo del euro.
                    let is_after_number = words.last().is_some_and(|(before, _): &(String, _)| {
                        before.ends_with(|c: char| c.is_ascii_digit())
                    });
                    if text == "É" && is_after_number {
                        text = "€".to_string();
                    }
                    words.push((text, area));
                }
                let middle = |mut values: Vec<f32>| {
                    values.sort_by(f32::total_cmp);
                    values.get(values.len() / 2).copied().unwrap_or(0.0)
                };
                // La línea en la que se apoyan: la de casi todas, sin las que bajan de ella.
                let base = middle(words.iter().map(|(_, area)| area.Y + area.Height).collect());
                let tall = middle(words.iter().map(|(_, area)| area.Height).collect());
                heights.push(f64::from(tall));
                seen.words
                    .extend(words.into_iter().map(|(text, area)| Letter {
                        text,
                        x0: f64::from(area.X),
                        x1: f64::from(area.X + area.Width),
                        y: f64::from(base),
                        middle: f64::from(area.Y + area.Height / 2.0),
                        // De una letra se ve el cuerpo, que es menos que su altura entera.
                        size: f64::from(tall) * TALLER,
                        angle: 0,
                    }));
            }
            heights.sort_by(f64::total_cmp);
            seen.height = heights.get(heights.len() / 2).copied().unwrap_or(0.0);
            Ok(seen)
        };
        see().ok()
    }
}

/// Una I mayúscula, una ele y un uno se imprimen igual, y una O y un cero, casi.
fn mended(word: &str, spanish: bool) -> String {
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let doubtful = word
        .chars()
        .filter(|c| matches!(c, 'O' | 'o' | 'l' | 'I'))
        .count();
    let is_number = word
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, 'O' | 'o' | 'l' | 'I' | '.' | ',' | '/' | '-'));
    if is_number && doubtful > 0 && digits > 1 && digits >= doubtful * 2 {
        return word.replace(['O', 'o'], "0").replace(['l', 'I'], "1");
    }
    // Detrás de una cifra no va una É: es el signo del euro.
    if let Some(number) = word.strip_suffix('É')
        && number.ends_with(|c: char| c.is_ascii_digit())
    {
        return format!("{number}€");
    }
    if spanish {
        match word {
            "EI" => return "El".to_string(),
            "Ia" | "Ias" | "Io" | "Ios" => return word.replacen('I', "l", 1),
            _ => {}
        }
    }
    // Detrás de una minúscula no hay una I mayúscula.
    let mut before = ' ';
    let letters = word.chars().map(|letter| {
        let is_l = letter == 'I' && before.is_lowercase();
        before = letter;
        if is_l { 'l' } else { letter }
    });
    letters.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrige_solo_lo_que_no_puede_ser_otra_cosa() {
        for (seen, wanted) in [
            ("eI", "el"),
            ("sueIo", "suelo"),
            ("EI", "El"),
            ("Ias", "las"),
            ("2O26", "2026"),
            ("l.234,56", "1.234,56"),
            ("2.421,39É", "2.421,39€"),
            ("CAFÉ", "CAFÉ"),
            // Siglas, códigos y palabras que se parecen.
            ("AI", "AI"),
            ("B1O", "B1O"),
            ("Il", "Il"),
            ("Olmo", "Olmo"),
            ("1O", "1O"),
        ] {
            assert_eq!(mended(seen, true), wanted, "{seen}");
        }
        assert_eq!(mended("EI", false), "EI");
    }

    #[test]
    fn cambiar_de_tamano_no_mueve_lo_que_se_ve() {
        // Una raya negra en la tercera columna de seis.
        let row = [255, 255, 0, 255, 255, 255];
        let picture = Picture {
            width: 6,
            height: 4,
            gray: row.repeat(4),
        };
        let same = picture.scaled(1.0);
        assert_eq!((same.width, same.height, &same.gray), (6, 4, &picture.gray));
        let large = picture.scaled(2.0);
        assert_eq!((large.width, large.height, large.gray.len()), (12, 8, 96));
        let darkest = |picture: &Picture| {
            let row = &picture.gray[..picture.width];
            let at = (0..row.len()).min_by_key(|at| row[*at]).unwrap();
            (at as f64 + 0.5) / row.len() as f64
        };
        assert!(
            (darkest(&large) - 2.5 / 6.0).abs() < 0.1,
            "{}",
            darkest(&large)
        );
        // Muy pequeña: en dos pasos, y la raya sigue notándose.
        let small = picture.scaled(0.34);
        assert_eq!((small.width, small.height), (2, 1));
        assert!(small.gray[0] < 240, "{:?}", small.gray);
    }

    #[test]
    fn mas_contraste_deja_la_letra_negra_y_el_fondo_blanco() {
        // Veinte puntos: tres de letra, uno de su borde y lo demás, fondo.
        let shot = |ground: u8, edge: u8, letter: u8| Picture {
            width: 20,
            height: 1,
            gray: [&[letter; 3][..], &[edge], &[ground; 16]].concat(),
        };
        for (ground, edge, letter) in [(244, 180, 60), (20, 90, 200)] {
            let picture = shot(ground, edge, letter);
            assert!(picture.is_screen());
            let gray = picture.bold().gray;
            assert_eq!((gray[0], gray[19]), (0, 255), "{ground} {letter}");
            // El borde se queda entre los dos.
            assert!((1..255).contains(&gray[3]), "{}", gray[3]);
        }
        // Toda igual: nada que resaltar.
        assert_eq!(shot(200, 200, 200).bold().gray, [200; 20]);
    }

    #[test]
    fn el_fondo_de_una_foto_no_es_todo_igual() {
        let paper = Picture {
            width: 100,
            height: 10,
            gray: (0..1_000).map(|at| 140 + (at % 100) as u8).collect(),
        };
        assert!(!paper.is_screen());
        let empty = Picture {
            width: 0,
            height: 0,
            gray: Vec::new(),
        };
        assert!(!empty.is_screen());
    }

    #[test]
    fn girar_un_cuarto_de_vuelta() {
        let picture = Picture {
            width: 3,
            height: 2,
            gray: vec![1, 2, 3, 4, 5, 6],
        };
        let turned = picture.turned();
        assert_eq!((turned.width, turned.height), (2, 3));
        assert_eq!(turned.gray, [4, 1, 5, 2, 6, 3]);
        let same = turned.turned().turned().turned();
        assert_eq!(same.gray, picture.gray);
    }
}
