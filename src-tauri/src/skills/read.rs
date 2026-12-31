//! Leer una habilidad de una carpeta o de un `.zip`, sin guardarla (T9, fase 1a).
//!
//! Lo que hay dentro viene de fuera. Se lee con las comprobaciones de un proyecto
//! ([`crate::projects`]): sin salir de la carpeta, sin seguir enlaces y sin copiar lo
//! que allí está oculto (claves, `.env`, `.git`…). Los topes son más bajos.
//!
//! Se es tolerante, como pide la guía oficial: con un nombre raro o una descripción
//! larga se avisa y se sigue. Solo se rechaza si no tiene descripción o no se puede
//! leer.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use super::header::{self, Header};
use super::{MAIN_FILE, MAX_DESCRIPTION, Skill, Warning, has_hidden_chars, slug};
use crate::engines::extract::ExtractLimits;
use crate::projects::Project;
use crate::projects::disk::Refusal;
use crate::projects::names::{RelPath, fold};
use crate::projects::text;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

const MAX_FILES: usize = 500;
pub(super) const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 20 * 1024 * 1024;
/// Habilidades que se ofrecen de una misma carpeta.
const MAX_FOUND: usize = 100;
/// Instrucciones a partir de las cuales se avisa: el estándar recomienda menos de
/// 5.000 tokens, que son unos 15.000 caracteres.
const LONG_BODY: usize = 15_000;

/// Los topes de un `.zip` con habilidades. Puede traer varias, y se elige una: el
/// repositorio de Anthropic, entero, no llega a 10 MB.
pub(crate) fn zip_limits() -> ExtractLimits {
    ExtractLimits {
        max_total_bytes: 200 * 1024 * 1024,
        max_file_bytes: 50 * 1024 * 1024,
        max_entries: 5_000,
        ..ExtractLimits::default()
    }
}

/// Dónde hay habilidades en un proyecto o en una carpeta: las carpetas con un
/// `SKILL.md`. La de más arriba, primero; dentro de una no se buscan más.
pub(crate) fn find(project: &Project, inside: &RelPath) -> Vec<RelPath> {
    let mut found: Vec<RelPath> = Vec::new();
    let _ = project.walk(inside, &AtomicBool::new(false), &mut |file, _| {
        if let Some((name, folder)) = file.parts().split_last()
            && *name == MAIN_FILE
        {
            found.push(RelPath::from_parts(folder.to_vec()));
        }
        true
    });
    found.sort_by_key(|folder| (folder.parts().len(), folder.key()));
    let mut tops: Vec<RelPath> = Vec::new();
    for folder in found {
        if tops.len() < MAX_FOUND && !tops.iter().any(|top| folder.is_within(top)) {
            tops.push(folder);
        }
    }
    tops
}

/// Lee entera la que hay en `folder`. `fallback` es el nombre de su carpeta, por si
/// ella no dice el suyo.
pub(crate) fn read(project: &Project, folder: &RelPath, fallback: &str) -> Result<Skill, UiText> {
    let cancel = AtomicBool::new(false);
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total = 0;
    let mut keys = 0;
    let mut problem = None;
    let walked = project
        .walk(folder, &cancel, &mut |file, size| {
            let too_big = size.is_some_and(|size| size > MAX_FILE_BYTES);
            if files.len() >= MAX_FILES || too_big || total > MAX_TOTAL_BYTES {
                problem = Some(too_much());
                return false;
            }
            let own = &file.parts()[folder.parts().len()..];
            match project.bytes(file, MAX_FILE_BYTES, &cancel) {
                Ok(bytes) => {
                    total += bytes.len() as u64;
                    files.insert(own.join("/"), bytes);
                }
                // Uno con una clave dentro cuenta como los demás ocultos.
                Err(Refusal::Hidden) => keys += 1,
                Err(_) => {
                    problem = Some(UiText::new("skill.error.file").text("path", own.join("/")));
                    return false;
                }
            }
            true
        })
        .map_err(|_| UiText::new("skill.error.unreadable"))?;
    if let Some(problem) = problem {
        return Err(problem);
    }
    if total > MAX_TOTAL_BYTES || walked.cut {
        return Err(too_much());
    }
    from_files(files, walked.hidden + keys, fallback)
}

fn too_much() -> UiText {
    UiText::new("skill.error.tooMuch")
        .int("files", MAX_FILES)
        .int("mb", MAX_TOTAL_BYTES >> 20)
        .int("each", MAX_FILE_BYTES >> 20)
}

