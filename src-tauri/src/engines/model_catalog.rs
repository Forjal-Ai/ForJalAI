//! T5 (fase 3) — Catálogo de Model Studio: las variantes de la tabla A con
//! su veredicto en ESTE equipo.
//!
//! No decide nada nuevo: cada fila es la evaluación del recomendador
//! ([`super::recommender::recommend`]) con las respuestas del usuario, la
//! MISMA que da «Empezar» ([`super::model_inventory::evaluate_here`]), más:
//!
//! - el veredicto de encaje de [`super::model_inventory::fit_of`]: lo que no
//!   se puede comprobar queda «sin comprobar» y no se ofrece;
//! - para qué sirve el modelo, según su ficha y lo que ForJalAI haya probado
//!   ([`super::recommender::uses_of`]: «sin dato» nunca cuenta);
//! - en qué se diferencia de las otras variantes del MISMO modelo y motor,
//!   según la fuente ([`VARIANT_NOTES`]); si no lo dice, se declara;
//! - la acción: «Instalar y empezar» si cabe y no está descargado, «Empezar
//!   con este» si cabe y ya está; nada si no cabe o no se puede comprobar.
//!
//! Orden: el del recomendador («mejor para ti»): la primera fila es la
//! recomendación de «Empezar» (puesto 1). La interfaz no reordena; solo filtra
//! y separa lo que no cabe.

use serde::Serialize;

use super::model_inventory::{FitDto, ModelInventoryError, fit_of};
use super::model_knowledge::{Download, VARIANTS, Variant};
use super::recommender::{
    Answers, CandidateDto, ExcludedModelDto, QUALITY_ORDERS, RecommendationDto, Use, uses_of,
};
use super::strata_models::StrataModelRow;
use crate::ui_text::{Cite, UiText};
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Versión del contrato del catálogo.
pub const SCHEMA_VERSION: u32 = 2;

/// Qué se puede hacer con una variante desde el catálogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CatalogStart {
    /// Descargar (y el motor si falta) y arrancar: «Instalar y empezar».
    InstallAndStart,
    /// Ya está descargada: «Empezar con este».
    StartWithThis,
}

/// Descripciones de las variantes de Inkling 2 Mini que da el propio Strata.
const INKLING_ABOUT: Cite = Cite::with(
    "common.data.literal",
    &[(
        "text",
        "Strata 0.2.34 strata_control/inkling_family.py BUILD_ABOUT: SQ-20 «bit-exact lossless»; SQ-15 «flagship quality (beats UD-Q4_K_XL)»; SQ-10 «compact high-speed build»; GSQ-RCO-IQ3_S «keeps 99.2% of the base model's task average»; UD-Q4_K_XL «high-quality GGUF … (basic support)»",
    )],
);

/// Diferencia documentada de una variante frente a las otras del mismo modelo
/// y motor: `(variante, código, GB de memoria que cita la fuente, fuente)`.
/// Sin fuente propia vale la de su fila del catálogo de Strata (nota y cita de
/// MODELS.md) o la de [`QUALITY_ORDERS`] (Basalt).
type VariantNote = (&'static str, &'static str, Option<f64>, Option<Cite>);

