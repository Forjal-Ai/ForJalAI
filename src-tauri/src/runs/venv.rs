//! El entorno de Python de un proyecto (`.venv`), para lo que se ejecuta (T10, fase 2).
//!
//! De él se copian los paquetes, como los de Node ([`super::packages`]). Con qué Python se
//! hizo lo dice su `pyvenv.cfg`, y tiene que ser ese: un paquete con partes compiladas solo
//! vale para el suyo.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::bench::BenchProblem;
use super::packages::mirror;
use crate::engines::tool_loop::Progress;
use crate::projects::disk::Root;

/// Cómo la llama casi todo el mundo.
const NAMES: [&str; 3] = [".venv", "venv", "env"];
/// Donde se guarda, en la copia de los paquetes del proyecto.
const FOLDER: &str = ".forjal-entorno";
/// Lo que no hace falta: con qué se instalan otros.
const NOT_NEEDED: [&str; 2] = ["pip", "__pycache__"];

/// El entorno de un proyecto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Venv {
    /// Sus paquetes.
    pub site: PathBuf,
    /// La carpeta del Python con el que se hizo.
    pub home: PathBuf,
}

/// El que tenga el proyecto, si se puede usar.
pub(crate) fn find(project: &Root) -> Option<Venv> {
    let project = PathBuf::from(project.path());
    NAMES.iter().find_map(|name| {
        let folder = project.join(name);
        let config = std::fs::read_to_string(folder.join("pyvenv.cfg")).ok()?;
        let home = PathBuf::from(config.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == "home").then(|| value.trim())
        })?);
        let site = folder.join("Lib").join("site-packages");
        // El de la tienda de Windows es un acceso directo: no se puede copiar.
        let python = std::fs::metadata(home.join("python.exe")).ok()?;
        (site.is_dir() && python.len() > 0 && crate::apps::plan::is_local(&home))
            .then_some(Venv { site, home })
    })
}

impl Venv {
    /// Pone al día la copia de sus paquetes, y dice dónde están.
    pub(crate) fn copy(
        &self,
        shelf: &Path,
        progress: &Progress,
        cancel: &AtomicBool,
    ) -> Result<PathBuf, BenchProblem> {
        let to = shelf.join(FOLDER);
        mirror(&self.site, &to, &NOT_NEEDED, progress, cancel)?;
        Ok(to)
    }
}
