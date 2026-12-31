//! Las herramientas con las que el modelo usa los archivos adjuntos (T13): buscar en ellos, leer unas
//! páginas y pedir una cuenta.
//!
//! Los nombres y las explicaciones son los que se midieron el 2026-12-27 con gpt-oss 20B y Ornith 9B:
//! diez de diez cuentas y nueve de nueve preguntas sobre un documento de 98 páginas. Lo que devuelven
//! es para el modelo y va en español, como el resto de lo que se le dice.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use super::client::Reader;
use super::search::{Part, search};
use super::tables::{Sheet, told, wrong};
use super::{Document, Problem, Unit};
use crate::engines::tool_loop::{Aim, StepEnd, Tool, ToolOutcome};

/// Así se guarda de dónde salen estos pasos.
pub(crate) const SOURCE: &str = "document";
/// Páginas que se leen de una vez.
const MAX_PAGES: usize = 3;

/// Cómo se dice dónde está algo.
pub(super) fn place(document: &Document, at: usize) -> String {
    let number = at + 1;
    match document.unit {
        Unit::Page => format!("pág. {number}"),
        Unit::Slide => format!("diapositiva {number}"),
        Unit::Part => match document.lines.get(at) {
            Some(line) => format!("parte {number}, desde la línea {line}"),
            None => format!("parte {number}"),
        },
    }
}

/// «98 páginas».
pub(super) fn size(document: &Document) -> String {
    let count = document.parts.len();
    let (one, many) = match document.unit {
        Unit::Page => ("página", "páginas"),
        Unit::Slide => ("diapositiva", "diapositivas"),
        Unit::Part => ("parte", "partes"),
    };
    format!("{count} {}", if count == 1 { one } else { many })
}

/// Lo que comparten las herramientas de una pregunta.
pub(super) struct Desk {
    pub reader: Reader,
    /// Los que tienen texto.
    pub texts: Vec<Arc<Document>>,
    pub sheets: Vec<Sheet>,
    /// Letras que se le dan de una vez.
    pub most: usize,
}

fn outcome(text: String, brief: String, end: StepEnd) -> ToolOutcome {
    ToolOutcome {
        text,
        brief,
        end,
        changes: Vec::new(),
        adds: None,
        reads: None,
    }
}

fn failed(error: &'static str, text: &str, what: &str) -> ToolOutcome {
    let end = StepEnd {
        error: Some(error),
        ..StepEnd::default()
    };
    outcome(format!("Error: {text}"), format!("{what}: no se pudo"), end)
}

fn text_of<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    let text = args.get(name)?.as_str()?;
    (!text.trim().is_empty()).then_some(text)
}

/// Un número, aunque lo escriba entre comillas.
fn number_of(args: &Value, name: &str) -> Option<usize> {
    let value = args.get(name)?;
    let number = value
        .as_u64()
        .or_else(|| value.as_f64().map(|number| number as u64))
        .or_else(|| value.as_str()?.trim().parse().ok())?;
    usize::try_from(number).ok()
}

impl Desk {
    /// El archivo que pide. Si solo hay uno, da igual cómo lo llame.
    fn find(&self, args: &Value) -> Result<&Document, String> {
        let names = || {
            let names: Vec<&str> = self.texts.iter().map(|it| it.name.as_str()).collect();
            names.join(", ")
        };
        if let [only] = &self.texts[..] {
            return Ok(only);
        }
        let Some(asked) = text_of(args, "archivo") else {
            return Err(format!("di en `archivo` cuál de estos: {}.", names()));
        };
        let asked = asked.trim().to_lowercase();
        let is_it = |name: &str| {
            let name = name.to_lowercase();
            name == asked || name.rsplit('/').next() == Some(&asked)
        };
        let found = self.texts.iter().find(|document| is_it(&document.name));
        found
            .map(Arc::as_ref)
            .ok_or_else(|| format!("no hay ningún «{asked}». Hay estos: {}.", names()))
    }

