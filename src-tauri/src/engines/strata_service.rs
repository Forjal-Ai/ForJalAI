//! Strata (T1.7B-1): perfil propio y su almacén propio.
//!
//! # Qué es
//!
//! [`StrataProfile`] es el tipo de perfil de Strata: los datos que el arranque
//! documentado necesita (raíz de la instalación de Strata de la app, run
//! config escrita por la descarga, familia/modelo del catálogo documentado,
//! contexto y puerto). [`StrataProfileStore`] lo persiste con la MISMA
//! política que [`super::store::ProfileStore`] de Basalt —un archivo JSON por
//! perfil (`<base>/<id>.json`), sobre de `schemaVersion`/fechas, escritura
//! atómica, bloqueo entre procesos, `create` que NUNCA sobrescribe
//! ([`StrataStoreError::IdAlreadyExists`])— pero en su propio directorio
//! (`strata-profiles/`): cero impacto en los perfiles de Basalt y SIN
//! migraciones (un esquema desconocido se rechaza, nunca se interpreta).
//!
//! # Por qué un tipo propio (y no extender `EngineProfile`)
//!
//! [`super::config::EngineProfile`] es 1:1 con los flags verificados de
//! Basalt y deserializa con `deny_unknown_fields`: los campos de Strata son
//! otros (`installRoot`/`runConfig`/`family`/`model` frente a `exe`/ruta de
//! modelo/`.basalt`), y cualquier unión (enum etiquetado o campos opcionales)
//! cambiaría el JSON de los perfiles de Basalt —prohibido— o toleraría campos
//! ajenos. Decisión declarada en docs/ARCHITECTURE.md (decisión 73).
//!
//! # Fuentes (verificadas de solo lectura el 2026-12-12)
//!
//! - Arranque documentado de Strata (decisión 73 de docs/ARCHITECTURE.md):
//!   run config + host loopback + puerto (`strata.py serve`).
//! - `docs/TERMINAL_LAUNCH.md` (release v0.2.29, bundle instalado): rango de
//!   contexto documentado 8K–512K (pantalla Context); puerto 1–65535.
//! - `strata_control/discovery.py`: la descarga escribe sus run configs
//!   (`strata-<tag>.json`) en el lugar principal del descubrimiento.
//!
//! Este módulo NO lanza procesos ni toca la red: es tipo + persistencia. El
//! arranque que lo consume llega en la fase B2 (decisión 73).

use std::fs;
use std::io::Read;
use std::io::Write;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::State;

use super::config::{Severity, ValidationIssue};
use super::http::MIN_PORT;
use super::store;
use super::tuning::{self, Tuning, strain::Strain};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Versión del esquema de almacenamiento de perfiles de Strata. Un archivo
/// con otra versión se rechaza: SIN migraciones (decisión 73).
pub const SCHEMA_VERSION: u32 = 1;

/// Rango de contexto documentado (TERMINAL_LAUNCH.md, release v0.2.29:
/// pantalla Context «8K to 512K»). Fuera de él el perfil no se crea.
pub const CONTEXT_MIN_TOKENS: u32 = 8_192;
pub const CONTEXT_MAX_TOKENS: u32 = 524_288;

/// Longitud máxima del nombre visible de un perfil.
pub const MAX_NAME_LEN: usize = 128;

/// Longitud máxima de familia/modelo (selectores del catálogo documentado).
pub const MAX_SELECTOR_LEN: usize = 64;

/// Tamaño máximo que se lee de un archivo de perfil (1 MiB; mismo criterio
/// que el store de Basalt).
const MAX_RECORD_BYTES: u64 = 1024 * 1024;

/// Contador de temporales por proceso (mismo patrón que el store de Basalt).
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Perfil de Strata: los datos que el arranque documentado necesita.
///
/// `deny_unknown_fields` + camelCase (mismo contrato que los perfiles de
/// Basalt): un archivo manipulado a mano se detecta como corrupto, nunca se
/// interpreta con campos ajenos.
///
/// T1.7B-1: los campos los consume el arranque de la fase B2 (decisión 73);
/// en esta fase el tipo y su almacén existen con sus pruebas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(dead_code)]
pub struct StrataProfile {
    /// Identificador (misma política que los perfiles de Basalt:
    /// [`store::is_valid_id`]).
    pub id: String,
    /// Nombre visible (único numerado en la propuesta guiada:
    /// [`suggest_unique_name`]).
    pub name: String,
    /// Raíz de la instalación de Strata de la app (`<raíz>/engines/strata/
    /// <versión>`; absoluta, sin segmentos de recorrido).
    pub install_root: String,
    /// Ruta de la run config escrita por la descarga documentada
    /// (`strata-<tag>.json`; absoluta, sin segmentos de recorrido).
    pub run_config: String,
    /// Familia del catálogo documentado (selector `--family`).
    pub family: String,
    /// Modelo del catálogo documentado (selector `--model`).
    pub model: String,
    /// Tokens de contexto (rango documentado [`CONTEXT_MIN_TOKENS`]..=
    /// [`CONTEXT_MAX_TOKENS`]).
    pub context_tokens: u32,
    /// Puerto del servicio (1..=65535; el arranque documentado usa host
    /// loopback 127.0.0.1).
    pub port: u16,
    /// Ajustes finos ([`super::tuning`]). Vacío = no se guarda y se arranca
    /// con la run config de Strata tal cual.
    #[serde(default, skip_serializing_if = "Tuning::is_empty")]
    pub tuning: Tuning,
}

/// Error del almacén de perfiles de Strata: mismo mapa de códigos estables
/// que el store de Basalt (la interfaz diferencía el tipo de fallo sin
/// depender del texto), con mensajes llanos en español.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StrataStoreError {
    /// El identificador no cumple la política (mismo criterio que Basalt).
    InvalidId(String),
    /// No existe un perfil con ese identificador.
    ProfileNotFound(String),
    /// Ya existe un perfil con ese identificador (colisión al crear:
    /// `create` NUNCA sobrescribe).
    IdAlreadyExists(String),
    /// El perfil viola los límites verificados (validación fail-closed).
    InvalidProfile(Vec<UiText>),
    /// El archivo existe pero no es un perfil legible (JSON inválido, campos
    /// desconocidos o identificador interno manipulado): no se toca su
    /// contenido; el usuario decide.
    Corrupted(String),
    /// El archivo usa otra versión de esquema (sin migraciones).
    SchemaVersion { found: u32 },
    /// El archivo supera el tamaño máximo permitido.
    TooLarge,
    /// El almacenamiento no está disponible ahora mismo (archivo ocupado,
    /// disco no accesible o bloqueo externo sostenido): la operación puede
    /// reintentarse y, en escrituras, el archivo anterior queda intacto.
    Io,
}

impl StrataStoreError {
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

impl StrataStoreError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::InvalidId(id) => {
                UiText::new("strataProfile.error.invalidId").text("id", id.to_string())
            }
            Self::ProfileNotFound(id) => {
                UiText::new("strataProfile.error.notFound").text("id", id.to_string())
            }
            Self::IdAlreadyExists(id) => {
                UiText::new("strataProfile.error.idExists").text("id", id.to_string())
            }
            Self::InvalidProfile(issues) => {
                let first = issues.first().map_or_else(
                    || UiText::new("strataProfile.issue.notValid"),
                    |i| i.clone(),
                );
                UiText::new("strataProfile.error.cannotSave").ui("first", first)
            }
            Self::Corrupted(id) => {
                UiText::new("strataProfile.error.corrupted").text("id", id.to_string())
            }
            Self::SchemaVersion { found } => {
                UiText::new("strataProfile.error.schemaVersion").int("found", *found)
            }
            Self::TooLarge => UiText::new("strataProfile.error.tooLarge"),
            Self::Io => UiText::new("strataProfile.error.storage"),
        }
    }
}

