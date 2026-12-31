//! Persistencia local y segura de perfiles de inferencia (Fase 2.1C).
//!
//! Almacena [`EngineProfile`] (definido en [`super::config`], reutilizado sin
//! duplicar) como archivos JSON versionados, uno por perfil, dentro de un
//! directorio base que **recibe el llamador desde Rust** (en el futuro será el
//! app-data de Tauri; aquí es un simple `PathBuf`, sin rutas fijas del equipo
//! de desarrollo).
//!
//! Diseño:
//! - Cada perfil vive en `<base>/<id>.json`. El nombre del archivo se deriva
//!   **solo del identificador validado**, nunca del nombre visible del perfil.
//! - El archivo es un sobre [`StoredProfile`] con `schemaVersion`,
//!   `createdAtMs`, `updatedAtMs` y el perfil en `profile`. Las fechas viajan
//!   como epoch en milisegundos (mismo criterio que `types::EngineCheckResult`),
//!   así que no se añade ninguna dependencia de fechas.
//! - Escritura atómica apta para Windows: se escribe un temporal
//!   `.<id>.<pid>.<n>.tmp` en el mismo directorio, se fuerza el volcado a disco
//!   (`sync_all`) y se sustituye el destino con `fs::rename` (en Windows usa
//!   `MoveFileExW` con `REPLACE_EXISTING`, dentro del mismo volumen). Un corte
//!   de energía o de proceso deja el archivo anterior intacto y un temporal
//!   huérfano, nunca un perfil a medias.
//! - Ninguna operación borra ni sobrescribe silenciosamente un archivo
//!   ilegible: se reporta `Corrupted` y el usuario decide. `delete` sí puede
//!   limpiarlo (opera sobre la ruta, no sobre su contenido).
//! - Todas las operaciones se serializan con un `Mutex` interno: la
//!   asignación de identificadores (duplicar) y el ciclo
//!   lectura-modificación-escritura no pueden entrelazarse y perder datos.
//!   El `Mutex` solo protege **este proceso**; entre instancias de la
//!   aplicación (dos copias abiertas con el mismo app-data) las mutaciones
//!   adquieren además un bloqueo exclusivo de archivo sobre `<base>/.lock`
//!   (Fase 2.1E.1, verificado en Windows con `LockFileEx`): el ciclo completo
//!   comprobación-lectura-escritura es atómico entre procesos. Las lecturas no
//!   bloquean: `rename` dentro del mismo volumen es atómico, así que un lector
//!   siempre ve el archivo anterior o el nuevo, nunca un estado intermedio.
//!
//! Este módulo no escribe nunca en configuraciones externas del motor: solo en
//! su propio directorio base. No registra rutas de modelo ni otros datos
//! sensibles en sus mensajes de error: solo identificadores y códigos.

use std::fs;
use std::io::Read;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::config::{self, EngineProfile, Severity, ValidationIssue};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Versión del esquema de almacenamiento. Un archivo con otra versión se
/// rechaza: aún no hay migraciones que las sustenten.
pub const SCHEMA_VERSION: u32 = 1;

/// Longitud máxima de un identificador de perfil.
const MAX_ID_LEN: usize = 64;

/// Tamaño máximo que se lee de un archivo de perfil (1 MiB). Un perfil válido
/// ocupa unos pocos KiB; más allá de esto hay daño o un ataque.
const MAX_RECORD_BYTES: u64 = 1024 * 1024;

/// Contador de temporales por proceso, para que nunca colidan dos escrituras.
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Nombres reservados por Windows: un archivo con uno de estos nombres (con o
/// sin extensión) es un dispositivo, no un perfil.
const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Archivo de bloqueo advisory entre procesos dentro del directorio base.
/// No termina en `.json`, así que [`profile_file_stem`] lo ignora al listar.
const LOCK_FILE_NAME: &str = ".lock";
/// Espera máxima por el bloqueo de otro proceso. Las operaciones propias son
/// de milisegundos; si otra instancia tarda más está bloqueada o colgada.
const LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);
/// Intervalo entre intentos de adquirir el bloqueo.
const LOCK_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);

/// Error del almacenamiento de perfiles. Diferencia **configuración inválida**
/// (`InvalidId`, `InvalidProfile`, `SchemaVersion`) de **recursos
/// temporalmente no disponibles** (`Io`: archivo en uso, disco ausente,
/// directorio ilegible). Los mensajes no exponen rutas de modelos ni del
/// sistema: solo el identificador, que no es sensible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// El identificador no cumple la política (caracteres, longitud o escape
    /// de rutas). Impide cualquier acceso al sistema de archivos.
    InvalidId(String),
    /// No existe un perfil con ese identificador.
    ProfileNotFound(String),
    /// Ya existe un perfil con ese identificador (colisión al crear).
    IdAlreadyExists(String),
    /// El perfil viola los límites verificados de Basalt (ver
    /// [`super::config::validate`]). Lleva los hallazgos de severidad error.
    InvalidProfile(Vec<ValidationIssue>),
    /// El archivo existe pero no es un perfil legible: JSON inválido, campos
    /// desconocidos o identificador interno manipulado. No se toca su
    /// contenido; el usuario decide (corregir fuera o `delete`).
    Corrupted(String),
    /// El archivo usa otra versión de esquema que la app no sabe leer.
    SchemaVersion { found: u32 },
    /// El archivo supera el tamaño máximo permitido.
    TooLarge,
    /// El almacenamiento no está disponible ahora mismo (archivo ocupado,
    /// disco no accesible, u otra instancia de la aplicación sosteniendo el
    /// bloqueo durante más de [`LOCK_TIMEOUT`] — Fase 2.1E.1). La operación
    /// puede reintentarse y, en escrituras, el archivo anterior queda intacto.
    Io,
}

impl StoreError {
    /// Identificador estable (camelCase) para que la interfaz diferencie el
    /// tipo de fallo sin depender del texto del mensaje.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidId(_) => "invalidId",
            Self::ProfileNotFound(_) => "profileNotFound",
            Self::IdAlreadyExists(_) => "idAlreadyExists",
            Self::InvalidProfile(_) => "invalidProfile",
            Self::Corrupted(_) => "corrupted",
            Self::SchemaVersion { .. } => "incompatibleSchema",
            Self::TooLarge => "tooLarge",
            Self::Io => "storageUnavailable",
        }
    }
}

impl StoreError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::InvalidId(id) => UiText::new("profile.error.invalidId")
                .text("id", id.to_string())
                .int("limit", MAX_ID_LEN),
            Self::ProfileNotFound(id) => {
                UiText::new("profile.error.notFound").text("id", id.to_string())
            }
            Self::IdAlreadyExists(id) => {
                UiText::new("profile.error.idExists").text("id", id.to_string())
            }
            Self::InvalidProfile(issues) => {
                let first = issues.first().map_or_else(
                    || UiText::new("profile.error.invalid"),
                    |i| i.message.clone(),
                );
                UiText::new("profile.error.cannotSave").ui("first", first)
            }
            Self::Corrupted(id) => {
                UiText::new("profile.error.corrupted").text("id", id.to_string())
            }
            Self::SchemaVersion { found } => {
                UiText::new("profile.error.schemaVersion").int("found", *found)
            }
            Self::TooLarge => UiText::new("profile.error.tooLarge"),
            Self::Io => UiText::new("profile.error.storageUnavailable"),
        }
    }
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for StoreError {}

