//! Quitar lo que ForJalAI ha dejado en el equipo (T16). Lo pide el desinstalador, con ForJalAI ya
//! cerrado y antes de borrar el programa: `ForJalAI.exe --borrar-datos conversaciones modelos`.
//!
//! Lo hace ForJalAI, y no el guion del instalador, porque hay dos cosas que solo él sabe quitar: los
//! contenedores de las aplicaciones conectadas y el permiso que se les dio sobre carpetas del
//! usuario. Solo borra lo que se le nombra, y nunca fuera de sus dos carpetas.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use crate::apps::cage::Cage;
use crate::apps::cards::Cards;
use crate::apps::plan::{self, Homes};
use crate::projects::disk::Places;

const MARK: &str = "--borrar-datos";
/// Lo de los modelos, en la carpeta local. Lo demás que hay en ella va con las conversaciones: la
/// ventana guarda ahí los ajustes, y la memoria en disco, lo que el modelo ha leído.
const MODELS: [&str; 2] = ["engines", "models"];
/// Los procesos de la ventana y del motor tardan un poco en soltar sus archivos.
const LET_GO: Duration = Duration::from_secs(15);

/// Lo que se quiere borrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct What {
    /// Conversaciones, ajustes, perfiles, habilidades y aplicaciones.
    pub conversations: bool,
    /// Motores y modelos.
    pub models: bool,
}

/// `Some` si a este ForJalAI lo ha llamado el desinstalador. `args`, sin el nombre del programa.
pub(crate) fn asked(mut args: impl Iterator<Item = OsString>) -> Option<What> {
    if args.next()? != MARK {
        return None;
    }
    let mut what = What::default();
    for word in args {
        match word.to_str() {
            Some("conversaciones") => what.conversations = true,
            Some("modelos") => what.models = true,
            // Ante algo que no se entiende, no se borra nada.
            _ => return Some(What::default()),
        }
    }
    Some(what)
}

/// Las carpetas de ForJalAI, y donde Windows guarda las de los contenedores.
struct Folders {
    roaming: PathBuf,
    local: PathBuf,
    packages: PathBuf,
}

impl Folders {
    /// El identificador entra en rutas que se borran: tiene que ser un nombre, y nada más.
    fn of(identifier: &str, roaming: &Path, local: &Path) -> Option<Self> {
        let mut parts = Path::new(identifier).components();
        let (Some(Component::Normal(name)), None) = (parts.next(), parts.next()) else {
            return None;
        };
        (roaming.is_absolute() && local.is_absolute()).then(|| Self {
            roaming: roaming.join(name),
            local: local.join(name),
            packages: local.join("Packages"),
        })
    }
}

/// Borra lo pedido. Lo que devuelve es el código con que acaba el programa: 0, no queda nada de
/// ello; 1, algo no se ha podido borrar; 2, hay otro ForJalAI abierto con esos datos.
pub(crate) fn run(identifier: &str, what: What) -> i32 {
    let Ok(_only) = crate::single_instance::claim(identifier) else {
        return 2;
    };
    let place = |name| std::env::var_os(name).map(PathBuf::from);
    let folders = place("APPDATA")
        .zip(place("LOCALAPPDATA"))
        .and_then(|(roaming, local)| Folders::of(identifier, &roaming, &local));
    match folders {
        Some(folders) if clear(&folders, what, LET_GO) => 0,
        _ => 1,
    }
}

/// `true` si no queda nada de lo pedido.
fn clear(folders: &Folders, what: What, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    let mut clean = true;
    if what.conversations {
        // Antes que las fichas: dicen qué carpetas se le dejaron a cada una.
        let homes = Homes {
            programs: folders.local.join("apps"),
            program_files: None,
            places: Places::default(),
            private: Vec::new(),
        };
        clean &= forget_apps(&homes, &Cards::new(folders.roaming.join("apps")));
        forget_containers(&homes, &folders.packages);
        clean &= remove(&folders.roaming, end);
    }
    let inside = std::fs::read_dir(&folders.local).into_iter().flatten();
    for entry in inside.flatten() {
        let is_model = MODELS.iter().any(|name| entry.file_name() == *name);
        if (is_model && what.models) || (!is_model && what.conversations) {
            clean &= remove(&entry.path(), end);
        }
    }
    // Solo si se ha quedado vacía.
    let _ = std::fs::remove_dir(&folders.local);
    clean
}

/// Las carpetas del usuario vuelven a tener los permisos de antes.
fn forget_apps(homes: &Homes, cards: &Cards) -> bool {
    let mut clean = true;
    for card in cards.all() {
        let given = card.folders.iter().map(|folder| &folder.path);
        for folder in given.chain(&card.granted) {
            clean &= plan::withdraw(homes, &card.id, folder).is_ok();
        }
    }
    clean
}

/// Los de este ForJalAI, también los que dejara a medias si se cerró de golpe.
fn forget_containers(homes: &Homes, packages: &Path) {
    let own = homes.container("").to_lowercase();
    let all = std::fs::read_dir(packages).into_iter().flatten();
    for entry in all.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.to_lowercase().starts_with(&own) {
            Cage::delete(&name);
        }
    }
}

/// Lo borra con todo lo de dentro, e insiste hasta `end`. De un enlace borra el enlace, no lo que
/// hay al otro lado.
fn remove(path: &Path, end: Instant) -> bool {
    loop {
        let Ok(found) = std::fs::symlink_metadata(path) else {
            return true;
        };
        let kind = found.file_type();
        let done = if kind.is_symlink() {
            std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))
        } else if kind.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        if done.is_ok() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests;
