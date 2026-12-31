//! T5 (fase 4, adelanto) — Estado GLOBAL de las descargas de modelos y del
//! recorrido «Instalar y empezar».
//!
//! El backend es la fuente de verdad: la interfaz puede cambiar de página o
//! recargarse y volver a engancharse con una sola consulta
//! (`model_downloads_status`), sin saber de antemano qué motor descarga:
//!
//! - `active`: la descarga en curso, sea de Basalt o de Strata (la dan sus
//!   gestores; aquí no se copia nada). Los GGUF de llama.cpp (T7) los baja el
//!   gestor de Basalt y su progreso va en el campo `basalt`;
//! - `last`: cómo acabó la última (terminada, cancelada o con fallo). Sin
//!   esto, una interfaz recargada a mitad no podría saber el resultado: la
//!   respuesta del comando se fue con la página anterior;
//! - `flow`: qué variante recorre «Instalar y empezar» y si está en pausa. Se
//!   guarda el candidato tal como lo dio Rust (con la ruta del archivo, si el
//!   usuario empezó con uno suyo): al reengancharse sigue con el MISMO y cada
//!   paso comprueba lo ya hecho.
//!
//! Vive en memoria, como las propias descargas: al cerrar la app se detienen y
//! este estado desaparece. Nada de aquí cancela una descarga.
//!
//! T6 (fase 2) — [`pending_downloads`]: lo que quedó a medias en el disco y el
//! espacio libre de cada destino. Solo lee.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use super::basalt_model_download::{
    BasaltDownloadProgressDto, BasaltDownloadStatusDto, BasaltModelDownloadManager, ModelPaths,
    partial_state,
};
use super::model_inventory::ModelInventoryError;
use super::model_knowledge::{BASE_MODELS, Download, Engine, VARIANTS, Variant, gguf_vision};
use super::strata_download::{
    StrataDownloadManager, StrataDownloadProgressDto, StrataDownloadStatusDto,
};
use crate::ui_text::UiText;

/// Qué modelo es: una variante de la tabla A o, si no está en ella, el nombre
/// que usa su motor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTargetDto {
    /// `None` = no está en la tabla A (no se puede continuar con ella).
    pub variant_id: Option<String>,
    pub engine_id: String,
    /// Nombre llano (Sencillo).
    pub model_name: String,
    /// Etiqueta exacta de la variante (Avanzado).
    pub label: String,
    /// No es el modelo, sino lo que le hace ver imágenes (T13).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub vision: bool,
}

/// Paquete que descarga la propia app (Basalt o GGUF); los de Strata los baja su
/// instalador.
fn pack_of(variant: &Variant) -> Option<&'static str> {
    match variant.download {
        Download::BasaltPack(pack) => Some(pack.file_stem),
        Download::Gguf(pack) => Some(pack.file_stem),
        Download::StrataInstaller { .. } => None,
    }
}

impl DownloadTargetDto {
    fn of(variant: &Variant) -> Self {
        Self {
            variant_id: Some(variant.id.to_string()),
            engine_id: match variant.engine {
                Engine::Basalt => "basalt",
                Engine::Strata => "strata",
                Engine::LlamaCpp => super::llama::ENGINE_ID,
            }
            .to_string(),
            model_name: BASE_MODELS
                .iter()
                .find(|base| base.id == variant.base)
                .map_or(variant.label, |base| base.name)
                .to_string(),
            label: variant.label.to_string(),
            vision: false,
        }
    }

    /// Paquete de Basalt o GGUF de llama.cpp (el nombre que recibe su comando
    /// de descarga, que es el mismo).
    pub fn pack(pack_id: &str) -> Self {
        if let Some((pack, _)) = gguf_vision(pack_id) {
            return Self {
                vision: true,
                ..Self::pack(pack.file_stem)
            };
        }
        VARIANTS
            .iter()
            .find(|v| pack_of(v) == Some(pack_id))
            .map_or_else(
                || Self {
                    variant_id: None,
                    engine_id: "basalt".to_string(),
                    model_name: pack_id.to_string(),
                    label: pack_id.to_string(),
                    vision: false,
                },
                Self::of,
            )
    }