impl std::fmt::Display for StrataStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for StrataStoreError {}

// ---------------------------------------------------------------------------
// Validación fail-closed del perfil
// ---------------------------------------------------------------------------

/// Valida un perfil de Strata contra los límites verificados (todo es
/// comprobación estructural: el catálogo documentado se comprueba al
/// descargar, no aquí). Devuelve los hallazgos (mensajes llanos); con
/// cualquiera, el perfil NO se escribe nunca.
pub fn validate_profile(profile: &StrataProfile) -> Vec<UiText> {
    let mut issues: Vec<UiText> = Vec::new();
    if !store::is_valid_id(&profile.id) {
        issues
            .push(UiText::new("strataProfile.issue.invalidId").text("id", profile.id.to_string()));
    }
    let name = profile.name.trim();
    if name.is_empty() {
        issues.push(UiText::new("strataProfile.issue.nameEmpty"));
    } else if name.chars().count() > MAX_NAME_LEN {
        issues.push(UiText::new("strataProfile.issue.nameTooLong").int("limit", MAX_NAME_LEN));
    }
    for (field, path) in [
        (
            UiText::new("strataProfile.field.installRoot"),
            &profile.install_root,
        ),
        (
            UiText::new("strataProfile.field.runConfig"),
            &profile.run_config,
        ),
    ] {
        let path = Path::new(path);
        if !path.is_absolute() {
            issues.push(UiText::new("strataProfile.issue.notAbsolute").ui("field", field));
        } else if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            issues.push(UiText::new("strataProfile.issue.traversal").ui("field", field));
        }
    }
    for (field, selector) in [
        (UiText::new("strataProfile.field.family"), &profile.family),
        (UiText::new("strataProfile.field.model"), &profile.model),
    ] {
        if selector.is_empty() {
            issues.push(UiText::new("strataProfile.issue.selectorEmpty").ui("field", field));
        } else if selector.len() > MAX_SELECTOR_LEN {
            issues.push(
                UiText::new("strataProfile.issue.selectorTooLong")
                    .ui("field", field)
                    .int("limit", MAX_SELECTOR_LEN),
            );
        } else if !selector
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        {
            issues.push(
                UiText::new("strataProfile.issue.selectorCharacters")
                    .ui("field", field)
                    .text("selector", selector.to_string()),
            );
        }
    }
    if !(CONTEXT_MIN_TOKENS..=CONTEXT_MAX_TOKENS).contains(&profile.context_tokens) {
        issues.push(
            UiText::new("strataProfile.issue.contextOutOfRange")
                .int("tokens", profile.context_tokens)
                .int("minimum", CONTEXT_MIN_TOKENS)
                .int("maximum", CONTEXT_MAX_TOKENS),
        );
    }
    // ForJalAI no habla con un motor en un puerto del sistema.
    if profile.port < MIN_PORT {
        issues.push(UiText::new("strataProfile.issue.port").int("minimum", MIN_PORT));
    }
    if !tuning::known_to_strata(&profile.tuning) {
        issues.push(UiText::new("strataProfile.issue.unknownTuning"));
    }
    issues
}

/// Prepara un perfil para guardarlo: si sus ajustes fijan el contexto, ese es
/// el del perfil, y si su run config se puede leer, todos tienen que valer
/// para ese modelo. (Al arrancar se vuelve a comprobar.)
fn settle(profile: &StrataProfile) -> Result<StrataProfile, StrataStoreError> {
    let mut profile = profile.clone();
    if let Some(tokens) = profile
        .tuning
        .get(tuning::MAX_CONTEXT)
        .and_then(serde_json::Value::as_u64)
    {
        profile.context_tokens = u32::try_from(tokens).unwrap_or(u32::MAX);
    }
    if !profile.tuning.is_empty()
        && let Some(config) = super::strata_models::read_run_config(Path::new(&profile.run_config))
    {
        let issues = tuning::validate_strata(&config, &profile.tuning);
        if !issues.is_empty() {
            return Err(StrataStoreError::InvalidProfile(
                issues.into_iter().map(|issue| issue.message).collect(),
            ));
        }
    }
    Ok(profile)
}

/// Lo que el almacén necesita saber de un perfil. Lo cumplen el de Strata y el
/// de llama.cpp ([`super::llama::LlamaProfile`]).
pub trait SavedProfile: Clone + Serialize + DeserializeOwned {
    fn id(&self) -> &str;
    fn set_id(&mut self, id: String);
    fn name(&self) -> &str;
    /// Hallazgos que impiden guardarlo.
    fn problems(&self) -> Vec<UiText>;
}

impl SavedProfile for StrataProfile {
    fn id(&self) -> &str {
        &self.id
    }
    fn set_id(&mut self, id: String) {
        self.id = id;
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn problems(&self) -> Vec<UiText> {
        validate_profile(self)
    }
}

/// Perfil de Strata guardado.
pub type StoredStrataProfile = Stored<StrataProfile>;

/// Sobre de almacenamiento de un perfil: los datos de gestión que lo
/// rodean (esquema, fechas) sin duplicar el perfil. Mismo contrato
/// que el sobre de Basalt (`StoredProfile`): `deny_unknown_fields`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stored<P> {
    /// Versión del esquema con la que se escribió el archivo.
    pub schema_version: u32,
    /// Momento de creación (epoch en milisegundos).
    pub created_at_ms: u64,
    /// Momento de la última modificación (epoch en milisegundos).
    pub updated_at_ms: u64,
    /// Perfil en sí (rutas y selectores; nunca los archivos que señala).
    pub profile: P,
}

// ---------------------------------------------------------------------------
// Almacén de perfiles (Strata y llama.cpp)
// ---------------------------------------------------------------------------

/// Almacén de perfiles de Strata.
pub type StrataProfileStore = JsonProfileStore<StrataProfile>;

/// Almacén de perfiles sobre el sistema de archivos, uno por motor.
///
/// Espeja la política de [`store::ProfileStore`] (misma documentación:
/// archivo por perfil, escritura atómica apta para Windows, serialización con
/// `Mutex` interno + bloqueo advisory entre procesos sobre `<base>/.lock`),
/// sobre SU propio directorio base (para Strata,
/// `<app-data>/strata-profiles`): los perfiles de Basalt quedan INTACTOS
/// (directorio separado, sin compartición de archivos) y no hay migraciones.
#[derive(Debug)]
pub struct JsonProfileStore<P> {
    base_dir: PathBuf,
    /// Serializa todas las operaciones (mismo criterio que el store de
    /// Basalt; nunca se sostiene fuera de una operación).
    guard: Mutex<()>,
    /// Serializa las mutaciones con las de OTRAS instancias de la aplicación
    /// (otro proceso con el mismo directorio base). Se adquiere siempre
    /// después de `guard`.
    cross_process_guard: Mutex<()>,
    profile: PhantomData<fn() -> P>,
}

