//! La numeración automática de Word: «Cláusula 4.2», «a)», «III.».
//!
//! No está escrita en el texto: Word la calcula al abrir el documento. Sin ella no se podría
//! preguntar por la cláusula 4.2 de un contrato.

use std::collections::HashMap;

use super::xml::{Step, Tag, walk};
use crate::documents::Problem;

/// Niveles que admite Word.
const LEVELS: usize = 9;

#[derive(Debug, Clone, Default)]
struct Level {
    start: u32,
    format: String,
    /// Como «%1.%2.»: cada cifra es la cuenta de un nivel.
    text: String,
}

#[derive(Debug, Clone, Default)]
struct List {
    levels: Vec<Level>,
}

#[derive(Debug, Clone, Default)]
struct Use {
    list: String,
    /// Los niveles que vuelven a empezar por otro número.
    starts: HashMap<usize, u32>,
}

#[derive(Default)]
pub(super) struct Numbering {
    lists: HashMap<String, List>,
    uses: HashMap<String, Use>,
    /// De qué lista es cada estilo, y a qué altura.
    styles: HashMap<String, (String, usize)>,
    counts: HashMap<String, [Option<u32>; LEVELS]>,
    /// Los usos que ya han empezado a contar.
    begun: Vec<String>,
    /// Elementos de lista abiertos, en OpenDocument.
    pub in_item: usize,
}

impl Numbering {
    /// `word/numbering.xml`.
    pub(super) fn read(&mut self, xml: &[u8]) -> Result<(), Problem> {
        #[derive(Default)]
        struct At {
            list: Option<String>,
            used: Option<String>,
            level: usize,
        }
        let mut at = At::default();
        walk(xml, &mut |step| {
            let tag = match step {
                Step::Open(tag, _) => tag,
                Step::Close("abstractNum") => {
                    at.list = None;
                    return Ok(());
                }
                Step::Close("num") => {
                    at.used = None;
                    return Ok(());
                }
                _ => return Ok(()),
            };
            match tag.name() {
                "abstractNum" => {
                    at.list = tag.get("abstractNumId");
                    if let Some(id) = &at.list {
                        self.lists.insert(id.clone(), List::default());
                    }
                }
                "num" => {
                    at.used = tag.get("numId");
                    if let Some(id) = &at.used {
                        self.uses.insert(id.clone(), Use::default());
                    }
                }
                "abstractNumId" => {
                    if let (Some(id), Some(list)) = (&at.used, tag.get("val"))
                        && let Some(used) = self.uses.get_mut(id)
                    {
                        used.list = list;
                    }
                }
                "lvl" | "lvlOverride" => {
                    at.level = tag.number("ilvl").unwrap_or(0usize).min(LEVELS - 1);
                    if let (Some(id), "lvl") = (&at.list, tag.name())
                        && let Some(list) = self.lists.get_mut(id)
                    {
                        let wanted = list.levels.len().max(at.level + 1);
                        list.levels.resize_with(wanted, || Level {
                            start: 1,
                            ..Level::default()
                        });
                    }
                }
                "startOverride" => {
                    if let (Some(id), Some(start)) = (&at.used, tag.number("val"))
                        && let Some(used) = self.uses.get_mut(id)
                    {
                        used.starts.insert(at.level, start);
                    }
                }
                name @ ("start" | "numFmt" | "lvlText") => {
                    let level = at.list.as_ref().and_then(|id| self.lists.get_mut(id));
                    if let Some(level) = level.and_then(|list| list.levels.get_mut(at.level)) {
                        match name {
                            "start" => level.start = tag.number("val").unwrap_or(1),
                            "numFmt" => level.format = tag.get("val").unwrap_or_default(),
                            _ => level.text = tag.get("val").unwrap_or_default(),
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        })
    }

    /// Un estilo que lleva su propia lista: así se numeran casi siempre los títulos.
    pub(super) fn style(&mut self, name: &str, tag: &Tag<'_>) {
        let entry = self.styles.entry(name.to_string()).or_default();
        match tag.name() {
            "numId" => entry.0 = tag.get("val").unwrap_or_default(),
            "ilvl" => entry.1 = tag.number("val").unwrap_or(0),
            _ => {}
        }
    }

    /// Lo que no diga un estilo de su lista lo dice aquel del que sale.
    pub(super) fn inherit(&mut self, style: &str, parent: &str) {
        let Some(theirs) = self.styles.get(parent).cloned() else {
            return;
        };
        let own = self.styles.entry(style.to_string()).or_default();
        if own.0.is_empty() {
            own.0 = theirs.0;
            if own.1 == 0 {
                own.1 = theirs.1;
            }
        }
    }

    /// Lo que va delante de un párrafo, y cuenta uno más; «-» si es una lista con puntos.
    pub(super) fn label(
        &mut self,
        style: Option<&str>,
        list: Option<&str>,
        level: Option<usize>,
    ) -> Option<String> {
        let by_style = style.and_then(|name| self.styles.get(name));
        let id = match list {
            Some(id) => id.to_string(),
            None => by_style.map(|(id, _)| id.clone())?,
        };
        let level = level
            .or(by_style.map(|(_, level)| *level))
            .unwrap_or(0)
            .min(LEVELS - 1);
        // La lista 0 es «ninguna»: así se quita la numeración de un estilo.
        let used = self.uses.get(&id).filter(|_| id != "0")?;
        let list = self.lists.get(&used.list)?;
        let own = list.levels.get(level)?;
        let counts = self.counts.entry(used.list.clone()).or_default();
        if !self.begun.contains(&id) {
            self.begun.push(id.clone());
            for (level, start) in &used.starts {
                counts[*level] = start.checked_sub(1);
                for deeper in counts.iter_mut().skip(level + 1) {
                    *deeper = None;
                }
            }
        }
        let next = counts[level].map_or(own.start, |count| count.saturating_add(1));
        counts[level] = Some(next);
        for deeper in counts.iter_mut().skip(level + 1) {
            *deeper = None;
        }
        if own.format == "bullet" {
            return Some("-".to_string());
        }
        if own.format == "none" {
            return None;
        }
        let mut label = own.text.clone();
        for (at, count) in counts.iter().enumerate().take(level + 1) {
            let known = list.levels.get(at);
            let start = known.map_or(1, |level| level.start);
            let format = known.map_or("decimal", |level| level.format.as_str());
            let mark = format!("%{}", at + 1);
            label = label.replace(&mark, &written(count.unwrap_or(start), format));
        }
        (!label.trim().is_empty()).then(|| label.trim().to_string())
    }
}

/// Un número, como lo escribe Word.
fn written(number: u32, format: &str) -> String {
    match format {
        "lowerLetter" => letters(number),
        "upperLetter" => letters(number).to_uppercase(),
        "lowerRoman" => roman(number).to_lowercase(),
        "upperRoman" => roman(number),
        "decimalZero" => format!("{number:02}"),
        "ordinal" => format!("{number}.º"),
        _ => number.to_string(),
    }
}

/// a, b… z, aa, bb, como Word.
fn letters(number: u32) -> String {
    let Some(at) = number.checked_sub(1) else {
        return String::new();
    };
    let letter = char::from(b'a' + (at % 26) as u8);
    let times = (at / 26 + 1).min(8);
    std::iter::repeat_n(letter, times as usize).collect()
}

fn roman(mut number: u32) -> String {
    const SIGNS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    if number > 3_999 {
        return number.to_string();
    }
    let mut out = String::new();
    for (value, sign) in SIGNS {
        while number >= value {
            out.push_str(sign);
            number -= value;
        }
    }
    out
}
