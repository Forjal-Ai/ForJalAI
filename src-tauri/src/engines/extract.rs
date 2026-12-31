//! Extracción segura de archives de paquetes de motor (T1.5A).
//!
//! # Qué es
//!
//! Extrae el paquete descargado y verificado (`.zip` de Windows, `.tar.gz` de
//! Linux) dentro de una carpeta de PREPARACIÓN propia del instalador
//! ([`super::install`]). El instalador es el dueño del ciclo de vida de esa
//! carpeta: este módulo solo escribe dentro de `dest` y nunca toca nada fuera
//! de ella.
//!
//! # Seguridad de la extracción (reglas de esta capa)
//!
//! - **Rutas de entrada validadas antes de escribir**: cada entrada exige una
//!   ruta RELATIVA con componentes `Normal`; se rechazan `..`, `.`,
//!   componentes vacíos, rutas absolutas (raíz, unidades con designador:
//!   `C:\`, UNC) y componentes con caracteres de control o `:` (designadores
//!   de unidad / ADS de NTFS). La ruta de destino se CONSTRUYE uniendo los
//!   componentes validados sobre `dest`: una entrada nunca puede escribir
//!   fuera de la preparación (ni por `..` ni por ruta absoluta).
//! - **Enlaces prohibidos**: las entradas que serían enlace simbólico,
//!   enlace físico o dispositivo (zip: `is_symlink`; tar: cualquier tipo que
//!   no sea fichero regular ni directorio) se RECHAZAN (`symlinkEntry`). Un
//!   archive instalado no puede apuntar a nada fuera de sí mismo.
//! - **Entradas cifradas prohibidas** (zip: `encryptedEntry`): no hay
//!   contraseña ninguna que verificar; se rechazan.
//! - **Tope de tamaño doble (anti zip-bomb)**: total descomprimido y por
//!   archivo se acotan DURANTE la copia en streaming (chunk a chunk, nunca se
//!   carga una entrada entera en memoria); superarse es `tooLarge`. El número
//!   de entradas también está acotado.
//! - **Modos POSIX**: en Unix se aplica el modo que el archive declara (el
//!   entrypoint del paquete Linux necesita su bit de ejecución); un modo
//!   ausente o cero se declara sin aplicar (el archivo se crea con los modos
//!   por defecto del sistema). En Windows no existe bit de ejecución: no se
//!   aplica nada (las ACL heredan de la carpeta).
//! - **Cancelación colaborativa** (T1.5A, corrección): el token opcional se
//!   consulta ENTRE entradas y durante la copia de cada archivo (chunk a
//!   chunk); activarlo aborta con `cancelled`. La limpieza de la preparación
//!   es del instalador (este módulo solo escribe dentro de `dest`).
//! - **Nunca se ejecuta nada**: este módulo escribe bytes; comprobar el
//!   entrypoint y registrar la instalación es del instalador.
//!
//! # Límites (acotamiento deliberado, cotas provisionales declaradas)
//!
//! El paquete Windows x64 de referencia ocupa ~76 MiB comprimidos; las cotas
//! son holgadas por diseño (protegen contra archives desmedidos o maliciosos,
//! no contra el tamaño legítimo de un motor):
//! [`MAX_TOTAL_BYTES`] total descomprimido, [`MAX_FILE_BYTES`] por archivo,
//! [`MAX_ENTRIES`] entradas (ficheros + directorios), [`MAX_DEPTH`] de
//! profundidad y [`MAX_COMPONENT_LEN`] por componente. Revisables con datos
//! reales de paquetes oficiales.

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path};
use std::sync::atomic::AtomicBool;

use super::manifest::ArchiveKind;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Límites de la extracción (constantes documentadas y aplicadas)
// ---------------------------------------------------------------------------

/// Total descomprimido máximo de un paquete (cota provisional declarada).
pub const MAX_TOTAL_BYTES: u64 = 8 * 1024 * 1024 * 1024;
/// Tamaño máximo de un único archivo del paquete (cota provisional declarada).
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Entradas máximas (ficheros + directorios) de un paquete.
pub const MAX_ENTRIES: usize = 20_000;
/// Profundidad máxima de componentes de ruta de una entrada.
pub const MAX_DEPTH: usize = 32;
/// Longitud máxima de un componente de ruta.
pub const MAX_COMPONENT_LEN: usize = 255;
/// Tamaño de chunk de la copia en streaming.
const CHUNK_SIZE: usize = 64 * 1024;

/// Límites de la extracción. Los valores por defecto son las cotas
/// declaradas del cabecero del módulo; el struct existe para poder probar la
/// protección anti-archive-desmedido con límites pequeños (la lógica de
/// límites es UNA sola: la misma que aplica producción).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractLimits {
    /// Total descomprimido máximo.
    pub max_total_bytes: u64,
    /// Tamaño máximo por archivo.
    pub max_file_bytes: u64,
    /// Entradas máximas (ficheros + directorios).
    pub max_entries: usize,
    /// Profundidad máxima de componentes de ruta.
    pub max_depth: usize,
    /// Longitud máxima de un componente de ruta.
    pub max_component_len: usize,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_total_bytes: MAX_TOTAL_BYTES,
            max_file_bytes: MAX_FILE_BYTES,
            max_entries: MAX_ENTRIES,
            max_depth: MAX_DEPTH,
            max_component_len: MAX_COMPONENT_LEN,
        }
    }
}

// ---------------------------------------------------------------------------
// Errores de la extracción
// ---------------------------------------------------------------------------