impl<P: SavedProfile> JsonProfileStore<P> {
    /// Crea un almacén sobre `base_dir`. No toca el disco hasta la primera
    /// escritura (construirlo nunca falla ni crea carpetas vacías).
    pub fn new(base_dir: PathBuf) -> Self {
        Self {
            base_dir,
            guard: Mutex::new(()),
            cross_process_guard: Mutex::new(()),
            profile: PhantomData,
        }
    }

    /// Directorio base del almacén (lo consume el cableado y las pruebas).
    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Carpeta con lo que ForJalAI escribe para arrancar un perfil: su run
    /// config derivada y el mapa de expertos aprendido.
    pub fn launch_dir(&self, id: &str) -> PathBuf {
        store::launch_dir(&self.base_dir, id)
    }

    /// Crea un perfil NUEVO. `create` NUNCA sobrescribe: si ya hay un perfil
    /// con ese identificador, falla con [`StrataStoreError::IdAlreadyExists`].
    pub fn create(&self, profile: &P) -> Result<Stored<P>, StrataStoreError> {
        let _lock = self.lock();
        self.check_profile(profile)?;
        let _file_guard = self.lock_cross_process()?;
        let path = self.file_path(profile.id())?;
        if path_exists(&path)? {
            return Err(StrataStoreError::IdAlreadyExists(profile.id().to_string()));
        }
        let now = now_ms();
        let record = Stored {
            schema_version: SCHEMA_VERSION,
            created_at_ms: now,
            updated_at_ms: now,
            profile: profile.clone(),
        };
        self.write_record(&record)?;
        Ok(record)
    }

    /// Actualiza un perfil existente (el identificador es la clave y no
    /// cambia). Conserva la fecha de creación.
    pub fn update(&self, profile: &P) -> Result<Stored<P>, StrataStoreError> {
        let _lock = self.lock();
        self.check_profile(profile)?;
        let _file_guard = self.lock_cross_process()?;
        let existing = self.read_record(profile.id())?;
        let record = Stored {
            schema_version: SCHEMA_VERSION,
            created_at_ms: existing.created_at_ms,
            updated_at_ms: now_ms().max(existing.updated_at_ms),
            profile: profile.clone(),
        };
        self.write_record(&record)?;
        Ok(record)
    }

    /// Recupera un perfil por identificador.
    pub fn get(&self, id: &str) -> Result<Stored<P>, StrataStoreError> {
        let _lock = self.lock();
        self.read_record(id)
    }

    /// Lista todos los perfiles, ordenados por identificador. Un archivo
    /// dañado se propaga como error en lugar de ocultarse (mismo criterio que
    /// el store de Basalt: es la lista de quien no puede equivocarse).
    pub fn list(&self) -> Result<Vec<Stored<P>>, StrataStoreError> {
        self.scan()?.all()
    }

    /// Los que se pueden leer y, aparte, los que no (mismo criterio que
    /// [`store::ProfileStore::scan`]).
    pub fn scan(&self) -> Result<store::Scan<Stored<P>, StrataStoreError>, StrataStoreError> {
        let _lock = self.lock();
        let mut scan = store::Scan {
            profiles: Vec::new(),
            unreadable: Vec::new(),
        };
        for id in store::profile_ids(&self.base_dir).map_err(|_| StrataStoreError::Io)? {
            match self.read_record(&id) {
                Ok(record) => scan.profiles.push(record),
                Err(StrataStoreError::ProfileNotFound(_)) => {}
                Err(error) => scan.unreadable.push((id, error)),
            }
        }
        Ok(scan)
    }

    /// Elimina un perfil propio. Funciona también con archivos dañados (opera
    /// sobre la ruta, no sobre el contenido, y solo toca `<id>.json` dentro
    /// del directorio autorizado).
    pub fn delete(&self, id: &str) -> Result<Option<Stored<P>>, StrataStoreError> {
        let _lock = self.lock();
        let _file_guard = self.lock_cross_process()?;
        let path = self.file_path(id)?;
        // Se intenta leer primero solo para poder devolver el perfil; un fallo
        // de lectura no impide borrar (recuperación ante archivos corruptos).
        let removed = match self.read_record(id) {
            Ok(record) => Some(record),
            Err(StrataStoreError::ProfileNotFound(_)) => {
                return Err(StrataStoreError::ProfileNotFound(id.to_string()));
            }
            Err(_) => None,
        };
        if removed.is_none() && !path_exists(&path)? {
            return Err(StrataStoreError::ProfileNotFound(id.to_string()));
        }
        match fs::remove_file(&path) {
            Ok(()) => {
                store::remove_launch_dir(&self.base_dir, id);
                Ok(removed)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Err(StrataStoreError::ProfileNotFound(id.to_string()))
            }
            Err(_) => Err(StrataStoreError::Io),
        }
    }

    // ------------------------------------------------------------------
    // Auxiliares (sin locks; se llaman siempre bajo `guard`)
    // ------------------------------------------------------------------

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.guard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Bloqueo advisory entre procesos (MISMA política que el store de
    /// Basalt: [`store::xproc::ProcessLock`], reutilizado en T1.7B-1).
    #[cfg(windows)]
    fn lock_cross_process(&self) -> Result<store::xproc::ProcessLock, StrataStoreError> {
        let _guard = self
            .cross_process_guard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        store::xproc::ProcessLock::acquire(&self.base_dir).map_err(|_| StrataStoreError::Io)
    }

    /// En plataformas sin `LockFileEx` (el proyecto apunta a Windows) la
    /// serialización la garantiza `guard`; degenera a un no-op.
    #[cfg(not(windows))]
    fn lock_cross_process(&self) -> Result<NoopLock, StrataStoreError> {
        let _guard = self
            .cross_process_guard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Ok(NoopLock)
    }

    /// Valida formato del identificador y contenido del perfil (fail-closed).
    fn check_profile(&self, profile: &P) -> Result<(), StrataStoreError> {
        if !store::is_valid_id(profile.id()) {
            return Err(StrataStoreError::InvalidId(profile.id().to_string()));
        }
        let issues = profile.problems();
        if !issues.is_empty() {
            return Err(StrataStoreError::InvalidProfile(issues));
        }
        Ok(())
    }

    /// Ruta de archivo del perfil. Doble guardia (mismo criterio que el store
    /// de Basalt): el identificador pasa la política y el nombre resultante
    /// es exactamente `<id>.json`, de modo que la ruta nunca sale del
    /// directorio base.
    fn file_path(&self, id: &str) -> Result<PathBuf, StrataStoreError> {
        if !store::is_valid_id(id) {
            return Err(StrataStoreError::InvalidId(id.to_string()));
        }
        let name = format!("{id}.json");
        let path = self.base_dir.join(&name);
        if path.file_name().and_then(|n| n.to_str()) != Some(name.as_str()) {
            return Err(StrataStoreError::InvalidId(id.to_string()));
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
    /// íntegro, esquema soportado, sin campos desconocidos e identificador
    /// interior coherente con la clave de archivo (anti-mancha).
    fn read_record(&self, id: &str) -> Result<Stored<P>, StrataStoreError> {
        let path = self.file_path(id)?;
        let mut file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(StrataStoreError::ProfileNotFound(id.to_string()));
            }
            Err(_) => return Err(StrataStoreError::Io),
        };
        // Límite aplicado al leer (no solo al stat) para resistir un cambio de
        // tamaño entre comprobaciones (mismo criterio que el store de Basalt).
        let mut buf = Vec::new();
        if (&mut file)
            .take(MAX_RECORD_BYTES + 1)
            .read_to_end(&mut buf)
            .is_err()
        {
            return Err(StrataStoreError::Io);
        }
        if buf.len() as u64 > MAX_RECORD_BYTES {
            return Err(StrataStoreError::TooLarge);
        }
        let Ok(record) = serde_json::from_slice::<Stored<P>>(&buf) else {
            return Err(StrataStoreError::Corrupted(id.to_string()));
        };
        if record.schema_version != SCHEMA_VERSION {
            return Err(StrataStoreError::SchemaVersion {
                found: record.schema_version,
            });
        }
        if record.profile.id() != id {
            return Err(StrataStoreError::Corrupted(id.to_string()));
        }
        Ok(record)
    }

    /// Escritura atómica (mismo procedimiento que el store de Basalt):
    /// temporal nuevo en el mismo directorio → datos + `sync_all` → `rename`
    /// sobre el destino. Cualquier fallo intermedio deja el archivo anterior
    /// intacto y limpia el temporal.
    fn write_record(&self, record: &Stored<P>) -> Result<(), StrataStoreError> {
        let path = self.file_path(record.profile.id())?;
        let bytes = serde_json::to_vec_pretty(record).map_err(|_| StrataStoreError::Io)?;
        if bytes.len() as u64 > MAX_RECORD_BYTES {
            return Err(StrataStoreError::TooLarge);
        }
        fs::create_dir_all(&self.base_dir).map_err(|_| StrataStoreError::Io)?;
        let temp = self.temp_path(record.profile.id());
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => file,
            Err(_) => return Err(StrataStoreError::Io),
        };
        let result = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        if let Err(err) = result {
            let _ = fs::remove_file(&temp);
            return Err(match err.kind() {
                std::io::ErrorKind::QuotaExceeded | std::io::ErrorKind::StorageFull => {
                    StrataStoreError::TooLarge
                }
                _ => StrataStoreError::Io,
            });
        }
        if fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(StrataStoreError::Io);
        }
        Ok(())
    }
}