const VARIANT_NOTES: &[VariantNote] = &[
    (
        "basalt:DeepSeek-V4.1-Flash-1017-UD-IQ1_M",
        "modelStudio.variant.lighterFasterSpill",
        None,
        None,
    ),
    (
        "basalt:DeepSeek-V4.1-Flash-1017-UD-IQ2_XXS",
        "modelStudio.variant.closerSlowerSpill",
        None,
        None,
    ),
    (
        "basalt:Qwen4-35B-A3B-NVFP4",
        "modelStudio.variant.lighterFaster",
        None,
        None,
    ),
    (
        "basalt:Qwen4-35B-A3B-MXFP8",
        "modelStudio.variant.closerSlower",
        None,
        None,
    ),
    (
        "strata:qwen/Q2_0",
        "modelStudio.variant.istaFastest",
        None,
        None,
    ),
    (
        "strata:qwen/IQ2_XS",
        "modelStudio.variant.istaFast",
        None,
        None,
    ),
    (
        "strata:qwen/IQ3_XXS",
        "modelStudio.variant.istaGood",
        None,
        None,
    ),
    (
        "strata:qwen/IQ3_S",
        "modelStudio.variant.istaBest",
        None,
        None,
    ),
    (
        "strata:unsloth/UD-IQ4_XS",
        "modelStudio.variant.unsloth",
        Some(72.0),
        None,
    ),
    (
        "strata:unsloth/UD-Q4_K_XL",
        "modelStudio.variant.unsloth",
        Some(88.0),
        None,
    ),
    (
        "strata:unsloth/UD-Q5_K_XL",
        "modelStudio.variant.unsloth",
        Some(108.0),
        None,
    ),
    (
        "strata:unsloth/UD-Q6_K_XL",
        "modelStudio.variant.unsloth",
        Some(118.0),
        None,
    ),
    (
        "strata:unsloth/Q8_0",
        "modelStudio.variant.unslothReference",
        Some(136.0),
        None,
    ),
    (
        "strata:gyro/Gyro-S",
        "modelStudio.variant.smallest",
        None,
        None,
    ),
    (
        "strata:gyro/Gyro-M",
        "modelStudio.variant.lessCardMemory",
        None,
        None,
    ),
    (
        "strata:nvfp4/NVFP4",
        "modelStudio.variant.nvidiaBest",
        None,
        None,
    ),
    (
        "strata:nvfp4/NVFP4-NVIDIA",
        "modelStudio.variant.nvidiaOwn",
        None,
        None,
    ),
    (
        "strata:nvfp4/NVFP4-QAD",
        "modelStudio.variant.nvidiaShort",
        None,
        None,
    ),
    (
        "strata:qwen36/UD-Q4_K_XL",
        "modelStudio.variant.planned",
        Some(32.0),
        None,
    ),
    (
        "strata:qwen36/UD-Q6_K_XL",
        "modelStudio.variant.planned",
        Some(44.0),
        None,
    ),
    (
        "strata:qwen36/Q8_0",
        "modelStudio.variant.plannedClosest",
        Some(52.0),
        None,
    ),
    (
        "strata:ornith/Q4_K_M",
        "modelStudio.variant.planned",
        Some(21.7),
        None,
    ),
    (
        "strata:ornith/Q5_K_M",
        "modelStudio.variant.planned",
        Some(25.3),
        None,
    ),
    (
        "strata:ornith/Q6_K",
        "modelStudio.variant.planned",
        Some(29.2),
        None,
    ),
    (
        "strata:ornith/Q8_0",
        "modelStudio.variant.plannedClosest",
        Some(37.8),
        None,
    ),
    (
        "strata:hy4-flash/SQ-64",
        "modelStudio.variant.planned",
        Some(64.0),
        None,
    ),
    (
        "strata:hy4-flash/SQ-96",
        "modelStudio.variant.planned",
        Some(96.0),
        None,
    ),
    (
        "strata:hy4-flash/SQ-128",
        "modelStudio.variant.plannedClosest",
        Some(128.0),
        None,
    ),
    (
        "strata:inkling-2-mini/SQ-20",
        "modelStudio.variant.lossless",
        None,
        Some(INKLING_ABOUT),
    ),
    (
        "strata:inkling-2-mini/SQ-15",
        "modelStudio.variant.flagship",
        None,
        Some(INKLING_ABOUT),
    ),
    (
        "strata:inkling-2-mini/SQ-10",
        "modelStudio.variant.compactFast",
        None,
        Some(INKLING_ABOUT),
    ),
    (
        "strata:inkling-2-mini/GSQ-RCO-IQ3_S",
        "modelStudio.variant.keepsResults",
        None,
        Some(INKLING_ABOUT),
    ),
    (
        "strata:inkling-2-mini/UD-Q4_K_XL",
        "modelStudio.variant.basicSupport",
        None,
        Some(INKLING_ABOUT),
    ),
];

/// En qué se diferencia una variante de las otras de su modelo.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantNoteDto {
    pub text: UiText,
    /// Fuente; `None` = la fuente no documenta ninguna diferencia.
    pub source: Option<UiText>,
}

fn same_model(a: &Variant, b: &Variant) -> bool {
    a.base == b.base && a.engine == b.engine
}

/// La diferencia documentada de `variant`; `None` si es la única de su modelo
/// y motor (no hay nada que distinguir).
fn variant_note(
    variant: &Variant,
    variants: &[Variant],
    notes: &[VariantNote],
) -> Option<VariantNoteDto> {
    if variants.iter().filter(|v| same_model(v, variant)).count() < 2 {
        return None;
    }
    let source_of = |own: &Option<Cite>| {
        own.or(match variant.download {
            Download::StrataInstaller { family, model, .. } => {
                StrataModelRow::find(family, model).map(|row| row.source)
            }
            Download::BasaltPack(_) | Download::Gguf(_) => QUALITY_ORDERS
                .iter()
                .find(|(_, id, _, _)| *id == variant.id)
                .map(|(_, _, _, source)| *source),
        })
    };
    let documented =
        notes
            .iter()
            .find(|(id, ..)| *id == variant.id)
            .and_then(|(_, code, gb, own)| {
                // Sin fuente no hay diferencia documentada que enseñar.
                let source = source_of(own)?.text();
                let text = UiText::new(code);
                Some(VariantNoteDto {
                    text: match gb {
                        Some(gb) => text.num("gb", *gb),
                        None => text,
                    },
                    source: Some(source),
                })
            });
    Some(documented.unwrap_or_else(|| VariantNoteDto {
        text: UiText::new("modelStudio.variant.undocumented"),
        source: None,
    }))
}