    /// Modelo de Strata (familia + modelo de su instalador).
    pub fn strata(family: &str, model: &str) -> Self {
        VARIANTS
            .iter()
            .find(|v| {
                matches!(v.download, Download::StrataInstaller { family: f, model: m, .. }
                    if f == family && m == model)
            })
            .map_or_else(
                || Self {
                    variant_id: None,
                    engine_id: "strata".to_string(),
                    model_name: format!("{family} {model}"),
                    label: format!("{family} {model}"),
                    vision: false,
                },
                Self::of,
            )
    }
}

/// Descarga en curso. El progreso es el de su motor, sin traducir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveDownloadDto {
    pub target: DownloadTargetDto,
    pub started_at_ms: u64,
    pub basalt: Option<BasaltDownloadProgressDto>,
    pub strata: Option<StrataDownloadProgressDto>,
}

/// Cómo acabó una descarga.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadOutcome {
    Completed,
    /// La paró el usuario: no es un fallo.
    Cancelled,
    Failed,
}

/// La última descarga que terminó (hasta que se descarta o empieza otra).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishedDownloadDto {
    pub target: DownloadTargetDto,
    pub outcome: DownloadOutcome,
    /// Código estable del fallo (`None` si terminó bien).
    pub code: Option<String>,
    pub message: Option<UiText>,
    pub finished_at_ms: u64,
}

/// Recorrido «Instalar y empezar» abierto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallFlowDto {
    pub target: DownloadTargetDto,
    /// El candidato (`CandidateDto`) que eligió el usuario, sin interpretar:
    /// aquí solo se comprueba que su variante es de la tabla A.
    pub candidate: serde_json::Value,
    /// Se detuvo o falló: espera a que el usuario pulse «Continuar».
    pub paused: bool,
}

/// Respuesta de `model_downloads_status`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadsDto {
    pub active: Option<ActiveDownloadDto>,
    pub last: Option<FinishedDownloadDto>,
    pub flow: Option<InstallFlowDto>,
}

#[derive(Debug, Default)]
struct Inner {
    last: Option<FinishedDownloadDto>,
    flow: Option<InstallFlowDto>,
}

/// Lo que los gestores de descarga no recuerdan: el último resultado y el
/// recorrido abierto. Instancia única por app.
#[derive(Debug, Default)]
pub struct ModelDownloadsState {
    inner: Mutex<Inner>,
}