/// Contrapartida no-op del bloqueo de archivo en plataformas sin `LockFileEx`
/// (mismo papel que la de Basalt).
#[cfg(not(windows))]
struct NoopLock;

/// ¿Existe la ruta? `NotFound` responde «no»; cualquier otro error del
/// sistema es una indisponibilidad (mismo criterio que el store de Basalt).
fn path_exists(path: &Path) -> Result<bool, StrataStoreError> {
    match path.try_exists() {
        Ok(true) => Ok(true),
        Ok(false) => Ok(false),
        Err(_) => Err(StrataStoreError::Io),
    }
}

/// Epoch en milisegundos; si el reloj del sistema está mal ajustado, 0.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Nombre único numerado para la propuesta guiada (decisión 73): el nombre
/// tal cual si está libre; si no, «nombre (2)», «nombre (3)», … (misma
/// semántica que [`super::guided`] usa para los nombres de Basalt).
pub fn suggest_unique_name(name: &str, existing: &[String]) -> String {
    let trimmed = name.trim();
    if existing.iter().all(|candidate| candidate != trimmed) {
        return trimmed.to_string();
    }
    for n in 2..=1000u32 {
        let candidate = format!("{trimmed} ({n})");
        if existing
            .iter()
            .all(|existing_name| existing_name != &candidate)
        {
            return candidate;
        }
    }
    trimmed.to_string()
}

// ---------------------------------------------------------------------------
// Comandos IPC de perfiles de Strata (T1.7B-2): crear / listar / borrar
// ---------------------------------------------------------------------------

/// Error de los comandos de perfiles de Strata: código estable (el de
/// [`StrataStoreError::code`]: `invalidId`, `profileNotFound`,
/// `idAlreadyExists`, `invalidProfile`, `corrupted`, `incompatibleSchema`,
/// `tooLarge`, `storageUnavailable`) + mensaje llano en español. Mismo
/// contrato `{code, message}` que el error de la descarga de Strata
/// (`StrataDownloadCommandError`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataProfileCommandError {
    pub code: String,
    pub message: UiText,
}

impl From<StrataStoreError> for StrataProfileCommandError {
    fn from(err: StrataStoreError) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.text(),
        }
    }
}

/// Crea un perfil de Strata NUEVO garantizando unicidad de identificador
/// cuando la app lo genera (mismo patrón que `engines::ipc::create_profile`
/// de Basalt): con `id` vacío se asigna un slug derivado del nombre
/// reintentando con sufijos numerados; con `id` presente se respeta y lo
/// valida la política del almacén. `create` NUNCA sobrescribe.
///
/// `pub(crate)` (T1.7B-2): lo reutiliza el asistente guiado de Strata
/// (fase B3) para crear el perfil propuesto SIN duplicar la asignación de
/// identificadores.
pub(crate) fn create_strata_profile(
    store: &StrataProfileStore,
    draft: &StrataProfile,
) -> Result<StoredStrataProfile, StrataStoreError> {
    create_unique(store, draft, "")
}

/// [`create_strata_profile`] para cualquier almacén; `prefix` va delante del
/// identificador que asigna la app.
pub(crate) fn create_unique<P: SavedProfile>(
    store: &JsonProfileStore<P>,
    draft: &P,
    prefix: &str,
) -> Result<Stored<P>, StrataStoreError> {
    if !draft.id().trim().is_empty() {
        return store.create(draft);
    }
    let base = super::ipc::slugify(draft.name());
    let mut attempt = draft.clone();
    for candidate in super::ipc::candidate_ids(&base) {
        attempt.set_id(format!("{prefix}{candidate}"));
        match store.create(&attempt) {
            Err(StrataStoreError::IdAlreadyExists(_)) => continue,
            outcome => return outcome,
        }
    }
    Err(StrataStoreError::IdAlreadyExists(base))
}

/// Comando IPC: lista los perfiles de Strata guardados, ordenados por
/// identificador (solo lectura del almacén propio `strata-profiles/`; los
/// perfiles de Basalt quedan intactos). Un archivo dañado se propaga como
/// error en lugar de ocultarse (mismo criterio que los perfiles de Basalt).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn strata_profiles_list(
    app: tauri::AppHandle,
    store: State<'_, StrataProfileStore>,
    folders: State<'_, super::model_folders::ModelFoldersStore>,
) -> Result<Vec<super::profile_origin::ListedProfile<StoredStrataProfile>>, StrataProfileCommandError>
{
    let own = super::profile_origin::OwnFolders::resolve(&app, &folders);
    Ok(store
        .scan()?
        .profiles
        .into_iter()
        .map(|stored| super::profile_origin::ListedProfile {
            origin: own.strata(&stored.profile.install_root, &stored.profile.run_config),
            stored,
        })
        .collect())
}

/// Comando IPC: crea un perfil de Strata NUEVO. Si `profile.id` viene
/// vacío, Rust asigna un identificador único derivado del nombre; la
/// interfaz no inventa claves. NUNCA sobrescribe un perfil existente
/// (`idAlreadyExists`).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn strata_profiles_create(
    profile: StrataProfile,
    store: State<'_, StrataProfileStore>,
) -> Result<StoredStrataProfile, StrataProfileCommandError> {
    settle(&profile)
        .and_then(|profile| create_strata_profile(store.inner(), &profile))
        .map_err(StrataProfileCommandError::from)
}