/// Error de la extracción, con código estable y mensaje legible en español.
/// Lo traduce el instalador a su propio error IPC (`InstallCommandError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractError {
    /// Una entrada tiene una ruta insegura (absoluta, `..`, componentes
    /// reservados): se rechaza ANTES de escribir nada con esa ruta.
    UnsafeEntryPath(UiText),
    /// Una entrada es un enlace (simbólico o físico), un dispositivo o un
    /// tipo especial no admitido: los archives instalados no apuntan a nada.
    SymlinkEntry(UiText),
    /// Una entrada del zip está cifrada: no hay contraseña que verificar.
    EncryptedEntry(String),
    /// Se superó un límite de la extracción (tamaño total, por archivo,
    /// entradas, profundidad o longitud de componente).
    TooLarge(UiText),
    /// La extracción fue cancelada por el usuario: el token de
    /// cancelación se activó entre entradas (o durante la copia de un
    /// archivo). El instalador borra la preparación completa.
    Cancelled,
    /// El archive está dañado, no es del formato declarado o no puede
    /// leerse.
    InvalidArchive(UiText),
    /// Fallo de E/S local durante la extracción.
    Io(UiText),
}

impl ExtractError {
    /// Código estable (camelCase) para que la interfaz diferencie el fallo.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsafeEntryPath(_) => "unsafeEntryPath",
            Self::SymlinkEntry(_) => "symlinkEntry",
            Self::EncryptedEntry(_) => "encryptedEntry",
            Self::TooLarge(_) => "tooLarge",
            Self::Cancelled => "cancelled",
            Self::InvalidArchive(_) => "invalidArchive",
            Self::Io(_) => "io",
        }
    }
}

impl ExtractError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::UnsafeEntryPath(entry) => {
                UiText::new("extract.error.unsafePath").ui("entry", entry.clone())
            }
            Self::SymlinkEntry(entry) => {
                UiText::new("extract.error.notRegular").ui("entry", entry.clone())
            }
            Self::EncryptedEntry(entry) => {
                UiText::new("extract.error.encrypted").text("entry", entry.to_string())
            }
            Self::TooLarge(reason) => {
                UiText::new("extract.error.tooLarge").ui("reason", reason.clone())
            }
            Self::Cancelled => UiText::new("extract.error.cancelled"),
            Self::InvalidArchive(reason) => {
                UiText::new("extract.error.invalidArchive").ui("reason", reason.clone())
            }
            Self::Io(reason) => UiText::new("extract.error.io").ui("reason", reason.clone()),
        }
    }
}

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for ExtractError {}

fn io_error(error: std::io::Error) -> ExtractError {
    ExtractError::Io(UiText::literal(error.to_string()))
}

/// Resumen de una extracción completada (lo consume el instalador para el
/// recibo y la verificación del entrypoint).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractSummary {
    /// Ficheros extraídos.
    pub files: usize,
    /// Directorios creados.
    pub directories: usize,
    /// Bytes de ficheros extraídos (descomprimidos).
    pub total_bytes: u64,
}

// ---------------------------------------------------------------------------
// Validación de componentes de ruta (compartida por zip y tar)
// ---------------------------------------------------------------------------

/// Valida los componentes de una ruta de entrada y devuelve los nombres
/// limpios para construir la ruta de destino. Reglas (fail-closed):
/// - La lista no puede estar vacía.
/// - Cada componente: no `.` ni `..`, sin caracteres de control, sin `:`
///   (designadores de unidad / ADS de NTFS) y con longitud acotada.
/// - La profundidad total está acotada ([`MAX_DEPTH`]).
fn validated_components<'a>(
    components: impl Iterator<Item = &'a str>,
    limits: &ExtractLimits,
) -> Result<Vec<String>, ExtractError> {
    let mut cleaned: Vec<String> = Vec::new();
    for component in components {
        if component.is_empty() || component == "." || component == ".." {
            return Err(ExtractError::UnsafeEntryPath(UiText::new(
                "extract.reason.emptyComponent",
            )));
        }
        if component.len() > limits.max_component_len {
            return Err(ExtractError::TooLarge(
                UiText::new("extract.reason.componentLength")
                    .int("limit", limits.max_component_len),
            ));
        }
        if component.chars().any(|c| c.is_control() || c == ':') {
            return Err(ExtractError::UnsafeEntryPath(
                UiText::new("extract.reason.reservedCharacters")
                    .text("component", component.to_string()),
            ));
        }
        cleaned.push(component.to_string());
        if cleaned.len() > limits.max_depth {
            return Err(ExtractError::TooLarge(
                UiText::new("extract.reason.depth").int("limit", limits.max_depth),
            ));
        }
    }
    if cleaned.is_empty() {
        return Err(ExtractError::UnsafeEntryPath(UiText::new(
            "extract.reason.noComponents",
        )));
    }
    Ok(cleaned)
}

/// Dos cosas con el mismo nombre en un proyecto: no se sabría cuál se está
/// leyendo.
pub(crate) fn repeated_entry(path: &str) -> ExtractError {
    ExtractError::InvalidArchive(UiText::new("extract.reason.repeated").text("path", path))
}

/// Todo lo que se comprueba de una entrada de `.zip` antes de leerla: cifrada,
/// enlace, ruta y tamaño declarado. Devuelve su ruta en partes. La comparten el
/// instalador y los proyectos en `.zip` (T8, fase 2a).
pub(crate) fn validated_zip_entry<R: Read>(
    entry: &zip::read::ZipFile<'_, R>,
    limits: &ExtractLimits,
) -> Result<Vec<String>, ExtractError> {
    let name = entry
        .name()
        .map_err(|error| ExtractError::InvalidArchive(UiText::literal(error.to_string())))?
        .into_owned();
    // Entradas cifradas: no hay contraseña que verificar.
    if entry.encrypted() {
        return Err(ExtractError::EncryptedEntry(name));
    }
    // Enlaces simbólicos: un archive no apunta a nada fuera.
    if entry.is_symlink() {
        return Err(ExtractError::SymlinkEntry(UiText::literal(name)));
    }
    // El zip usa `/`; un `\` en el nombre se trata también como separador
    // (en Windows crearía directorios anidados de todos modos: fail-closed,
    // nunca se interpretan dos significados). Una `/` FINAL es el marcador de
    // directorio del zip (no un componente vacío): se descarta una sola vez;
    // `/` inicial, doble o final repetida siguen siendo componentes vacíos
    // rechazados.
    let path = name.strip_suffix('/').unwrap_or(name.as_str());
    let components = validated_components(path.split(['/', '\\']), limits)?;
    // Size declarado como rechazo rápido (quien la lee aplica el límite REAL:
    // un archive malicioso puede mentir).
    if !entry.is_dir() && entry.size() > limits.max_file_bytes {
        return Err(ExtractError::TooLarge(
            UiText::new("extract.reason.declaredSize")
                .text("entry", name)
                .int("declared", entry.size())
                .int("limit", limits.max_file_bytes),
        ));
    }
    Ok(components)
}

