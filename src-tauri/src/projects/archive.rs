//! Un proyecto dentro de un `.zip`, leído sin descomprimirlo en el disco (T8,
//! fase 2a).
//!
//! Las rutas, los enlaces y lo cifrado se comprueban con las mismas reglas que
//! los paquetes de los motores ([`crate::engines::extract`]), con topes más
//! bajos. Al abrirlo se descomprime todo una vez, sin guardarlo, para medir lo
//! que ocupa de verdad: un `.zip` malicioso miente en lo que declara.
//!
//! El archivo se queda abierto mientras dura el proyecto y nadie puede escribir
//! en él: lo que se lee después es lo que se comprobó.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};

use super::disk::{Entry, Refusal};
use super::names::RelPath;
use crate::engines::extract::{ExtractError, ExtractLimits, repeated_entry, validated_zip_entry};
use crate::ui_text::UiText;

/// Topes de un `.zip` de proyecto. Los de los motores son 8 GB, 4 GB y 20.000.
pub(crate) fn limits() -> ExtractLimits {
    ExtractLimits {
        max_total_bytes: 512 * 1024 * 1024,
        max_file_bytes: 128 * 1024 * 1024,
        max_entries: 10_000,
        ..ExtractLimits::default()
    }
}

/// Tamaño máximo del propio `.zip`. Lo que lleva dentro no puede pasar de lo mismo.
const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug)]
struct Item {
    /// Su posición en el `.zip`; `None` en una carpeta.
    index: Option<usize>,
    path: RelPath,
    size: u64,
}

pub(crate) struct Archive {
    zip: Mutex<zip::ZipArchive<File>>,
    /// Por ruta en minúsculas.
    items: BTreeMap<String, Item>,
    /// Lo que hay en cada carpeta, por su ruta en minúsculas.
    folders: HashMap<String, Vec<Entry>>,
    /// Archivos con un nombre que Windows no admite: no se pueden pedir.
    pub(crate) unusable: usize,
}

impl std::fmt::Debug for Archive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Archive({})", self.items.len())
    }
}