/// Comando IPC: actualiza un perfil de Strata existente (T6).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn strata_profiles_update(
    profile: StrataProfile,
    store: State<'_, StrataProfileStore>,
) -> Result<StoredStrataProfile, StrataProfileCommandError> {
    settle(&profile)
        .and_then(|profile| store.update(&profile))
        .map_err(StrataProfileCommandError::from)
}

/// Comprobación de los archivos de un perfil de Strata (T6): lo que dice su
/// run config y los hallazgos por campo (`installRoot`, `runConfig`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataProfileCheck {
    pub config: Option<super::strata_models::StrataConfigInfoDto>,
    /// Lo que se puede ajustar en ese modelo (vacío = nada, o archivo
    /// ilegible).
    pub tuning: Vec<tuning::KnobDto>,
    pub issues: Vec<ValidationIssue>,
}

/// Comprueba en disco, sin ejecutar nada, la instalación y la run config de
/// un perfil, y si `chosen` vale para ese modelo. Una ruta vacía no produce
/// hallazgos (misma regla que [`super::paths`]).
pub fn check_files(install_root: &str, run_config: &str, chosen: &Tuning) -> StrataProfileCheck {
    use super::strata_models::{StrataConfigProblem, read_config_info, read_run_config};
    let issue = |field: &str, code: &str, message: UiText| ValidationIssue {
        field: field.to_string(),
        code: code.to_string(),
        message,
        severity: Severity::Error,
    };
    let mut issues = Vec::new();
    if !install_root.trim().is_empty() {
        let (python, script) = super::strata::runtime_paths(Path::new(install_root));
        if !(python.is_file() && script.is_file()) {
            issues.push(issue(
                "installRoot",
                "runtimeMissing",
                UiText::new("strataProfile.issue.notAnInstallation"),
            ));
        }
    }
    let mut config = None;
    let mut knobs = Vec::new();
    if !run_config.trim().is_empty() {
        if let Some(value) = read_run_config(Path::new(run_config)) {
            knobs = tuning::strata_options(&value);
            issues.extend(tuning::validate_strata(&value, chosen));
            // No es un error: se puede arrancar, pero conviene saberlo antes (decisión 199).
            let slow = tuning::strain::on_disk(&value, chosen).and_then(Strain::warning);
            issues.extend(slow.map(|message| ValidationIssue {
                severity: Severity::Warning,
                ..issue("runConfig", super::strata_serve::SLOW_START, message)
            }));
        }
        match read_config_info(Path::new(run_config)) {
            Ok(info) => config = Some(info),
            Err(StrataConfigProblem::Unreadable) => issues.push(issue(
                "runConfig",
                "runConfigUnreadable",
                UiText::new("strataProfile.issue.configUnreadable"),
            )),
            Err(StrataConfigProblem::NoContext) => issues.push(issue(
                "runConfig",
                "runConfigNoContext",
                UiText::new("strataProfile.issue.configNoContext"),
            )),
        }
    }
    StrataProfileCheck {
        config,
        tuning: knobs,
        issues,
    }
}

/// Comando IPC de [`check_files`] (solo lectura).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn strata_profile_check(
    install_root: String,
    run_config: String,
    tuning: Tuning,
) -> StrataProfileCheck {
    check_files(&install_root, &run_config, &tuning)
}

/// Comando IPC: elimina un perfil de Strata (también uno dañado, para
/// recuperación: opera sobre la ruta, no sobre el contenido). Devuelve el
/// registro borrado si era legible. Solo toca el almacén propio de Strata.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn strata_profiles_delete(
    id: String,
    store: State<'_, StrataProfileStore>,
) -> Result<Option<StoredStrataProfile>, StrataProfileCommandError> {
    store.delete(&id).map_err(StrataProfileCommandError::from)
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("strataProfile.error.invalidId", &[("id", ParamKind::Text)]),
    UiCode::new("strataProfile.error.notFound", &[("id", ParamKind::Text)]),
    UiCode::new("strataProfile.error.idExists", &[("id", ParamKind::Text)]),
    UiCode::new("strataProfile.issue.notValid", &[]),
    UiCode::new(
        "strataProfile.error.cannotSave",
        &[("first", ParamKind::UiText)],
    ),
    UiCode::new("strataProfile.error.corrupted", &[("id", ParamKind::Text)]),
    UiCode::new(
        "strataProfile.error.schemaVersion",
        &[("found", ParamKind::Int)],
    ),
    UiCode::new("strataProfile.error.tooLarge", &[]),
    UiCode::new("strataProfile.error.storage", &[]),
    UiCode::new("strataProfile.issue.invalidId", &[("id", ParamKind::Text)]),
    UiCode::new("strataProfile.issue.nameEmpty", &[]),
    UiCode::new(
        "strataProfile.issue.nameTooLong",
        &[("limit", ParamKind::Int)],
    ),
    UiCode::new("strataProfile.field.installRoot", &[]),
    UiCode::new("strataProfile.field.runConfig", &[]),
    UiCode::new("strataProfile.field.family", &[]),
    UiCode::new("strataProfile.field.model", &[]),
    UiCode::new(
        "strataProfile.issue.notAbsolute",
        &[("field", ParamKind::UiText)],
    ),
    UiCode::new(
        "strataProfile.issue.traversal",
        &[("field", ParamKind::UiText)],
    ),
    UiCode::new(
        "strataProfile.issue.selectorEmpty",
        &[("field", ParamKind::UiText)],
    ),
    UiCode::new(
        "strataProfile.issue.selectorTooLong",
        &[("field", ParamKind::UiText), ("limit", ParamKind::Int)],
    ),
    UiCode::new(
        "strataProfile.issue.selectorCharacters",
        &[("field", ParamKind::UiText), ("selector", ParamKind::Text)],
    ),
    UiCode::new(
        "strataProfile.issue.contextOutOfRange",
        &[
            ("tokens", ParamKind::Int),
            ("minimum", ParamKind::Int),
            ("maximum", ParamKind::Int),
        ],
    ),
    UiCode::new("strataProfile.issue.port", &[("minimum", ParamKind::Int)]),
    UiCode::new("strataProfile.issue.unknownTuning", &[]),
    UiCode::new("strataProfile.issue.notAnInstallation", &[]),
    UiCode::new("strataProfile.issue.configUnreadable", &[]),
    UiCode::new("strataProfile.issue.configNoContext", &[]),
];

