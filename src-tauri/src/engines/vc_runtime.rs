//! Las bibliotecas de Visual C++ que necesita llama.cpp (T16).
//!
//! Un Windows recién instalado no las trae. Y con unas antiguas, de las que dejan muchos juegos, el
//! motor se cierra nada más empezar sin decir por qué: medido con las 14.27 y las 14.30
//! (`0xC0000005`); con las 14.40 y las 14.44, con que se compila, funciona.
//!
//! El instalador de ForJalAI trae las de Microsoft, sin modificar. Aquí se copian junto al motor, que
//! es donde Windows mira primero: ni hace falta ser administrador ni cambia nada para los demás
//! programas. Si Windows tiene unas iguales o más nuevas, valen las suyas, que se actualizan solas, y
//! se quitan las que se hubieran dejado: allí ganarían siempre.

use std::path::{Path, PathBuf};

use super::dependencies::LibraryHit;
use crate::system::file_details::{Version, version};

const LIBRARIES: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];
/// Con unas anteriores el motor no arranca. La misma, en `scripts/installer.mjs`.
pub(crate) const OLDEST: Version = [14, 40, 0, 0];
/// Donde las deja el instalador, al lado de `ForJalAI.exe`. En su misma carpeta las usaría también lo
/// que otros programas meten en ForJalAI (el controlador de la tarjeta, las extensiones del
/// Explorador), que puede necesitar unas más nuevas.
const FOLDER: &str = "visual-cpp";

/// La carpeta de las que trae ForJalAI y la de las de Windows.
fn folders() -> (Option<PathBuf>, PathBuf) {
    #[cfg(test)]
    if let Some(pretended) = tests::PRETENDED.with_borrow(Clone::clone) {
        return pretended;
    }
    let own = std::env::current_exe().map(|exe| exe.with_file_name(FOLDER));
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    (own.ok(), Path::new(&root).join("System32"))
}

/// La más antigua de las tres. `None` si falta alguna.
fn version_in(folder: &Path) -> Option<Version> {
    let all: Option<Vec<Version>> = LIBRARIES
        .iter()
        .map(|name| version(&folder.join(name)))
        .collect();
    all?.into_iter().min()
}

/// Las que trae ForJalAI, si están y valen. En desarrollo no hay.
fn carried(folder: Option<PathBuf>) -> Option<(PathBuf, Version)> {
    let folder = folder?;
    let found = version_in(&folder).filter(|found| *found >= OLDEST)?;
    Some((folder, found))
}

/// Antes de lanzar un programa de un llama.cpp que instaló ForJalAI: le deja al lado las bibliotecas,
/// si las de Windows faltan o son más viejas; si no, quita las que le dejó. Si no se puede, se lanza
/// igual: puede que baste.
pub(crate) fn lend(program: &Path) {
    let (own, windows) = folders();
    let (Some(engine), Some((own, ours))) = (program.parent(), carried(own)) else {
        return;
    };
    let better = version_in(&windows).filter(|theirs| *theirs >= ours);
    for name in LIBRARIES {
        let there = engine.join(name);
        let done = match better {
            None => put(&own.join(name), &there),
            Some(theirs) if version(&there).is_some_and(|left| left <= theirs) => {
                std::fs::remove_file(&there)
            }
            Some(_) => Ok(()),
        };
        if let Err(error) = done {
            eprintln!("[forjalai] {name}, junto al motor: {error}");
        }
    }
}

/// La que ya esté no se toca: la trae el motor, o es la de otro arranque.
fn put(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        return Ok(());
    }
    // De golpe: con una a medias, el motor no arrancaría nunca más.
    let half = to.with_extension("dll.nueva");
    std::fs::copy(from, &half)?;
    std::fs::rename(&half, to)
}

/// Repasa lo encontrado en el equipo para un motor: quita las que no le valdrían y dice cuáles son,
/// con su versión. `own`: lo instala ForJalAI, y cuentan las que él trae.
pub(crate) fn review(
    patterns: &[String],
    own: bool,
    hits: &mut Vec<LibraryHit>,
) -> Vec<(PathBuf, Version)> {
    let (ours, windows) = folders();
    let ours = carried(ours.filter(|_| own));
    let mut old = Vec::new();
    for name in LIBRARIES {
        if !patterns.iter().any(|pattern| pattern == name) {
            continue;
        }
        // La que cargaría Windows: la suya y, si no la tiene, la primera del PATH.
        let theirs = windows.join(name);
        let loaded = if theirs.is_file() {
            Some(theirs)
        } else {
            hits.iter()
                .find(|hit| hit.pattern == name)
                .map(|hit| Path::new(&hit.directory).join(&hit.file_name))
        };
        // De la que no dice su versión no se sabe nada malo.
        if let Some(file) = loaded
            && let Some(found) = version(&file).filter(|found| *found < OLDEST)
        {
            hits.retain(|hit| hit.pattern != name);
            old.push((file, found));
        }
        if let Some((folder, _)) = &ours {
            hits.push(LibraryHit {
                pattern: name.to_string(),
                file_name: name.to_string(),
                directory: folder.to_string_lossy().into_owned(),
            });
        }
    }
    // Con las de ForJalAI ya no importa cómo sean las de Windows.
    if ours.is_some() {
        old.clear();
    }
    old
}

#[cfg(test)]
pub(crate) mod tests;