/// Sobre de almacenamiento de un perfil: los datos de gestión que rodean al
/// [`EngineProfile`] (esquema, fechas) sin duplicar el perfil.
///
/// Los campos desconocidos se rechazan al deserializar (`deny_unknown_fields`),
/// de modo que un archivo manipulado a mano se detecta como corrupto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredProfile {
    /// Versión del esquema con la que se escribió el archivo.
    pub schema_version: u32,
    /// Momento de creación (epoch en milisegundos).
    pub created_at_ms: u64,
    /// Momento de la última modificación (epoch en milisegundos).
    pub updated_at_ms: u64,
    /// Perfil en sí; aquí es solo una referencia (rutas al modelo y al exe),
    /// nunca los archivos que señala.
    pub profile: EngineProfile,
}

/// Lo que hay guardado: los perfiles que se pueden leer y, aparte, los que no,
/// cada uno con su identificador (el nombre del archivo) y el motivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan<R, E> {
    pub profiles: Vec<R>,
    pub unreadable: Vec<(String, E)>,
}

impl<R, E> Scan<R, E> {
    /// Todos, o el fallo del primero que no se pueda leer.
    pub(super) fn all(self) -> Result<Vec<R>, E> {
        match self.unreadable.into_iter().next() {
            Some((_, error)) => Err(error),
            None => Ok(self.profiles),
        }
    }
}

/// Almacén de perfiles sobre el sistema de archivos.
///
/// Construido con el directorio base que aporta el llamador (Rust); el store
/// lo crea si falta, solo al escribir. Es `Send + Sync`: todas sus
/// operaciones se serializan internamente, así que puede compartirse (p. ej.
/// `Arc<ProfileStore>` dentro del estado de Tauri) sin perder consistencia.
#[derive(Debug)]
pub struct ProfileStore {
    base_dir: PathBuf,
    /// Serializa todas las operaciones: evita que dos ciclos
    /// lectura-modificación-escritura o dos asignaciones de identificador se
    /// entrelazen y pierdan datos. Solo protege esta estructura; nunca se
    /// sostiene fuera de una operación.
    guard: Mutex<()>,
    /// Serializa las mutaciones con las de **otras instancias** de la
    /// aplicación (otro proceso con el mismo directorio base). Se adquiere
    /// siempre después de `guard`, nunca antes.
    cross_process_guard: Mutex<()>,
}

/// Carpeta de arranque de un perfil dentro de su almacén. `list` solo mira
/// archivos `.json` sueltos: no la ve.
pub(super) fn launch_dir(base_dir: &Path, id: &str) -> PathBuf {
    base_dir.join("launch").join(id)
}

/// Borra la carpeta de arranque de un perfil ya eliminado. Si no se puede,
/// quedan archivos sueltos sin perfil: no es motivo para fallar.
pub(super) fn remove_launch_dir(base_dir: &Path, id: &str) {
    if is_valid_id(id) {
        let _ = fs::remove_dir_all(launch_dir(base_dir, id));
    }
}

impl ProfileStore {
    /// Crea un almacén sobre `base_dir`. No toca el disco hasta la primera
    /// escritura, de modo que construirlo nunca falla ni crea carpetas vacías.
    pub fn new(base_dir: PathBuf) -> Self {
        Self {
            base_dir,
            guard: Mutex::new(()),
            cross_process_guard: Mutex::new(()),
        }
    }

    /// Carpeta con lo que ForJalAI guarda para arrancar un perfil (el mapa de
    /// expertos aprendido).
    pub fn launch_dir(&self, id: &str) -> PathBuf {
        launch_dir(&self.base_dir, id)
    }

    /// Crea un perfil nuevo. `draft.profile.id` se valida contra la política
    /// de identificadores y contra los existentes; si ya hay un perfil con ese
    /// identificador, falla con [`StoreError::IdAlreadyExists`] (no sobreescribe).
    pub fn create(&self, draft: &EngineProfile) -> Result<StoredProfile, StoreError> {
        let _lock = self.lock();
        self.check_draft(draft)?;
        let _file_guard = self.lock_cross_process()?;
        self.create_unlocked(draft)
    }

    /// Guarda un perfil: crea si el identificador está libre, actualiza si
    /// existe (conservando la fecha de creación original). Falla si el
    /// archivo existente está dañado: nunca se sobrescribe sin avisar.
    pub fn save(&self, draft: &EngineProfile) -> Result<StoredProfile, StoreError> {
        let _lock = self.lock();
        self.check_draft(draft)?;
        let _file_guard = self.lock_cross_process()?;
        match self.read_record(&draft.id) {
            Ok(existing) => {
                self.validate_existing_id(&existing, &draft.id)?;
                let now = now_ms();
                let record = StoredProfile {
                    schema_version: SCHEMA_VERSION,
                    created_at_ms: existing.created_at_ms,
                    updated_at_ms: now.max(existing.updated_at_ms),
                    profile: draft.clone(),
                };
                self.write_record(&record)?;
                Ok(record)
            }
            Err(StoreError::ProfileNotFound(_)) => self.create_unlocked(draft),
            Err(other) => Err(other),
        }
    }

    /// Recupera un perfil por identificador.
    pub fn get(&self, id: &str) -> Result<StoredProfile, StoreError> {
        let _lock = self.lock();
        self.read_record(id)
    }

    /// Lista todos los perfiles, ordenados por identificador.
    ///
    /// Un archivo dañado se propaga como error en lugar de ocultarse: es la
    /// lista de quien no puede equivocarse (desinstalar un motor o borrar un
    /// modelo). Para enseñarlos o usarlos, [`Self::scan`].
    /// `delete(id)` funciona también sobre archivos dañados para recuperarse.
    pub fn list(&self) -> Result<Vec<StoredProfile>, StoreError> {
        self.scan()?.all()
    }

    /// Los perfiles que se pueden leer, ordenados por identificador, y aparte
    /// los que no: uno dañado no esconde a los demás (decisión 141).
    pub fn scan(&self) -> Result<Scan<StoredProfile, StoreError>, StoreError> {
        let _lock = self.lock();
        let mut scan = Scan {
            profiles: Vec::new(),
            unreadable: Vec::new(),
        };
        for id in profile_ids(&self.base_dir).map_err(|_| StoreError::Io)? {
            match self.read_record(&id) {
                Ok(record) => scan.profiles.push(record),
                // Otra ventana de ForJalAI lo borró entre medias.
                Err(StoreError::ProfileNotFound(_)) => {}
                Err(error) => scan.unreadable.push((id, error)),
            }
        }
        Ok(scan)
    }

    /// Actualiza un perfil existente (el identificador no cambia: es la clave).
    /// Conserva la fecha de creación y refresca la de modificación.
    pub fn update(&self, draft: &EngineProfile) -> Result<StoredProfile, StoreError> {
        let _lock = self.lock();
        self.check_draft(draft)?;
        let _file_guard = self.lock_cross_process()?;
        let existing = self.read_record(&draft.id)?;
        self.validate_existing_id(&existing, &draft.id)?;
        let now = now_ms();
        let record = StoredProfile {
            schema_version: SCHEMA_VERSION,
            created_at_ms: existing.created_at_ms,
            updated_at_ms: now.max(existing.updated_at_ms),
            profile: draft.clone(),
        };
        self.write_record(&record)?;
        Ok(record)
    }

    /// Elimina un perfil propio. Funciona también con archivos dañados: opera
    /// sobre la ruta, no sobre el contenido, y solo toca `<id>.json` dentro del
    /// directorio autorizado. Devuelve el registro borrado si era legible.
    pub fn delete(&self, id: &str) -> Result<Option<StoredProfile>, StoreError> {
        let _lock = self.lock();
        let _file_guard = self.lock_cross_process()?;
        let path = self.file_path(id)?;
        // Se intenta leer primero solo para poder devolver el perfil; un fallo
        // de lectura no impide borrar (recuperación ante archivos corruptos).
        let removed = match self.read_record(id) {
            Ok(record) => Some(record),
            Err(StoreError::ProfileNotFound(_)) => {
                return Err(StoreError::ProfileNotFound(id.to_string()));
            }
            Err(_) => None,
        };
        if removed.is_none() && !path_exists(&path)? {
            return Err(StoreError::ProfileNotFound(id.to_string()));
        }
        match fs::remove_file(&path) {
            Ok(()) => {
                remove_launch_dir(&self.base_dir, id);
                Ok(removed)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Err(StoreError::ProfileNotFound(id.to_string()))
            }
            Err(_) => Err(StoreError::Io),
        }
    }

