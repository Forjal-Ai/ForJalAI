//! Los paquetes instalados de un proyecto (`node_modules`), copiados a la carpeta de ForJalAI
//! para lo que se ejecuta (T10, fase 2).
//!
//! La copia se queda de una vez para otra. Antes de cada ejecución se compara con la del
//! usuario por tamaño y fecha, que Windows da al listar una carpeta, y se copia lo que haya
//! cambiado. De la suya no cambia nada, ni los permisos. Y lo encerrado no puede cambiar la
//! copia: si pudiera, lo que dejara hoy un programa se ejecutaría mañana.
//!
//! Medido el 2026-12-25: comparar 11.000 archivos, 30 ms. Lo que
//! tarda la primera vez no es copiarlos, sino el antivirus, que revisa cada archivo nuevo al
//! abrirlo: por eso se abren según se copian, varios a la vez.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use super::bench::BenchProblem;
use crate::apps::cage::{Access, Cage, like};
use crate::engines::tool_loop::Progress;
use crate::projects::disk::Root;
use crate::projects::names::RelPath;
use crate::projects::write::Digest;

/// Con más no se copia: el proyecto se ejecuta sin ellos, y se dice. Uno de los de antes con
/// `react-scripts` tiene 38.000.
const MAX_FILES: usize = 100_000;
const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Proyectos de los que se guarda la copia, y lo que pueden ocupar entre todas.
const KEPT: usize = 3;
const KEPT_BYTES: u64 = MAX_BYTES;
/// Copiar y abrir es esperar al disco y al antivirus: con 16 a la vez, un tercio menos que
/// con 8.
const THREADS: usize = 16;
/// Lo que empieza por punto y es de los paquetes. Lo demás (`.cache`, `.vite`, `.astro`…) lo
/// dejan las herramientas: puede llevar dentro una clave del proyecto, y si estuviera no lo
/// podrían cambiar.
const OWN_DOTS: [&str; 9] = [
    ".bin",
    ".package-lock.json",
    ".modules.yaml",
    ".pnpm",
    ".store",
    ".bun",
    ".yarn-integrity",
    ".yarn-state.yml",
    ".prisma",
];
/// Lo que se abre al copiarlo: es lo que después lee quien ejecuta.
const OPENED: [&str; 9] = [
    "js", "mjs", "cjs", "json", "node", "exe", "dll", "py", "pyd",
];
/// Donde se guardan, junto a la copia del proyecto.
pub(crate) const PLACE: &str = "_paquetes";
pub(crate) const MODULES: &str = "node_modules";
pub(super) const MANIFEST: &str = "package.json";
pub(super) const LOCK: &str = "package-lock.json";
/// Al lado van las carpetas del proyecto que tienen paquetes: que no se confundan.
const STATE: &str = ".forjal-estado.json";
const SAMPLE: &str = ".forjal-muestra";
/// Lo que pide `package.json`, por grupos.
const GROUPS: [&str; 6] = [
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
    "overrides",
    "workspaces",
];
/// Lo que se espera a que Windows suelte una carpeta de un programa que acaba de morir.
const PATIENCE: Duration = Duration::from_secs(3);

/// Lo que se recuerda de una copia.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// La copia del proyecto a la que llevan sus enlaces: `V:\proyecto`.
    base: Option<String>,
    used_ms: u64,
    bytes: u64,
    /// Las carpetas del proyecto que tienen paquetes: la suya, y las de sus partes.
    places: Vec<String>,
    /// Lo que ha instalado ForJalAI en la copia y aún no está en la carpeta del usuario.
    ahead: Option<Ahead>,
}

/// La copia va por delante de la carpeta del usuario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Ahead {
    /// Cómo estaba la suya. Si cambia, ha instalado algo por su cuenta y manda la suya.
    yours: String,
    /// La carpeta del `package.json` con el que se instaló.
    folder: String,
    /// Los paquetes que pide ([`asks`]). Cuando el suyo pida los mismos, se le ponen.
    asks: String,
    /// Su `package-lock.json`, si lo tenía. Si ya no es ese, no se le cambia.
    lock: Option<String>,
}

/// Los paquetes que pide un `package.json`, resumidos. Lo demás que cambie no importa.
pub(super) fn asks(manifest: &str) -> String {
    let package: serde_json::Value =
        serde_json::from_str(manifest.trim_start_matches('\u{FEFF}')).unwrap_or_default();
    let groups: BTreeMap<&str, &serde_json::Value> = GROUPS
        .iter()
        .filter_map(|group| Some((*group, package.get(group)?)))
        .filter(|(_, asked)| asked.as_object().is_none_or(|asked| !asked.is_empty()))
        .collect();
    let text = serde_json::to_vec(&groups).unwrap_or_default();
    crate::engines::download::to_hex(&Sha256::digest(text))
}