/// Una variante del catálogo.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRowDto {
    /// La evaluación del recomendador (la que usa «Instalar y empezar»).
    pub candidate: CandidateDto,
    pub fit: FitDto,
    /// Para qué sirve, según su ficha y lo que ForJalAI ha probado (para filtrar).
    pub uses: Vec<Use>,
    /// Qué la distingue de las otras variantes del mismo modelo y motor;
    /// `None` = es la única.
    pub variant_note: Option<VariantNoteDto>,
    pub start: Option<CatalogStart>,
}

/// Respuesta de `model_catalog`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogDto {
    pub schema_version: u32,
    pub knowledge_version: String,
    pub knowledge_gathered_on: String,
    /// Respuestas con las que se ha ordenado, y los usos que cuentan.
    pub answers: Answers,
    pub effective_uses: Vec<Use>,
    /// Reglas declaradas del recomendador (Avanzado).
    pub rules: Vec<UiText>,
    /// En el orden del recomendador.
    pub rows: Vec<CatalogRowDto>,
    /// Modelos que la app no ofrece, con su motivo (Avanzado).
    pub excluded_models: Vec<ExcludedModelDto>,
}

/// Construye el catálogo a partir de la evaluación del recomendador (PURO).
pub fn build_catalog(recommendation: &RecommendationDto) -> ModelCatalogDto {
    let rows = recommendation
        .ranking
        .iter()
        .filter_map(|candidate| {
            let variant = VARIANTS.iter().find(|v| v.id == candidate.variant_id)?;
            let start = candidate.eligible.then_some(if candidate.present {
                CatalogStart::StartWithThis
            } else {
                CatalogStart::InstallAndStart
            });
            Some(CatalogRowDto {
                fit: fit_of(candidate),
                candidate: candidate.clone(),
                uses: uses_of(variant),
                variant_note: variant_note(variant, VARIANTS, VARIANT_NOTES),
                start,
            })
        })
        .collect();
    ModelCatalogDto {
        schema_version: SCHEMA_VERSION,
        knowledge_version: recommendation.knowledge_version.clone(),
        knowledge_gathered_on: recommendation.knowledge_gathered_on.clone(),
        answers: recommendation.answers.clone(),
        effective_uses: recommendation.effective_uses.clone(),
        rules: recommendation.rules.clone(),
        rows,
        excluded_models: recommendation.excluded_models.clone(),
    }
}

/// Comando IPC: el catálogo ordenado para las respuestas dadas, con el
/// veredicto de este equipo. Solo lectura.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_catalog(
    app: tauri::AppHandle,
    cache: tauri::State<'_, crate::system::cache::SystemFactsCache>,
    store: tauri::State<'_, super::store::ProfileStore>,
    strata_store: tauri::State<'_, super::strata_service::StrataProfileStore>,
    storage: tauri::State<'_, std::sync::Arc<crate::storage::StorageState>>,
    folders_store: tauri::State<'_, super::model_folders::ModelFoldersStore>,
    answers: Answers,
) -> Result<ModelCatalogDto, ModelInventoryError> {
    let evaluation = super::model_inventory::evaluate_here(
        &app,
        &cache,
        &store,
        &strata_store,
        &storage,
        &folders_store,
        &answers,
    )
    .await?;
    Ok(build_catalog(&evaluation.recommendation))
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("modelStudio.variant.undocumented", &[]),
    UiCode::new("modelStudio.variant.lighterFasterSpill", &[]),
    UiCode::new("modelStudio.variant.closerSlowerSpill", &[]),
    UiCode::new("modelStudio.variant.lighterFaster", &[]),
    UiCode::new("modelStudio.variant.closerSlower", &[]),
    UiCode::new("modelStudio.variant.istaFastest", &[]),
    UiCode::new("modelStudio.variant.istaFast", &[]),
    UiCode::new("modelStudio.variant.istaGood", &[]),
    UiCode::new("modelStudio.variant.istaBest", &[]),
    UiCode::new("modelStudio.variant.unsloth", &[("gb", ParamKind::Number)]),
    UiCode::new(
        "modelStudio.variant.unslothReference",
        &[("gb", ParamKind::Number)],
    ),
    UiCode::new("modelStudio.variant.smallest", &[]),
    UiCode::new("modelStudio.variant.lessCardMemory", &[]),
    UiCode::new("modelStudio.variant.nvidiaBest", &[]),
    UiCode::new("modelStudio.variant.nvidiaOwn", &[]),
    UiCode::new("modelStudio.variant.nvidiaShort", &[]),
    UiCode::new("modelStudio.variant.planned", &[("gb", ParamKind::Number)]),
    UiCode::new(
        "modelStudio.variant.plannedClosest",
        &[("gb", ParamKind::Number)],
    ),
    UiCode::new("modelStudio.variant.lossless", &[]),
    UiCode::new("modelStudio.variant.flagship", &[]),
    UiCode::new("modelStudio.variant.compactFast", &[]),
    UiCode::new("modelStudio.variant.keepsResults", &[]),
    UiCode::new("modelStudio.variant.basicSupport", &[]),
];

#[cfg(test)]
mod tests;