/// Valida una ruta de entrada de TAR: todos los componentes deben ser
/// `Normal` (una raíz de unidad, una raíz absoluta o `..`/`.` son rutas
/// inseguras) y sus nombres pasan [`validated_components`].
fn validated_tar_components(
    path: &Path,
    limits: &ExtractLimits,
) -> Result<Vec<String>, ExtractError> {
    let mut names: Vec<String> = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => {
                names.push(name.to_string_lossy().into_owned());
            }
            other => {
                return Err(ExtractError::UnsafeEntryPath(
                    UiText::new("extract.reason.forbiddenComponent")
                        .text("path", path.to_string_lossy().to_string())
                        .text("component", format!("{:?}", other)),
                ));
            }
        }
    }
    validated_components(names.iter().map(String::as_str), limits)
}

// ---------------------------------------------------------------------------
// Copia en streaming con límites (compartida por zip y tar)
// ---------------------------------------------------------------------------

/// Copia una entrada del archive al destino con los límites del módulo
/// (tamaño por archivo + total descomprimido, en streaming: nunca se carga la
/// entrada entera en memoria). Actualiza el total del resumen.
///
/// T1.5A (corrección): `cancel` (opcional) se consulta en cada vuelta del
/// bucle de chunks: una copia larga puede cancelarse sin esperar a que la
/// entrada termine (`cancelled`).
fn copy_limited<R: Read>(
    source: &mut R,
    mut destination: File,
    summary: &mut ExtractSummary,
    limits: &ExtractLimits,
    cancel: Option<&AtomicBool>,
) -> Result<(), ExtractError> {
    use std::sync::atomic::Ordering;
    let mut written = 0u64;
    let mut chunk = vec![0u8; CHUNK_SIZE];
    loop {
        if cancel.is_some_and(|cancel| cancel.load(Ordering::Relaxed)) {
            return Err(ExtractError::Cancelled);
        }
        let read = source.read(&mut chunk).map_err(io_error)?;
        if read == 0 {
            break;
        }
        let next_file_total = written + read as u64;
        if next_file_total > limits.max_file_bytes {
            return Err(ExtractError::TooLarge(
                UiText::new("extract.reason.fileSize").int("limit", limits.max_file_bytes),
            ));
        }
        if summary.total_bytes + next_file_total > limits.max_total_bytes {
            return Err(ExtractError::TooLarge(
                UiText::new("extract.reason.totalSize").int("limit", limits.max_total_bytes),
            ));
        }
        std::io::Write::write_all(&mut destination, &chunk[..read]).map_err(io_error)?;
        written = next_file_total;
    }
    summary.total_bytes += written;
    Ok(())
}

/// Aplica el modo POSIX declarado por el archive (solo Unix: el entrypoint
/// del paquete Linux necesita su bit de ejecución). Un modo ausente o sin
/// bits de permisos se declara sin aplicar (el archivo se crea con los modos
/// por defecto del sistema). En Windows no existe bit de ejecución: no hay
/// nada que aplicar (las ACL heredan de la carpeta).
#[cfg(unix)]
fn apply_unix_mode(path: &Path, mode: Option<u32>) -> Result<(), ExtractError> {
    use std::os::unix::fs::PermissionsExt;
    let Some(mode) = mode else { return Ok(()) };
    let permission_bits = mode & 0o7777;
    if permission_bits == 0 {
        return Ok(());
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(permission_bits))
        .map_err(io_error)
}

#[cfg(not(unix))]
fn apply_unix_mode(_path: &Path, _mode: Option<u32>) -> Result<(), ExtractError> {
    Ok(())
}

/// Construye la ruta de destino uniendo los componentes validados sobre la
/// carpeta de preparación (la construcción desde componentes RELATIVOS
/// validados garantiza que la ruta queda dentro de `dest`).
fn destination_path(dest: &Path, components: &[String]) -> std::path::PathBuf {
    let mut target = dest.to_path_buf();
    for component in components {
        target.push(component);
    }
    target
}

// ---------------------------------------------------------------------------
// Extractor ZIP (paquetes Windows)
// ---------------------------------------------------------------------------

/// Extrae un `.zip` dentro de `dest`. Las reglas de seguridad del cabecero
/// del módulo aplican a cada entrada ANTES de escribir. `place` dice en qué ruta
/// se deja cada una, o que no se extrae; solo ve rutas ya validadas.
fn extract_zip(
    archive_path: &Path,
    dest: &Path,
    limits: &ExtractLimits,
    cancel: Option<&AtomicBool>,
    place: &mut dyn FnMut(&[String]) -> Option<usize>,
) -> Result<ExtractSummary, ExtractError> {
    use std::sync::atomic::Ordering;
    let file = File::open(archive_path).map_err(io_error)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| ExtractError::InvalidArchive(UiText::literal(error.to_string())))?;
    let entry_count = archive.len();
    if entry_count > limits.max_entries {
        return Err(ExtractError::TooLarge(
            UiText::new("extract.reason.entryCount")
                .int("count", entry_count)
                .int("limit", limits.max_entries),
        ));
    }
    let mut summary = ExtractSummary {
        files: 0,
        directories: 0,
        total_bytes: 0,
    };
    for index in 0..entry_count {
        // T1.5A (corrección): cancelación colaborativa ENTRE entradas.
        if cancel.is_some_and(|cancel| cancel.load(Ordering::Relaxed)) {
            return Err(ExtractError::Cancelled);
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|error| ExtractError::InvalidArchive(UiText::literal(error.to_string())))?;
        let components = validated_zip_entry(&entry, limits)?;
        // Cuántas carpetas de delante se quitan.
        let Some(skipped) = place(&components) else {
            continue;
        };
        let target = destination_path(dest, &components[skipped..]);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(io_error)?;
            summary.directories += 1;
            apply_unix_mode(&target, entry.unix_mode())?;
        } else {
            // El resto son ficheros regulares (`is_file` = no directorio ni
            // enlace; los enlaces ya se rechazaron arriba).
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(io_error)?;
            }
            let destination = File::create(&target).map_err(io_error)?;
            copy_limited(&mut entry, destination, &mut summary, limits, cancel)?;
            summary.files += 1;
            apply_unix_mode(&target, entry.unix_mode())?;
        }
    }
    Ok(summary)
}