/// La copia de los paquetes de un proyecto.
pub(crate) struct Shelf {
    folder: PathBuf,
}

/// La clave con la que se guarda lo de un proyecto.
pub(crate) fn key_of(project_id: &str) -> String {
    let digest = Sha256::digest(project_id.as_bytes());
    digest[..6]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Shelf {
    pub(crate) fn of(programs: &Path, key: &str) -> Self {
        Self {
            folder: programs.join(PLACE).join(key),
        }
    }

    fn state(&self) -> State {
        std::fs::read(self.folder.join(STATE))
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    fn save(&self, state: &State) -> Result<(), BenchProblem> {
        let text = serde_json::to_vec(state).unwrap_or_default();
        Ok(std::fs::write(self.folder.join(STATE), text)?)
    }

    /// La unidad que conviene pedir: sus enlaces van por ella.
    pub(crate) fn letter(&self) -> Option<char> {
        let base = self.state().base?;
        let mut chars = base.chars();
        let letter = chars.next().filter(char::is_ascii_uppercase)?;
        (chars.as_str() == format!(r":\{}", super::bench::PROJECT)).then_some(letter)
    }

    pub(crate) fn ahead(&self) -> Option<Ahead> {
        self.state().ahead
    }

    /// `node_modules` de una carpeta del proyecto, en la copia.
    pub(crate) fn modules(&self, place: &RelPath) -> PathBuf {
        inside(&self.folder, place).join(MODULES)
    }

    /// La lista de versiones de lo que ha instalado ForJalAI ahí y aún no tiene el usuario.
    pub(super) fn lock_of(&self, place: &RelPath) -> Option<Vec<u8>> {
        let ahead = self.ahead()?;
        (ahead.folder == place.to_string())
            .then(|| std::fs::read(inside(&self.folder, place).join(LOCK)).ok())
            .flatten()
    }

    /// ¿Pide ya el `package.json` del usuario lo que se ha instalado en la copia?
    pub(crate) fn is_wanted(&self, project: &Root) -> bool {
        let Some(ahead) = self.ahead() else {
            return false;
        };
        let Ok(folder) = RelPath::parse(&ahead.folder) else {
            return false;
        };
        let manifest = inside(Path::new(&project.path()), &folder).join(MANIFEST);
        std::fs::read_to_string(manifest).is_ok_and(|manifest| asks(&manifest) == ahead.asks)
    }

    /// El usuario no quiere el `package.json` de esa carpeta: lo instalado para él, tampoco.
    pub(crate) fn refuse(&self, folder: &RelPath) {
        let state = self.state();
        if state
            .ahead
            .as_ref()
            .is_some_and(|ahead| ahead.folder == folder.to_string())
        {
            // Sin apuntarlo, la próxima vez se copian los suyos.
            let done = self.save(&State {
                ahead: None,
                ..state
            });
            if done.is_err() {
                self.forget();
            }
        }
    }

    pub(crate) fn forget(&self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }

    /// Prepara la carpeta: `reads` la puede leer; `installs`, cambiar. Los permisos se dan
    /// vacía, y lo que llegue nace con ellos.
    pub(super) fn begin(&self, reads: &Cage, installs: &Cage) -> Result<Root, BenchProblem> {
        let cage = |problem| BenchProblem::Failed(format!("{problem:?}"));
        let own = |folder: &Path| {
            Root::own(folder).map_err(|problem| BenchProblem::Failed(format!("{problem:?}")))
        };
        if self.folder.is_dir() {
            let root = own(&self.folder)?;
            if reads.has(&root, Access::Read) && installs.has(&root, Access::Change) {
                return Ok(root);
            }
            std::fs::remove_dir_all(&self.folder)?;
        }
        std::fs::create_dir_all(&self.folder)?;
        let root = own(&self.folder)?;
        reads.allow(&root, Access::Read).map_err(cage)?;
        installs.allow(&root, Access::Change).map_err(cage)?;
        Ok(root)
    }

    /// Pone la copia al día con los paquetes del usuario. `places` son las carpetas del
    /// proyecto que podrían tenerlos.
    pub(crate) fn refresh(&self, job: &Refresh<'_>) -> Result<(), BenchProblem> {
        let theirs: Vec<(RelPath, PathBuf)> = job
            .places
            .iter()
            .filter_map(|place| Some((place.clone(), in_project(job.project?, place)?)))
            .collect();
        let before = self.state();
        if theirs.is_empty() && before.places.is_empty() {
            return Ok(());
        }
        let mut trees = Vec::new();
        for (place, folder) in theirs {
            trees.push((place, look(&folder, &is_cache, job.cancel)?, folder));
        }
        let yours = fingerprint(trees.iter().map(|(place, tree, _)| (place, tree)));
        // Lo que ha instalado ForJalAI vale mientras el usuario no instale otra cosa.
        if before
            .ahead
            .as_ref()
            .is_some_and(|ahead| ahead.yours == yours)
        {
            self.relink(&before, job)?;
            return self.save(&State {
                base: Some(text(&job.base)),
                used_ms: now_ms(),
                ..before
            });
        }
        let (files, bytes) = trees.iter().fold((0, 0), |(files, bytes), (_, tree, _)| {
            (files + tree.files.len(), bytes + tree.bytes())
        });
        if files > MAX_FILES || bytes > MAX_BYTES {
            self.forget();
            return Err(BenchProblem::TooBig);
        }
        self.begin(job.reads, job.installs)?;
        // Los que ya no están.
        for gone in &before.places {
            if !trees.iter().any(|(place, ..)| place.to_string() == *gone)
                && let Ok(place) = RelPath::parse(gone)
            {
                let _ = std::fs::remove_dir_all(self.modules(&place));
            }
        }
        for (place, tree, folder) in &trees {
            self.copy(place, folder, tree, job)?;
        }
        self.save(&State {
            base: Some(text(&job.base)),
            used_ms: now_ms(),
            bytes,
            places: trees.iter().map(|(place, ..)| place.to_string()).collect(),
            ahead: None,
        })?;
        Ok(())
    }

    /// Los enlaces de la copia, por la unidad de ahora.
    fn relink(&self, state: &State, job: &Refresh<'_>) -> Result<(), BenchProblem> {
        let now = text(&job.base);
        let Some(before) = state.base.as_ref().filter(|base| **base != now) else {
            return Ok(());
        };
        for place in state
            .places
            .iter()
            .filter_map(|place| RelPath::parse(place).ok())
        {
            let modules = self.modules(&place);
            for (path, target) in look(&modules, &is_cache, job.cancel)?.links {
                if let Some(inside) = inside_of(&target, Path::new(before)) {
                    let link = modules.join(path);
                    remove(&link);
                    junction(&link, &job.base.join(inside))?;
                }
            }
        }
        Ok(())
    }

    /// Deja la copia de una carpeta igual que la del usuario.
    fn copy(
        &self,
        place: &RelPath,
        from: &Path,
        theirs: &Tree,
        job: &Refresh<'_>,
    ) -> Result<(), BenchProblem> {
        let to = self.modules(place);
        std::fs::create_dir_all(&to)?;
        let mine = look(&to, &is_cache, job.cancel)?;
        // En la copia, un enlace a algo del proyecto lleva a la copia del proyecto.
        let links = theirs.links_as(|target| {
            let inside = inside_of(target, Path::new(&job.project?.path()))?;
            Some(job.base.join(inside))
        });
        let changes = Changes::between(theirs, &links, &mine);
        if changes.is_empty() {
            return Ok(());
        }
        self.unlock(&to)?;
        changes.make(from, &to, job.progress, job.cancel)?;
        self.lock(&to, job.reads)
    }

    /// Lo que nazca en `node_modules` tendrá los permisos de la copia, como lo demás.
    pub(crate) fn unlock(&self, modules: &Path) -> Result<(), BenchProblem> {
        let failed = |problem| BenchProblem::Failed(format!("{problem:?}"));
        let sample = self.folder.join(SAMPLE);
        let _ = std::fs::remove_dir_all(&sample);
        std::fs::create_dir(&sample)?;
        let root =
            Root::own(modules).map_err(|problem| BenchProblem::Failed(format!("{problem:?}")))?;
        let done = like(&root, &sample).map_err(failed);
        let _ = std::fs::remove_dir(&sample);
        done
    }

    /// Y desde aquí, lo que cree un programa será suyo, y los paquetes no los podrá tocar.
    pub(crate) fn lock(&self, modules: &Path, reads: &Cage) -> Result<(), BenchProblem> {
        let root =
            Root::own(modules).map_err(|problem| BenchProblem::Failed(format!("{problem:?}")))?;
        reads
            .allow_new(&root)
            .map_err(|problem| BenchProblem::Failed(format!("{problem:?}")))
    }

    /// Lleva los paquetes a la copia del proyecto. Vuelven al soltar lo que devuelve.
    pub(crate) fn lend(&self, project: &Path) -> Result<Lent, BenchProblem> {
        let mut lent = Lent { moved: Vec::new() };
        for place in self.state().places {
            let Ok(place) = RelPath::parse(&place) else {
                continue;
            };
            let from = self.modules(&place);
            let to = inside(project, &place).join(MODULES);
            let names = names_in(&from);
            // Una parte del proyecto que el modelo ha quitado.
            if !from.is_dir() || !to.parent().is_some_and(Path::is_dir) {
                continue;
            }
            std::fs::rename(&from, &to)?;
            lent.moved.push(Moved { from, to, names });
        }
        Ok(lent)
    }

    /// Apunta lo que se acaba de instalar en la copia.
    pub(super) fn installed(&self, new: &New<'_>, cancel: &AtomicBool) -> Result<(), BenchProblem> {
        let theirs = theirs(new.project, new.places, cancel)?;
        let mut own = Vec::new();
        let mut bytes = 0;
        for place in new.places {
            let modules = self.modules(place);
            if modules.is_dir() {
                bytes += look(&modules, &is_cache, cancel)?.bytes();
                own.push(place.to_string());
            }
        }
        let place = inside(&self.folder, new.folder);
        std::fs::create_dir_all(&place)?;
        std::fs::write(place.join(LOCK), new.lock)?;
        let lock = new
            .project
            .and_then(|root| root.digest(&new.folder.join(LOCK)).ok());
        self.save(&State {
            base: Some(text(new.base)),
            used_ms: now_ms(),
            bytes,
            places: own,
            ahead: Some(Ahead {
                yours: fingerprint(theirs.iter().map(|(place, tree)| (place, tree))),
                folder: new.folder.to_string(),
                asks: asks(new.manifest),
                lock: lock.map(|lock| lock.to_string()),
            }),
        })
    }

    /// Pone en la carpeta del usuario lo que ForJalAI ha instalado en la copia (con su
    /// permiso), si su `package.json` ya lo pide. La copia deja de ir por delante. Si mientras
    /// tanto él ha instalado algo, no toca nada. Dice si lo ha hecho.
    pub(crate) fn deliver(
        &self,
        project: &Root,
        progress: &Progress,
        cancel: &AtomicBool,
    ) -> Result<bool, BenchProblem> {
        let state = self.state();
        let Some(ahead) = state.ahead.as_ref().filter(|_| self.is_wanted(project)) else {
            return Ok(false);
        };
        let places: Vec<RelPath> = state
            .places
            .iter()
            .filter_map(|place| RelPath::parse(place).ok())
            .collect();
        let theirs = theirs(Some(project), &places, cancel)?;
        if fingerprint(theirs.iter().map(|(place, tree)| (place, tree))) != ahead.yours {
            return Ok(false);
        }
        let own = PathBuf::from(project.path());
        for place in &places {
            let from = self.modules(place);
            let parent = inside(&own, place);
            if !from.is_dir() || !parent.is_dir() {
                continue;
            }
            let mine = look(&from, &is_cache, cancel)?;
            // Los enlaces de la copia van por su unidad: aquí, por la carpeta de verdad.
            let base = state.base.as_deref().map(Path::new);
            let links = mine.links_as(|target| Some(own.join(inside_of(target, base?)?)));
            let to = parent.join(MODULES);
            if to.exists() {
                let there = look(&to, &is_cache, cancel)?;
                Changes::between(&mine, &links, &there).make(&from, &to, progress, cancel)?;
            } else {
                // De golpe: o están todos, o no hay ninguno.
                let partial = parent.join(".node_modules-forjal");
                let _ = std::fs::remove_dir_all(&partial);
                std::fs::create_dir(&partial)?;
                let done = Changes::between(&mine, &links, &Tree::default())
                    .make(&from, &partial, progress, cancel)
                    .and_then(|()| rename(&partial, &to));
                if done.is_err() {
                    let _ = std::fs::remove_dir_all(&partial);
                }
                done?;
            }
        }
        self.deliver_lock(project, ahead)?;
        self.save(&State {
            ahead: None,
            ..state
        })?;
        Ok(true)
    }

    /// Las versiones que se han instalado, para que otro equipo ponga las mismas.
    fn deliver_lock(&self, project: &Root, ahead: &Ahead) -> Result<(), BenchProblem> {
        let failed = |problem| BenchProblem::Failed(format!("{problem:?}"));
        let folder = RelPath::parse(&ahead.folder)
            .map_err(|problem| BenchProblem::Failed(format!("{problem:?}")))?;
        let (path, mine) = (folder.join(LOCK), inside(&self.folder, &folder).join(LOCK));
        let Ok(mine) = std::fs::read(mine) else {
            return Ok(());
        };
        let now = project.digest(&path).ok();
        if mine.is_empty() || now == Some(Digest::of(&mine)) {
            return Ok(());
        }
        match (now, ahead.lock.as_deref().and_then(Digest::parse)) {
            (None, None) => project
                .create_file(&path, &mine)
                .map(|_| ())
                .map_err(failed),
            (Some(now), Some(before)) if now == before => {
                project.replace_file(&path, now, &mine).map_err(failed)
            }
            // La ha cambiado él: manda la suya.
            _ => Ok(()),
        }
    }
}

/// Lo que se ha instalado, y con qué.
pub(super) struct New<'a> {
    /// La carpeta del usuario; `None` si es un `.zip`.
    pub project: Option<&'a Root>,
    pub places: &'a [RelPath],
    /// La del `package.json`.
    pub folder: &'a RelPath,
    pub manifest: &'a str,
    pub lock: &'a str,
    /// Dónde estaba la copia del proyecto, como la veía npm.
    pub base: &'a Path,
}

/// Los paquetes que tiene el usuario en esas carpetas.
fn theirs(
    project: Option<&Root>,
    places: &[RelPath],
    cancel: &AtomicBool,
) -> Result<Vec<(RelPath, Tree)>, BenchProblem> {
    let mut found = Vec::new();
    for place in places {
        if let Some(folder) = project.and_then(|root| in_project(root, place)) {
            found.push((place.clone(), look(&folder, &is_cache, cancel)?));
        }
    }
    Ok(found)
}

/// Una carpeta del proyecto, dentro de otra.
pub(super) fn inside(folder: &Path, place: &RelPath) -> PathBuf {
    place
        .parts()
        .iter()
        .fold(folder.to_path_buf(), |folder, part| folder.join(part))
}

/// Lo que hace falta para poner al día la copia.
pub(crate) struct Refresh<'a> {
    /// La carpeta del usuario; `None` si es un `.zip`, que no los lleva.
    pub project: Option<&'a Root>,
    pub places: &'a [RelPath],
    /// Dónde estará la copia del proyecto, como la ve quien ejecuta.
    pub base: PathBuf,
    /// Quien ejecuta.
    pub reads: &'a Cage,
    /// Quien instala.
    pub installs: &'a Cage,
    pub progress: &'a Progress,
    pub cancel: &'a AtomicBool,
}

