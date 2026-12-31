//! Guardar en una carpeta el proyecto de un `.zip` (T8, fase 3b).
//!
//! Un `.zip` no se cambia nunca. Para aplicar un cambio, el proyecto entero se
//! guarda antes en una carpeta vacía que elige el usuario, y se sigue con ella.
//!
//! Lo que hay dentro ya se comprobó al abrirlo ([`super::archive`]). Aquí se escribe
//! archivo a archivo con las mismas garantías que un cambio ([`super::write`]): si
//! algo falla, la carpeta se queda vacía, como estaba.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::archive::Archive;
use super::disk::{Places, Root, RootProblem};
use super::names::RelPath;
use super::write::WriteProblem;

/// Por qué no se ha guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnpackProblem {
    /// La carpeta elegida no sirve para un proyecto.
    Folder(RootProblem),
    NotEmpty,
    Write(WriteProblem),
}

/// Lo que se ha guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unpacked {
    pub files: usize,
    /// Archivos con un nombre que Windows no admite: se quedan en el `.zip`.
    pub left_out: usize,
}

/// Escribe en `folder`, que tiene que estar vacía, todo lo que hay en el `.zip`,
/// también lo que en Programar está oculto: el proyecto es del usuario.
pub(crate) fn unpack(
    archive: &Archive,
    folder: &Path,
    places: &Places,
    max_file_bytes: u64,
) -> Result<Unpacked, UnpackProblem> {
    let root = Root::open(folder, places).map_err(UnpackProblem::Folder)?;
    let there = root
        .entries(&RelPath::default())
        .map_err(|refusal| UnpackProblem::Write(refusal.into()))?;
    if !there.is_empty() {
        return Err(UnpackProblem::NotEmpty);
    }
    Ok(Unpacked {
        files: put(archive, &root, max_file_bytes).map_err(UnpackProblem::Write)?,
        left_out: archive.unusable,
    })
}

/// Escribe todos los archivos y dice cuántos son. Si uno falla, quita los que ha
/// puesto, y solo esos.
fn put(archive: &Archive, root: &Root, max_file_bytes: u64) -> Result<usize, WriteProblem> {
    let mut made: Vec<&RelPath> = Vec::new();
    let work = archive.everything().try_for_each(|(path, is_folder)| {
        if is_folder {
            return root.create_folder(path);
        }
        let bytes = archive.read(path, max_file_bytes, &AtomicBool::new(false))?;
        root.create_file(path, &bytes)?;
        made.push(path);
        Ok(())
    });
    if let Err(problem) = work {
        for path in &made {
            root.discard(path, false);
        }
        // De dentro hacia fuera, y solo las que se quedan vacías.
        for (path, is_folder) in archive.everything().collect::<Vec<_>>().iter().rev() {
            if *is_folder {
                root.discard(path, true);
            }
        }
        return Err(problem);
    }
    Ok(made.len())
}

#[cfg(test)]
mod tests;
