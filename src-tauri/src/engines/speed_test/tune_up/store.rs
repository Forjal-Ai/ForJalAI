//! Lo que se ha afinado, en `<datos de la app>/tune-ups.json`. Con ello se puede deshacer, y se
//! sabe en qué equipo se hizo: si el disco se muda, lo que valía allí puede no valer aquí.
//!
//! El archivo sigue las reglas de [`crate::engines::speed_test_store`], y sus fallos se cuentan con
//! los mismos textos.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engines::speed_test_store::{
    EngineRecord, Measurement, ModelRecord, ProfileRecord, ResultFile, SpeedStoreError,
};

pub const FILE_NAME: &str = "tune-ups.json";
const SCHEMA_VERSION: u32 = 1;
pub(super) const MAX_RESULTS: usize = 50;

/// Un equipo, como lo apunta [`crate::engines::machine_log`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MachineRecord {
    pub cpu: String,
    /// Nombre y memoria de cada tarjeta.
    pub cards: Vec<String>,
}

/// Cómo fue un intento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttemptOutcome {
    /// Mejora algo claramente y no empeora nada: se queda.
    Better,
    Same,
    /// Empeora algo, aunque mejore otra cosa.
    Worse,
    /// Tardaba tanto que no dejaba tiempo para lo demás: se cortó.
    Slow,
    /// El motor no arrancó así.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Attempt {
    /// El ajuste que se cambió, y con qué valor.
    pub knob: String,
    pub value: Value,
    pub outcome: AttemptOutcome,
    pub measurement: Option<Measurement>,
}

/// Qué hizo el usuario con lo propuesto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    Pending,
    Kept,
    Undone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TuneUp {
    pub id: String,
    pub finished_at_ms: u64,
    /// El de la prueba de velocidad.
    pub method: u32,
    pub profile: ProfileRecord,
    pub engine: EngineRecord,
    /// `None` = no se pudo ver el equipo entero.
    pub machine: Option<MachineRecord>,
    pub model: ModelRecord,
    /// El perfil tal como estaba.
    pub before: Measurement,
    pub attempts: Vec<Attempt>,
    /// Ajustes que no dio tiempo a probar.
    pub skipped: Vec<String>,
    /// Lo mejor que se encontró, medido otra vez. `None` = nada mejor.
    pub after: Option<Measurement>,
    pub decision: Decision,
}

#[derive(Debug)]
pub struct TuneUpStore(ResultFile<TuneUp>);

impl TuneUpStore {
    pub fn new(path: PathBuf) -> Self {
        Self(ResultFile::new(path, SCHEMA_VERSION..=SCHEMA_VERSION))
    }

    /// Del más antiguo al más nuevo. Sin archivo, ninguno.
    pub fn list(&self) -> Result<Vec<TuneUp>, SpeedStoreError> {
        self.0.list()
    }

    pub fn add(&self, done: TuneUp) -> Result<(), SpeedStoreError> {
        self.0.change(|results| {
            results.push(done);
            // Lo guardado en un perfil es con lo que se deshace: se va lo último.
            while results.len() > MAX_RESULTS {
                let oldest = results.iter().position(|it| it.decision != Decision::Kept);
                results.remove(oldest.unwrap_or(0));
            }
            true
        })
    }

    /// Apunta qué se ha hecho con uno.
    pub fn decide(&self, id: &str, decision: Decision) -> Result<(), SpeedStoreError> {
        self.0.change(|results| {
            let found = results.iter_mut().find(|one| one.id == id);
            found.map(|one| one.decision = decision).is_some()
        })
    }
}