    /// Duplica un perfil: copia todos los parámetros bajo un identificador
    /// nuevo y libre (`<id>-copia`, `<id>-copia-2`, …) y un nombre nuevo
    /// (`«nombre» (copia)` o el indicado). El original queda intacto.
    pub fn duplicate(&self, id: &str, new_name: Option<&str>) -> Result<StoredProfile, StoreError> {
        let _lock = self.lock();
        let _file_guard = self.lock_cross_process()?;
        let source = self.read_record(id)?;
        self.validate_existing_id(&source, id)?;
        let new_id = self.next_duplicate_id(id)?;
        let name = match new_name {
            Some(n) if !n.trim().is_empty() => n.trim().to_string(),
            _ => format!("{} (copia)", source.profile.name),
        };
        let mut draft = source.profile.clone();
        draft.id = new_id;
        draft.name = name;
        self.check_draft(&draft)?;
        let now = now_ms();
        let record = StoredProfile {
            schema_version: SCHEMA_VERSION,
            created_at_ms: now,
            updated_at_ms: now,
            profile: draft,
        };
        self.write_record(&record)?;
        Ok(record)
    }

    // ------------------------------------------------------------------
    // Auxiliares (sin locks; se llaman siempre bajo `guard`)
    // ------------------------------------------------------------------

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        // El mutex solo serializa operaciones sin estado interior: si una
        // operación anterior se interrumpió (panic en un llamador), no hay
        // datos inconsistentes que recuperar; se continúa con el guard.
        self.guard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Adquiere el bloqueo de archivo que serializa mutaciones con las de
    /// otras instancias de la aplicación (otro proceso sobre el mismo base).
    /// Se llama siempre bajo `guard`, que ya excluye a los demás hilos propios.
    /// Si el bloqueo no se libera en [`LOCK_TIMEOUT`], la operación se rechaza
    /// con [`StoreError::Io`] («no disponible ahora»): nada se escribe a medias.
    /// (T1.7B-1: el bloqueo es reutilizable —[`xproc::ProcessLock`] es
    /// `pub(crate)`— para que el almacén de perfiles de Strata aplique la
    /// MISMA política entre procesos; el mapeo de cualquier fallo a
    /// [`StoreError::Io`] no cambia.)
    #[cfg(windows)]
    fn lock_cross_process(&self) -> Result<xproc::ProcessLock, StoreError> {
        let _guard = self
            .cross_process_guard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        xproc::ProcessLock::acquire(&self.base_dir).map_err(|_| StoreError::Io)
    }

    /// En Windows (plataforma objetivo) ver [`Self::lock_cross_process`]; en
    /// otras plataformas degenera a un no-op sin perder seguridad frente a
    /// hilos propios, que ya excluye `guard`.
    #[cfg(not(windows))]
    fn lock_cross_process(&self) -> Result<NoopLock, StoreError> {
        let _guard = self
            .cross_process_guard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Ok(NoopLock)
    }

    fn create_unlocked(&self, draft: &EngineProfile) -> Result<StoredProfile, StoreError> {
        let path = self.file_path(&draft.id)?;
        if path_exists(&path)? {
            return Err(StoreError::IdAlreadyExists(draft.id.clone()));
        }
        let now = now_ms();
        let record = StoredProfile {
            schema_version: SCHEMA_VERSION,
            created_at_ms: now,
            updated_at_ms: now,
            profile: draft.clone(),
        };
        self.write_record(&record)?;
        Ok(record)
    }

    /// Valida formato del identificador y contenido del perfil con la lógica
    /// existente ([`super::config::validate`]): un perfil con errores no se
    /// escribe nunca.
    fn check_draft(&self, draft: &EngineProfile) -> Result<(), StoreError> {
        validate_id(&draft.id)?;
        let report = config::validate(draft);
        let errors: Vec<ValidationIssue> = report
            .issues
            .into_iter()
            .filter(|issue| issue.severity == Severity::Error)
            .collect();
        if !errors.is_empty() {
            return Err(StoreError::InvalidProfile(errors));
        }
        Ok(())
    }

    /// Ruta de archivo del perfil. Doble guardia: el identificador pasa la
    /// política y el nombre resultante es exactamente `<id>.json`, de modo que
    /// la ruta nunca sale del directorio base.
    fn file_path(&self, id: &str) -> Result<PathBuf, StoreError> {
        validate_id(id)?;
        let name = format!("{id}.json");
        let path = self.base_dir.join(&name);
        if path.file_name().and_then(|n| n.to_str()) != Some(name.as_str()) {
            return Err(StoreError::InvalidId(id.to_string()));
        }
        Ok(path)
    }

    /// Ruta temporal única dentro del base para la escritura atómica.
    fn temp_path(&self, id: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        self.base_dir
            .join(format!(".{id}.{:x}.{seq:x}.tmp", std::process::id()))
    }

    /// Lee y valida el registro de un perfil: existe, tamaño razonable, JSON
    /// íntegro, esquema soportado, sin campos desconocidos, e identificador
    /// interior coherente con la clave de archivo (anti-mancha).
    fn read_record(&self, id: &str) -> Result<StoredProfile, StoreError> {
        let path = self.file_path(id)?;
        let mut file = match fs::File::open(&path) {
            Ok(file) => file,
            // «No existe» es ProfileNotFound; un archivo bloqueado por otro
            // proceso o un directorio ilegible es indisponibilidad temporal.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(StoreError::ProfileNotFound(id.to_string()));
            }
            Err(_) => return Err(StoreError::Io),
        };
        // Límite aplicado al leer (no solo al stat) para resistir un cambio de
        // tamaño entre comprobaciones.
        let mut buf = Vec::new();
        if (&mut file)
            .take(MAX_RECORD_BYTES + 1)
            .read_to_end(&mut buf)
            .is_err()
        {
            return Err(StoreError::Io);
        }
        if buf.len() as u64 > MAX_RECORD_BYTES {
            return Err(StoreError::TooLarge);
        }
        let Ok(record) = serde_json::from_slice::<StoredProfile>(&buf) else {
            return Err(StoreError::Corrupted(id.to_string()));
        };
        if record.schema_version != SCHEMA_VERSION {
            return Err(StoreError::SchemaVersion {
                found: record.schema_version,
            });
        }
        self.validate_existing_id(&record, id)?;
        Ok(record)
    }

    /// El perfil guardado debe tener el mismo identificador que su archivo:
    /// un archivo copiado o editado a mano se rechaza como corrupto.
    fn validate_existing_id(
        &self,
        record: &StoredProfile,
        expected_id: &str,
    ) -> Result<(), StoreError> {
        if record.profile.id != expected_id {
            return Err(StoreError::Corrupted(expected_id.to_string()));
        }
        Ok(())
    }

    /// Escritura atómica: temporal nuevo en el mismo directorio → datos +
    /// `sync_all` → `rename` sobre el destino. Cualquier fallo intermedio deja
    /// el archivo anterior intacto y limpia el temporal.
    fn write_record(&self, record: &StoredProfile) -> Result<(), StoreError> {
        let path = self.file_path(&record.profile.id)?;
        let bytes = serde_json::to_vec_pretty(record).map_err(|_| StoreError::Io)?;
        if bytes.len() as u64 > MAX_RECORD_BYTES {
            return Err(StoreError::TooLarge);
        }
        fs::create_dir_all(&self.base_dir).map_err(|_| StoreError::Io)?;
        let temp = self.temp_path(&record.profile.id);
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => file,
            Err(_) => return Err(StoreError::Io),
        };
        let result = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        if let Err(err) = result {
            let _ = fs::remove_file(&temp);
            // El destino puede seguir en uso: la escritura del temporal también
            // puede fallar por disco lleno. Ambos son «no disponible ahora».
            return Err(match err.kind() {
                std::io::ErrorKind::QuotaExceeded | std::io::ErrorKind::StorageFull => {
                    StoreError::TooLarge
                }
                _ => StoreError::Io,
            });
        }
        // En Windows esto sustituye el destino de forma atómica dentro del
        // mismo volumen; si el destino está en uso (otro proceso lo tiene
        // abierto), falla y lo anterior permanece intacto.
        if fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(StoreError::Io);
        }
        Ok(())
    }

    /// Identificador libre para una copia: `-copia`, `-copia-2`, … Recorta la
    /// base si hace falta para respetar la longitud máxima (ASCII puro, por la
    /// propia política de identificadores).
    fn next_duplicate_id(&self, source: &str) -> Result<String, StoreError> {
        for n in 1..=1000u32 {
            let suffix = if n == 1 {
                String::from("-copia")
            } else {
                format!("-copia-{n}")
            };
            let Some(budget) = MAX_ID_LEN.checked_sub(suffix.len()) else {
                break;
            };
            let mut base: String = source.chars().take(budget).collect();
            while base.ends_with(['-', '_']) {
                base.pop();
            }
            if base.is_empty() {
                break;
            }
            let candidate = format!("{base}{suffix}");
            if !is_valid_id(&candidate) {
                continue;
            }
            if !path_exists(&self.file_path(&candidate)?)? {
                return Ok(candidate);
            }
        }
        Err(StoreError::IdAlreadyExists(source.to_string()))
    }
}

