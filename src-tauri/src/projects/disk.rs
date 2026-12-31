//! Leer dentro de una carpeta sin poder salir de ella (T8, fase 2a).
//!
//! Comparar textos no basta: entre mirar una ruta y abrirla, otro programa puede
//! cambiar una carpeta por un enlace. Por eso aquí se hace al revés. Se abre, se
//! le pregunta a Windows qué ha abierto de verdad (`GetFinalPathNameByHandleW`),
//! se compara con lo pedido y se lee de eso mismo, sin volver a pasar por la
//! ruta. Vale para archivos y para listar carpetas.
//!
//! Lo que esa pregunta no descubre, se mira aparte: un enlace físico es otro
//! nombre del mismo archivo, así que se piden todos sus nombres
//! (`FindFirstFileNameW`).
//!
//! Escribir va aparte, con las mismas comprobaciones ([`super::write`]).

use std::ffi::OsString;
use std::fs::File;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_HANDLE_EOF, ERROR_LOCK_VIOLATION,
    ERROR_MORE_DATA, ERROR_NO_MORE_FILES, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION,
    GENERIC_READ, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE,
    FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_BOTH_DIR_INFO,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileAttributeTagInfo,
    FileIdBothDirectoryInfo, FileIdBothDirectoryRestartInfo, FindClose, FindFirstFileNameW,
    FindNextFileNameW, GetFileAttributesW, GetFileInformationByHandle,
    GetFileInformationByHandleEx, GetFinalPathNameByHandleW, INVALID_FILE_ATTRIBUTES,
    OPEN_EXISTING,
};

use super::hidden::secret_folder;
use super::names::{RelPath, fold};

/// Ruta más larga que da Windows.
const MAX_WIDE: usize = 32_768;
/// Elementos de una carpeta que se leen, como mucho.
pub(crate) const MAX_ENTRIES: usize = 50_000;
/// Nombres de un mismo archivo que se comprueban, como mucho.
const MAX_LINKS: usize = 1_024;

/// Lo que está en la nube y habría que descargar para leerlo.
const ONLY_IN_CLOUD: u32 =
    FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;

/// Por qué no se lee algo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    NotFound,
    /// Lo abierto no está en la carpeta del proyecto.
    Outside,
    /// Se llega por un enlace, una unión o un nombre corto: no es lo pedido.
    Link,
    /// Está oculto y no se ha enseñado.
    Hidden,
    /// Solo está en la nube.
    Cloud,
    /// Es una carpeta y se pedía un archivo, o al revés.
    WrongKind,
    TooBig,
    NotText,
    /// Otro programa lo tiene cogido.
    InUse,
    Denied,
    Unreadable,
}

/// Algo de una carpeta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    /// Un enlace no se sigue nunca.
    pub link: bool,
    pub cloud: bool,
}

/// Un archivo abierto y comprobado.
#[derive(Debug)]
pub(crate) struct Opened {
    pub file: File,
    pub size: u64,
    /// Sus otros nombres dentro del proyecto, si tiene varios.
    pub aliases: Vec<RelPath>,
}

/// Carpetas del equipo que no se abren como proyecto.
#[derive(Debug, Clone, Default)]
pub(crate) struct Places {
    pub windows: Option<PathBuf>,
    pub profile: Option<PathBuf>,
    pub app_data: Option<PathBuf>,
}

/// Por qué una carpeta no se puede abrir como proyecto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RootProblem {
    WholeDrive,
    Windows,
    WholeUser,
    AppData,
    Credentials,
    Network,
    Missing,
    NotFolder,
    Unreadable,
}

/// Por qué un `.zip` no se abre, antes de mirarlo por dentro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileProblem {
    Missing,
    Network,
    Cloud,
    Unreadable,
}