// ---------------------------------------------------------------------------
// Extractor TAR.GZ (paquetes Linux)
// ---------------------------------------------------------------------------

/// Extrae un `.tar.gz` dentro de `dest` (la descompresión gzip la aporta
/// `flate2` con su backend puro-Rust). Las reglas de seguridad del cabecero
/// del módulo aplican a cada entrada ANTES de escribir. Las cabeceras de
/// metadatos (nombres largos GNU/PAX) las consume el lector de tar de forma
/// transparente; los tipos de entrada distintos de fichero regular o
/// directorio (enlaces, dispositivos, fifos, sparse) se rechazan.
fn extract_tar_gz(
    archive_path: &Path,
    dest: &Path,
    limits: &ExtractLimits,
    cancel: Option<&AtomicBool>,
) -> Result<ExtractSummary, ExtractError> {
    use std::sync::atomic::Ordering;
    let file = File::open(archive_path).map_err(io_error)?;
    let gzip = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(gzip);
    let mut entries = archive
        .entries()
        .map_err(|error| ExtractError::InvalidArchive(UiText::literal(error.to_string())))?;
    let mut summary = ExtractSummary {
        files: 0,
        directories: 0,
        total_bytes: 0,
    };
    let mut entry_count = 0usize;
    while let Some(entry_result) = entries.next() {
        // T1.5A (corrección): cancelación colaborativa ENTRE entradas.
        if cancel.is_some_and(|cancel| cancel.load(Ordering::Relaxed)) {
            return Err(ExtractError::Cancelled);
        }
        let mut entry = entry_result
            .map_err(|error| ExtractError::InvalidArchive(UiText::literal(error.to_string())))?;
        entry_count += 1;
        if entry_count > limits.max_entries {
            return Err(ExtractError::TooLarge(
                UiText::new("extract.reason.entryLimit").int("limit", limits.max_entries),
            ));
        }
        let header = entry.header();
        let entry_path = entry
            .path()
            .map_err(|error| ExtractError::InvalidArchive(UiText::literal(error.to_string())))?
            .into_owned();
        match header.entry_type() {
            tar::EntryType::Regular | tar::EntryType::Directory => {}
            other => {
                return Err(ExtractError::SymlinkEntry(
                    UiText::new("extract.reason.specialEntry")
                        .ui(
                            "kind",
                            match other {
                                tar::EntryType::Link => UiText::new("extract.kind.hardLink"),
                                tar::EntryType::Symlink => UiText::new("extract.kind.symlink"),
                                tar::EntryType::Char => UiText::new("extract.kind.charDevice"),
                                tar::EntryType::Block => UiText::new("extract.kind.blockDevice"),
                                tar::EntryType::Fifo => UiText::new("extract.kind.fifo"),
                                tar::EntryType::Continuous => {
                                    UiText::new("extract.kind.continuous")
                                }
                                tar::EntryType::GNUSparse => UiText::new("extract.kind.gnuSparse"),
                                _ => UiText::new("extract.kind.special"),
                            },
                        )
                        .text("path", entry_path.to_string_lossy().to_string()),
                ));
            }
        }
        let components = validated_tar_components(&entry_path, limits)?;
        let target = destination_path(dest, &components);
        // Modo POSIX declarado por el archive (cabecera legible o nada: un
        // modo ilegible haría inválida la cabecera).
        let declared_mode = header
            .mode()
            .map_err(|error| ExtractError::InvalidArchive(UiText::literal(error.to_string())))?;
        if header.entry_type() == tar::EntryType::Directory {
            std::fs::create_dir_all(&target).map_err(io_error)?;
            summary.directories += 1;
            apply_unix_mode(&target, Some(declared_mode))?;
        } else {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(io_error)?;
            }
            // Size declarado como rechazo rápido (la copia en streaming
            // aplica el límite REAL).
            let declared_size = header.entry_size().map_err(|error| {
                ExtractError::InvalidArchive(UiText::literal(error.to_string()))
            })?;
            if declared_size > limits.max_file_bytes {
                return Err(ExtractError::TooLarge(
                    UiText::new("extract.reason.declaredSize")
                        .text("entry", entry_path.to_string_lossy().to_string())
                        .int("declared", declared_size)
                        .int("limit", limits.max_file_bytes),
                ));
            }
            let destination = File::create(&target).map_err(io_error)?;
            copy_limited(&mut entry, destination, &mut summary, limits, cancel)?;
            summary.files += 1;
            apply_unix_mode(&target, Some(declared_mode))?;
        }
    }
    Ok(summary)
}

// ---------------------------------------------------------------------------
// Punto de entrada del módulo
// ---------------------------------------------------------------------------