/// Lo mismo, con los archivos ya leídos: una que se escribe en ForJalAI, o la copia que
/// ya se tiene.
pub(crate) fn from_files(
    files: BTreeMap<String, Vec<u8>>,
    left_out: usize,
    fallback: &str,
) -> Result<Skill, UiText> {
    let main = files
        .get(MAIN_FILE)
        .ok_or_else(|| UiText::new("skill.error.noMain"))?;
    let (main, _) = text::read(main).ok_or_else(|| UiText::new("skill.error.unreadable"))?;
    let Header {
        name: own_name,
        description,
        compatibility,
        asks_tools,
        body,
    } = header::read(&main).ok_or_else(|| UiText::new("skill.error.noHeader"))?;
    let description = description.ok_or_else(|| UiText::new("skill.error.noDescription"))?;
    let wanted = own_name.as_deref().unwrap_or(fallback);
    let name = slug(wanted)
        .or_else(|| slug(fallback))
        .ok_or_else(|| UiText::new("skill.error.noName"))?;

    let mut warnings = Vec::new();
    let mut warn = |warning, when: bool| {
        if when {
            warnings.push(warning);
        }
    };
    let long = description.chars().count() > MAX_DESCRIPTION;
    let texts = || files.values().filter_map(|bytes| text::read(bytes));
    warn(Warning::Runs, runs(&files, &body));
    warn(
        Warning::Invisible,
        texts().any(|(text, _)| has_hidden_chars(&text)),
    );
    warn(Warning::Renamed, name != wanted);
    warn(Warning::LongDescription, long);
    warn(Warning::LeftOut, left_out > 0);
    warn(Warning::Long, body.chars().count() > LONG_BODY);
    warn(Warning::AsksTools, asks_tools);
    Ok(Skill {
        name,
        // En una sola línea: así va en la lista que lee el modelo.
        description: description
            .chars()
            .take(MAX_DESCRIPTION)
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        compatibility,
        body,
        files,
        warnings,
        left_out,
    })
}

/// Extensiones de programas que alguien podría querer ejecutar.
const PROGRAMS: [&str; 16] = [
    "py", "sh", "bash", "zsh", "js", "mjs", "cjs", "ts", "ps1", "bat", "cmd", "exe", "rb", "pl",
    "php", "jar",
];
/// Lenguajes de un bloque de código que son órdenes para una consola.
const CONSOLES: [&str; 10] = [
    "bash",
    "sh",
    "shell",
    "zsh",
    "console",
    "terminal",
    "powershell",
    "ps1",
    "cmd",
    "bat",
];
/// Con lo que empieza una orden, dentro de un trozo de código en una línea.
const COMMANDS: [&str; 20] = [
    "python ", "python3 ", "node ", "npx ", "npm ", "pnpm ", "yarn ", "pip ", "pip3 ", "uv ",
    "uvx ", "bash ", "sh ", "git ", "gh ", "docker ", "curl ", "brew ", "cargo ", "./",
];

/// ¿Es un programa? Por su carpeta, que es la del estándar, o por su extensión.
pub(super) fn is_program(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    fold(path).starts_with("scripts/")
        || name
            .rsplit_once('.')
            .is_some_and(|(_, kind)| PROGRAMS.contains(&fold(kind).as_str()))
}

/// ¿Trae programas, o pide ejecutar alguno? Se dice antes de añadirla y debajo de
/// las respuestas en que se use: el modelo se inventaba el resultado 10 de 11 veces
/// (2026-12-23).
fn runs(files: &BTreeMap<String, Vec<u8>>, body: &str) -> bool {
    let mut fence: Option<&str> = None;
    let asks = body.lines().any(|line| {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix("```") {
            fence = match fence {
                Some(_) => None,
                None => Some(rest.trim()),
            };
            return fence.is_some_and(|language| {
                let language = language.split_whitespace().next().unwrap_or_default();
                CONSOLES.contains(&fold(language).as_str())
            });
        }
        // `python scripts/x.py`, entre comillas invertidas.
        fence.is_none()
            && line.split('`').skip(1).step_by(2).any(|code| {
                let code = code.trim_start_matches(['$', '>', ' ']);
                COMMANDS
                    .iter()
                    .any(|command| code.starts_with(command) && code.len() > command.len())
            })
    });
    asks || files.keys().any(|path| is_program(path))
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("skill.error.file", &[("path", ParamKind::Text)]),
    UiCode::new("skill.error.unreadable", &[]),
    UiCode::new(
        "skill.error.tooMuch",
        &[
            ("files", ParamKind::Int),
            ("mb", ParamKind::Int),
            ("each", ParamKind::Int),
        ],
    ),
    UiCode::new("skill.error.noMain", &[]),
    UiCode::new("skill.error.noHeader", &[]),
    UiCode::new("skill.error.noDescription", &[]),
    UiCode::new("skill.error.noName", &[]),
];

#[cfg(test)]
mod tests;