struct Moved {
    from: PathBuf,
    to: PathBuf,
    /// Lo que había: lo demás es del programa.
    names: HashSet<std::ffi::OsString>,
}

/// Los paquetes, puestos en la copia del proyecto.
pub(crate) struct Lent {
    moved: Vec<Moved>,
}

impl Lent {
    /// Las carpetas de paquetes que hay ahora en la copia del proyecto.
    pub(super) fn folders(&self) -> Vec<PathBuf> {
        self.moved.iter().map(|moved| moved.to.clone()).collect()
    }

    /// Los guarda con lo que se acaba de instalar: todo lo que hay ahí es suyo.
    pub(super) fn take(
        &mut self,
        project: &Path,
        places: &[RelPath],
        shelf: &Shelf,
    ) -> Result<(), BenchProblem> {
        self.moved.clear();
        // Si se queda a medias, la próxima vez se copian los del usuario.
        remove(&shelf.folder.join(STATE));
        for place in places {
            let from = inside(project, place).join(MODULES);
            let to = shelf.modules(place);
            let _ = std::fs::remove_dir_all(&to);
            if !from.is_dir() {
                continue;
            }
            for name in names_in(&from) {
                if name.to_str().is_some_and(is_cache) {
                    remove(&from.join(name));
                }
            }
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            rename(&from, &to)?;
        }
        Ok(())
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        // Al revés: los de dentro, antes que los de fuera.
        for Moved { from, to, names } in self.moved.drain(..).rev() {
            for name in names_in(&to) {
                if !names.contains(&name) {
                    remove(&to.join(name));
                }
            }
            if rename(&to, &from).is_err() {
                // Se quedarían a medias: la próxima vez se copian otra vez.
                if let Some(shelf) = from.parent() {
                    let _ = std::fs::remove_file(shelf.join(STATE));
                }
            }
        }
    }
}