/// Extrae el archive (`archive_path`) dentro de la carpeta de preparación
/// (`dest`, que debe existir y ser propiedad del instalador) según el tipo
/// de archive declarado por el manifiesto del paquete, con los límites por
/// defecto del módulo y cancelación opcional (T1.5A, corrección).
///
/// Punto de entrada de PRODUCCIÓN del instalador. Devuelve el resumen de la
/// extracción. Cualquier fallo deja `dest` en un estado PARCIAL: la limpieza
/// de la preparación es responsabilidad del instalador (él es el dueño del
/// ciclo de vida de la carpeta).
pub fn extract_archive_with_cancel(
    archive_path: &Path,
    dest: &Path,
    kind: ArchiveKind,
    cancel: Option<&AtomicBool>,
) -> Result<ExtractSummary, ExtractError> {
    extract_archive_with_limits(archive_path, dest, kind, &ExtractLimits::default(), cancel)
}

/// Variante con límites inyectables + cancelación (la lógica de límites y
/// cancelación es la MISMA que aplica producción; las pruebas usan límites
/// pequeños para verificar la protección anti-archive-desmedido).
pub fn extract_archive_with_limits(
    archive_path: &Path,
    dest: &Path,
    kind: ArchiveKind,
    limits: &ExtractLimits,
    cancel: Option<&AtomicBool>,
) -> Result<ExtractSummary, ExtractError> {
    match kind {
        ArchiveKind::Zip => extract_zip(archive_path, dest, limits, cancel, &mut |_| Some(0)),
        ArchiveKind::TarGz => extract_tar_gz(archive_path, dest, limits, cancel),
    }
}