impl Archive {
    pub(crate) fn open(
        path: &Path,
        limits: &ExtractLimits,
        cancel: &AtomicBool,
    ) -> Result<Self, ExtractError> {
        let invalid = |error: zip::result::ZipError| {
            ExtractError::InvalidArchive(UiText::literal(error.to_string()))
        };
        let file = std::fs::OpenOptions::new()
            .read(true)
            // Se puede mover o borrar, pero no cambiar.
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(path)
            .map_err(|error| ExtractError::Io(UiText::literal(error.to_string())))?;
        let bytes = file
            .metadata()
            .map_err(|error| ExtractError::Io(UiText::literal(error.to_string())))?
            .len();
        if bytes > MAX_ARCHIVE_BYTES {
            return Err(ExtractError::TooLarge(
                UiText::new("extract.reason.totalSize").int("limit", MAX_ARCHIVE_BYTES),
            ));
        }
        let too_many = |count: usize| {
            ExtractError::TooLarge(
                UiText::new("extract.reason.entryCount")
                    .int("count", count)
                    .int("limit", limits.max_entries),
            )
        };
        // El índice se repasa primero entrada a entrada: `ZipArchive` lo carga
        // entero en memoria, y de dos entradas con el mismo nombre se queda con
        // una sin decirlo.
        let mut index =
            zip::unstable::read::ZipIterable::try_new(&file, zip::read::Config::default())
                .map_err(invalid)?;
        if index.len() > limits.max_entries {
            return Err(too_many(index.len()));
        }
        let mut names = HashSet::new();
        for entry in index.files().map_err(invalid)? {
            let entry = entry.map_err(invalid)?;
            let name = entry.name().map_err(invalid)?.into_owned();
            if let Some(name) = names.replace(name) {
                return Err(repeated_entry(&name));
            }
        }
        let mut zip = zip::ZipArchive::new(file).map_err(invalid)?;
        // Dos entradas que comparten bytes multiplican lo que ocupa el `.zip`.
        if zip.has_overlapping_entries().map_err(invalid)? {
            return Err(ExtractError::InvalidArchive(UiText::literal(
                "overlapping entries",
            )));
        }
        let mut items: BTreeMap<String, Item> = BTreeMap::new();
        let mut unusable = 0;
        let mut total = 0;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(invalid)?;
            let parts = validated_zip_entry(&entry, limits)?;
            let folder = entry.is_dir();
            let size = if folder {
                0
            } else {
                measure(&mut entry, &mut total, limits, cancel)?
            };
            // Lo que después no se podría pedir: un nombre que Windows no admite, o
            // una ruta larguísima.
            let path = RelPath::from_parts(parts);
            if RelPath::parse(&path.to_string()).as_ref() != Ok(&path) {
                unusable += usize::from(!folder);
                continue;
            }
            for depth in 1..path.parts().len() {
                let above = RelPath::from_parts(path.parts()[..depth].to_vec());
                let known = items.entry(above.key()).or_insert(Item {
                    index: None,
                    path: above,
                    size: 0,
                });
                if known.index.is_some() {
                    return Err(repeated_entry(&path.to_string()));
                }
            }
            let item = Item {
                index: (!folder).then_some(index),
                size,
                path: path.clone(),
            };
            match items.insert(path.key(), item) {
                Some(before) if before.index.is_some() || !folder => {
                    return Err(repeated_entry(&path.to_string()));
                }
                _ => {}
            }
            // También las carpetas que se dan por hechas al nombrar un archivo.
            if items.len() > limits.max_entries {
                return Err(too_many(items.len()));
            }
        }
        let mut folders: HashMap<String, Vec<Entry>> = HashMap::from([(String::new(), vec![])]);
        for item in items.values() {
            let Some((name, above)) = item.path.parts().split_last() else {
                continue;
            };
            if item.index.is_none() {
                folders.entry(item.path.key()).or_default();
            }
            let above = RelPath::from_parts(above.to_vec());
            folders.entry(above.key()).or_default().push(Entry {
                name: name.clone(),
                folder: item.index.is_none(),
                size: item.size,
                link: false,
                cloud: false,
            });
        }
        Ok(Self {
            zip: Mutex::new(zip),
            items,
            folders,
            unusable,
        })
    }

    /// Todo lo que hay, cada carpeta antes que lo de dentro, y si es una carpeta.
    pub(super) fn everything(&self) -> impl Iterator<Item = (&RelPath, bool)> {
        self.items
            .values()
            .map(|item| (&item.path, item.index.is_none()))
    }

    pub(crate) fn entries(&self, path: &RelPath) -> Result<Vec<Entry>, Refusal> {
        match self.folders.get(&path.key()) {
            Some(entries) => Ok(entries.clone()),
            None if self.items.contains_key(&path.key()) => Err(Refusal::WrongKind),
            None => Err(Refusal::NotFound),
        }
    }

    /// El archivo entero, si no pasa de `max` bytes descomprimidos.
    pub(crate) fn read(
        &self,
        path: &RelPath,
        max: u64,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, Refusal> {
        let item = self.items.get(&path.key()).ok_or(Refusal::NotFound)?;
        let index = item.index.ok_or(Refusal::WrongKind)?;
        if item.size > max {
            return Err(Refusal::TooBig);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(Refusal::Unreadable);
        }
        let mut zip = self.zip.lock().unwrap_or_else(|error| error.into_inner());
        let entry = zip.by_index(index).map_err(|_| Refusal::Unreadable)?;
        let mut bytes = Vec::new();
        entry
            .take(max + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Refusal::Unreadable)?;
        if bytes.len() as u64 > max {
            return Err(Refusal::TooBig);
        }
        Ok(bytes)
    }
}

/// Descomprime sin guardar nada: cuánto ocupa de verdad, y que se puede leer.
fn measure(
    source: &mut impl Read,
    total: &mut u64,
    limits: &ExtractLimits,
    cancel: &AtomicBool,
) -> Result<u64, ExtractError> {
    let mut chunk = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(ExtractError::Cancelled);
        }
        let read = source
            .read(&mut chunk)
            .map_err(|error| ExtractError::InvalidArchive(UiText::literal(error.to_string())))?;
        if read == 0 {
            return Ok(size);
        }
        size += read as u64;
        *total += read as u64;
        if size > limits.max_file_bytes {
            return Err(ExtractError::TooLarge(
                UiText::new("extract.reason.fileSize").int("limit", limits.max_file_bytes),
            ));
        }
        if *total > limits.max_total_bytes {
            return Err(ExtractError::TooLarge(
                UiText::new("extract.reason.totalSize").int("limit", limits.max_total_bytes),
            ));
        }
    }
}

#[cfg(test)]
mod tests;