impl ModelDownloadsState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Empieza una descarga: el resultado anterior deja de contar.
    pub fn started(&self) {
        self.lock().last = None;
    }

    /// Guarda cómo acabó. Se llama ANTES de liberar la plaza del gestor: así
    /// nadie ve «ni en curso ni terminada».
    pub fn finished(
        &self,
        target: DownloadTargetDto,
        error: Option<(&str, UiText)>,
        finished_at_ms: u64,
    ) {
        let outcome = match &error {
            None => DownloadOutcome::Completed,
            Some(("cancelled", _)) => DownloadOutcome::Cancelled,
            Some(_) => DownloadOutcome::Failed,
        };
        self.lock().last = Some(FinishedDownloadDto {
            target,
            outcome,
            code: error.as_ref().map(|(code, _)| (*code).to_string()),
            message: error.map(|(_, message)| message),
            finished_at_ms,
        });
    }

    /// El usuario ya vio el resultado.
    pub fn dismiss(&self) {
        self.lock().last = None;
    }

    /// Abre (o actualiza) el recorrido. Solo variantes de la tabla A.
    pub fn set_flow(
        &self,
        candidate: serde_json::Value,
        paused: bool,
    ) -> Result<(), ModelInventoryError> {
        let variant_id = candidate["variantId"].as_str().unwrap_or_default();
        let variant = VARIANTS
            .iter()
            .find(|v| v.id == variant_id)
            .ok_or_else(|| ModelInventoryError {
                code: "unknownPack".to_string(),
                message: UiText::new("modelStudio.error.unknownPack")
                    .text("pack", variant_id.to_string()),
            })?;
        self.lock().flow = Some(InstallFlowDto {
            target: DownloadTargetDto::of(variant),
            candidate,
            paused,
        });
        Ok(())
    }

    /// Cierra el recorrido (terminó o el usuario lo descartó). Nunca cancela
    /// la descarga que hubiera en curso.
    pub fn clear_flow(&self) {
        self.lock().flow = None;
    }

    /// Estado completo a partir del de los gestores (leído ANTES que este).
    pub fn status(
        &self,
        basalt: BasaltDownloadStatusDto,
        strata: StrataDownloadStatusDto,
    ) -> ModelDownloadsDto {
        let active = match (basalt.pack_id, strata.family, strata.model) {
            (Some(pack_id), _, _) if basalt.in_progress => Some(ActiveDownloadDto {
                target: DownloadTargetDto::pack(&pack_id),
                started_at_ms: basalt.started_at_ms.unwrap_or_default(),
                basalt: basalt.progress,
                strata: None,
            }),
            (_, Some(family), Some(model)) if strata.in_progress => Some(ActiveDownloadDto {
                target: DownloadTargetDto::strata(&family, &model),
                started_at_ms: strata.started_at_ms.unwrap_or_default(),
                basalt: None,
                strata: strata.progress,
            }),
            _ => None,
        };
        let inner = self.lock();
        ModelDownloadsDto {
            active,
            last: inner.last.clone(),
            flow: inner.flow.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Lo que quedó a medias y el espacio libre (T6, fase 2)
// ---------------------------------------------------------------------------

/// Descarga de Basalt o de un GGUF que quedó a medias.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialDownloadDto {
    pub target: DownloadTargetDto,
    /// Para continuarla o descartarla (nunca una ruta).
    pub pack_id: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// `false` = lo guardado no sirve (cambió la versión publicada).
    pub resumable: bool,
}

/// Adónde van las descargas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadPlace {
    AppModels,
    StrataData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSpaceDto {
    pub place: DownloadPlace,
    pub path: String,
    /// `None` = no se pudo saber.
    pub free_bytes: Option<u64>,
}

/// Respuesta de `model_downloads_pending`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDownloadsDto {
    pub partials: Vec<PartialDownloadDto>,
    /// Lo que Strata tiene a medias en su carpeta. No se sabe de qué modelo
    /// es: Strata lo aprovecha al repetir esa descarga. `None` = nada, o hay
    /// una descarga suya en curso.
    pub strata_partial_bytes: Option<u64>,
    pub space: Vec<DownloadSpaceDto>,
}

/// Límites de la búsqueda de archivos a medias de Strata.
const STRATA_PART_DEPTH: usize = 3;
const STRATA_PART_ENTRIES: usize = 4_096;

/// Suma de los `*.part` de la carpeta de datos de Strata, acotada y sin
/// seguir enlaces.
fn strata_part_bytes(data_folder: &Path) -> u64 {
    let mut pending = vec![(data_folder.to_path_buf(), 0)];
    let mut seen = 0;
    let mut total = 0;
    while let Some((folder, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > STRATA_PART_ENTRIES {
                return total;
            }
            // Datos de la propia entrada: un enlace no es carpeta ni archivo.
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.is_dir() && depth < STRATA_PART_DEPTH {
                pending.push((entry.path(), depth + 1));
            } else if meta.is_file() && entry.path().extension().is_some_and(|e| e == "part") {
                total += meta.len();
            }
        }
    }
    total
}

