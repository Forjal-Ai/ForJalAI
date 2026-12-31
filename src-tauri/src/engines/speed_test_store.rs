//! Resultados guardados de las pruebas de velocidad (T7, fase 3; decisión 111).
//!
//! Un archivo propio, `<datos de la app>/speed-tests.json`, con su versión. No
//! toca la base de conversaciones ni crea mensajes, y sus cifras no entran en
//! la velocidad del recomendador (decisión 110).
//!
//! - Escritura atómica (temporal → `sync_all` → `rename`), como el resto de
//!   almacenes. Un archivo dañado o de otra versión se declara y NO se
//!   sobrescribe.
//! - Como mucho [`MAX_RESULTS`] resultados: al pasar, se van los más antiguos.
//! - Se guardan las repeticiones tal como salieron. La mediana y la
//!   variabilidad se calculan al leer: hay una sola cuenta.
//! - Exclusión solo dentro del proceso, como `model_folders`.

use std::io::Write as _;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::tuning::Tuning;
#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

pub const FILE_NAME: &str = "speed-tests.json";
/// 2 (T12): cada medida puede llevar lo que tardó en reescribir un archivo. Los
/// archivos de la 1 se leen igual, y pasan a la 2 al guardar.
pub const SCHEMA_VERSION: u32 = 2;
const FIRST_SCHEMA_VERSION: u32 = 1;
pub const MAX_RESULTS: usize = 200;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Una prueba terminada: un reparto, o dos del mismo modelo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpeedTest {
    pub id: String,
    pub finished_at_ms: u64,
    /// Versión del texto y los parámetros: solo se comparan pruebas con la
    /// misma.
    pub method: u32,
    pub profile: ProfileRecord,
    pub engine: EngineRecord,
    pub system: SystemRecord,
    pub model: ModelRecord,
    /// Lo que mide el perfil tal como está guardado.
    pub a: Measurement,
    /// El otro reparto, en una comparación.
    pub b: Option<Measurement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileRecord {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EngineRecord {
    /// Motor (`llama-cpp`).
    pub id: String,
    /// La del recibo de la instalación. `None` = no lo instaló ForJalAI.
    pub version: Option<String>,
    /// La compilación que declara el propio motor.
    pub build: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SystemRecord {
    pub cpu: Option<String>,
    pub ram_total_bytes: Option<u64>,
    pub cards: Vec<CardRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardRecord {
    pub name: Option<String>,
    pub driver: Option<String>,
    pub memory_total_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelRecord {
    /// Archivo, sin carpeta.
    pub file: String,
    /// El nombre que dice su cabecera.
    pub name: Option<String>,
    pub architecture: String,
    /// Formato de los pesos. `None` = la cabecera no lo dice.
    pub quantization: Option<String>,
    pub size_bytes: u64,
}

/// Si el motor tenía ya leído el texto. Sale de lo que cuenta el motor en
/// cada repetición, no de lo que se le pidió.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CacheState {
    /// Leyó el texto entero cada vez.
    Cold,
    /// Tenía leída más de la mitad cada vez.
    Warm,
    /// Unas veces sí y otras no.
    Mixed,
}

/// Lo medido con un reparto.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Measurement {
    pub tuning: Tuning,
    /// Argumentos con los que arrancó el motor.
    pub args: Vec<String>,
    /// Contexto con el que quedó.
    pub context_tokens: Option<i64>,
    /// Memoria libre justo antes de arrancar: en automático, el motor reparte
    /// según ella.
    pub free_ram_bytes: Option<u64>,
    pub free_vram_bytes: Option<u64>,
    pub cache: CacheState,
    pub rounds: Vec<Round>,
    /// Reescribir un archivo, una vez por vuelta. Vacío en las de antes de T12.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rewrites: Vec<Round>,
}

/// Una repetición, con los tiempos que da el motor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Round {
    /// Tokens del texto que leyó esta vez.
    pub prompt_tokens: u64,
    /// Los que ya tenía leídos.
    pub cached_tokens: u64,
    pub prompt_ms: f64,
    pub written_tokens: u64,
    pub written_ms: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredList<T> {
    schema_version: u32,
    /// Del más antiguo al más nuevo.
    results: Vec<T>,
}

/// El archivo no se puede usar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedStoreError {
    /// Dañado, o de una versión que esta app no conoce. No se toca.
    Unusable,
    Unavailable,
}

impl SpeedStoreError {
    pub fn text(self) -> UiText {
        match self {
            Self::Unusable => UiText::new("speedTest.error.storeUnusable"),
            Self::Unavailable => UiText::new("speedTest.error.storeUnavailable"),
        }
    }
}

/// Una lista de resultados en un archivo JSON, con su versión. La usan las pruebas de velocidad
/// y lo afinado (T12), con las reglas de arriba.
#[derive(Debug)]
pub(crate) struct ResultFile<T> {
    path: PathBuf,
    /// Las versiones que se leen; se escribe la última.
    versions: RangeInclusive<u32>,
    lock: Mutex<()>,
    holds: std::marker::PhantomData<fn() -> T>,
}

impl<T: Serialize + DeserializeOwned> ResultFile<T> {
    pub(crate) fn new(path: PathBuf, versions: RangeInclusive<u32>) -> Self {
        Self {
            path,
            versions,
            lock: Mutex::new(()),
            holds: std::marker::PhantomData,
        }
    }

    /// Del más antiguo al más nuevo. Sin archivo, ninguno.
    pub(crate) fn list(&self) -> Result<Vec<T>, SpeedStoreError> {
        let _guard = self.guard();
        self.read()
    }

    /// Cambia la lista. `false` = no ha cambiado nada, y no se escribe.
    pub(crate) fn change(
        &self,
        edit: impl FnOnce(&mut Vec<T>) -> bool,
    ) -> Result<(), SpeedStoreError> {
        let _guard = self.guard();
        let mut results = self.read()?;
        if edit(&mut results) {
            self.write(results)
        } else {
            Ok(())
        }
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn read(&self) -> Result<Vec<T>, SpeedStoreError> {
        match std::fs::metadata(&self.path) {
            Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE_BYTES => {}
            Ok(_) => return Err(SpeedStoreError::Unusable),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(SpeedStoreError::Unavailable),
        }
        let raw = std::fs::read(&self.path).map_err(|_| SpeedStoreError::Unavailable)?;
        let file: StoredList<T> =
            serde_json::from_slice(&raw).map_err(|_| SpeedStoreError::Unusable)?;
        if !self.versions.contains(&file.schema_version) {
            return Err(SpeedStoreError::Unusable);
        }
        Ok(file.results)
    }

    fn write(&self, results: Vec<T>) -> Result<(), SpeedStoreError> {
        let failed = |_| SpeedStoreError::Unavailable;
        let bytes = serde_json::to_vec_pretty(&StoredList {
            schema_version: *self.versions.end(),
            results,
        })
        .map_err(|_| SpeedStoreError::Unavailable)?;
        let dir = self.path.parent().ok_or(SpeedStoreError::Unavailable)?;
        std::fs::create_dir_all(dir).map_err(failed)?;
        let name = self.path.file_name().ok_or(SpeedStoreError::Unavailable)?;
        let temp = dir.join(format!(
            ".{}.{}.tmp",
            name.to_string_lossy(),
            std::process::id()
        ));
        let written = std::fs::File::create(&temp)
            .and_then(|mut handle| {
                handle.write_all(&bytes)?;
                handle.sync_all()
            })
            .and_then(|()| std::fs::rename(&temp, &self.path));
        written.map_err(|error| {
            let _ = std::fs::remove_file(&temp);
            failed(error)
        })
    }
}

#[derive(Debug)]
pub struct SpeedTestStore(ResultFile<SpeedTest>);

impl SpeedTestStore {
    pub fn new(path: PathBuf) -> Self {
        Self(ResultFile::new(path, FIRST_SCHEMA_VERSION..=SCHEMA_VERSION))
    }

    /// Del más antiguo al más nuevo. Sin archivo, ninguno.
    pub fn list(&self) -> Result<Vec<SpeedTest>, SpeedStoreError> {
        self.0.list()
    }

    pub fn add(&self, test: SpeedTest) -> Result<(), SpeedStoreError> {
        self.0.change(|results| {
            results.push(test);
            let extra = results.len().saturating_sub(MAX_RESULTS);
            results.drain(..extra);
            true
        })
    }

    /// Borra uno. Que ya no esté no es un fallo.
    pub fn delete(&self, id: &str) -> Result<(), SpeedStoreError> {
        self.0.change(|results| {
            let before = results.len();
            results.retain(|test| test.id != id);
            results.len() < before
        })
    }
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("speedTest.error.storeUnusable", &[]),
    UiCode::new("speedTest.error.storeUnavailable", &[]),
];