/// Un archivo, una carpeta o un enlace. De un enlace, lo de detrás no se toca.
fn remove(path: &Path) {
    let Ok(info) = std::fs::symlink_metadata(path) else {
        return;
    };
    let _ = if info.is_dir() {
        std::fs::remove_dir_all(path)
    } else if info.is_symlink() {
        std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))
    } else {
        std::fs::remove_file(path)
    };
}

/// Cambia una carpeta de sitio. Un programa que acaba de morir puede tenerla cogida un
/// momento.
fn rename(from: &Path, to: &Path) -> Result<(), BenchProblem> {
    let started = std::time::Instant::now();
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if started.elapsed() >= PATIENCE => return Err(error.into()),
            Err(_) => std::thread::sleep(Duration::from_millis(60)),
        }
    }
}

fn names_in(folder: &Path) -> HashSet<std::ffi::OsString> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name())
        .collect()
}

/// El programa de un paquete que se llama así, por su ruta desde `node_modules`. Solo los que
/// están escritos para Node.
pub(crate) fn program_in(modules: &Path, name: &str) -> Option<RelPath> {
    let fine = |name: &str| RelPath::parse(name).is_ok_and(|path| path.parts().len() == 1);
    if !fine(name) {
        return None;
    }
    // npm, pnpm y yarn dejan una orden de Windows por programa, que dice dónde está:
    // `"%dp0%\..\vitest\vitest.mjs" %*`.
    let shim = std::fs::read_to_string(modules.join(".bin").join(format!("{name}.cmd")));
    let by_shim = shim.ok().and_then(|text| {
        [r"%dp0%\..\", r"%~dp0\..\"].iter().find_map(|mark| {
            let at = text.find(mark)? + mark.len();
            text[at..].split('"').next().map(str::to_string)
        })
    });
    let by_name = || {
        let text = std::fs::read(modules.join(name).join(MANIFEST)).ok()?;
        let package: serde_json::Value = serde_json::from_slice(&text).ok()?;
        let entry = package["bin"]
            .as_str()
            .or_else(|| package["bin"][name].as_str())?;
        Some(format!("{name}/{entry}"))
    };
    let path = RelPath::parse(&by_shim.or_else(by_name)?).ok()?;
    let file = inside(modules, &path);
    let kind = file.extension().unwrap_or_default().to_ascii_lowercase();
    (["", "js", "mjs", "cjs"].iter().any(|one| kind == *one) && file.is_file()).then_some(path)
}

