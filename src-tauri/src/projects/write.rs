//! Escribir en la carpeta de un proyecto sin poder salir de ella ni dejar un
//! archivo a medias (T8, fase 3b).
//!
//! Entre comprobar una ruta y escribir en ella, otro programa podría cambiar una
//! carpeta por un enlace. Por eso la carpeta se abre sin dejar que nadie la mueva
//! ni la borre, se comprueba, y sigue abierta hasta que se ha escrito.
//!
//! Lo nuevo se escribe aparte, en la misma carpeta, y cuando ha llegado al disco
//! ocupa el sitio de lo viejo de un solo paso. En todo momento el archivo existe
//! entero, con lo viejo o con lo nuevo.
//!
//! `ReplaceFileW` conserva los permisos, los atributos y la fecha de creación, pero
//! no va de un solo paso: matando el programa mientras escribía, 3 de 40 veces el
//! archivo se quedó sin nombre (2026-12-23). Por eso no se usa con el nombre del
//! archivo, sino con otro que se le da un momento ([`Partial::dress`]).
//!
//! Mientras tanto nadie puede escribir en el archivo: lo que se sustituye es lo
//! que se ha comparado.

use std::fs::File;
use std::io::{Read, Write};

use sha2::{Digest as _, Sha256};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_DISK_FULL, ERROR_FILE_EXISTS,
    ERROR_HANDLE_DISK_FULL, ERROR_INVALID_FUNCTION, ERROR_LOCK_VIOLATION, ERROR_NOT_SUPPORTED,
    ERROR_SHARING_VIOLATION, ERROR_UNABLE_TO_REMOVE_REPLACED, GENERIC_READ, GENERIC_WRITE,
    GetLastError,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateDirectoryW, CreateHardLinkW, DELETE, DeleteFileW, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_READONLY, FILE_DISPOSITION_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileDispositionInfo, MOVEFILE_WRITE_THROUGH, MoveFileExW, OPEN_EXISTING,
    RemoveDirectoryW, ReplaceFileW, SetFileInformationByHandle,
};

use super::MAX_FILE_BYTES;
use super::disk::{Refusal, Root, identity, information, open_as, raw, real_path, wide};
use super::names::RelPath;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Lo que hay en un archivo, resumido en su SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Digest([u8; 32]);

impl Digest {
    pub(crate) fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    /// Como se guarda; `None` si eso no es un SHA-256.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut bytes = [0; 32];
        if text.len() != 64 || !text.is_ascii() {
            return None;
        }
        for (at, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[at * 2..at * 2 + 2], 16).ok()?;
        }
        Some(Self(bytes))
    }
}

impl std::fmt::Display for Digest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// Por qué no se ha escrito. En todos los casos, lo que había sigue igual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteProblem {
    /// Ya no hay lo que se esperaba.
    Changed,
    /// Se iba a crear y ya existe algo con ese nombre.
    Exists,
    ReadOnly,
    /// El archivo tiene otros nombres (enlaces físicos): se separarían.
    Linked,
    NoSpace,
    /// Un nombre no cabe donde está la carpeta, o Windows no lo admite.
    BadName,
    /// Lo mismo por lo que no se podría leer.
    Refused(Refusal),
}

impl From<Refusal> for WriteProblem {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// Nuestros archivos a medias: `~forjal-`, dieciséis cifras y `.tmp` o `.old`.
const PARTIAL: &str = "~forjal-";

/// El último error de Windows en este hilo, dicho de una escritura.
fn last_problem() -> WriteProblem {
    // SAFETY: solo lee el último error de este hilo.
    match unsafe { GetLastError() } {
        ERROR_ALREADY_EXISTS | ERROR_FILE_EXISTS => WriteProblem::Exists,
        ERROR_DISK_FULL | ERROR_HANDLE_DISK_FULL => WriteProblem::NoSpace,
        ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_UNABLE_TO_REMOVE_REPLACED => {
            WriteProblem::Refused(Refusal::InUse)
        }
        ERROR_ACCESS_DENIED => WriteProblem::Refused(Refusal::Denied),
        // Rutas demasiado largas o nombres que ese disco no admite.
        3 | 123 | 206 => WriteProblem::BadName,
        _ => WriteProblem::Refused(Refusal::Unreadable),
    }
}

fn io_problem(error: &std::io::Error) -> WriteProblem {
    match error.kind() {
        std::io::ErrorKind::StorageFull => WriteProblem::NoSpace,
        std::io::ErrorKind::PermissionDenied => WriteProblem::Refused(Refusal::Denied),
        _ => WriteProblem::Refused(Refusal::Unreadable),
    }
}

/// Un archivo a medias. Si no llega a ocupar su sitio, desaparece.
struct Partial {
    path: String,
    /// El otro nombre que se le da al archivo viejo mientras se copia lo suyo.
    second: String,
}

impl Partial {
    /// Escribe `bytes` en un archivo nuevo de esa carpeta y espera a que lleguen
    /// al disco.
    fn write(folder: &str, bytes: &[u8]) -> Result<Self, WriteProblem> {
        let name = format!("{folder}\\{PARTIAL}{:016x}", random());
        let path = format!("{name}.tmp");
        let mut file = open_as(
            path.as_ref(),
            false,
            GENERIC_WRITE,
            FILE_SHARE_READ,
            CREATE_NEW,
        )
        .map_err(|_| last_problem())?;
        let partial = Self {
            path,
            second: format!("{name}.old"),
        };
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|error| io_problem(&error))?;
        Ok(partial)
    }