/// ¿Está ese archivo en este equipo? Lo mismo que se pide a una carpeta: ni en la
/// red, ni solo en la nube.
pub(crate) fn check_file(path: &Path) -> Result<(), FileProblem> {
    if crate::engines::scope::drive_block(path).is_some() {
        return Err(FileProblem::Network);
    }
    let handle = open(path.as_os_str(), true).map_err(|refusal| match refusal {
        Refusal::NotFound => FileProblem::Missing,
        _ => FileProblem::Unreadable,
    })?;
    let info = information(&handle).ok_or(FileProblem::Unreadable)?;
    let real = real_path(&handle).ok_or(FileProblem::Unreadable)?;
    if crate::engines::scope::drive_block(Path::new(&real)).is_some() {
        return Err(FileProblem::Network);
    }
    if info.dwFileAttributes & ONLY_IN_CLOUD != 0 {
        return Err(FileProblem::Cloud);
    }
    Ok(())
}

/// La carpeta de un proyecto, por su ruta real (`\\?\C:\…`).
#[derive(Debug, Clone)]
pub(crate) struct Root {
    real: String,
}

impl Root {
    pub(crate) fn open(chosen: &Path, places: &Places) -> Result<Self, RootProblem> {
        // Aquí sí se siguen los enlaces: lo que se comprueba es a dónde llevan.
        let handle = open(chosen.as_os_str(), true).map_err(|refusal| match refusal {
            Refusal::NotFound => RootProblem::Missing,
            _ => RootProblem::Unreadable,
        })?;
        let info = information(&handle).ok_or(RootProblem::Unreadable)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(RootProblem::NotFolder);
        }
        let real = real_path(&handle).ok_or(RootProblem::Unreadable)?;
        let real = real.trim_end_matches('\\').to_string();
        check_root(&real, places)?;
        Ok(Self { real })
    }

    /// Una carpeta que no elige el usuario como proyecto: la copia de una habilidad,
    /// que vive en AppData, o de dónde salió (T9, fase 1a). Se lee con las mismas
    /// comprobaciones; solo cambia dónde puede estar.
    pub(crate) fn own(folder: &Path) -> Result<Self, RootProblem> {
        let handle = open(folder.as_os_str(), true).map_err(|refusal| match refusal {
            Refusal::NotFound => RootProblem::Missing,
            _ => RootProblem::Unreadable,
        })?;
        let info = information(&handle).ok_or(RootProblem::Unreadable)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(RootProblem::NotFolder);
        }
        let real = real_path(&handle).ok_or(RootProblem::Unreadable)?;
        Ok(Self {
            real: real.trim_end_matches('\\').to_string(),
        })
    }

    /// Algo de la carpeta, o ella misma, abierto para otra cosa que leerlo (T9, fase
    /// 2a). Tiene que ser exactamente eso: si en su sitio hay un enlace, no se abre.
    pub(crate) fn reopen(&self, path: &RelPath, access: u32) -> Result<File, Refusal> {
        let mut full = self.full(path);
        if full.ends_with(':') {
            full.push('\\');
        }
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let full = OsString::from(full);
        let handle = open_as(&full, false, access, share, OPEN_EXISTING)?;
        // Abierto así, un enlace es él y no lo de detrás: su ruta es la pedida.
        let info = information(&handle).ok_or(Refusal::Unreadable)?;
        let is_link = info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            && !is_transparent(reparse_tag(&handle).ok_or(Refusal::Unreadable)?);
        if is_link || !self.is_at(&handle, path) {
            return Err(Refusal::Link);
        }
        Ok(handle)
    }

    /// La ruta para enseñarla y guardarla. El modelo no la ve nunca.
    pub(crate) fn path(&self) -> String {
        plain(&self.real).to_string()
    }

    /// Abre un archivo del proyecto y comprueba que es ese y está dentro.
    pub(crate) fn file(&self, path: &RelPath) -> Result<Opened, Refusal> {
        let (file, info) = self.checked(path)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return Err(Refusal::WrongKind);
        }
        let aliases = if info.nNumberOfLinks > 1 {
            self.aliases(path, info.nNumberOfLinks as usize, identity(&info))?
        } else {
            Vec::new()
        };
        Ok(Opened {
            file,
            size: u64::from(info.nFileSizeHigh) << 32 | u64::from(info.nFileSizeLow),
            aliases,
        })
    }

    /// Lo que hay en una carpeta del proyecto, sin entrar en ninguna otra.
    pub(crate) fn entries(&self, path: &RelPath) -> Result<Vec<Entry>, Refusal> {
        let (folder, info) = self.checked(path)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(Refusal::WrongKind);
        }
        read_folder(&folder)
    }

    /// La ruta entera, para dársela a Windows.
    pub(super) fn full(&self, path: &RelPath) -> String {
        let mut full = self.real.clone();
        for part in path.parts() {
            full.push('\\');
            full.push_str(part);
        }
        full
    }

    /// ¿Lo que está abierto es exactamente esa ruta del proyecto?
    pub(super) fn is_at(&self, file: &File, path: &RelPath) -> bool {
        real_path(file)
            .and_then(|real| self.relative(&real))
            .is_some_and(|found| found.key() == path.key())
    }

    /// Lo que hay en esa ruta, abierto, y solo si es exactamente eso.
    pub(super) fn checked(
        &self,
        path: &RelPath,
    ) -> Result<(File, BY_HANDLE_FILE_INFORMATION), Refusal> {
        let mut full = self.real.clone();
        for (at, part) in path.parts().iter().enumerate() {
            // Las carpetas del camino, de una en una. Con el camino entero, Windows
            // seguiría un enlace que haya en medio, y podría llevar a otro equipo.
            if at > 0 && is_link(&full)? {
                return Err(Refusal::Link);
            }
            full.push('\\');
            full.push_str(part);
        }
        if path.is_root() && full.ends_with(':') {
            full.push('\\');
        }
        let full = OsString::from(full);
        let mut handle = open(&full, false)?;
        let mut info = information(&handle).ok_or(Refusal::Unreadable)?;
        // Primero dónde está: de lo de fuera no se dice nada más.
        let place = |handle: &File| {
            let real = real_path(handle).ok_or(Refusal::Unreadable)?;
            let found = self.relative(&real).ok_or(Refusal::Outside)?;
            if found.key() == path.key() {
                Ok(())
            } else {
                Err(Refusal::Link)
            }
        };
        place(&handle)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            if !is_transparent(reparse_tag(&handle).ok_or(Refusal::Unreadable)?) {
                return Err(Refusal::Link);
            }
            // OneDrive y la compresión de Windows también son puntos de
            // reanálisis, pero no llevan a otro sitio: para leer lo que hay
            // dentro se vuelven a abrir, y tiene que ser el mismo archivo.
            if info.dwFileAttributes & ONLY_IN_CLOUD != 0 {
                return Err(Refusal::Cloud);
            }
            let first = identity(&info);
            handle = open(&full, true)?;
            info = information(&handle).ok_or(Refusal::Unreadable)?;
            if identity(&info) != first {
                return Err(Refusal::Link);
            }
        }
        place(&handle)?;
        if info.dwFileAttributes & ONLY_IN_CLOUD != 0 {
            return Err(Refusal::Cloud);
        }
        Ok((handle, info))
    }

    /// La parte de una ruta real que cuelga de la carpeta; `None` si está fuera.
    fn relative(&self, real: &str) -> Option<RelPath> {
        let root: Vec<String> = self.real.split('\\').map(fold).collect();
        let mut parts = real.trim_end_matches('\\').split('\\');
        for expected in &root {
            if fold(parts.next()?) != *expected {
                return None;
            }
        }
        Some(RelPath::from_parts(parts.map(str::to_string).collect()))
    }

    /// Los demás nombres de un archivo con enlaces físicos. Si alguno está fuera
    /// de la carpeta, o no se pueden saber todos, no se lee. Windows los da por la
    /// ruta y no por el archivo abierto, así que se comprueba que cada uno lleva a
    /// `file`: si no, son los de otro que han puesto en su sitio.
    fn aliases(
        &self,
        path: &RelPath,
        expected: usize,
        file: (u32, u32, u32),
    ) -> Result<Vec<RelPath>, Refusal> {
        if expected > MAX_LINKS {
            return Err(Refusal::Unreadable);
        }
        // Los nombres vienen sin la unidad: `\carpeta\archivo`.
        let volume = self
            .real
            .match_indices('\\')
            .nth(3)
            .map_or(self.real.as_str(), |(at, _)| &self.real[..at]);
        let names = link_names(&self.full(path)).ok_or(Refusal::Unreadable)?;
        let mut own = false;
        let mut others = Vec::new();
        for name in &names {
            let full = format!("{volume}{name}");
            let found = self.relative(&full).ok_or(Refusal::Outside)?;
            let same = open(std::ffi::OsStr::new(&full), false)
                .ok()
                .and_then(|handle| information(&handle))
                .is_some_and(|info| identity(&info) == file);
            if !same {
                return Err(Refusal::Unreadable);
            }
            if found.key() == path.key() {
                own = true;
            } else {
                others.push(found);
            }
        }
        if !own || names.len() < expected {
            return Err(Refusal::Unreadable);
        }
        Ok(others)
    }
}

