//! Programar: un proyecto en una carpeta o en un `.zip` (T8, fases 2 y 3).
//!
//! Aquí se decide qué se ve de un proyecto. Las reglas son las mismas para el
//! árbol de archivos y para el modelo; la diferencia es que el usuario puede ver
//! qué hay oculto y enseñar un archivo, y al modelo solo se le dice cuántos son.
//!
//! El modelo no escribe: propone ([`draft`]). Quien escribe es el usuario, archivo
//! a archivo, con [`write`].

pub(crate) mod archive;
pub(crate) mod copies;
pub(crate) mod diff;
pub(crate) mod disk;
pub(crate) mod draft;
pub(crate) mod hidden;
pub(crate) mod names;
pub(crate) mod open;
pub(crate) mod text;
pub(crate) mod tools;
pub(crate) mod unpack;
pub(crate) mod write;

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use archive::Archive;
use disk::{Entry, Refusal, Root};
use draft::Original;
use names::RelPath;
use text::Encoding;
use write::Digest;

/// Tamaño máximo de un archivo que se lee.
pub(crate) const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Archivos y carpetas que se recorren de una vez, como mucho.
const MAX_WALKED: usize = 50_000;

/// Dónde está el proyecto.
#[derive(Debug)]
pub(crate) enum Source {
    Folder(Root),
    Zip(Archive),
}

/// Un proyecto abierto. Lo que se enseña a mano se olvida al cerrarlo.
#[derive(Debug)]
pub(crate) struct Project {
    source: Source,
    /// Archivos ocultos que el usuario ha enseñado.
    shown: Mutex<HashMap<String, RelPath>>,
    /// Archivos en los que se ha visto una clave privada al leerlos.
    keys: Mutex<HashSet<String>>,
}

/// Por qué algo del árbol sale con candado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Lock {
    /// Se puede enseñar, si es un archivo.
    Hidden,
    /// No se sigue nunca.
    Link,
    /// Hay que descargarlo antes.
    Cloud,
}

/// Una línea del árbol de archivos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TreeItem {
    pub name: String,
    pub path: String,
    pub folder: bool,
    pub lock: Option<Lock>,
    /// Estaba oculto y lo ha enseñado el usuario.
    pub shown: bool,
}