    /// Le pone los permisos, los atributos, la fecha de creación y lo demás que
    /// tenga `target`. Lo hace Windows, sobre un segundo nombre del archivo: si algo
    /// se corta, `target` sigue siendo el de antes.
    fn dress(&mut self, target: &str) -> Result<(), WriteProblem> {
        let (own, second) = (wide(self.path.as_ref()), wide(self.second.as_ref()));
        // SAFETY: las cadenas acaban en NUL y viven durante la llamada; lo demás es
        // nulo, como admite la función.
        let linked = unsafe {
            CreateHardLinkW(
                second.as_ptr(),
                wide(target.as_ref()).as_ptr(),
                std::ptr::null(),
            )
        };
        if linked == 0 {
            // SAFETY: solo lee el último error de este hilo.
            return match unsafe { GetLastError() } {
                // Un disco sin segundos nombres (FAT, exFAT) tampoco tiene permisos.
                ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED => Ok(()),
                _ => Err(last_problem()),
            };
        }
        // SAFETY: como arriba.
        let dressed = unsafe {
            ReplaceFileW(
                second.as_ptr(),
                own.as_ptr(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if dressed == 0 {
            return Err(last_problem());
        }
        // Lo nuevo lleva ahora el segundo nombre.
        std::mem::swap(&mut self.path, &mut self.second);
        Ok(())
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        for name in [&self.path, &self.second] {
            // SAFETY: la cadena acaba en NUL y vive durante la llamada. Si ya ha
            // ocupado su sitio, ese nombre no existe.
            unsafe { DeleteFileW(wide(name.as_ref()).as_ptr()) };
        }
    }
}

/// Un número que no se repite. No es un secreto: solo evita que dos nombres
/// coincidan.
fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.finish()
}

/// ¿Es un resto nuestro? Queda si Windows se apaga en mitad de una escritura.
fn is_leftover(name: &str) -> bool {
    let Some((id, kind)) = name
        .strip_prefix(PARTIAL)
        .and_then(|rest| rest.split_at_checked(16))
    else {
        return false;
    };
    id.bytes().all(|b| b.is_ascii_hexdigit())
        && (matches!(kind, ".tmp" | ".old")
            // El nombre que le pone Windows mientras cambia uno por otro.
            || kind.starts_with(".old~RF") && kind.ends_with(".TMP"))
}

fn above(path: &RelPath) -> Result<RelPath, WriteProblem> {
    match path.parts().split_last() {
        Some((_, above)) => Ok(RelPath::from_parts(above.to_vec())),
        None => Err(WriteProblem::Refused(Refusal::WrongKind)),
    }
}

/// Lee lo que queda de un archivo abierto, si no es enorme.
fn read_all(file: &mut File) -> Result<Vec<u8>, WriteProblem> {
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| io_problem(&error))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(WriteProblem::Refused(Refusal::TooBig));
    }
    Ok(bytes)
}