/// `\\?\C:\x` → `C:\x`.
fn plain(real: &str) -> &str {
    real.strip_prefix("\\\\?\\").unwrap_or(real)
}

/// Lo que no se abre como proyecto: allí están las contraseñas guardadas, o es
/// tanto que ninguna pregunta tendría sentido.
fn check_root(real: &str, places: &Places) -> Result<(), RootProblem> {
    if fold(real).starts_with("\\\\?\\unc\\") {
        return Err(RootProblem::Network);
    }
    let path = plain(real);
    if path.len() <= 2 || !path.contains('\\') {
        return Err(RootProblem::WholeDrive);
    }
    if crate::engines::scope::drive_block(Path::new(&format!("{path}\\"))).is_some() {
        return Err(RootProblem::Network);
    }
    let known = |place: &Option<PathBuf>| {
        place.as_ref().map(|place| {
            // Como la escribe Windows: la de las variables puede ir por un enlace.
            let real = open(place.as_os_str(), true)
                .ok()
                .and_then(|handle| real_path(&handle))
                .unwrap_or_else(|| place.to_string_lossy().into_owned());
            fold(plain(&real)).trim_end_matches('\\').to_string()
        })
    };
    let path = fold(path);
    let within = |inner: &str, outer: &str| {
        inner == outer
            || inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('\\'))
    };
    if let Some(windows) = known(&places.windows)
        && (within(&path, &windows) || within(&windows, &path))
    {
        return Err(RootProblem::Windows);
    }
    let app_data = known(&places.app_data);
    let profile = known(&places.profile);
    let users = profile.as_deref().and_then(parent);
    // La suya, o la de otra persona del equipo.
    let of_someone = users
        .and_then(|users| path.strip_prefix(users)?.strip_prefix('\\'))
        .is_some_and(|inside| inside.split('\\').nth(1) == Some("appdata"));
    if of_someone || app_data.as_ref().is_some_and(|place| within(&path, place)) {
        return Err(RootProblem::AppData);
    }
    if let Some(profile) = &profile {
        // La suya, la de todos, o la de otra persona del equipo.
        if within(profile, &path) || users.is_some_and(|users| parent(&path) == Some(users)) {
            return Err(RootProblem::WholeUser);
        }
    }
    if app_data.is_some_and(|place| within(&place, &path)) {
        return Err(RootProblem::AppData);
    }
    if path.split('\\').any(secret_folder) {
        return Err(RootProblem::Credentials);
    }
    Ok(())
}