/// Lo que ha dado un recorrido.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Walked {
    /// Archivos y carpetas que no se enseñan. Una carpeta cuenta una vez.
    pub hidden: usize,
    /// Había más de [`MAX_WALKED`].
    pub cut: bool,
    /// Lo ha parado el usuario.
    pub stopped: bool,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Project {
    pub(crate) fn new(source: Source) -> Self {
        Self {
            source,
            shown: Mutex::default(),
            keys: Mutex::default(),
        }
    }

    fn entries(&self, path: &RelPath) -> Result<Vec<Entry>, Refusal> {
        match &self.source {
            Source::Folder(root) => root.entries(path),
            Source::Zip(archive) => archive.entries(path),
        }
    }

    fn is_folder(&self, path: &RelPath) -> bool {
        self.entries(path).is_ok()
    }

    fn is_file(&self, path: &RelPath) -> bool {
        matches!(self.entries(path), Err(Refusal::WrongKind))
    }

    fn is_hidden(&self, path: &RelPath, folder: bool) -> bool {
        let key = path.key();
        (hidden::hidden_path(path, folder) || locked(&self.keys).contains(&key))
            && !locked(&self.shown).contains_key(&key)
    }

    fn lock(&self, path: &RelPath, entry: &Entry) -> Option<Lock> {
        if entry.link {
            Some(Lock::Link)
        } else if self.is_hidden(path, entry.folder) {
            Some(Lock::Hidden)
        } else if entry.cloud {
            Some(Lock::Cloud)
        } else {
            None
        }
    }

    /// Una carpeta del árbol: primero las carpetas, y todo por orden alfabético.
    /// Es para el usuario: lo oculto sale, con su candado.
    pub(crate) fn tree(&self, path: &RelPath) -> Result<Vec<TreeItem>, Refusal> {
        let mut entries = self.entries(path)?;
        sort(&mut entries);
        Ok(entries
            .into_iter()
            .map(|entry| {
                let inner = path.join(&entry.name);
                TreeItem {
                    lock: self.lock(&inner, &entry),
                    shown: locked(&self.shown).contains_key(&inner.key()),
                    path: inner.to_string(),
                    folder: entry.folder,
                    name: entry.name,
                }
            })
            .collect())
    }

    /// El usuario enseña un archivo oculto, hasta que cierre el proyecto.
    pub(crate) fn show(&self, path: &RelPath) -> Result<(), Refusal> {
        let (Some(name), above) = (
            path.parts().last(),
            RelPath::from_parts(path.parts()[..path.parts().len().saturating_sub(1)].to_vec()),
        ) else {
            return Err(Refusal::WrongKind);
        };
        let wanted = names::fold(name);
        let entry = self
            .entries(&above)?
            .into_iter()
            .find(|entry| names::fold(&entry.name) == wanted)
            .ok_or(Refusal::NotFound)?;
        if entry.folder {
            return Err(Refusal::WrongKind);
        }
        if entry.link {
            return Err(Refusal::Link);
        }
        // Se apunta sin distinguir mayúsculas, como todo lo demás. En una carpeta
        // que sí las distinga (las de WSL), enseñar `.env` enseña también `.ENV`.
        locked(&self.shown).insert(path.key(), above.join(&entry.name));
        Ok(())
    }

    /// Los archivos enseñados que hay dentro de una carpeta oculta.
    fn shown_in(&self, folder: &RelPath) -> Vec<RelPath> {
        let inside = format!("{}/", folder.key());
        let mut found: Vec<RelPath> = locked(&self.shown)
            .iter()
            .filter(|(key, _)| key.starts_with(&inside))
            .map(|(_, path)| path.clone())
            .collect();
        found.sort_by_key(RelPath::key);
        found
    }

    /// La carpeta en la que se puede escribir; `None` si es un `.zip`.
    pub(crate) fn root(&self) -> Option<&Root> {
        match &self.source {
            Source::Folder(root) => Some(root),
            Source::Zip(_) => None,
        }
    }

    /// El `.zip` del que sale; `None` si es una carpeta.
    pub(crate) fn archive(&self) -> Option<&Archive> {
        match &self.source {
            Source::Folder(_) => None,
            Source::Zip(archive) => Some(archive),
        }
    }

    pub(crate) fn is_hidden_file(&self, path: &RelPath) -> bool {
        self.is_hidden(path, false)
    }

    /// El texto de un archivo que se puede ver.
    pub(crate) fn text(&self, path: &RelPath, cancel: &AtomicBool) -> Result<String, Refusal> {
        self.read(path, cancel).map(|(_, text, _)| text)
    }

    /// Un archivo que se puede ver, con lo que hace falta para cambiarlo.
    pub(crate) fn original(
        &self,
        path: &RelPath,
        cancel: &AtomicBool,
    ) -> Result<Original, Refusal> {
        let (bytes, text, encoding) = self.read(path, cancel)?;
        // Si escrito otra vez no saliera igual, cambiar una línea estropearía otras.
        if text::encode(&text, encoding).as_ref() != Some(&bytes) {
            return Err(Refusal::NotText);
        }
        Ok(Original {
            digest: Digest::of(&bytes),
            text,
            encoding,
        })
    }

    /// ¿Se puede proponer ahí un archivo nuevo? `WrongKind` si ya hay algo.
    pub(crate) fn can_create(&self, path: &RelPath) -> Result<(), Refusal> {
        if self.is_hidden(path, false) {
            return Err(Refusal::Hidden);
        }
        match self.entries(path) {
            Err(Refusal::NotFound) => {}
            Ok(_) => return Err(Refusal::WrongKind),
            Err(refusal) => return Err(refusal),
        }
        // Lo que tiene encima son carpetas, o no existe todavía.
        let parts = path.parts();
        for depth in (1..parts.len()).rev() {
            match self.entries(&RelPath::from_parts(parts[..depth].to_vec())) {
                Ok(_) => break,
                Err(Refusal::NotFound) => {}
                Err(Refusal::WrongKind) => return Err(Refusal::Unreadable),
                Err(refusal) => return Err(refusal),
            }
        }
        Ok(())
    }

    fn read(
        &self,
        path: &RelPath,
        cancel: &AtomicBool,
    ) -> Result<(Vec<u8>, String, Encoding), Refusal> {
        let bytes = self.raw(path, MAX_FILE_BYTES, cancel)?;
        let (text, encoding) = text::read(&bytes).ok_or(Refusal::NotText)?;
        self.check_key(path, &text)?;
        Ok((bytes, text, encoding))
    }

    /// Un archivo que se puede ver, sea texto o no, si no pasa de `max`.
    pub(crate) fn bytes(
        &self,
        path: &RelPath,
        max: u64,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, Refusal> {
        let bytes = self.raw(path, max, cancel)?;
        if let Some((text, _)) = text::read(&bytes) {
            self.check_key(path, &text)?;
        }
        Ok(bytes)
    }

    /// Un archivo con una clave privada dentro se oculta, se llame como se llame.
    fn check_key(&self, path: &RelPath, text: &str) -> Result<(), Refusal> {
        let key = path.key();
        if hidden::has_private_key(text) && !locked(&self.shown).contains_key(&key) {
            locked(&self.keys).insert(key);
            return Err(Refusal::Hidden);
        }
        Ok(())
    }

    fn raw(&self, path: &RelPath, max: u64, cancel: &AtomicBool) -> Result<Vec<u8>, Refusal> {
        if self.is_hidden(path, false) {
            return Err(Refusal::Hidden);
        }
        match &self.source {
            Source::Folder(root) => {
                let opened = root.file(path).map_err(|refusal| {
                    // «Es una carpeta» diría que existe una que no se enseña.
                    if refusal == Refusal::WrongKind && self.is_hidden(path, true) {
                        Refusal::Hidden
                    } else {
                        refusal
                    }
                })?;
                // Es otro nombre de un archivo oculto.
                if opened
                    .aliases
                    .iter()
                    .any(|name| self.is_hidden(name, false))
                {
                    return Err(Refusal::Hidden);
                }
                if opened.size > max {
                    return Err(Refusal::TooBig);
                }
                let mut bytes = Vec::with_capacity(opened.size as usize);
                opened
                    .file
                    .take(max + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| Refusal::Unreadable)?;
                if bytes.len() as u64 > max {
                    return Err(Refusal::TooBig);
                }
                Ok(bytes)
            }
            Source::Zip(_) if self.is_hidden(path, true) && self.is_folder(path) => {
                Err(Refusal::Hidden)
            }
            Source::Zip(archive) => archive.read(path, max, cancel),
        }
    }

    /// Pasa por todos los archivos que se pueden ver a partir de `path`, que
    /// puede ser uno solo. `visit` devuelve `false` para dejarlo ahí.
    pub(crate) fn walk(
        &self,
        path: &RelPath,
        cancel: &AtomicBool,
        visit: &mut dyn FnMut(&RelPath, Option<u64>) -> bool,
    ) -> Result<Walked, Refusal> {
        self.walk_up_to(MAX_WALKED, path, cancel, visit)
    }

    fn walk_up_to(
        &self,
        limit: usize,
        path: &RelPath,
        cancel: &AtomicBool,
        visit: &mut dyn FnMut(&RelPath, Option<u64>) -> bool,
    ) -> Result<Walked, Refusal> {
        let mut walked = Walked {
            hidden: match &self.source {
                Source::Zip(archive) if path.is_root() => archive.unusable,
                _ => 0,
            },
            ..Walked::default()
        };
        if self.is_hidden(path, true) {
            let shown = self.shown_in(path);
            if shown.is_empty() {
                // Un archivo que se llama `dist` sí se ve.
                if self.is_hidden(path, false) || !self.is_file(path) {
                    return Err(Refusal::Hidden);
                }
                visit(path, None);
            }
            for file in shown {
                if !visit(&file, None) {
                    break;
                }
            }
            return Ok(walked);
        }
        let mut pending = vec![path.clone()];
        let mut seen = 0;
        while let Some(folder) = pending.pop() {
            let mut entries = match self.entries(&folder) {
                Ok(entries) => entries,
                // Un archivo suelto.
                Err(Refusal::WrongKind) if folder == *path && !self.is_hidden(path, false) => {
                    visit(path, None);
                    return Ok(walked);
                }
                // De un archivo oculto no se dice ni si está.
                Err(_) if folder == *path && self.is_hidden(path, false) => {
                    return Err(Refusal::Hidden);
                }
                Err(refusal) if folder == *path => return Err(refusal),
                // Una carpeta sin permiso, o que han borrado ahora mismo.
                Err(_) => continue,
            };
            // De una carpeta enorme no se leen más.
            walked.cut |= entries.len() >= disk::MAX_ENTRIES;
            sort(&mut entries);
            let mut inside = Vec::new();
            for entry in entries {
                if cancel.load(Ordering::Relaxed) {
                    walked.stopped = true;
                    return Ok(walked);
                }
                let inner = folder.join(&entry.name);
                let lock = self.lock(&inner, &entry);
                if lock.is_none() {
                    // Más abajo no se podría pedir: ninguna ruta tan honda vale.
                    if inner.parts().len() > names::MAX_DEPTH {
                        walked.cut = true;
                        continue;
                    }
                    seen += 1;
                    if seen > limit {
                        walked.cut = true;
                        return Ok(walked);
                    }
                }
                match lock {
                    Some(Lock::Hidden) => {
                        walked.hidden += 1;
                        for file in self.shown_in(&inner) {
                            if !visit(&file, None) {
                                return Ok(walked);
                            }
                        }
                    }
                    Some(Lock::Link | Lock::Cloud) => {}
                    None if entry.folder => inside.push(inner),
                    None => {
                        if !visit(&inner, Some(entry.size)) {
                            return Ok(walked);
                        }
                    }
                }
            }
            // La primera carpeta, la siguiente en salir.
            pending.extend(inside.into_iter().rev());
        }
        Ok(walked)
    }
}

fn sort(entries: &mut [Entry]) {
    entries.sort_by_cached_key(|entry| (!entry.folder, names::fold(&entry.name)));
}

#[cfg(test)]
mod tests;