impl Root {
    /// Una carpeta del proyecto, comprobada y sujeta: mientras viva lo que
    /// devuelve, nadie puede moverla, borrarla ni poner otra en su sitio.
    fn hold(&self, folder: &RelPath) -> Result<File, WriteProblem> {
        let (_, info) = self.checked(folder)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(WriteProblem::Refused(Refusal::WrongKind));
        }
        let held = open_as(
            self.full(folder).as_ref(),
            true,
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            OPEN_EXISTING,
        )?;
        let now = information(&held).ok_or(Refusal::Unreadable)?;
        if identity(&now) != identity(&info) || !self.is_at(&held, folder) {
            return Err(WriteProblem::Refused(Refusal::Link));
        }
        Ok(held)
    }

    /// El archivo que hay ahí, abierto con `access` y comprobado, sin dejar que
    /// nadie más escriba en él.
    fn hold_file(&self, path: &RelPath, access: u32) -> Result<File, WriteProblem> {
        let (_, info) = self.checked(path)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return Err(WriteProblem::Refused(Refusal::WrongKind));
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0 {
            return Err(WriteProblem::ReadOnly);
        }
        if info.nNumberOfLinks > 1 {
            return Err(WriteProblem::Linked);
        }
        let held = open_as(
            self.full(path).as_ref(),
            true,
            access,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            OPEN_EXISTING,
        )?;
        let now = information(&held).ok_or(Refusal::Unreadable)?;
        if identity(&now) != identity(&info) || !self.is_at(&held, path) {
            return Err(WriteProblem::Refused(Refusal::Link));
        }
        Ok(held)
    }

    /// Lo que hay en un archivo ahora mismo.
    pub(crate) fn digest(&self, path: &RelPath) -> Result<Digest, WriteProblem> {
        let mut opened = self.file(path)?;
        Ok(Digest::of(&read_all(&mut opened.file)?))
    }

    /// Cambia lo que hay en un archivo, si sigue siendo `expected`.
    pub(crate) fn replace_file(
        &self,
        path: &RelPath,
        expected: Digest,
        bytes: &[u8],
    ) -> Result<(), WriteProblem> {
        let folder = above(path)?;
        let _folder = self.hold(&folder)?;
        self.clean(&folder);
        let mut current = self.hold_file(path, GENERIC_READ)?;
        if Digest::of(&read_all(&mut current)?) != expected {
            return Err(WriteProblem::Changed);
        }
        // Con sus mayúsculas: con otras, Windows le cambiaría el nombre.
        let target = real_path(&current).ok_or(Refusal::Unreadable)?;
        let mut partial = Partial::write(&self.full(&folder), bytes)?;
        partial.dress(&target)?;
        // En NTFS sustituye de un solo paso, aunque alguien lo esté leyendo.
        std::fs::rename(&partial.path, &target).map_err(|error| io_problem(&error))
    }

    /// Crea un archivo que no existe, y las carpetas que falten hasta él. Devuelve
    /// cuántas ha creado.
    pub(crate) fn create_file(&self, path: &RelPath, bytes: &[u8]) -> Result<usize, WriteProblem> {
        let folder = above(path)?;
        self.with_folders(&folder, || {
            match self.checked(path) {
                Err(Refusal::NotFound) => {}
                Ok(_) => return Err(WriteProblem::Exists),
                Err(refusal) => return Err(refusal.into()),
            }
            self.clean(&folder);
            let partial = Partial::write(&self.full(&folder), bytes)?;
            // SAFETY: las dos cadenas acaban en NUL y viven durante la llamada. Sin
            // permiso para sustituir: si alguien lo acaba de crear, falla.
            let placed = unsafe {
                MoveFileExW(
                    wide(partial.path.as_ref()).as_ptr(),
                    wide(self.full(path).as_ref()).as_ptr(),
                    MOVEFILE_WRITE_THROUGH,
                )
            };
            if placed == 0 {
                return Err(last_problem());
            }
            Ok(())
        })
    }

    /// Hace `work` con todas las carpetas de ese camino creadas y sujetas. Si falla,
    /// quita las que haya creado. Devuelve cuántas son.
    fn with_folders(
        &self,
        folder: &RelPath,
        work: impl FnOnce() -> Result<(), WriteProblem>,
    ) -> Result<usize, WriteProblem> {
        let mut held = vec![self.hold(&RelPath::default())?];
        let mut made: Vec<String> = Vec::new();
        let done = (|| {
            for depth in 1..=folder.parts().len() {
                let part = RelPath::from_parts(folder.parts()[..depth].to_vec());
                let found = match self.hold(&part) {
                    Err(WriteProblem::Refused(Refusal::NotFound)) => {
                        let full = self.full(&part);
                        // SAFETY: la cadena acaba en NUL y vive durante la llamada.
                        let done = unsafe {
                            CreateDirectoryW(wide(full.as_ref()).as_ptr(), std::ptr::null())
                        };
                        if done == 0 {
                            return Err(last_problem());
                        }
                        made.push(full);
                        self.hold(&part)
                    }
                    found => found,
                };
                held.push(found?);
            }
            work()
        })();
        drop(held);
        if let Err(problem) = done {
            for folder in made.iter().rev() {
                remove_folder(folder);
            }
            return Err(problem);
        }
        Ok(made.len())
    }

    /// Borra un archivo si sigue siendo `expected`, y las `folders` carpetas que lo
    /// contienen si se quedan vacías.
    pub(crate) fn remove_file(
        &self,
        path: &RelPath,
        expected: Digest,
        folders: usize,
    ) -> Result<(), WriteProblem> {
        let folder = above(path)?;
        let held = self.hold(&folder)?;
        let mut current = self.hold_file(path, GENERIC_READ | DELETE)?;
        if Digest::of(&read_all(&mut current)?) != expected {
            return Err(WriteProblem::Changed);
        }
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: el archivo está abierto con permiso para borrarlo, y el tamaño
        // es el del tipo que corresponde a esa orden.
        let done = unsafe {
            SetFileInformationByHandle(
                raw(&current),
                FileDispositionInfo,
                (&raw const info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if done == 0 {
            return Err(last_problem());
        }
        // Se borra al cerrarlo.
        drop(current);
        drop(held);
        let parts = folder.parts();
        for depth in (parts.len().saturating_sub(folders) + 1..=parts.len()).rev() {
            let part = RelPath::from_parts(parts[..depth].to_vec());
            // Solo si es de verdad esa, y Windows no borra una con algo dentro.
            if self.checked(&part).is_err() || !remove_folder(&self.full(&part)) {
                break;
            }
        }
        Ok(())
    }

    /// Crea una carpeta vacía y las que falten hasta ella.
    pub(super) fn create_folder(&self, path: &RelPath) -> Result<(), WriteProblem> {
        for depth in 1..=path.parts().len() {
            let part = RelPath::from_parts(path.parts()[..depth].to_vec());
            let _above = self.hold(&above(&part)?)?;
            // SAFETY: la cadena acaba en NUL y vive durante la llamada.
            let made = unsafe {
                CreateDirectoryW(wide(self.full(&part).as_ref()).as_ptr(), std::ptr::null())
            };
            if made == 0 {
                match last_problem() {
                    WriteProblem::Exists => drop(self.hold(&part)?),
                    problem => return Err(problem),
                }
            }
        }
        Ok(())
    }

    /// Quita algo que ha escrito ForJalAI, si se puede. Solo si es exactamente eso y
    /// está dentro; de las carpetas, solo las vacías.
    pub(crate) fn discard(&self, path: &RelPath, folder: bool) {
        if self.checked(path).is_err() {
            return;
        }
        let full = self.full(path);
        if folder {
            remove_folder(&full);
        } else {
            // SAFETY: la cadena acaba en NUL y vive durante la llamada.
            unsafe { DeleteFileW(wide(full.as_ref()).as_ptr()) };
        }
    }

    /// Quita de una carpeta los restos de una escritura que se cortó.
    fn clean(&self, folder: &RelPath) {
        for entry in self.entries(folder).unwrap_or_default() {
            if !entry.folder && !entry.link && is_leftover(&entry.name) {
                // SAFETY: la cadena acaba en NUL y vive durante la llamada.
                unsafe {
                    DeleteFileW(wide(self.full(&folder.join(&entry.name)).as_ref()).as_ptr())
                };
            }
        }
    }
}

fn remove_folder(folder: &str) -> bool {
    // SAFETY: la cadena acaba en NUL y vive durante la llamada.
    unsafe { RemoveDirectoryW(wide(folder.as_ref()).as_ptr()) != 0 }
}

/// Registro de los textos de `protected/changes.rs`. Va aquí porque la ventana experimental no
/// compila ese módulo, y el registro es el mismo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("change.refused.missing", &[]),
    UiCode::new("change.refused.link", &[]),
    UiCode::new("change.refused.hidden", &[]),
    UiCode::new("change.refused.cloud", &[]),
    UiCode::new("change.refused.inUse", &[]),
    UiCode::new("change.refused.denied", &[]),
    UiCode::new("change.refused.tooBig", &[]),
    UiCode::new("change.refused.unreadable", &[]),
    UiCode::new("change.refused.changed", &[]),
    UiCode::new("change.refused.exists", &[]),
    UiCode::new("change.refused.readOnly", &[]),
    UiCode::new("change.refused.linked", &[]),
    UiCode::new("change.refused.noSpace", &[]),
    UiCode::new("change.refused.badName", &[]),
    UiCode::new("change.refused.unfit", &[]),
    UiCode::new("change.refused.encoding", &[]),
    UiCode::new("change.refused.noCopy", &[]),
    UiCode::new("change.refused.zip", &[]),
    UiCode::new("change.error.gone", &[]),
    UiCode::new("change.error.copy", &[("error", ParamKind::Text)]),
    UiCode::new("project.unpack.taken", &[]),
    UiCode::new("project.unpack.notEmpty", &[]),
    UiCode::new("project.unpack.folder", &[]),
    UiCode::new("project.unpack.failed", &[("reason", ParamKind::UiText)]),
];

#[cfg(test)]
mod tests;