/// De un `.zip`, solo lo que hay en `from` y se nombra en `only` (un archivo, o una carpeta con
/// todo lo suyo), y sin la carpeta `from` (T11). Es un error que falte algo de `only`.
pub fn extract_selected(
    archive_path: &Path,
    dest: &Path,
    from: &str,
    only: &[String],
    cancel: Option<&AtomicBool>,
) -> Result<ExtractSummary, ExtractError> {
    let from: Vec<&str> = from.split('/').collect();
    let wanted: Vec<Vec<&str>> = only.iter().map(|path| path.split('/').collect()).collect();
    let mut found = vec![false; wanted.len()];
    let mut place = |components: &[String]| {
        let starts = |names: &[String], path: &[&str]| {
            names.len() >= path.len() && names.iter().zip(path).all(|(name, part)| name == part)
        };
        let inside = starts(components, &from).then(|| &components[from.len()..])?;
        let at = wanted.iter().position(|path| starts(inside, path))?;
        found[at] = true;
        Some(from.len())
    };
    let limits = ExtractLimits::default();
    let summary = extract_zip(archive_path, dest, &limits, cancel, &mut place)?;
    match only.iter().zip(&found).find(|(_, found)| !**found) {
        Some((missing, _)) => Err(ExtractError::InvalidArchive(
            UiText::new("extract.reason.missing").text("path", missing.as_str()),
        )),
        None => Ok(summary),
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("extract.error.unsafePath", &[("entry", ParamKind::UiText)]),
    UiCode::new("extract.error.notRegular", &[("entry", ParamKind::UiText)]),
    UiCode::new("extract.error.encrypted", &[("entry", ParamKind::Text)]),
    UiCode::new("extract.error.tooLarge", &[("reason", ParamKind::UiText)]),
    UiCode::new("extract.error.cancelled", &[]),
    UiCode::new(
        "extract.error.invalidArchive",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("extract.error.io", &[("reason", ParamKind::UiText)]),
    UiCode::new("extract.reason.emptyComponent", &[]),
    UiCode::new(
        "extract.reason.componentLength",
        &[("limit", ParamKind::Int)],
    ),
    UiCode::new(
        "extract.reason.reservedCharacters",
        &[("component", ParamKind::Text)],
    ),
    UiCode::new("extract.reason.depth", &[("limit", ParamKind::Int)]),
    UiCode::new("extract.reason.noComponents", &[]),
    UiCode::new("extract.reason.repeated", &[("path", ParamKind::Text)]),
    UiCode::new("extract.reason.missing", &[("path", ParamKind::Text)]),
    UiCode::new(
        "extract.reason.forbiddenComponent",
        &[("path", ParamKind::Text), ("component", ParamKind::Text)],
    ),
    UiCode::new("extract.reason.fileSize", &[("limit", ParamKind::Int)]),
    UiCode::new("extract.reason.totalSize", &[("limit", ParamKind::Int)]),
    UiCode::new(
        "extract.reason.entryCount",
        &[("count", ParamKind::Int), ("limit", ParamKind::Int)],
    ),
    UiCode::new(
        "extract.reason.declaredSize",
        &[
            ("entry", ParamKind::Text),
            ("declared", ParamKind::Int),
            ("limit", ParamKind::Int),
        ],
    ),
    UiCode::new("extract.reason.entryLimit", &[("limit", ParamKind::Int)]),
    UiCode::new("extract.kind.hardLink", &[]),
    UiCode::new("extract.kind.symlink", &[]),
    UiCode::new("extract.kind.charDevice", &[]),
    UiCode::new("extract.kind.blockDevice", &[]),
    UiCode::new("extract.kind.fifo", &[]),
    UiCode::new("extract.kind.continuous", &[]),
    UiCode::new("extract.kind.gnuSparse", &[]),
    UiCode::new("extract.kind.special", &[]),
    UiCode::new(
        "extract.reason.specialEntry",
        &[("kind", ParamKind::UiText), ("path", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Directorio temporal aislado por prueba (mismo patrón que el store).
    struct TempDir {
        path: std::path::PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-extract-{tag}-{:x}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn join(&self, relative: &str) -> std::path::PathBuf {
            self.path.join(relative)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// Límites pequeños para probar la protección anti-archive-desmedido con
    /// fixtures diminutos (la lógica de límites es la de producción).
    fn tiny_limits() -> ExtractLimits {
        ExtractLimits {
            max_total_bytes: 60,
            max_file_bytes: 60,
            max_entries: 10,
            max_depth: 3,
            max_component_len: 64,
        }
    }

    // -----------------------------------------------------------------------
    // Fixtures: archives construidos con los propios crates (sin red, sin
    // programas externos).
    // -----------------------------------------------------------------------

    fn build_zip_fixture(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).expect("crear el zip de prueba");
        let mut writer = zip::ZipWriter::new(file);
        for (name, content) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("iniciar la entrada");
            writer.write_all(content).expect("escribir la entrada");
        }
        writer.finish().expect("cerrar el zip");
    }

    fn build_zip_with_symlink(path: &Path, link_name: &str, target: &str) {
        let file = File::create(path).expect("crear el zip de prueba");
        let mut writer = zip::ZipWriter::new(file);
        // Entrada de enlace simbólico: atributos externos con el modo POSIX
        // de symlink (S_IFLNK | 0777) en los bits altos y sistema de
        // archivos Unix. (`unix_permissions()` NO sirve: enmascara con
        // 0o777 y descarta los bits de tipo de archivo.)
        writer
            .start_file(
                link_name,
                zip::write::SimpleFileOptions::default()
                    .system(zip::System::Unix)
                    .external_attributes((0o120_777u32) << 16),
            )
            .expect("iniciar la entrada");
        writer
            .write_all(target.as_bytes())
            .expect("escribir el destino");
        writer.finish().expect("cerrar el zip");
    }

    fn build_zip_with_directory(path: &Path, directory: &str, file_name: &str, content: &[u8]) {
        let file = File::create(path).expect("crear el zip de prueba");
        let mut writer = zip::ZipWriter::new(file);
        // Los directorios del zip se nombran con / final.
        writer
            .add_directory(directory, zip::write::SimpleFileOptions::default())
            .expect("añadir el directorio");
        writer
            .start_file(file_name, zip::write::SimpleFileOptions::default())
            .expect("iniciar la entrada");
        writer.write_all(content).expect("escribir la entrada");
        writer.finish().expect("cerrar el zip");
    }

    fn build_tar_gz_fixture(path: &Path, files: &[(&str, &[u8])], directory: Option<&str>) {
        let file = File::create(path).expect("crear el tar.gz de prueba");
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        if let Some(directory) = directory {
            // Directorio vacío real como origen de la entrada de directorio.
            let empty = std::env::temp_dir().join(format!(
                "lawa-extract-empty-{}-{directory}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&empty);
            std::fs::create_dir_all(&empty).expect("crear el directorio vacío");
            builder
                .append_dir(directory, &empty)
                .expect("añadir el directorio");
            let _ = std::fs::remove_dir_all(&empty);
        }
        for (name, content) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_entry_type(tar::EntryType::Regular);
            builder
                .append_data(&mut header, *name, *content)
                .expect("añadir el fichero");
        }
        builder.finish().expect("cerrar el tar");
        builder
            .into_inner()
            .expect("cerrar el gzip")
            .finish()
            .expect("finalizar");
    }

    fn build_tar_gz_with_link(path: &Path, link_name: &str, target: &str, is_hard: bool) {
        let file = File::create(path).expect("crear el tar.gz de prueba");
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        // Un fichero real como origen del enlace físico.
        let source = std::env::temp_dir().join(format!(
            "lawa-extract-link-src-{}-{link_name}",
            std::process::id()
        ));
        std::fs::write(&source, b"origen").expect("escribir el origen");
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o777);
        // Tamaño 0 numérico: los enlaces no llevan datos, pero el campo debe
        // ser parseable (el lector de tar lo examina al iterar).
        header.set_size(0);
        if is_hard {
            header.set_entry_type(tar::EntryType::Link);
            builder
                .append_link(&mut header, link_name, &source)
                .expect("añadir el enlace físico");
        } else {
            header.set_entry_type(tar::EntryType::Symlink);
            builder
                .append_link(&mut header, link_name, target)
                .expect("añadir el enlace simbólico");
        }
        builder.finish().expect("cerrar el tar");
        builder
            .into_inner()
            .expect("cerrar el gzip")
            .finish()
            .expect("finalizar");
        let _ = std::fs::remove_file(&source);
    }

    // -----------------------------------------------------------------------
    // ZIP: extracción segura
    // -----------------------------------------------------------------------

    #[test]
    fn extrae_un_zip_seguro_con_ficheros_y_directorio() {
        let dir = TempDir::new("zip-ok");
        let archive = dir.join("paquete.zip");
        build_zip_with_directory(
            &archive,
            "bin/",
            "bin/basalt.exe",
            b"contenido del entrypoint",
        );
        let dest = dir.join("payload");
        std::fs::create_dir_all(&dest).expect("crear la preparación");

        let summary = extract_archive_with_cancel(&archive, &dest, ArchiveKind::Zip, None)
            .expect("extracción");
        assert_eq!(summary.files, 1);
        assert_eq!(summary.directories, 1);
        assert_eq!(summary.total_bytes, 24);
        assert_eq!(
            std::fs::read(dest.join("bin").join("basalt.exe")).expect("leer el entrypoint"),
            b"contenido del entrypoint"
        );
    }

    #[test]
    fn rechaza_rutas_inseguras_en_zip_sin_escribir_nada_fuera() {
        // Cada ruta insegura se rechaza ANTES de escribir; la preparación
        // queda vacía y NADA aparece fuera de ella.
        let unsafe_names = [
            "../escape.txt",
            "..\\escape.txt",
            "/absoluto.txt",
            "C:\\windows\\system.txt",
            "carpeta/../../escape.txt",
            "./relative.txt",
        ];
        for name in unsafe_names {
            let dir = TempDir::new("zip-unsafe");
            let archive = dir.join("paquete.zip");
            build_zip_fixture(&archive, &[(name, b"contenido")]);
            let dest = dir.join("payload");
            std::fs::create_dir_all(&dest).expect("crear la preparación");

            let error = extract_archive_with_cancel(&archive, &dest, ArchiveKind::Zip, None)
                .expect_err("la ruta insegura debe rechazarse");
            assert!(
                matches!(error, ExtractError::UnsafeEntryPath(_)),
                "«{name}» debe dar unsafeEntryPath, recibió {error:?}"
            );
            // Nada escrito dentro de la preparación.
            let mut entries = std::fs::read_dir(&dest).expect("leer la preparación");
            assert!(
                entries.next().is_none(),
                "«{name}» escribió dentro de la preparación"
            );
            // Y el directorio padre (fuera de la preparación) no ganó nada.
            assert!(
                !dir.join("escape.txt").exists(),
                "«{name}» escapó de la preparación"
            );
        }
    }

    #[test]
    fn rechaza_enlaces_simbolicos_en_zip() {
        let dir = TempDir::new("zip-symlink");
        let archive = dir.join("paquete.zip");
        build_zip_with_symlink(&archive, "link", "/etc/passwd");
        let dest = dir.join("payload");
        std::fs::create_dir_all(&dest).expect("crear la preparación");

        let error = extract_archive_with_cancel(&archive, &dest, ArchiveKind::Zip, None)
            .expect_err("el enlace debe rechazarse");
        assert!(matches!(error, ExtractError::SymlinkEntry(_)), "{error:?}");
    }

    // -----------------------------------------------------------------------
    // Límites (la protección anti-archive-desmedido con fixtures diminutos)
    // -----------------------------------------------------------------------

    #[test]
    fn los_limites_acotan_archivos_total_entradas_y_profundidad() {
        let limits = tiny_limits();
        // Archivo por encima del tope por archivo.
        let dir = TempDir::new("limits-file");
        let archive = dir.join("paquete.zip");
        build_zip_fixture(&archive, &[("grande.txt", &[0u8; 80])]);
        let dest = dir.join("payload");
        std::fs::create_dir_all(&dest).expect("crear la preparación");
        let error = extract_archive_with_limits(&archive, &dest, ArchiveKind::Zip, &limits, None)
            .expect_err("el archivo debe exceder el tope");
        assert!(matches!(error, ExtractError::TooLarge(_)), "{error:?}");

        // Total descomprimido por encima del tope (dos archivos de 40 con
        // tope total de 60... el tope por archivo es 60: cada uno pasa el
        // archivo pero no el total).
        let dir = TempDir::new("limits-total");
        let archive = dir.join("paquete.zip");
        build_zip_fixture(&archive, &[("a.txt", &[0u8; 40]), ("b.txt", &[0u8; 40])]);
        let dest = dir.join("payload");
        std::fs::create_dir_all(&dest).expect("crear la preparación");
        let error = extract_archive_with_limits(&archive, &dest, ArchiveKind::Zip, &limits, None)
            .expect_err("el total debe exceder el tope");
        assert!(matches!(error, ExtractError::TooLarge(_)), "{error:?}");

        // Demasiadas entradas.
        let dir = TempDir::new("limits-entries");
        let archive = dir.join("paquete.zip");
        let many: Vec<(&str, &[u8])> = (0..12)
            .map(|i| {
                let name = [
                    "f0.txt", "f1.txt", "f2.txt", "f3.txt", "f4.txt", "f5.txt", "f6.txt", "f7.txt",
                    "f8.txt", "f9.txt", "f10.txt", "f11.txt",
                ][i];
                (name, b"x".as_slice())
            })
            .collect();
        build_zip_fixture(&archive, &many);
        let dest = dir.join("payload");
        std::fs::create_dir_all(&dest).expect("crear la preparación");
        let error = extract_archive_with_limits(&archive, &dest, ArchiveKind::Zip, &limits, None)
            .expect_err("las entradas deben exceder el tope");
        assert!(matches!(error, ExtractError::TooLarge(_)), "{error:?}");

        // Profundidad por encima del tope.
        let dir = TempDir::new("limits-depth");
        let archive = dir.join("paquete.zip");
        build_zip_fixture(&archive, &[("a/b/c/d/e.txt", b"x")]);
        let dest = dir.join("payload");
        std::fs::create_dir_all(&dest).expect("crear la preparación");
        let error = extract_archive_with_limits(&archive, &dest, ArchiveKind::Zip, &limits, None)
            .expect_err("la profundidad debe exceder el tope");
        assert!(matches!(error, ExtractError::TooLarge(_)), "{error:?}");
    }

    // -----------------------------------------------------------------------
    // Cancelación colaborativa (T1.5A, corrección)
    // -----------------------------------------------------------------------

    #[test]
    fn la_extracción_cancelada_no_escribe_nada() {
        // Token activado ANTES de extraer: el bucle lo recoge entre
        // entradas (`cancelled`) y no se escribe nada en la preparación
        // (la limpieza es del instalador). Sin token, la misma extracción
        // procede (control).
        use std::sync::atomic::AtomicBool;
        let dir = TempDir::new("cancel-zip");
        let archive = dir.join("paquete.zip");
        build_zip_fixture(
            &archive,
            &[("a.txt", b"uno".as_slice()), ("b.txt", b"dos".as_slice())],
        );

        // Con token activado: cancelada (zip y tar.gz).
        let cancel = AtomicBool::new(true);
        let dest = dir.join("payload-zip");
        std::fs::create_dir_all(&dest).expect("crear la preparación");
        let error = extract_archive_with_cancel(&archive, &dest, ArchiveKind::Zip, Some(&cancel))
            .expect_err("debe cancelarse");
        assert_eq!(error.code(), "cancelled");
        assert!(
            std::fs::read_dir(&dest)
                .expect("leer la preparación")
                .next()
                .is_none(),
            "no se escribe nada"
        );

        let archive_tgz = dir.join("paquete.tar.gz");
        build_tar_gz_fixture(&archive_tgz, &[("a.txt", b"uno")], None);
        let dest_tgz = dir.join("payload-tgz");
        std::fs::create_dir_all(&dest_tgz).expect("crear la preparación");
        let error =
            extract_archive_with_cancel(&archive_tgz, &dest_tgz, ArchiveKind::TarGz, Some(&cancel))
                .expect_err("debe cancelarse");
        assert_eq!(error.code(), "cancelled");

        // Control: sin token, la extracción procede.
        let dest_ok = dir.join("payload-ok");
        std::fs::create_dir_all(&dest_ok).expect("crear la preparación");
        let summary = extract_archive_with_cancel(&archive, &dest_ok, ArchiveKind::Zip, None)
            .expect("sin token se extrae");
        assert_eq!(summary.files, 2);
    }

    // -----------------------------------------------------------------------
    // TAR.GZ: extracción segura
    // -----------------------------------------------------------------------

    #[test]
    fn extrae_un_tar_gz_seguro_con_ficheros_y_directorio() {
        let dir = TempDir::new("targz-ok");
        let archive = dir.join("paquete.tar.gz");
        build_tar_gz_fixture(
            &archive,
            &[("bin/basalt", b"contenido del entrypoint")],
            Some("bin"),
        );
        let dest = dir.join("payload");
        std::fs::create_dir_all(&dest).expect("crear la preparación");

        let summary = extract_archive_with_cancel(&archive, &dest, ArchiveKind::TarGz, None)
            .expect("extracción");
        assert_eq!(summary.files, 1);
        assert_eq!(summary.directories, 1);
        assert_eq!(
            std::fs::read(dest.join("bin").join("basalt")).expect("leer el entrypoint"),
            b"contenido del entrypoint"
        );
    }

    #[test]
    fn rechaza_enlaces_en_tar_gz() {
        // Enlace simbólico y enlace físico: tipos no admitidos.
        for is_hard in [false, true] {
            let dir = TempDir::new("targz-link");
            let archive = dir.join("paquete.tar.gz");
            build_tar_gz_with_link(&archive, "link", "/etc/passwd", is_hard);
            let dest = dir.join("payload");
            std::fs::create_dir_all(&dest).expect("crear la preparación");

            let error = extract_archive_with_cancel(&archive, &dest, ArchiveKind::TarGz, None)
                .expect_err("el enlace debe rechazarse");
            assert!(matches!(error, ExtractError::SymlinkEntry(_)), "{error:?}");
        }
    }

    #[test]
    fn un_tar_gz_dañado_se_declara_invalido() {
        let dir = TempDir::new("targz-danado");
        let archive = dir.join("paquete.tar.gz");
        std::fs::write(&archive, b"esto no es un gzip").expect("escribir basura");
        let dest = dir.join("payload");
        std::fs::create_dir_all(&dest).expect("crear la preparación");

        let error = extract_archive_with_cancel(&archive, &dest, ArchiveKind::TarGz, None)
            .expect_err("el archive dañado debe rechazarse");
        assert!(
            matches!(error, ExtractError::InvalidArchive(_)),
            "{error:?}"
        );
    }

    // -----------------------------------------------------------------------
    // Validación de componentes (función pura compartida)
    // -----------------------------------------------------------------------

    #[test]
    fn la_validación_de_componentes_es_fail_closed() {
        let limits = ExtractLimits::default();
        // Rutas relativas seguras: aceptadas.
        assert!(validated_components(["bin", "basalt.exe"].into_iter(), &limits).is_ok());
        // Componentes reservados, vacíos, con caracteres de control o `:`:
        // rechazados.
        let largo = "a".repeat(256);
        for invalid in [
            vec!["..".to_string()],
            vec![".".to_string()],
            vec![String::new()],
            vec!["a".to_string(), String::new()],
            vec!["a\u{0}b".to_string()],
            vec!["C:".to_string()],
            vec![largo.clone()],
        ] {
            assert!(
                validated_components(invalid.iter().map(String::as_str), &limits).is_err(),
                "{invalid:?} debe rechazarse"
            );
        }
        // Lista vacía: rechazada.
        assert!(validated_components(std::iter::empty(), &limits).is_err());
    }

    #[test]
    fn de_una_biblioteca_solo_sale_lo_que_se_pide() {
        let dir = TempDir::new("elegido");
        let archive = dir.join("biblioteca.whl");
        build_zip_fixture(
            &archive,
            &[
                ("raiz/bin/hipblas.dll", b"uno"),
                ("raiz/bin/MIOpen.dll", b"medio giga que no hace falta"),
                ("raiz/bin/rocblas/library/a.dat", b"dos"),
                ("raiz/bin/rocblas/library/b.dat", b"tres"),
                ("raiz/bin/rocblas.dll", b"cuatro"),
                ("otra/bin/hipblas.dll", b"de otra carpeta"),
                ("raiz.dist-info/RECORD", b""),
            ],
        );
        let only = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };
        let dest = dir.join("rocm");
        let wanted = only(&["bin/hipblas.dll", "bin/rocblas"]);
        let summary = extract_selected(&archive, &dest, "raiz", &wanted, None).expect("se extrae");
        assert_eq!(summary.files, 3);
        assert_eq!(std::fs::read(dest.join("bin/hipblas.dll")).unwrap(), b"uno");
        assert_eq!(
            std::fs::read(dest.join("bin/rocblas/library/b.dat")).unwrap(),
            b"tres"
        );
        // Ni lo que no se pidió, ni lo que solo empieza por el mismo nombre.
        assert!(!dest.join("bin/MIOpen.dll").exists());
        assert!(!dest.join("bin/rocblas.dll").exists());

        // Si falta algo de lo pedido, no vale: el motor no arrancaría.
        let more = only(&["bin/hipblas.dll", "bin/origami.dll"]);
        let error = extract_selected(&archive, &dir.join("otro"), "raiz", &more, None);
        assert!(
            matches!(error, Err(ExtractError::InvalidArchive(_))),
            "{error:?}"
        );
        // Y las rutas que no se extraen se miran igual.
        let evil = dir.join("mala.whl");
        build_zip_fixture(&evil, &[("raiz/bin/a.dll", b"x"), ("../fuera.dll", b"y")]);
        let error = extract_selected(&evil, &dir.join("mal"), "raiz", &only(&["bin/a.dll"]), None);
        assert!(
            matches!(error, Err(ExtractError::UnsafeEntryPath(_))),
            "{error:?}"
        );
    }
}