    /// Cómo se llama el que pide, para enseñarlo; si no hay ninguno así, lo que ha dicho.
    fn named(&self, args: &Value) -> Option<String> {
        match self.find(args) {
            Ok(document) => Some(document.name.clone()),
            Err(_) => Aim::shown(args.get("archivo")),
        }
    }

    fn search(&self, args: &Value) -> ToolOutcome {
        let Some(words) = text_of(args, "palabras") else {
            return failed(
                "badArguments",
                "falta `palabras`, qué hay que buscar.",
                "una búsqueda",
            );
        };
        let shown: String = words.chars().take(80).collect();
        let what = format!("buscado «{shown}»");
        // Sin decir en cuál, en todos.
        let chosen: Vec<&Document> = match text_of(args, "archivo") {
            None => self.texts.iter().map(Arc::as_ref).collect(),
            Some(_) => match self.find(args) {
                Ok(document) => vec![document],
                Err(why) => return failed("notFound", &why, &what),
            },
        };
        let several = self.texts.len() > 1;
        let parts: Vec<Part<'_>> = chosen
            .iter()
            .flat_map(|document| {
                let parts = document.parts.iter().enumerate();
                parts.map(move |(at, text)| Part {
                    place: match several {
                        true => format!("{}, {}", document.name, place(document, at)),
                        false => place(document, at),
                    },
                    text,
                })
            })
            .collect();
        let found = search(words, &parts);
        let absent = if found.absent.is_empty() {
            String::new()
        } else {
            format!(" No sale en ninguna parte: {}.", found.absent.join(", "))
        };
        let text = if found.places.is_empty() {
            format!(
                "No sale.{absent} Si ya has probado con otras palabras, di que el documento no lo \
                 pone."
            )
        } else {
            let places: Vec<String> = found
                .places
                .iter()
                .map(|(place, text)| format!("[{place}] …{text}…"))
                .collect();
            format!(
                "Las que más hablan de eso, de {}.{absent}\n{}",
                found.total,
                places.join("\n")
            )
        };
        let end = StepEnd {
            total: Some(found.total as i64),
            ..StepEnd::default()
        };
        outcome(text, format!("{what}: {} páginas", found.total), end)
    }

    fn read(&self, args: &Value) -> ToolOutcome {
        let document = match self.find(args) {
            Ok(document) => document,
            Err(why) => return failed("notFound", &why, "leer un archivo"),
        };
        let what = format!("leído {}", document.name);
        let count = document.parts.len();
        let from = number_of(args, "desde").unwrap_or(1).max(1);
        if from > count {
            let text = format!("{} solo tiene {}.", document.name, size(document));
            return failed("badArguments", &text, &what);
        }
        let wanted = number_of(args, "hasta").unwrap_or(from).clamp(from, count);
        let mut out = String::new();
        let mut last = from;
        let mut broken = false;
        for number in from..=wanted.min(from + MAX_PAGES - 1) {
            let text = &document.parts[number - 1];
            let head = format!("[{}]\n", place(document, number - 1));
            let left = self.most.saturating_sub(out.chars().count() + head.len());
            let fits = text.chars().count() <= left;
            if !fits && number > from {
                break;
            }
            out.push_str(&head);
            out.extend(text.chars().take(left));
            out.push('\n');
            last = number;
            broken = !fits;
            if broken {
                break;
            }
        }
        let cut = broken || last < wanted;
        if broken {
            out.push_str("(cortado: no te cabe entera; busca dentro lo que te falte)");
        } else if cut {
            out.push_str(&format!(
                "(hasta aquí de una vez; sigue desde la {})",
                last + 1
            ));
        }
        let end = StepEnd {
            first_line: Some(from as i64),
            last_line: Some(last as i64),
            total: Some(count as i64),
            cut,
            ..StepEnd::default()
        };
        outcome(out, format!("{what}, de la {from} a la {last}"), end)
    }