fn parent(path: &str) -> Option<&str> {
    path.rsplit_once('\\').map(|(parent, _)| parent)
}

/// Abre para leer, sin seguir el último enlace (salvo `follow`), sin descargar
/// nada de la nube y sin estorbar a los demás programas.
fn open(path: &std::ffi::OsStr, follow: bool) -> Result<File, Refusal> {
    open_as(
        path,
        follow,
        GENERIC_READ,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        OPEN_EXISTING,
    )
}

/// Una ruta como la pide Windows, acabada en NUL.
pub(crate) fn wide(path: &std::ffi::OsStr) -> Vec<u16> {
    path.encode_wide().chain(Some(0)).collect()
}

/// [`open`], diciendo para qué, qué se deja hacer mientras a los demás programas,
/// y si tiene que existir ya o hay que crearlo.
pub(super) fn open_as(
    path: &std::ffi::OsStr,
    follow: bool,
    access: u32,
    share: u32,
    create: u32,
) -> Result<File, Refusal> {
    let wide = wide(path);
    let mut flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL;
    if !follow {
        flags |= FILE_FLAG_OPEN_REPARSE_POINT;
    }
    // SAFETY: `wide` acaba en NUL y vive durante la llamada; los demás punteros
    // son nulos, como admite la función.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            share,
            std::ptr::null(),
            create,
            flags,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        // SAFETY: solo lee el último error de este hilo.
        return Err(match unsafe { GetLastError() } {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Refusal::NotFound,
            ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION => Refusal::InUse,
            ERROR_ACCESS_DENIED => Refusal::Denied,
            _ => Refusal::Unreadable,
        });
    }
    // SAFETY: el identificador es válido y nadie más lo cierra.
    Ok(unsafe { File::from_raw_handle(handle.cast()) })
}