/// La carpeta de paquetes que hay en ese sitio del proyecto, si es una carpeta de verdad.
pub(crate) fn in_project(project: &Root, place: &RelPath) -> Option<PathBuf> {
    let folder = inside(Path::new(&project.path()), place).join(MODULES);
    std::fs::symlink_metadata(&folder)
        .is_ok_and(|info| info.is_dir() && !info.is_symlink())
        .then_some(folder)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// La parte de una ruta que cuelga de una carpeta, sin distinguir mayúsculas.
pub(super) fn inside_of(path: &Path, folder: &Path) -> Option<PathBuf> {
    let (path, folder) = (path.to_str()?, folder.to_str()?);
    let folder = format!("{}\\", folder.trim_end_matches('\\'));
    let start = path.get(..folder.len())?;
    (start.to_lowercase() == folder.to_lowercase()).then(|| PathBuf::from(&path[folder.len()..]))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// Borra las copias de más: se quedan las últimas que se han usado. `keep` no se toca.
pub(crate) fn tidy(programs: &Path, keep: &str) {
    let mut all: Vec<(u64, u64, String)> = std::fs::read_dir(programs.join(PLACE))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let key = entry.file_name().into_string().ok()?;
            let state = Shelf::of(programs, &key).state();
            let used = if key == keep { u64::MAX } else { state.used_ms };
            Some((used, state.bytes, key))
        })
        .collect();
    all.sort_by(|one, other| other.cmp(one));
    let mut total = 0;
    for (at, (used, bytes, key)) in all.iter().enumerate() {
        total += bytes;
        if *used != u64::MAX && (at >= KEPT || total > KEPT_BYTES) {
            Shelf::of(programs, key).forget();
        }
    }
}