    fn count(&self, args: &Value, cancel: &AtomicBool) -> ToolOutcome {
        let what = "hecha una cuenta";
        let Some(sql) = text_of(args, "sql") else {
            return failed("badArguments", "falta `sql`, la orden SELECT.", what);
        };
        match self.reader.count(&self.sheets, sql, cancel) {
            Ok(Ok(answer)) => {
                let end = StepEnd {
                    total: Some(answer.total as i64),
                    cut: answer.total > answer.rows.len(),
                    ..StepEnd::default()
                };
                let shown: String = sql.chars().take(200).collect();
                outcome(
                    told(&answer, &self.sheets, sql),
                    format!("{what}: {shown}"),
                    end,
                )
            }
            Ok(Err(why)) => ToolOutcome {
                text: wrong(&why, &self.sheets),
                ..failed("badQuery", "", what)
            },
            Err(Problem::Stopped) => failed("stopped", "lo ha detenido el usuario.", what),
            Err(Problem::TooSlow | Problem::TooBig) => failed(
                "tooSlow",
                "la consulta es demasiado pesada: hazla más sencilla.",
                what,
            ),
            Err(_) => failed("internal", "no se ha podido hacer la cuenta.", what),
        }
    }
}

/// Las que hacen falta para lo que hay adjunto.
pub(super) fn tools(desk: Desk) -> Vec<Tool> {
    type Run = fn(&Desk, &Value, &AtomicBool) -> ToolOutcome;
    type Show = fn(&Desk, &Value) -> Aim;
    let several = desk.texts.len() > 1;
    let (has_texts, has_tables) = (!desk.texts.is_empty(), !desk.sheets.is_empty());
    let desk = Arc::new(desk);
    let tool = |name: &'static str, about: &str, parameters: Value, aim: Show, run: Run| {
        let desk = Arc::clone(&desk);
        let shown = Arc::clone(&desk);
        Tool {
            source: SOURCE,
            name: name.into(),
            label: None,
            writes: None,
            definition: json!({
                "type": "function",
                "function": { "name": name, "description": about, "parameters": parameters },
            }),
            aim: Box::new(move |args| aim(&shown, args)),
            asks: None,
            progress: None,
            run: Box::new(move |args, cancel| run(&desk, args, cancel)),
        }
    };
    let which = json!({ "type": "string", "description": "El nombre del archivo" });
    let mut all = Vec::new();
    if has_texts {
        let mut fields = json!({
            "palabras": {
                "type": "string",
                "description": "De qué quieres saber, en pocas palabras",
            },
        });
        if several {
            fields["archivo"] = which.clone();
        }
        all.push(tool(
            "buscar",
            "Busca en los archivos adjuntos y dice en qué páginas se habla de eso, empezando por las \
             que más, con un trozo de cada una. No hace falta que las palabras sean exactas.",
            json!({ "type": "object", "properties": fields, "required": ["palabras"] }),
            |desk, args| Aim {
                target: desk.named(args),
                query: Aim::shown(args.get("palabras")),
            },
            |desk, args, _| desk.search(args),
        ));
        let mut fields = json!({
            "desde": { "type": "integer" },
            "hasta": { "type": "integer" },
        });
        let mut required = vec!["desde"];
        if several {
            fields["archivo"] = which;
            required.insert(0, "archivo");
        }
        all.push(tool(
            "leer_paginas",
            "Devuelve el texto de una página o de varias seguidas de un archivo adjunto, tres como \
             mucho.",
            json!({ "type": "object", "properties": fields, "required": required }),
            // Lo que pide son páginas, diapositivas o partes: así lo dice el paso.
            |desk, args| Aim {
                target: desk.named(args),
                query: desk
                    .find(args)
                    .ok()
                    .map(|document| document.unit.as_str().to_string()),
            },
            |desk, args, _| desk.read(args),
        ));
    }
    if has_tables {
        all.push(tool(
            "consultar_tabla",
            "Hace la cuenta en la tabla con una orden SELECT de SQLite y devuelve el resultado \
             exacto. Úsala para sumar, contar, comparar, ordenar o buscar filas.",
            json!({
                "type": "object",
                "properties": {
                    "sql": { "type": "string", "description": "Una sola orden SELECT" },
                },
                "required": ["sql"],
            }),
            |_, args| Aim {
                target: None,
                query: Aim::shown(args.get("sql")),
            },
            Desk::count,
        ));
    }
    all
}

#[cfg(test)]
mod tests;