// ----------------------------------------------------------------------
// Bloqueo de archivo entre procesos (Fase 2.1E.1)
// ----------------------------------------------------------------------

/// Contrapartida no-op del bloqueo de archivo en plataformas sin `LockFileEx`.
/// El proyecto apunta a Windows; aquí la serialización la garantiza `guard`.
#[cfg(not(windows))]
struct NoopLock;

/// Bloqueo exclusivo entre procesos sobre `<base>/.lock` con `LockFileEx`.
///
/// Propiedades verificadas en Windows:
/// - El bloqueo es **advisory**: lo cumplen los procesos que lo usan (todas
///   las instancias de esta app); un agente externo que escriba en el
///   directorio queda fuera de toda protección — el store es el único
///   propietario legítimo del directorio.
/// - El sistema operativo libera el bloqueo cuando el proceso dueño muere o
///   cierra el handle: una instancia colgada no bloquea a las demás de forma
///   permanente (además `acquire` impone [`LOCK_TIMEOUT`]).
///
/// T1.7B-1: `pub(crate)` — el almacén de perfiles de Strata
/// ([`super::strata_service`]) aplica la MISMA política de bloqueo entre
/// procesos sobre su propio directorio. Los fallos se devuelven como
/// `std::io::Error` (cada consumidor los mapea a su tipo de error: en el
/// store de Basalt, [`StoreError::Io`], sin cambiar el comportamiento).
#[cfg(windows)]
pub(crate) mod xproc {
    use std::fs;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::thread;
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{FALSE, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::{
        LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, UnlockFile,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;

    use super::{LOCK_FILE_NAME, LOCK_RETRY_INTERVAL, LOCK_TIMEOUT};

    /// Mantiene el bloqueo exclusivo hasta caer fuera de alcance.
    pub(crate) struct ProcessLock {
        file: fs::File,
    }

    impl ProcessLock {
        /// Crea el directorio si falta y toma el bloqueo exclusivo, reintentando
        /// hasta [`LOCK_TIMEOUT`]. Cualquier fallo responde `std::io::Error`.
        pub(crate) fn acquire(base_dir: &Path) -> std::io::Result<Self> {
            fs::create_dir_all(base_dir)?;
            let path = base_dir.join(LOCK_FILE_NAME);
            // Sin truncate: el archivo nunca se lee ni se escribe, solo se bloquea.
            let file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .open(&path)?;
            let handle = file.as_raw_handle() as HANDLE;
            // Offset 0 y sin evento: la llamada es sincronosa. Se pasa una
            // estructura real en lugar de `NULL` porque en algunas builds de
            // Windows `LockFileEx` referencia `lpOverlapped` incluso con
            // handle no superpuesto (acceso nulo verificado en máquina).
            let mut overlapped = unsafe { core::mem::zeroed::<OVERLAPPED>() };
            let deadline = Instant::now() + LOCK_TIMEOUT;
            loop {
                // Fail-immediately + reintento con límite: un bloqueo exclusivo
                // puro bloquearía el hilo IPC un tiempo incontrolable si otra
                // instancia escribiese muy despacio.
                // Se bloquea 1 byte (no «hasta el EOF» con longitud 0): sobre
                // un archivo vacío esa longitud no bloquea nada y dos instancias
                // creerían tener el paso franco (verificado en máquina).
                let ok = unsafe {
                    LockFileEx(
                        handle,
                        LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                        0,
                        1,
                        0,
                        &mut overlapped,
                    )
                };
                if ok != FALSE {
                    return Ok(Self { file });
                }
                if Instant::now() >= deadline {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "el bloqueo exclusivo no se liberó en el plazo",
                    ));
                }
                thread::sleep(LOCK_RETRY_INTERVAL);
            }
        }
    }

    impl Drop for ProcessLock {
        fn drop(&mut self) {
            let handle = self.file.as_raw_handle() as HANDLE;
            // Se ignora el fallo: si el handle va a cerrarse, el sistema
            // libera el bloqueo de todos modos. El rango debe coincidir con
            // el de `acquire` (offset 0, 1 byte).
            unsafe { UnlockFile(handle, 0, 0, 1, 0) };
        }
    }
}

// ----------------------------------------------------------------------
// Política de identificadores y utilidades libres
// ----------------------------------------------------------------------

/// Política de identificadores de perfil, pensada para que un id jamás pueda
/// escapar del directorio base ni convertirse en un archivo sorpresa en
/// Windows:
/// - 1..=64 bytes ASCII;
/// - empieza por letra o dígito;
/// - solo letras, dígitos, `-` y `_` (nada de `.`, `/`, `\`, `:`, espacios,
///   puntos suspensivos ni caracteres de control);
/// - termina en letra o dígito (Windows recorta puntos y espacios finales, lo
///   que permitiría colisiones y rutas «iguales» distintas);
/// - no coincide con un nombre reservado de Windows (`CON`, `NUL`, `COM1`…).
pub fn is_valid_id(id: &str) -> bool {
    if id.is_empty() || id.len() > MAX_ID_LEN {
        return false;
    }
    let bytes = id.as_bytes();
    let first = bytes[0];
    let last = bytes[bytes.len() - 1];
    if !(first.is_ascii_alphanumeric() && last.is_ascii_alphanumeric()) {
        return false;
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
    {
        return false;
    }
    let upper = id.to_uppercase();
    !WINDOWS_RESERVED.contains(&upper.as_str())
}

/// ¿Es un aparato y no un archivo? Windows los reserva también con extensión
/// («con.txt») y con superíndices en los puertos («COM¹»).
pub(crate) fn is_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem
        .to_uppercase()
        .replace('¹', "1")
        .replace('²', "2")
        .replace('³', "3");
    WINDOWS_RESERVED.contains(&stem.as_str()) || matches!(stem.as_str(), "CONIN$" | "CONOUT$")
}

