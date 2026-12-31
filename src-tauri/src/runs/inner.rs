//! Con qué se ejecuta dentro del encierro (T10, fase 2): un Node y un Python que se puedan
//! abrir también desde ahí.
//!
//! El Node instalado en el equipo tiene los permisos que le puso su instalador, y encerrado no
//! se llega a él: ForJalAI puede arrancarlo, pero lo que arranca no puede abrir otro, y Vitest,
//! Jest o Next lo hacen. El Python de un solo usuario, ni eso. Se copian una vez a la carpeta
//! de ForJalAI, sin tocar los suyos.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use super::bench::BenchProblem;
use super::packages::mirror;
use crate::apps::cage::share_with_caged;
use crate::apps::plan::Homes;
use crate::engines::tool_loop::Progress;
use crate::projects::disk::Root;

/// Dos a la vez escribirían en el mismo sitio.
static ONE: Mutex<()> = Mutex::new(());
/// Lo que ocupa y no hace falta para ejecutar: su documentación, sus pruebas y los paquetes
/// de otros proyectos.
const NOT_NEEDED: [&str; 8] = [
    "Doc",
    "tcl",
    "Tools",
    "include",
    "libs",
    r"Lib\test",
    r"Lib\idlelib",
    r"Lib\site-packages",
];

fn failed(problem: impl std::fmt::Debug) -> BenchProblem {
    BenchProblem::Failed(format!("{problem:?}"))
}

/// El que baja ForJalAI ya se puede abrir; del otro se hace una copia, con su npm.
pub(crate) fn node(
    homes: &Homes,
    node: &Path,
    progress: &Progress,
    cancel: &AtomicBool,
) -> Result<PathBuf, BenchProblem> {
    if node.starts_with(homes.common()) {
        return Ok(node.to_path_buf());
    }
    let home = node.parent().unwrap_or(node);
    let folder = copied(homes, "nodo", node, |to| {
        std::fs::copy(node, to.join("node.exe"))?;
        let npm = Path::new("node_modules").join("npm");
        if home.join(&npm).is_dir() {
            mirror(&home.join(&npm), &to.join(&npm), &[], progress, cancel)?;
        }
        Ok(())
    })?;
    Ok(folder.join("node.exe"))
}

/// La carpeta del Python con el que se hizo el entorno de un proyecto. Uno instalado para
/// todos los usuarios ya se puede leer; el de uno solo se copia.
pub(crate) fn python(
    homes: &Homes,
    home: &Path,
    progress: &Progress,
    cancel: &AtomicBool,
) -> Result<PathBuf, BenchProblem> {
    let shared = homes
        .program_files
        .as_ref()
        .is_some_and(|place| home.starts_with(place));
    if shared || home.starts_with(homes.common()) {
        return Ok(home.to_path_buf());
    }
    copied(homes, "piton", &home.join("python.exe"), |to| {
        mirror(home, to, &NOT_NEEDED, progress, cancel)
    })
}

/// La copia de ese programa, hecha una sola vez: si cambia él, se hace otra. `fill` la llena.
fn copied(
    homes: &Homes,
    name: &str,
    program: &Path,
    fill: impl FnOnce(&Path) -> Result<(), BenchProblem>,
) -> Result<PathBuf, BenchProblem> {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let info = std::fs::metadata(program)?;
    let date = info
        .modified()
        .ok()
        .and_then(|date| date.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |date| date.as_secs());
    let place = super::packages::key_of(&program.to_string_lossy().to_lowercase());
    let start = format!("{name}-{place}-");
    let folder = homes
        .common()
        .join(format!("{start}{:x}-{date:x}", info.len()));
    if folder.is_dir() {
        return Ok(folder);
    }
    // Las de antes de que cambiara.
    for old in std::fs::read_dir(homes.common())
        .into_iter()
        .flatten()
        .flatten()
    {
        if old.file_name().to_string_lossy().starts_with(&start) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
    // Con otro nombre hasta que esté entera.
    let partial = folder.with_extension("copiando");
    let _ = std::fs::remove_dir_all(&partial);
    std::fs::create_dir_all(&partial)?;
    let done = Root::own(&partial)
        .map_err(failed)
        .and_then(|root| share_with_caged(&root).map_err(failed))
        .and_then(|()| fill(&partial))
        .and_then(|()| Ok(std::fs::rename(&partial, &folder)?));
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&partial);
    }
    done.map(|()| folder)
}