/// Reúne lo pendiente (bloqueante: disco). Lo que está en curso no cuenta.
pub fn pending_downloads(
    paths: &ModelPaths,
    strata_data: &Path,
    active_pack: Option<&str>,
    strata_active: bool,
    free: &dyn Fn(&Path) -> Option<u64>,
) -> PendingDownloadsDto {
    let partials = VARIANTS
        .iter()
        .flat_map(|variant| {
            // Lo que hace ver a un modelo se baja aparte (T13).
            let vision = match &variant.download {
                Download::Gguf(pack) if pack.vision.is_some() => Some(pack.vision_id()),
                _ => None,
            };
            pack_of(variant)
                .map(str::to_string)
                .into_iter()
                .chain(vision)
        })
        .filter_map(|pack_id| {
            if active_pack == Some(pack_id.as_str()) {
                return None;
            }
            let state = partial_state(paths, &pack_id)?;
            Some(PartialDownloadDto {
                target: DownloadTargetDto::pack(&pack_id),
                pack_id,
                done_bytes: state.done_bytes,
                total_bytes: state.total_bytes,
                resumable: state.resumable,
            })
        })
        .collect();
    let space = |place, path: &Path| DownloadSpaceDto {
        place,
        path: path.to_string_lossy().into_owned(),
        free_bytes: free(path),
    };
    PendingDownloadsDto {
        partials,
        strata_partial_bytes: (!strata_active)
            .then(|| strata_part_bytes(strata_data))
            .filter(|bytes| *bytes > 0),
        space: vec![
            space(DownloadPlace::AppModels, &paths.basalt_dir),
            space(DownloadPlace::StrataData, strata_data),
        ],
    }
}

/// Comando IPC: lo que quedó a medias y el espacio libre. Solo lectura.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_downloads_pending(
    app: tauri::AppHandle,
    basalt: tauri::State<'_, BasaltModelDownloadManager>,
    strata: tauri::State<'_, StrataDownloadManager>,
) -> Result<PendingDownloadsDto, ModelInventoryError> {
    let paths = super::basalt_model_download::app_model_paths(&app).map_err(|error| {
        ModelInventoryError {
            code: error.code().to_string(),
            message: error.text(),
        }
    })?;
    let active_pack = basalt.status().pack_id;
    let strata_active = strata.status().in_progress;
    tauri::async_runtime::spawn_blocking(move || {
        let data = PathBuf::from(super::strata_models::scan_models().data_folder.path);
        pending_downloads(
            &paths,
            &data,
            active_pack.as_deref(),
            strata_active,
            &|path| crate::system::real::probe_volume_at(path).free_bytes,
        )
    })
    .await
    .map_err(|error| ModelInventoryError {
        code: "internal".to_string(),
        message: UiText::new("modelStudio.error.taskFailed").text("error", error.to_string()),
    })
}

/// Comando IPC: qué se descarga, cómo acabó lo último y qué recorrido está
/// abierto. Solo lectura, en memoria.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn model_downloads_status(
    basalt: tauri::State<'_, BasaltModelDownloadManager>,
    strata: tauri::State<'_, StrataDownloadManager>,
    state: tauri::State<'_, ModelDownloadsState>,
) -> ModelDownloadsDto {
    state.status(basalt.status(), strata.status())
}

/// Comando IPC: descarta el aviso de la última descarga.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn model_downloads_dismiss(state: tauri::State<'_, ModelDownloadsState>) {
    state.dismiss();
}

/// Comando IPC: recuerda el recorrido «Instalar y empezar» abierto.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn install_flow_set(
    state: tauri::State<'_, ModelDownloadsState>,
    candidate: serde_json::Value,
    paused: bool,
) -> Result<(), ModelInventoryError> {
    state.set_flow(candidate, paused)
}

/// Comando IPC: olvida el recorrido (no cancela ninguna descarga).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn install_flow_clear(state: tauri::State<'_, ModelDownloadsState>) {
    state.clear_flow();
}

#[cfg(test)]
mod tests;