/// Error claro de identificador inválido (no se deja pasar al sistema de archivos).
fn validate_id(id: &str) -> Result<(), StoreError> {
    if is_valid_id(id) {
        Ok(())
    } else {
        Err(StoreError::InvalidId(id.to_string()))
    }
}

/// `<id>` si el archivo es un `X.json` candidato de perfil, `None` si es un
/// temporal o un archivo ajeno al store.
fn profile_file_stem(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(".json")?;
    if stem.is_empty() {
        return None;
    }
    Some(stem)
}

/// Identificadores de los perfiles de una carpeta, en orden. Solo cuentan los
/// archivos «<id>.json»: los temporales y los ajenos se ignoran.
pub(super) fn profile_ids(base_dir: &Path) -> std::io::Result<Vec<String>> {
    let entries = match fs::read_dir(base_dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut ids = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if let Some(id) = profile_file_stem(&path).filter(|stem| is_valid_id(stem)) {
            ids.push(id.to_string());
        }
    }
    ids.sort();
    Ok(ids)
}

/// ¿Existe la ruta? `NotFound` responde «no»; cualquier otro error del sistema
/// es una indisponibilidad, no un «no existe» (impide borrar/sobrescribir a
/// ciegas si el directorio es ilegible).
fn path_exists(path: &Path) -> Result<bool, StoreError> {
    match path.try_exists() {
        Ok(true) => Ok(true),
        Ok(false) => Ok(false),
        Err(_) => Err(StoreError::Io),
    }
}