// ---------------------------------------------------------------------------
// Mirar y copiar
// ---------------------------------------------------------------------------

/// Lo que hay en una carpeta, sin abrir nada. Las rutas, desde ella.
#[derive(Debug, Default)]
struct Tree {
    /// Tamaño y fecha.
    files: HashMap<String, (u64, u64)>,
    folders: HashSet<String>,
    links: HashMap<String, PathBuf>,
}

impl Tree {
    fn bytes(&self) -> u64 {
        self.files.values().map(|(size, _)| size).sum()
    }

    /// Los enlaces, a donde tienen que llevar. Los que salen del proyecto no se copian.
    fn links_as(&self, to: impl Fn(&Path) -> Option<PathBuf>) -> HashMap<String, PathBuf> {
        self.links
            .iter()
            .filter_map(|(path, target)| Some((path.clone(), to(target)?)))
            .collect()
    }
}

/// Lo que no se mira de una carpeta, por su ruta desde ella.
type Skip<'a> = &'a (dyn Fn(&str) -> bool + Sync);

/// Lo que hay en `node_modules` y no es de los paquetes.
fn is_cache(path: &str) -> bool {
    path.starts_with('.') && !path.contains('\\') && !OWN_DOTS.contains(&path)
}

fn look(folder: &Path, skip: Skip<'_>, cancel: &AtomicBool) -> Result<Tree, BenchProblem> {
    let tree = Mutex::new(Tree::default());
    spread(vec![String::new()], cancel, |place, more| {
        let mut found = Tree::default();
        for entry in std::fs::read_dir(folder.join(&place))
            .into_iter()
            .flatten()
            .flatten()
        {
            let (Ok(info), Ok(name)) = (entry.metadata(), entry.file_name().into_string()) else {
                continue;
            };
            let path = if place.is_empty() {
                name
            } else {
                format!("{place}\\{name}")
            };
            if skip(&path) {
                continue;
            }
            if info.is_symlink() {
                if let Ok(target) = std::fs::read_link(entry.path()) {
                    found.links.insert(path, target);
                }
            } else if info.is_dir() {
                more.push(path.clone());
                found.folders.insert(path);
            } else {
                found
                    .files
                    .insert(path, (info.file_size(), info.last_write_time()));
            }
        }
        let mut tree = tree.lock().unwrap_or_else(PoisonError::into_inner);
        tree.files.extend(found.files);
        tree.folders.extend(found.folders);
        tree.links.extend(found.links);
        Ok(())
    })?;
    Ok(tree.into_inner().unwrap_or_else(PoisonError::into_inner))
}

