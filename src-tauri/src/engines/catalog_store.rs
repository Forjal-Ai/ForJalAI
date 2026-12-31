//! Lo último que contestó la fuente oficial de cada motor, en disco (T16, decisión 193).
//!
//! GitHub contesta 60 consultas por hora a cada conexión a Internet, y entrar en Motores gasta siete.
//! Con lo consultado solo en memoria, abrir ForJalAI unas cuantas veces seguidas las gastaba, y ya no se
//! podía ni saber qué versiones hay ni instalar ninguna.
//!
//! Un archivo por motor en `<datos locales de la app>/engine-catalog/`: lo publicado, tal como se
//! validó al recibirlo, y cuándo se preguntó. Nada del usuario ni de su equipo.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::catalog::CatalogRelease;

pub const FOLDER: &str = "engine-catalog";
const SCHEMA_VERSION: u32 = 1;
/// La lista más larga, la de Strata, ocupaba 0,7 MB el 2026-12-30.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeptCatalog {
    pub fetched_at_ms: u64,
    pub truncated: bool,
    pub skipped_releases: usize,
    pub skipped_assets: usize,
    pub releases: Vec<CatalogRelease>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CatalogFile<T> {
    schema_version: u32,
    catalog: T,
}

/// `engine_id` ya está validado: vale como nombre de archivo.
fn file_of(folder: &Path, engine_id: &str) -> PathBuf {
    folder.join(format!("{engine_id}.json"))
}

/// Lo guardado de un motor. Un archivo dañado o de otra versión no vale: se vuelve a preguntar.
pub fn read(folder: &Path, engine_id: &str) -> Option<KeptCatalog> {
    let path = file_of(folder, engine_id);
    if std::fs::metadata(&path).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let file: CatalogFile<KeptCatalog> =
        serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    (file.schema_version == SCHEMA_VERSION).then_some(file.catalog)
}

/// De una vez, para que nunca quede a medias. Si no se puede, se vuelve a preguntar otro día.
pub fn write(folder: &Path, engine_id: &str, catalog: &KeptCatalog) -> Option<()> {
    let bytes = serde_json::to_vec(&CatalogFile {
        schema_version: SCHEMA_VERSION,
        catalog,
    })
    .ok()?;
    std::fs::create_dir_all(folder).ok()?;
    let path = file_of(folder, engine_id);
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, bytes)
        .and_then(|()| std::fs::rename(&temp, &path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
        .ok()
}