/// ¿Lleva esa carpeta a otro sitio? Se pregunta por ella, no por lo de detrás. Si
/// no se puede saber, lo dirá quien la abra.
fn is_link(folder: &str) -> Result<bool, Refusal> {
    let wide: Vec<u16> = folder.encode_utf16().chain(Some(0)).collect();
    // SAFETY: la cadena acaba en NUL y vive durante la llamada.
    let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
    if attributes == INVALID_FILE_ATTRIBUTES || attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return Ok(false);
    }
    let handle = open(std::ffi::OsStr::new(folder), false)?;
    Ok(!is_transparent(
        reparse_tag(&handle).ok_or(Refusal::Unreadable)?,
    ))
}

pub(crate) fn raw(file: &File) -> HANDLE {
    file.as_raw_handle().cast()
}

pub(super) fn information(file: &File) -> Option<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: el archivo está abierto e `info` es memoria propia.
    (unsafe { GetFileInformationByHandle(raw(file), &mut info) } != 0).then_some(info)
}

pub(super) fn identity(info: &BY_HANDLE_FILE_INFORMATION) -> (u32, u32, u32) {
    (
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    )
}

fn reparse_tag(file: &File) -> Option<u32> {
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: el tamaño es el del tipo que corresponde a esa consulta.
    let read = unsafe {
        GetFileInformationByHandleEx(
            raw(file),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    (read != 0).then_some(info.ReparseTag)
}

/// Puntos de reanálisis que no llevan a otra ruta: archivos de OneDrive (las
/// dieciséis variantes de `IO_REPARSE_TAG_CLOUD` y `IO_REPARSE_TAG_ONEDRIVE`),
/// deduplicados y comprimidos por Windows. Cualquier otro cuenta como enlace.
fn is_transparent(tag: u32) -> bool {
    tag & 0xFFFF_0FFF == 0x9000_001A || matches!(tag, 0x8000_0021 | 0x8000_0013 | 0x8000_0017)
}

/// La ruta verdadera de lo que está abierto, con unidad (`\\?\C:\…`).
pub(super) fn real_path(file: &File) -> Option<String> {
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: el archivo está abierto y se pasa el tamaño real de la memoria.
        let length = unsafe {
            GetFinalPathNameByHandleW(raw(file), buffer.as_mut_ptr(), buffer.len() as u32, 0)
        } as usize;
        if length == 0 || length > MAX_WIDE {
            return None;
        }
        if length < buffer.len() {
            // Un nombre que no es texto no coincidiría con ningún otro.
            return String::from_utf16(&buffer[..length]).ok();
        }
        buffer.resize(length + 1, 0);
    }
}

/// Todos los nombres de un archivo, sin la unidad.
fn link_names(full: &str) -> Option<Vec<String>> {
    let wide: Vec<u16> = full.encode_utf16().chain(Some(0)).collect();
    let mut buffer = vec![0u16; MAX_WIDE];
    let text = |buffer: &[u16]| {
        let end = buffer.iter().position(|&unit| unit == 0)?;
        String::from_utf16(&buffer[..end]).ok()
    };
    let mut length = buffer.len() as u32;
    // SAFETY: las dos cadenas son memoria propia y `length` es su tamaño.
    let search = unsafe { FindFirstFileNameW(wide.as_ptr(), 0, &mut length, buffer.as_mut_ptr()) };
    if search == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut names = vec![text(&buffer)];
    let complete = loop {
        length = buffer.len() as u32;
        // SAFETY: la búsqueda sigue abierta; lo demás, como arriba.
        if unsafe { FindNextFileNameW(search, &mut length, buffer.as_mut_ptr()) } == 0 {
            // SAFETY: solo lee el último error de este hilo.
            break unsafe { GetLastError() } == ERROR_HANDLE_EOF;
        }
        names.push(text(&buffer));
        if names.len() > MAX_LINKS {
            break false;
        }
    };
    // SAFETY: la búsqueda es válida y se cierra una sola vez.
    unsafe { FindClose(search) };
    if !complete {
        return None;
    }
    names.into_iter().collect()
}

/// Lo que hay en una carpeta ya abierta y comprobada, leído de ella misma.
fn read_folder(folder: &File) -> Result<Vec<Entry>, Refusal> {
    // `u64` para que quede alineada como pide la estructura.
    let mut buffer = vec![0u64; 8 * 1024];
    let mut class = FileIdBothDirectoryRestartInfo;
    let mut entries = Vec::new();
    loop {
        let bytes = size_of_val(buffer.as_slice());
        // SAFETY: la memoria es propia, está alineada y se pasa su tamaño.
        let read = unsafe {
            GetFileInformationByHandleEx(
                raw(folder),
                class,
                buffer.as_mut_ptr().cast(),
                bytes as u32,
            )
        };
        if read == 0 {
            // SAFETY: solo lee el último error de este hilo.
            return match unsafe { GetLastError() } {
                ERROR_NO_MORE_FILES | ERROR_FILE_NOT_FOUND => Ok(entries),
                ERROR_ACCESS_DENIED => Err(Refusal::Denied),
                ERROR_MORE_DATA => {
                    buffer.resize(buffer.len() * 2, 0);
                    continue;
                }
                _ => Err(Refusal::Unreadable),
            };
        }
        class = FileIdBothDirectoryInfo;
        let mut at = 0usize;
        loop {
            // SAFETY: Windows deja en la memoria una cadena de estas
            // estructuras; `at` avanza con el desplazamiento que da cada una y
            // se comprueba que ni ella ni su nombre se salgan.
            let info = unsafe {
                assert!(at + size_of::<FILE_ID_BOTH_DIR_INFO>() <= bytes);
                &*buffer.as_ptr().byte_add(at).cast::<FILE_ID_BOTH_DIR_INFO>()
            };
            let units = info.FileNameLength as usize / 2;
            let start = at + std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
            assert!(start + units * 2 <= bytes);
            // SAFETY: lo acaba de comprobar la línea anterior.
            let name = unsafe {
                std::slice::from_raw_parts(buffer.as_ptr().byte_add(start).cast::<u16>(), units)
            };
            // Un nombre que no es texto no se podría pedir después.
            if let Ok(name) = OsString::from_wide(name).into_string()
                && name != "."
                && name != ".."
            {
                let attributes = info.FileAttributes;
                let reparse = attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
                entries.push(Entry {
                    name,
                    folder: attributes & FILE_ATTRIBUTE_DIRECTORY != 0,
                    size: u64::try_from(info.EndOfFile).unwrap_or(0),
                    // En un punto de reanálisis, `EaSize` es su clase.
                    link: reparse && !is_transparent(info.EaSize),
                    cloud: attributes & ONLY_IN_CLOUD != 0,
                });
            }
            if entries.len() >= MAX_ENTRIES {
                return Ok(entries);
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            at += info.NextEntryOffset as usize;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