/// Deja una carpeta igual que otra, sin lo que diga `skip`. Los enlaces no se copian.
pub(super) fn mirror(
    from: &Path,
    to: &Path,
    skip: &[&str],
    progress: &Progress,
    cancel: &AtomicBool,
) -> Result<(), BenchProblem> {
    std::fs::create_dir_all(to)?;
    let theirs = look(from, &|path| skip.contains(&path), cancel)?;
    let mine = look(to, &|_| false, cancel)?;
    if theirs.files.len() > MAX_FILES || theirs.bytes() > MAX_BYTES {
        return Err(BenchProblem::TooBig);
    }
    Changes::between(&theirs, &HashMap::new(), &mine).make(from, to, progress, cancel)
}

/// Cambia si cambia cualquier archivo de esas carpetas.
fn fingerprint<'a>(trees: impl Iterator<Item = (&'a RelPath, &'a Tree)>) -> String {
    let mut hasher = Sha256::new();
    for (place, tree) in trees {
        hasher.update(place.key().as_bytes());
        let mut files: Vec<_> = tree.files.iter().collect();
        files.sort_unstable();
        for (path, (size, date)) in files {
            hasher.update(path.as_bytes());
            hasher.update(size.to_le_bytes());
            hasher.update(date.to_le_bytes());
        }
        let mut links: Vec<_> = tree.links.keys().collect();
        links.sort_unstable();
        for link in links {
            hasher.update(link.as_bytes());
        }
    }
    crate::engines::download::to_hex(&hasher.finalize())
}

/// Lo que hay que hacer para que una carpeta quede como otra.
#[derive(Debug, Default)]
struct Changes {
    remove: Vec<String>,
    folders: Vec<String>,
    files: Vec<String>,
    links: Vec<(String, PathBuf)>,
}

impl Changes {
    fn between(from: &Tree, links: &HashMap<String, PathBuf>, to: &Tree) -> Self {
        let mut remove: Vec<String> = to
            .files
            .keys()
            .filter(|path| !from.files.contains_key(*path))
            .chain(
                to.folders
                    .iter()
                    .filter(|path| !from.folders.contains(*path)),
            )
            .chain(
                to.links
                    .iter()
                    .filter(|(path, target)| links.get(*path) != Some(*target))
                    .map(|(path, _)| path),
            )
            .cloned()
            .collect();
        // Con una carpeta se va lo que lleva dentro.
        remove.sort_unstable();
        let mut last = String::new();
        remove.retain(|path| {
            let within = !last.is_empty() && path.starts_with(&last);
            if !within {
                last = format!("{path}\\");
            }
            !within
        });
        let mut folders: Vec<String> = from.folders.difference(&to.folders).cloned().collect();
        folders.sort_unstable();
        Self {
            remove,
            folders,
            files: from
                .files
                .iter()
                .filter(|(path, seen)| to.files.get(*path) != Some(*seen))
                .map(|(path, _)| path.clone())
                .collect(),
            links: links
                .iter()
                .filter(|(path, target)| to.links.get(*path) != Some(*target))
                .map(|(path, target)| (path.clone(), target.clone()))
                .collect(),
        }
    }

    fn is_empty(&self) -> bool {
        self.remove.is_empty()
            && self.folders.is_empty()
            && self.files.is_empty()
            && self.links.is_empty()
    }