#[cfg(test)]
mod tests {
    use super::super::config::{ExpertCache, GpuMode, GpuSelection, KvCache};
    use super::super::store::ProfileStore;
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Directorio temporal aislado por prueba (mismo patrón que el store de
    /// Basalt).
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "lawa-strata-store-{tag}-{:x}-{n}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        /// Almacén de Strata sobre `<tmp>/strata-profiles` (la app usa ese
        /// nombre de directorio; aquí es el mismísimo patrón).
        fn strata_store(&self) -> StrataProfileStore {
            StrataProfileStore::new(self.path.join("strata-profiles"))
        }

        /// Almacén de Basalt sobre `<tmp>/profiles` (el de la app).
        fn basalt_store(&self) -> ProfileStore {
            ProfileStore::new(self.path.join("profiles"))
        }

        fn strata_profile_path(&self, id: &str) -> PathBuf {
            self.path.join("strata-profiles").join(format!("{id}.json"))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    /// Perfil de Strata base válido.
    fn profile(id: &str) -> StrataProfile {
        StrataProfile {
            id: id.to_string(),
            name: format!("Perfil {id}"),
            install_root: "C:\\ficticio\\AppData\\Local\\io.github.forjal-ai.forjalai\\engines\\strata\\0.2.29".to_string(),
            run_config: "C:\\ficticio\\AppData\\Local\\Strata\\install\\strata-qwen3.8-flash-next-iq3_s.json".to_string(),
            family: "qwen".to_string(),
            model: "IQ3_S".to_string(),
            context_tokens: 32_768,
            port: 8080,
            tuning: Default::default(),
        }
    }

    /// Perfil base válido de Basalt (mismo patrón que los tests de `store`).
    fn basalt_draft(id: &str) -> super::super::config::EngineProfile {
        super::super::config::EngineProfile {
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

    #[test]
    fn un_perfil_nuevo_se_crea_y_se_recupera() {
        let tmp = TempDir::new("crear");
        let store = tmp.strata_store();
        // Sin directorio: listar vacío no crea nada en disco.
        assert!(store.list().expect("listar vacío").is_empty());
        let created = store.create(&profile("strata-1")).expect("crear");
        assert_eq!(created.profile.id, "strata-1");
        assert_eq!(created.schema_version, SCHEMA_VERSION);
        assert!(created.created_at_ms > 0);
        assert!(created.updated_at_ms >= created.created_at_ms);
        let got = store.get("strata-1").expect("recuperar");
        assert_eq!(got, created);
        // El archivo usa el identificador, no el nombre visible.
        assert!(tmp.strata_profile_path("strata-1").is_file());
        // Persistencia tras reabrir el almacenamiento.
        drop(store);
        let reopened = tmp.strata_store();
        assert_eq!(
            reopened.get("strata-1").expect("recuperar").profile,
            created.profile
        );
    }

    #[test]
    fn create_nunca_sobrescribe() {
        let tmp = TempDir::new("no-sobrescribe");
        let store = tmp.strata_store();
        let first = store.create(&profile("strata-1")).expect("primer.create");
        let bytes = fs::read(tmp.strata_profile_path("strata-1")).expect("leer el archivo");
        // Segundo create con el MISMO identificador: rechazo (no sobrescribe).
        let mut second = profile("strata-1");
        second.name = "Otro nombre".to_string();
        second.model = "Q8_0".to_string();
        let error = store.create(&second).expect_err("el create no sobrescribe");
        assert_eq!(
            error,
            StrataStoreError::IdAlreadyExists("strata-1".to_string())
        );
        assert_eq!(error.code(), "idAlreadyExists");
        // El archivo original queda byte a byte intacto.
        assert_eq!(
            fs::read(tmp.strata_profile_path("strata-1")).expect("leer"),
            bytes
        );
        assert_eq!(store.get("strata-1").expect("recuperar"), first);
    }

    #[test]
    fn update_cambia_el_perfil_y_conserva_su_fecha_de_creacion() {
        let tmp = TempDir::new("update");
        let store = tmp.strata_store();
        let created = store.create(&profile("uno")).expect("crear");
        let mut draft = profile("uno");
        draft.name = "Otro nombre".to_string();
        draft.port = 9000;
        let updated = store.update(&draft).expect("actualizar");
        assert_eq!(updated.profile, draft);
        assert_eq!(updated.created_at_ms, created.created_at_ms);
        assert_eq!(store.get("uno").expect("leer"), updated);

        // Ni crea uno que no existe ni guarda uno inválido.
        assert_eq!(
            store.update(&profile("dos")),
            Err(StrataStoreError::ProfileNotFound("dos".to_string()))
        );
        draft.port = 0;
        assert!(matches!(
            store.update(&draft),
            Err(StrataStoreError::InvalidProfile(_))
        ));
        assert_eq!(store.list().expect("listar"), vec![updated]);
    }

    /// Antes se dejaba guardar: el que ya esté así se sigue viendo y se puede
    /// corregir.
    #[test]
    fn un_perfil_de_antes_con_un_puerto_del_sistema_se_corrige() {
        let tmp = TempDir::new("puerto-bajo");
        let store = tmp.strata_store();
        store.create(&profile("uno")).expect("crear");
        let path = tmp.strata_profile_path("uno");
        let text = fs::read_to_string(&path).expect("leer");
        fs::write(&path, text.replace("\"port\": 8080", "\"port\": 80")).expect("escribir");

        let mut old = store.scan().expect("leer").profiles.remove(0).profile;
        assert_eq!(old.port, 80);
        old.port = 1024;
        assert_eq!(store.update(&old).expect("corregir").profile.port, 1024);
    }

    #[test]
    fn al_guardar_los_ajustes_fijan_el_contexto_y_valen_para_el_modelo() {
        let tmp = TempDir::new("ajustes");
        let config = tmp.path().join("modelo.json");
        fs::write(&config, r#"{"arch":"qwen35moe","args":[]}"#).expect("escribir");
        let mut draft = profile("strata-1");
        draft.run_config = config.to_string_lossy().into_owned();
        assert_eq!(settle(&draft).expect("sin ajustes"), draft);

        draft.tuning.insert("maxContext".to_string(), 65_536.into());
        assert_eq!(settle(&draft).expect("válido").context_tokens, 65_536);

        draft
            .tuning
            .insert("expertStore".to_string(), "ramSsd".into());
        assert_eq!(
            settle(&draft).expect_err("no lo admite").code(),
            "invalidProfile"
        );
        draft.tuning.clear();
        draft.tuning.insert("--api-key".to_string(), "x".into());
        assert!(!validate_profile(&draft).is_empty());
    }

    /// Golden de `strata_profile_check`: instalación y archivo buenos, y los
    /// tres problemas posibles. Lo lee `strataProfileCheck.golden.test.ts`.
    #[test]
    fn la_comprobacion_de_archivos_dice_que_falla_en_cada_campo() {
        let tmp = TempDir::new("check");
        let root = tmp.path().join("strata");
        let (python, script) = super::super::strata::runtime_paths(&root);
        for file in [&python, &script] {
            fs::create_dir_all(file.parent().expect("carpeta")).expect("crear carpeta");
            fs::write(file, b"").expect("crear archivo");
        }
        let write = |name: &str, body: &str| {
            let path = tmp.path().join(name);
            fs::write(&path, body).expect("escribir");
            path.to_string_lossy().into_owned()
        };
        let good = write(
            "strata-inkling-2-mini-sq-10.json",
            r#"{"model_name":"inkling-2-mini-sq-10","arch":"inkling2_loop","port":8080,"drafting":"auto","gpu":0,
                "args":["--max-context","32768","--vram-experts-gb","6.38","--ram-experts-gb","2.50"]}"#,
        );
        let other = write("otro.json", "{}");
        let slow = write(
            "strata-inkling-2-mini-gsq-rco-iq3_s.json",
            r#"{"model_name":"inkling-2-mini-gsq-rco-iq3_s","arch":"inkling2_loop","port":8080,"drafting":"auto",
                "args":["--native","m.strata","--max-context","32768","--ram-experts-gb","0","--ssd-experts"]}"#,
        );
        let root = root.to_string_lossy().into_owned();
        let empty = tmp.path().to_string_lossy().into_owned();

        let ok = check_files(&root, &good, &Tuning::new());
        assert!(ok.issues.is_empty() && ok.config.is_some());
        let nothing = check_files("", " ", &Tuning::new());
        assert!(nothing.issues.is_empty() && nothing.config.is_none());
        let no_context = check_files(&empty, &other, &Tuning::new());
        let unreadable = check_files(&root, &empty, &Tuning::new());
        // Se puede arrancar, pero antes se dice que va a leer del disco (decisión 199).
        let slow = check_files(&root, &slow, &Tuning::new());
        assert!(slow.config.is_some());
        let all = slow.issues.iter().map(|it| (it.severity, it.message.code));
        let warned = [(Severity::Warning, "strataServe.slow.allOnDisk")];
        assert_eq!(all.collect::<Vec<_>>(), warned);
        let codes = |check: &StrataProfileCheck| -> Vec<(String, String)> {
            check
                .issues
                .iter()
                .map(|issue| (issue.field.clone(), issue.code.clone()))
                .collect()
        };
        let pair = |field: &str, code: &str| (field.to_string(), code.to_string());
        assert_eq!(
            codes(&no_context),
            [
                pair("installRoot", "runtimeMissing"),
                pair("runConfig", "runConfigNoContext")
            ]
        );
        assert_eq!(
            codes(&unreadable),
            [pair("runConfig", "runConfigUnreadable")]
        );
        crate::engines::golden::assert_golden(
            "strata_profile_check",
            &[ok, no_context, unreadable, slow],
        );
    }

    #[test]
    fn la_validacion_rechaza_perfiles_invalidos() {
        let tmp = TempDir::new("validar");
        let store = tmp.strata_store();
        // Identificador inválido (carácter fuera de la política de
        // identificadores: la política DOCUMENTADA permite letras, dígitos,
        // `-` y `_`; «no_valido» sería VÁLIDO, se usa uno claramente fuera).
        let mut invalido = profile("mal-id");
        invalido.id = "no-valido!".to_string();
        assert_eq!(
            store.create(&invalido).expect_err("id inválido"),
            StrataStoreError::InvalidId("no-valido!".to_string())
        );
        // Nombre vacío.
        let mut invalido = profile("strata-2");
        invalido.name = "   ".to_string();
        assert!(matches!(
            store.create(&invalido).expect_err("nombre vacío"),
            StrataStoreError::InvalidProfile(_)
        ));
        // Rutas relativas y con segmentos de recorrido.
        let mut invalido = profile("strata-3");
        invalido.install_root = "relativo\\strata".to_string();
        assert!(matches!(
            store.create(&invalido).expect_err("ruta relativa"),
            StrataStoreError::InvalidProfile(_)
        ));
        let mut invalido = profile("strata-4");
        invalido.run_config = "C:\\datos\\..\\ajeno.json".to_string();
        assert!(matches!(
            store.create(&invalido).expect_err("recorrido"),
            StrataStoreError::InvalidProfile(_)
        ));
        // Selectores con caracteres fuera del catálogo documentado.
        let mut invalido = profile("strata-5");
        invalido.family = "qwen; rm".to_string();
        assert!(matches!(
            store.create(&invalido).expect_err("familia inválida"),
            StrataStoreError::InvalidProfile(_)
        ));
        // Contexto fuera del rango documentado y puerto del sistema.
        let mut invalido = profile("strata-6");
        invalido.context_tokens = 1_024;
        assert!(matches!(
            store
                .create(&invalido)
                .expect_err("contexto fuera de rango"),
            StrataStoreError::InvalidProfile(_)
        ));
        for port in [0, 80, 1023] {
            let mut invalido = profile("strata-7");
            invalido.port = port;
            assert_eq!(
                store.create(&invalido).expect_err("puerto del sistema"),
                StrataStoreError::InvalidProfile(vec![
                    UiText::new("strataProfile.issue.port").int("minimum", 1024)
                ])
            );
        }
        // Nada de lo rechazado se escribió en disco.
        assert!(store.list().expect("listar").is_empty());
    }

    #[test]
    fn un_archivo_danado_o_de_otro_esquema_se_declara() {
        let tmp = TempDir::new("danado");
        let store = tmp.strata_store();
        store.create(&profile("strata-1")).expect("crear");
        // JSON inválido.
        fs::write(tmp.strata_profile_path("strata-1"), b"{no-es-json").expect("escribir");
        assert_eq!(
            store.get("strata-1").expect_err("dañado"),
            StrataStoreError::Corrupted("strata-1".to_string())
        );
        // Esquema desconocido (sin migraciones).
        fs::write(
            tmp.strata_profile_path("strata-1"),
            br#"{"schemaVersion":99,"createdAtMs":1,"updatedAtMs":1,"profile":{"id":"strata-1","name":"x","installRoot":"C:\\a","runConfig":"C:\\b.json","family":"qwen","model":"Q2_0","contextTokens":32768,"port":8080}}"#,
        )
        .expect("escribir");
        assert_eq!(
            store.get("strata-1").expect_err("otro esquema"),
            StrataStoreError::SchemaVersion { found: 99 }
        );
        // Identificador interior que no coincide con la clave del archivo.
        fs::write(
            tmp.strata_profile_path("strata-1"),
            br#"{"schemaVersion":1,"createdAtMs":1,"updatedAtMs":1,"profile":{"id":"OTRO","name":"x","installRoot":"C:\\a","runConfig":"C:\\b.json","family":"qwen","model":"Q2_0","contextTokens":32768,"port":8080}}"#,
        )
        .expect("escribir");
        assert_eq!(
            store.get("strata-1").expect_err("id interior ajeno"),
            StrataStoreError::Corrupted("strata-1".to_string())
        );
        // delete recupera de un archivo dañado (opera sobre la ruta).
        fs::write(tmp.strata_profile_path("strata-1"), b"{roto").expect("escribir");
        store.delete("strata-1").expect("delete dañado");
        assert!(!tmp.strata_profile_path("strata-1").exists());
    }

    #[test]
    fn delete_elimina_y_el_rechazo_se_declara() {
        let tmp = TempDir::new("borrar");
        let store = tmp.strata_store();
        store.create(&profile("strata-1")).expect("crear");
        store.create(&profile("strata-2")).expect("crear");
        let removed = store.delete("strata-1").expect("borrar");
        assert_eq!(
            removed.expect("el borrado era legible").profile.id,
            "strata-1"
        );
        assert_eq!(
            store.delete("strata-1").expect_err("ya no existe").code(),
            "profileNotFound"
        );
        assert_eq!(
            store
                .list()
                .expect("listar")
                .iter()
                .map(|r| r.profile.id.clone())
                .collect::<Vec<_>>(),
            vec!["strata-2".to_string()]
        );
    }

    #[test]
    fn los_perfiles_de_basalt_quedan_intactos() {
        // Los dos almacenes conviven bajo la MISMA base (como en la app:
        // `<app-data>/profiles` y `<app-data>/strata-profiles`): las
        // operaciones de Strata NO tocan un solo archivo de Basalt y al
        // revés.
        let tmp = TempDir::new("basalt-intacto");
        let basalt = tmp.basalt_store();
        let strata = tmp.strata_store();
        let basalt_created = basalt
            .create(&basalt_draft("perf-basalt"))
            .expect("crear Basalt");
        let basalt_path = tmp.path().join("profiles").join("perf-basalt.json");
        let bytes_antes = fs::read(&basalt_path).expect("leer el perfil de Basalt");
        // Operaciones de Strata: crear, listar, borrar.
        strata.create(&profile("strata-1")).expect("crear Strata");
        assert_eq!(strata.list().expect("listar Strata").len(), 1);
        strata.delete("strata-1").expect("borrar Strata");
        // El archivo de Basalt: byte a byte idéntico y su listado intacto.
        assert_eq!(
            fs::read(&basalt_path).expect("leer tras las operaciones de Strata"),
            bytes_antes
        );
        let basalt_list = basalt.list().expect("listar Basalt");
        assert_eq!(basalt_list.len(), 1);
        assert_eq!(basalt_list[0], basalt_created);
        // Los directorios son separados: ningún archivo de Strata nació en
        // `profiles/` ni ninguno de Basalt en `strata-profiles/`.
        assert!(!tmp.path().join("profiles").join("strata-1.json").exists());
        assert!(
            !tmp.path()
                .join("strata-profiles")
                .join("perf-basalt.json")
                .exists()
        );
    }

    #[test]
    fn suggest_unique_name_numera_los_repeticos() {
        // Misma semántica que la propuesta guiada de Basalt.
        assert_eq!(suggest_unique_name("Chat", &[]), "Chat");
        assert_eq!(suggest_unique_name("  Chat  ", &[]), "Chat");
        let existing = vec!["Chat".to_string()];
        assert_eq!(suggest_unique_name("Chat", &existing), "Chat (2)");
        let existing2 = vec!["Chat".to_string(), "Chat (2)".to_string()];
        assert_eq!(suggest_unique_name("Chat", &existing2), "Chat (3)");
        assert_eq!(suggest_unique_name("Chat", &["Otro".to_string()]), "Chat");
    }

    #[test]
    fn el_contrato_json_es_camelcase_y_rechaza_campos_ajenos() {
        let perfil = profile("strata-1");
        let json = serde_json::to_value(&perfil).expect("serializar");
        for clave in [
            "id",
            "name",
            "installRoot",
            "runConfig",
            "family",
            "model",
            "contextTokens",
            "port",
        ] {
            assert!(
                json.get(clave).is_some(),
                "la clave pública `{clave}` debe existir"
            );
        }
        // deny_unknown_fields: un campo ajeno se rechaza (archivo manipulado
        // a mano = corrupto, nunca interpretado).
        let con_ajeno = serde_json::json!({
            "id": "strata-1", "name": "x", "installRoot": "C:\\a", "runConfig": "C:\\b.json",
            "family": "qwen", "model": "Q2_0", "contextTokens": 32768, "port": 8080,
            "campoAjeno": 1
        });
        assert!(serde_json::from_str::<StrataProfile>(&con_ajeno.to_string()).is_err());
        // El sobre del archivo también es camelCase y con deny_unknown_fields.
        let tmp = TempDir::new("contrato");
        let store = tmp.strata_store();
        store.create(&perfil).expect("crear");
        let texto = fs::read_to_string(tmp.strata_profile_path("strata-1")).expect("leer");
        let valor: serde_json::Value = serde_json::from_str(&texto).expect("JSON válido");
        for clave in ["schemaVersion", "createdAtMs", "updatedAtMs", "profile"] {
            assert!(
                valor.get(clave).is_some(),
                "la clave del sobre `{clave}` debe existir"
            );
        }
    }

    // ── Comandos IPC de perfiles (T1.7B-2): núcleo testeable ──────────────
    //
    // Los comandos `#[tauri::command]` (`strata_profiles_list/create/delete`)
    // sólo envoltorio de `State`; su lógica (asignación de identificador y
    // traducción de errores) vive en `create_strata_profile` y
    // `StrataProfileCommandError`, que se prueban sin app Tauri.

    /// Con `id` presente se respeta tal cual: `create_strata_profile`
    /// delega en el almacén (que valida la política de ids).
    #[test]
    fn los_comandos_de_perfil_respetan_un_id_presente() {
        let tmp = TempDir::new("perfil-id-presente");
        let store = tmp.strata_store();
        let mut draft = profile("strata-explicito");
        let creado = create_strata_profile(&store, &draft).expect("crear con id propio");
        assert_eq!(creado.profile.id, "strata-explicito");
        // El segundo con el MISMO id no sobrescribe (política del almacén).
        let error = create_strata_profile(&store, &draft).expect_err("no sobrescribe");
        assert_eq!(error.code(), "idAlreadyExists");
    }

    /// Con `id` vacío la app asigna un slug derivado del nombre (nunca la
    /// interfaz): «Mi Modelo Qwen» → `mi-modelo-qwen`.
    #[test]
    fn los_comandos_de_perfil_asignan_un_slug_cuando_el_id_esta_vacio() {
        let tmp = TempDir::new("perfil-slug");
        let store = tmp.strata_store();
        let draft = StrataProfile {
            id: String::new(),
            name: "Mi Modelo Qwen".to_string(),
            ..profile("cualquiera")
        };
        let creado = create_strata_profile(&store, &draft).expect("crear sin id");
        assert_eq!(creado.profile.id, "mi-modelo-qwen");
    }

    /// Si el slug base ya está ocupado se reintenta con sufijos numerados
    /// (`slug-2`, `slug-3`, …): la asignación nunca pisa un perfil ajeno.
    #[test]
    fn los_comandos_de_perfil_numeran_los_slug_repeticos() {
        let tmp = TempDir::new("perfil-slug-repetido");
        let store = tmp.strata_store();
        // Se ocupa el slug base a mano.
        store.create(&profile("chat")).expect("ocupar el slug base");
        let draft = StrataProfile {
            id: String::new(),
            name: "Chat".to_string(),
            ..profile("cualquiera")
        };
        let creado = create_strata_profile(&store, &draft).expect("crear con sufijo");
        assert_eq!(creado.profile.id, "chat-2");
    }

    /// Un nombre sin ningún carácter ASCII derivable cae al identificador
    /// por defecto (`perfil`) en lugar de fallar.
    #[test]
    fn los_comandos_de_perfil_tienen_un_respeldo_para_nombres_ajenos() {
        let tmp = TempDir::new("perfil-sin-slug");
        let store = tmp.strata_store();
        let draft = StrataProfile {
            id: String::new(),
            name: "日本語のみ".to_string(),
            ..profile("cualquiera")
        };
        let creado = create_strata_profile(&store, &draft).expect("crear con respeldo");
        assert_eq!(creado.profile.id, "perfil");
    }

    /// La traducción de errores del almacén al contrato IPC conserva el
    /// código estable (lo que diferencia la interfaz el tipo de fallo) y
    /// aporta un mensaje llano.
    #[test]
    fn el_error_de_perfil_conserva_el_codigo_estable() {
        let tmp = TempDir::new("perfil-error");
        let store = tmp.strata_store();
        store.create(&profile("strata-1")).expect("crear");
        // Id duplicado → código `idAlreadyExists` + mensaje legible.
        let dup = StrataProfileCommandError::from(
            create_strata_profile(&store, &profile("strata-1")).expect_err("duplicado"),
        );
        assert_eq!(dup.code, "idAlreadyExists");
        assert!(dup.message.has("strataProfile.error.idExists"));
        // Serializa al contrato `{code, message}` que consume la interfaz.
        let valor = serde_json::to_value(&dup).expect("serializable");
        assert_eq!(valor["code"], serde_json::json!("idAlreadyExists"));
        // T3b 4b-3 (D6 A): texto con código, ya no una frase.
        assert!(valor["message"]["code"].is_string());
        // Perfil inexistente → `profileNotFound`.
        let ausente =
            StrataProfileCommandError::from(store.get("no-existe").expect_err("inexistente"));
        assert_eq!(ausente.code, "profileNotFound");
    }
}