/// Epoch en milisegundos; si el reloj del sistema está mal ajustado, 0.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("profile.error.invalid", &[]),
    UiCode::new(
        "profile.error.invalidId",
        &[("id", ParamKind::Text), ("limit", ParamKind::Int)],
    ),
    UiCode::new("profile.error.notFound", &[("id", ParamKind::Text)]),
    UiCode::new("profile.error.idExists", &[("id", ParamKind::Text)]),
    UiCode::new("profile.error.cannotSave", &[("first", ParamKind::UiText)]),
    UiCode::new("profile.error.corrupted", &[("id", ParamKind::Text)]),
    UiCode::new("profile.error.schemaVersion", &[("found", ParamKind::Int)]),
    UiCode::new("profile.error.tooLarge", &[]),
    UiCode::new("profile.error.storageUnavailable", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::super::config::{ExpertCache, GpuMode, GpuSelection, KvCache};

    /// Directorio temporal aislado por prueba, único por proceso y contador,
    /// que se elimina al terminar (aunque la prueba falle).
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("lawa-store-{tag}-{:x}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        fn store(&self) -> ProfileStore {
            ProfileStore::new(self.path.join("perfiles"))
        }

        fn profile_path(&self, id: &str) -> PathBuf {
            self.path.join("perfiles").join(format!("{id}.json"))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    /// Perfil base válido (mismo patrón que los tests de `config`).
    fn draft(id: &str) -> EngineProfile {
        EngineProfile {
            id: id.into(),
            name: format!("Perfil {id}"),
            exe_path: "C:\\Basalt\\bin\\basalt.exe".into(),
            python_path: Some("C:\\Basalt\\.venv\\Scripts\\python.exe".into()),
            model_path: "D:\\modelos\\qwen.basalt".into(),
            port: 8123,
            max_context: 131_072,
            gpu: GpuSelection::Cards { cards: vec![0, 1] },
            gpu_mode: Some(GpuMode::Split),
            gpu_share: vec![],
            peer_reserve_mib: 600,
            kv: KvCache::Int8,
            kv_resident: 32_768,
            expert_cache: ExpertCache::Auto,
            vram_reserve_mib: 700,
            ram_reserve_mib: 8192,
            resident_experts: true,
            parallel: 1,
            slot_full_context: false,
            ple_io: None,
            tuning: Default::default(),
        }
    }

    // 1. Crear y recuperar un perfil.
    #[test]
    fn crea_y_recupera_un_perfil() {
        let tmp = TempDir::new("crear");
        let store = tmp.store();
        let created = store.create(&draft("perf-1")).expect("crear");
        assert_eq!(created.profile.id, "perf-1");
        assert_eq!(created.schema_version, SCHEMA_VERSION);
        assert!(created.created_at_ms > 0);
        assert!(created.updated_at_ms >= created.created_at_ms);
        let got = store.get("perf-1").expect("recuperar");
        assert_eq!(got, created);
        // El archivo usa el identificador, no el nombre visible.
        assert!(tmp.profile_path("perf-1").is_file());
    }

    // 2. Persistencia tras reabrir el almacenamiento.
    #[test]
    fn persiste_tras_reabrir_el_almacen() {
        let tmp = TempDir::new("reabrir");
        let created = tmp.store().create(&draft("perf-1")).expect("crear");
        drop(tmp.store());
        let reopened = tmp.store();
        let got = reopened.get("perf-1").expect("recuperar tras reabrir");
        assert_eq!(got, created);
    }

    // 3. Listado ordenado y vacío inicial.
    #[test]
    fn lista_los_perfiles_por_identificador() {
        let tmp = TempDir::new("listar");
        let store = tmp.store();
        assert!(store.list().expect("listar vacío").is_empty());
        for id in ["zeta", "alfa", "m-mio"] {
            store.create(&draft(id)).expect("crear");
        }
        // Un temporal de escritura no debe aparecer en el listado.
        fs::write(tmp.path.join("perfiles").join(".alfa.deadbeef.0.tmp"), "x").unwrap();
        let ids: Vec<String> = store
            .list()
            .expect("listar")
            .into_iter()
            .map(|r| r.profile.id)
            .collect();
        assert_eq!(ids, ["alfa", "m-mio", "zeta"]);
    }

    // 4. Actualización: cambia el perfil, conserva la creación.
    #[test]
    fn actualiza_conservando_la_fecha_de_creacion() {
        let tmp = TempDir::new("actualizar");
        let store = tmp.store();
        let created = store.create(&draft("perf-1")).expect("crear");
        let mut changed = created.profile.clone();
        changed.port = 9000;
        changed.name = "Renombrado con espacios".into();
        let updated = store.update(&changed).expect("actualizar");
        assert_eq!(updated.profile.port, 9000);
        assert_eq!(updated.profile.name, "Renombrado con espacios");
        assert_eq!(updated.created_at_ms, created.created_at_ms);
        assert!(updated.updated_at_ms >= created.updated_at_ms);
        assert_eq!(store.get("perf-1").expect("recuperar").profile.port, 9000);
    }

    #[test]
    fn guardar_es_upsert() {
        let tmp = TempDir::new("upsert");
        let store = tmp.store();
        let first = store.save(&draft("perf-1")).expect("guardar nuevo");
        let mut changed = first.profile.clone();
        changed.max_context = 8192;
        let second = store.save(&changed).expect("guardar existente");
        assert_eq!(second.created_at_ms, first.created_at_ms);
        assert_eq!(second.profile.max_context, 8192);
        assert_eq!(store.list().expect("listar").len(), 1);
    }

    // 5. Eliminación.
    #[test]
    fn elimina_un_perfil_y_no_reaparece() {
        let tmp = TempDir::new("eliminar");
        let store = tmp.store();
        let created = store.create(&draft("perf-1")).expect("crear");
        let removed = store.delete("perf-1").expect("borrar").expect("legible");
        assert_eq!(removed, created);
        assert!(!tmp.profile_path("perf-1").exists());
        assert_eq!(
            store.delete("perf-1"),
            Err(StoreError::ProfileNotFound("perf-1".into()))
        );
        assert!(store.list().expect("listar").is_empty());
    }

    // 6. Duplicación.
    #[test]
    fn duplica_con_identificador_y_nombre_nuevos() {
        let tmp = TempDir::new("duplicar");
        let store = tmp.store();
        let source = store.create(&draft("perf-1")).expect("crear");
        let copy = store.duplicate("perf-1", None).expect("duplicar");
        assert_eq!(copy.profile.id, "perf-1-copia");
        assert_eq!(copy.profile.name, "Perfil perf-1 (copia)");
        let mut same = copy.profile.clone();
        same.id = source.profile.id.clone();
        same.name = source.profile.name.clone();
        assert_eq!(
            same, source.profile,
            "la copia debe conservar los parámetros"
        );
        // Segunda copia: otro identificador libre.
        let copy2 = store
            .duplicate("perf-1", Some("Mi copia").into())
            .expect("duplicar otra vez");
        assert_eq!(copy2.profile.id, "perf-1-copia-2");
        assert_eq!(copy2.profile.name, "Mi copia");
        // El original intacto y los tres accesibles.
        assert_eq!(
            store.get("perf-1").expect("original").created_at_ms,
            source.created_at_ms
        );
        assert_eq!(store.list().expect("listar").len(), 3);
    }

    #[test]
    fn duplicar_recura_la_base_si_hace_falta() {
        let tmp = TempDir::new("duplicar-largo");
        let store = tmp.store();
        let long_id = "a".repeat(64);
        store.create(&draft(&long_id)).expect("crear");
        let copy = store.duplicate(&long_id, None).expect("duplicar id largo");
        assert!(copy.profile.id.len() <= 64);
        assert!(is_valid_id(&copy.profile.id));
        assert!(copy.profile.id.ends_with("-copia"));
        assert!(!copy.profile.id.ends_with('-'));
    }

    // 7. Identificadores duplicados.
    #[test]
    fn segundo_perfil_con_el_mismo_id_se_rechaza() {
        let tmp = TempDir::new("colision");
        let store = tmp.store();
        store.create(&draft("perf-1")).expect("crear");
        assert_eq!(
            store.create(&draft("perf-1")),
            Err(StoreError::IdAlreadyExists("perf-1".into()))
        );
        // Y no se ha tocado el original.
        assert_eq!(
            store.get("perf-1").expect("original intacto").profile.name,
            "Perfil perf-1"
        );
    }

    // 8. Perfil inválido (lógica de validación existente), no se escribe.
    #[test]
    fn perfil_invalido_no_se_guarda() {
        let tmp = TempDir::new("invalido");
        let store = tmp.store();
        let mut broken = draft("bad-1");
        // El puerto por debajo de 1024 es ERROR en la validación (línea de
        // comandos del motor). T1.6: la reserva de VRAM por debajo del suelo
        // ya NO es error — Basalt 0.7.x la ELEVAA al suelo al arrancar y lo
        // dice en su registro (`docs/running.md` §Memory floors)—, así que
        // el valor que invalida el perfil debe ser uno que el motor rechace.
        broken.port = 80;
        let err = store.create(&broken).expect_err("debe rechazarse");
        assert!(matches!(err, StoreError::InvalidProfile(_)));
        assert_eq!(err.code(), "invalidProfile");
        assert!(!tmp.profile_path("bad-1").exists());
        // `save` (upsert) y `update` aplican la misma validación.
        assert_eq!(
            store
                .save(&broken)
                .expect_err("save también rechaza")
                .code(),
            "invalidProfile"
        );
        assert_eq!(
            store
                .update(&broken)
                .expect_err("update también rechaza")
                .code(),
            "invalidProfile"
        );
    }

    /// Decisión 141: uno dañado se salta y se dice cuál es; los demás siguen.
    #[test]
    fn un_archivo_danado_no_esconde_a_los_demas() {
        let tmp = TempDir::new("salta-danado");
        let store = tmp.store();
        for id in ["perf-3", "perf-1"] {
            store.create(&draft(id)).expect("crear");
        }
        fs::write(tmp.profile_path("perf-2"), b"{ a medias").unwrap();
        let other = fs::read_to_string(tmp.profile_path("perf-1"))
            .unwrap()
            .replace("\"schemaVersion\": 1", "\"schemaVersion\": 99");
        fs::write(tmp.profile_path("perf-0"), other).unwrap();
        // Lo que no es un perfil no cuenta.
        fs::write(tmp.path.join("perfiles").join("perf 4 (copia).json"), b"{").unwrap();

        let scan = store.scan().expect("la carpeta se lee");
        let ids: Vec<&str> = scan
            .profiles
            .iter()
            .map(|p| p.profile.id.as_str())
            .collect();
        assert_eq!(ids, ["perf-1", "perf-3"]);
        assert_eq!(
            scan.unreadable,
            [
                (
                    "perf-0".to_string(),
                    StoreError::SchemaVersion { found: 99 }
                ),
                ("perf-2".to_string(), StoreError::Corrupted("perf-2".into())),
            ]
        );
        // Quien va a borrar algo pide todos o ninguno.
        assert_eq!(store.list(), Err(StoreError::SchemaVersion { found: 99 }));
    }

    /// Un archivo que tiene cogido otro programa no está dañado: se dice con
    /// otro código, y sus vecinos se leen igual.
    #[cfg(windows)]
    #[test]
    fn un_archivo_ocupado_no_pasa_por_danado() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = TempDir::new("salta-ocupado");
        let store = tmp.store();
        for id in ["perf-1", "perf-2"] {
            store.create(&draft(id)).expect("crear");
        }
        let busy = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(tmp.profile_path("perf-1"))
            .expect("ocuparlo");
        let scan = store.scan().expect("la carpeta se lee");
        assert_eq!(scan.profiles.len(), 1);
        assert_eq!(scan.unreadable, [("perf-1".to_string(), StoreError::Io)]);
        drop(busy);
        assert_eq!(store.scan().expect("ya libre").profiles.len(), 2);
    }

    // 9. JSON corrupto: se detecta, no se sobrescribe ni se borra.
    #[test]
    fn archivo_corrupto_se_detecta_y_no_se_toca() {
        let tmp = TempDir::new("corrupto");
        let store = tmp.store();
        fs::create_dir_all(tmp.path.join("perfiles")).unwrap();
        let damaged = b"{ this no es json ";
        fs::write(tmp.profile_path("perf-1"), damaged).unwrap();
        assert_eq!(
            store.get("perf-1"),
            Err(StoreError::Corrupted("perf-1".into()))
        );
        assert_eq!(
            store
                .list()
                .expect_err("el listado informa del daño")
                .code(),
            "corrupted"
        );
        // Ninguna operación normal sobrescribe el archivo dañado...
        assert_eq!(
            store
                .save(&draft("perf-1"))
                .expect_err("no sobrescribe en silencio")
                .code(),
            "corrupted"
        );
        assert_eq!(
            store
                .update(&draft("perf-1"))
                .expect_err("no actualiza sobre daño")
                .code(),
            "corrupted"
        );
        // ...y el contenido sigue intacto.
        assert_eq!(fs::read(tmp.profile_path("perf-1")).unwrap(), damaged);
        // La recuperación explícita es borrar y volver a crear.
        assert!(store.delete("perf-1").expect("borrar dañado").is_none());
        store.create(&draft("perf-1")).expect("crear tras limpiar");
        assert_eq!(store.get("perf-1").expect("recuperar").profile.id, "perf-1");
    }

    #[test]
    fn campos_desconocidos_o_id_incoherente_se_ven_como_dano() {
        let tmp = TempDir::new("dano-estructural");
        let store = tmp.store();
        let record = store.create(&draft("perf-1")).expect("crear");
        let mut value = serde_json::to_value(&record).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("inventado".into(), serde_json::json!(1));
        fs::write(
            tmp.profile_path("perf-1"),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
        assert_eq!(store.get("perf-1").unwrap_err().code(), "corrupted");
        // Archivo con el perfil de otro: la clave del archivo manda y la
        // incoherencia es daño.
        let mut ajeno = serde_json::to_value(&record).unwrap();
        ajeno
            .as_object_mut()
            .unwrap()
            .get_mut("profile")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("id".into(), serde_json::json!("otro"));
        fs::write(
            tmp.profile_path("perf-2"),
            serde_json::to_vec(&ajeno).unwrap(),
        )
        .unwrap();
        assert_eq!(store.get("perf-2").unwrap_err().code(), "corrupted");
    }

    // 10. Versión de esquema incompatible.
    #[test]
    fn version_de_esquema_incompatible_se_rechaza() {
        let tmp = TempDir::new("esquema");
        let store = tmp.store();
        let mut record =
            serde_json::to_value(&store.create(&draft("perf-1")).expect("crear")).unwrap();
        for version in [0u32, 2, 999] {
            record
                .as_object_mut()
                .unwrap()
                .insert("schemaVersion".into(), serde_json::json!(version));
            fs::write(
                tmp.profile_path("perf-1"),
                serde_json::to_vec(&record).unwrap(),
            )
            .unwrap();
            assert_eq!(
                store.get("perf-1"),
                Err(StoreError::SchemaVersion { found: version }),
                "versión {version} debe rechazarse"
            );
        }
        assert_eq!(
            store.get("perf-1").unwrap_err().code(),
            "incompatibleSchema"
        );
    }

    // 11. Identificadores maliciosos y escape de directorios.
    #[test]
    fn identificadores_maliciosos_se_rechazan_sin_tocar_el_disco() {
        let tmp = TempDir::new("malicioso");
        let store = tmp.store();
        fs::create_dir_all(tmp.path.join("perfiles")).unwrap();
        let larguisimo = "x".repeat(65);
        let malicious = [
            "..",
            ".",
            "../evil",
            "..\\evil",
            "a/../../evil",
            "C:\\Windows\\evil",
            "\\\\servidor\\share\\x",
            ".hidden",
            "punto.",
            "espacio ",
            " con espacio",
            "con/slash",
            "con\\backslash",
            "con:dospuntos",
            "CON",
            "con",
            "Prn",
            "aux",
            "NUL",
            "com1",
            "LPT9",
            "a b",
            "a\"b",
            "a\nb",
            "ñame",
            "диск",
            larguisimo.as_str(),
            "",
        ];
        for id in malicious {
            assert!(!is_valid_id(id), "la política debe rechazar {id:?}");
            // Ninguna operación llega al sistema de archivos con ellos.
            assert_eq!(
                store.get(id),
                Err(StoreError::InvalidId(id.into())),
                "get({id:?})"
            );
            assert_eq!(
                store.delete(id),
                Err(StoreError::InvalidId(id.into())),
                "delete({id:?})"
            );
            let bad = draft(id);
            assert_eq!(
                store.create(&bad).expect_err("create debe rechazar"),
                StoreError::InvalidId(id.into()),
                "create({id:?})"
            );
            assert_eq!(
                store.save(&bad).unwrap_err(),
                StoreError::InvalidId(id.into())
            );
            assert_eq!(
                store.update(&bad).unwrap_err(),
                StoreError::InvalidId(id.into())
            );
        }
        // Y no se ha escrito nada dentro ni fuera del directorio autorizado.
        assert_eq!(store.list().expect("listado"), Vec::new());
        assert!(!tmp.path().join("evil.json").exists());
        assert!(!tmp.path().join("perfiles").join("evil.json").exists());
    }

    // 12. Rutas base con espacios y caracteres Unicode.
    #[test]
    fn rutas_base_con_espacios_y_unicode() {
        let tmp = TempDir::new("unicode");
        let base = tmp.path().join("Mis Perfiles").join("Ñoño 日本語 é");
        let store = ProfileStore::new(base.clone());
        let created = store
            .create(&draft("perf-1"))
            .expect("crear en ruta unicode");
        assert!(base.join("perf-1.json").is_file());
        assert_eq!(store.get("perf-1").expect("recuperar"), created);
        let copy = store.duplicate("perf-1", None).expect("duplicar");
        assert_eq!(store.list().expect("listar").len(), 2);
        store.delete(&copy.profile.id).expect("borrar copia");
        assert_eq!(store.list().expect("listar tras borrar").len(), 1);
    }

    // 13. Fallos de escritura e infraestructura.
    #[test]
    fn escritura_bajo_una_ruta_imposible_falla_sin_dejar_rastro() {
        let tmp = TempDir::new("sin-escritura");
        // El «directorio base» cuelga de un archivo: crear dentro es imposible.
        let bloqueante = tmp.path().join("soy-un-archivo");
        fs::write(&bloqueante, b"no soy un directorio").unwrap();
        let store = ProfileStore::new(bloqueante.join("perfiles"));
        assert_eq!(
            store.create(&draft("perf-1")).unwrap_err().code(),
            "storageUnavailable"
        );
        assert!(!bloqueante.join("perfiles").exists());
    }

    #[test]
    fn archivo_demasiado_grande_se_rechaza_al_leer() {
        let tmp = TempDir::new("grande");
        let store = tmp.store();
        fs::create_dir_all(tmp.path.join("perfiles")).unwrap();
        fs::write(
            tmp.profile_path("perf-1"),
            vec![b'x'; (MAX_RECORD_BYTES + 1) as usize],
        )
        .unwrap();
        assert_eq!(store.get("perf-1").unwrap_err(), StoreError::TooLarge);
        assert_eq!(store.get("perf-1").unwrap_err().code(), "tooLarge");
        // Vaciar y recrear sigue siendo posible.
        assert!(store.delete("perf-1").expect("borrar").is_none());
        store.create(&draft("perf-1")).expect("recrear");
    }

    // 14. Ante un fallo de guardado, el archivo anterior se conserva.
    // Inyección específica de Windows (plataforma objetivo del proyecto): un
    // destino de solo lectura hace fallar el `fs::rename` de sustitución.
    // Nota: mantener el archivo abierto con `File::open` no vale porque la
    // librería estándar abre los archivos en Windows con `FILE_SHARE_DELETE`
    // y el rename tendría éxito.
    #[cfg(windows)]
    #[test]
    fn fallo_de_guardado_conserva_el_archivo_anterior() {
        /// Poner/quitar el atributo solo-lectura con la utilidad `attrib` de
        /// Windows (la API estable de `std` no permite tocarlo).
        fn set_readonly(path: &Path, on: bool) {
            let flag = if on { "+R" } else { "-R" };
            let salida = std::process::Command::new("cmd")
                .args(["/C", "attrib", flag])
                .arg(path)
                .status()
                .expect("ejecutar attrib");
            assert!(salida.success(), "attrib {flag} falló");
        }

        let tmp = TempDir::new("conservar");
        let store = tmp.store();
        let created = store.create(&draft("perf-1")).expect("crear");
        let path = tmp.profile_path("perf-1");
        set_readonly(&path, true);
        let mut changed = created.profile.clone();
        changed.port = 9999;
        assert_eq!(
            store.update(&changed).unwrap_err().code(),
            "storageUnavailable",
            "el rename sobre un destino de solo lectura debe fallar"
        );
        // El perfil sigue siendo el anterior, íntegro.
        assert_eq!(store.get("perf-1").expect("anterior intacto"), created);
        // No han quedado temporales huérfanos.
        let leftovers: Vec<_> = fs::read_dir(tmp.path().join("perfiles"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temporales huérfanos: {leftovers:?}");
        // Restaurado el permiso, el reintento tiene éxito.
        set_readonly(&path, false);
        let updated = store.update(&changed).expect("reintentar");
        assert_eq!(updated.profile.port, 9999);
    }

    // 15. Operaciones concurrentes sobre un mismo store compartido.
    #[test]
    fn operaciones_concurrentes_no_pierden_datos() {
        let tmp = TempDir::new("concurrente");
        let store = Arc::new(tmp.store());

        // Creaciones de identificadores distintos: todas se persisten.
        let handles: Vec<_> = (0..8u32)
            .map(|i| {
                let store = Arc::clone(&store);
                std::thread::spawn(move || store.create(&draft(&format!("hilo-{i}"))).is_ok())
            })
            .collect();
        assert_eq!(
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(|ok| *ok)
                .count(),
            8
        );

        // Creaciones del mismo identificador: solo una gana (colisión gestionada).
        let handles: Vec<_> = (0..8u32)
            .map(|_| {
                let store = Arc::clone(&store);
                std::thread::spawn(move || store.create(&draft("mismo")).is_ok())
            })
            .collect();
        assert_eq!(
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(|ok| *ok)
                .count(),
            1
        );

        // Actualizaciones y lecturas simultáneas: todo lo leído es coherente
        // (puerto viejo o nuevo, nunca JSON roto) y nada se pierde.
        let handles: Vec<_> = (0..4u32)
            .map(|i| {
                let store = Arc::clone(&store);
                std::thread::spawn(move || {
                    for _ in 0..25 {
                        let mut p = store.get("hilo-0").expect("hilo-0 existe");
                        p.profile.port = if i % 2 == 0 { 8123 } else { 9999 };
                        // Otro pude actualizar en paralelo: el store responde
                        // y nunca corrompe; simplemente reaplicamos.
                        let _ = store.update(&p.profile);
                    }
                })
            })
            .chain((0..4u32).map(|_| {
                let store = Arc::clone(&store);
                std::thread::spawn(move || {
                    for _ in 0..25 {
                        let got = store
                            .get("hilo-0")
                            .expect("nunca corrupto durante la concurrencia");
                        assert!(
                            matches!(got.profile.port, 8123 | 9999),
                            "lectura incoherente: {}",
                            got.profile.port
                        );
                        let _ = store.list().expect("listado siempre legible");
                    }
                })
            }))
            .collect();
        for handle in handles {
            handle.join().expect("sin panics");
        }
        // Estado final: 9 perfiles íntegros.
        let all = store.list().expect("listado final");
        assert_eq!(all.len(), 9);
        assert!(
            all.iter()
                .all(|r| r.profile.id == r.profile.id.as_str().to_lowercase())
        );
    }

    // Política de identificadores y utilidades.
    #[test]
    fn politica_de_identificadores_acepta_formas_seguras() {
        for id in ["perf-1", "A_9", "a", "1", "com11", "lpt0", "nul1", "a-b_c9"] {
            assert!(is_valid_id(id), "{id:?} debería ser válido");
        }
    }

    #[test]
    fn un_archivo_vacio_es_dano_no_perfil() {
        let tmp = TempDir::new("vacio");
        let store = tmp.store();
        fs::create_dir_all(tmp.path.join("perfiles")).unwrap();
        fs::write(tmp.profile_path("perf-1"), "").unwrap();
        assert_eq!(store.get("perf-1").unwrap_err().code(), "corrupted");
    }

    // 16. Bloqueo entre instancias de la aplicación (Fase 2.1E.1).
    /// Toma el bloqueo exclusivo de `<base>/.lock` como lo haría otra
    /// instancia; el handle devuelto lo mantiene hasta caer.
    #[cfg(windows)]
    fn hold_external_lock(dir: &Path) -> fs::File {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::FALSE;
        use windows_sys::Win32::Storage::FileSystem::{
            LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
        };
        use windows_sys::Win32::System::IO::OVERLAPPED;

        fs::create_dir_all(dir).unwrap();
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(dir.join(LOCK_FILE_NAME))
            .expect("abrir el archivo de bloqueo");
        let mut overlapped = unsafe { core::mem::zeroed::<OVERLAPPED>() };
        let ok = unsafe {
            LockFileEx(
                file.as_raw_handle() as _,
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                0,
                1,
                0,
                &mut overlapped,
            )
        };
        assert_ne!(ok, FALSE, "debe poder tomar el bloqueo de prueba");
        file
    }

    #[cfg(windows)]
    #[test]
    fn bloqueo_de_otra_instancia_impide_escribir_sin_impedir_leer() {
        let tmp = TempDir::new("bloqueo");
        let store = tmp.store();
        let created = store.create(&draft("perf-1")).expect("crear");
        let lock = hold_external_lock(&tmp.path().join("perfiles"));

        // Las mutaciones se rechazan con el código estable de indisponibilidad…
        let update = {
            let mut changed = created.profile.clone();
            changed.port = 9000;
            store.update(&changed)
        };
        for outcome in [
            update.map(|_| ()),
            store.delete("perf-1").map(|_| ()),
            store.duplicate("perf-1", None).map(|_| ()),
        ] {
            let err = outcome.expect_err("con bloqueo ajeno debe fallar");
            assert_eq!(err.code(), "storageUnavailable");
        }
        // …y nada se escribió ni se tocó.
        assert_eq!(store.get("perf-1").expect("lecturas siguen"), created);
        assert_eq!(store.list().expect("listado sigue").len(), 1);

        // Liberado el bloqueo ajeno, las mutaciones continúan.
        drop(lock);
        let mut changed = created.profile.clone();
        changed.port = 9000;
        let updated = store.update(&changed).expect("reintentar sin bloqueo");
        assert_eq!(updated.profile.port, 9000);
    }

    #[cfg(windows)]
    #[test]
    fn dos_stores_del_mismo_directorio_alternan_escrituras() {
        // Dos `ProfileStore` sobre el mismo base simulan dos instancias: cada
        // uno tiene su `Mutex` de proceso, así que solo el bloqueo de archivo
        // puede serializarlos.
        let tmp = TempDir::new("dos-instancias");
        let dir = tmp.path().join("perfiles");
        let store_a = ProfileStore::new(dir.clone());
        let store_b = ProfileStore::new(dir);
        store_a.create(&draft("uno")).expect("crear en A");
        store_b.create(&draft("dos")).expect("crear en B");
        let mut uno = store_b.get("uno").expect("B lee lo de A").profile;
        uno.max_context = 16_384;
        store_b.update(&uno).expect("B actualiza lo de A");
        assert_eq!(
            store_a
                .get("uno")
                .expect("A ve lo de B")
                .profile
                .max_context,
            16_384
        );
        store_a.delete("dos").expect("A borra lo de B");
        assert_eq!(store_b.list().expect("listado coherente").len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn el_archivo_de_bloqueo_no_es_un_perfil() {
        let tmp = TempDir::new("lock-listado");
        let store = tmp.store();
        store
            .create(&draft("perf-1"))
            .expect("crear (adquiere el bloqueo)");
        let lock_path = tmp.path().join("perfiles").join(LOCK_FILE_NAME);
        assert!(lock_path.is_file(), "la mutación debió crear el bloqueo");
        // El listado ignora el bloqueo: solo cuenta perfiles.
        assert_eq!(store.list().expect("listar").len(), 1);
        // Borrar un perfil sigue funcionando con el bloqueo presente en el dir.
        store.delete("perf-1").expect("borrar");
        assert!(store.list().expect("listar tras borrar").is_empty());
    }
}