    fn make(
        self,
        from: &Path,
        to: &Path,
        progress: &Progress,
        cancel: &AtomicBool,
    ) -> Result<(), BenchProblem> {
        for path in &self.remove {
            remove(&to.join(path));
        }
        for path in &self.folders {
            match std::fs::create_dir(to.join(path)) {
                Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                    return Err(error.into());
                }
                _ => {}
            }
        }
        progress.copying(self.files.len() as u64);
        spread(self.files, cancel, |path, _| {
            let copy = to.join(&path);
            std::fs::copy(from.join(&path), &copy)?;
            prepare(&copy);
            progress.one_more();
            Ok(())
        })?;
        for (path, target) in &self.links {
            junction(&to.join(path), target)?;
        }
        Ok(())
    }
}

/// Un archivo recién copiado: que se pueda cambiar o borrar cuando toque, y que el antivirus
/// lo revise ya.
fn prepare(file: &Path) {
    if let Ok(info) = std::fs::metadata(file)
        && info.permissions().readonly()
    {
        let mut open = info.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        open.set_readonly(false);
        let _ = std::fs::set_permissions(file, open);
    }
    let kind = file.extension().unwrap_or_default().to_ascii_lowercase();
    if OPENED.iter().any(|opened| kind == *opened)
        && let Ok(mut opened) = std::fs::File::open(file)
    {
        let _ = opened.read(&mut [0; 1]);
    }
}

/// Reparte un trabajo entre varios hilos. Uno puede dar más trabajo. Al primer problema, o al
/// detenerlo, se deja.
fn spread<T: Send>(
    first: Vec<T>,
    cancel: &AtomicBool,
    work: impl Fn(T, &mut Vec<T>) -> std::io::Result<()> + Sync,
) -> Result<(), BenchProblem> {
    struct Pile<T> {
        left: Vec<T>,
        working: usize,
        problem: Option<BenchProblem>,
    }
    let pile = Mutex::new(Pile {
        left: first,
        working: 0,
        problem: None,
    });
    let news = Condvar::new();
    let hands = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..THREADS.min(hands * 2) {
            scope.spawn(|| {
                let mut now = pile.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        now.problem.get_or_insert(BenchProblem::Stopped);
                    }
                    if now.problem.is_some() || (now.left.is_empty() && now.working == 0) {
                        news.notify_all();
                        return;
                    }
                    let Some(one) = now.left.pop() else {
                        now = news.wait(now).unwrap_or_else(PoisonError::into_inner);
                        continue;
                    };
                    now.working += 1;
                    drop(now);
                    let mut more = Vec::new();
                    let done = work(one, &mut more);
                    now = pile.lock().unwrap_or_else(PoisonError::into_inner);
                    now.working -= 1;
                    now.left.append(&mut more);
                    if let Err(error) = done {
                        now.problem.get_or_insert(error.into());
                    }
                    news.notify_all();
                }
            });
        }
    });
    let pile = pile.into_inner().unwrap_or_else(PoisonError::into_inner);
    pile.problem.map_or(Ok(()), Err)
}

/// Un enlace a otra carpeta, como los que hacen npm y pnpm. No hace falta que esté.
pub(crate) fn junction(link: &Path, target: &Path) -> std::io::Result<()> {
    const SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const MOUNT_POINT: u32 = 0xA000_0003;
    std::fs::create_dir(link)?;
    let handle = OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(link)?;
    let shown: Vec<u16> = target.to_string_lossy().encode_utf16().collect();
    let real: Vec<u16> = r"\??\"
        .encode_utf16()
        .chain(shown.iter().copied())
        .collect();
    let bytes = |text: &[u16]| (text.len() * 2) as u16;
    // Cada texto acaba en cero, que no cuenta en su tamaño.
    let length = 8 + bytes(&real) + 2 + bytes(&shown) + 2;
    let mut data: Vec<u16> = vec![
        MOUNT_POINT as u16,
        (MOUNT_POINT >> 16) as u16,
        length,
        0,
        0,
        bytes(&real),
        bytes(&real) + 2,
        bytes(&shown),
    ];
    data.extend(real.into_iter().chain([0]).chain(shown).chain([0]));
    let mut returned = 0;
    // SAFETY: el identificador está abierto para escribir, y `data` es un bloque de ese tamaño
    // con el formato de `REPARSE_DATA_BUFFER` para un punto de montaje.
    let done = unsafe {
        DeviceIoControl(
            handle.as_raw_handle().cast(),
            SET_REPARSE_POINT,
            data.as_ptr().cast(),
            size_of_val(data.as_slice()) as u32,
            null_mut(),
            0,
            &mut returned,
            null::<windows_sys::Win32::System::IO::OVERLAPPED>().cast_mut(),
        )
    };
    if done == 0 {
        let error = std::io::Error::last_os_error();
        drop(handle);
        let _ = std::fs::remove_dir(link);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
