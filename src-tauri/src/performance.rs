//! Rendimiento (T6, contrato 4.4): a qué velocidad han respondido los modelos
//! en este equipo, según las respuestas ya guardadas.
//!
//! # Solo cifras
//! Lo único que se lee de las conversaciones son sus columnas de métricas, su
//! título y su fecha ([`StorageState::performance_rows`]): nunca lo que se
//! preguntó ni lo que respondió el modelo. Solo lectura: nada cambia en la base.
//!
//! # Una sola velocidad
//! La de un modelo es la que usa el recomendador (D3): mismas filas, mismos
//! perfiles y la misma cuenta ([`recommender::habitual_speed`]). El desglose
//! por perfil aplica esa cuenta a las respuestas de cada perfil. Lo que se midió
//! en otro equipo no entra en ella ([`MeasuredHere`], T11).
//!
//! # Lo que falta, falta
//! Un total (tokens, duración) solo se da si TODAS sus respuestas traen el
//! dato: uno incompleto parecería una cifra más baja, no una cifra a medias.
//!
//! [`recommender::habitual_speed`]: crate::engines::recommender::habitual_speed

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use crate::engines::machine_log::{MeasuredHere, measured_here};
use crate::engines::model_inventory::{SavedProfiles, saved_profiles};
use crate::engines::model_knowledge::{VARIANTS, Variant, base_by_id};
use crate::engines::recommender::{
    self, MEASURED_MIN_ANSWERS, MEASURED_MIN_TOKENS, MEASURED_WINDOW, ProfileVariant, SpeedSample,
};
use crate::storage::ipc::PerformanceRows;
use crate::storage::store::{AnswerMetricsRow, ConversationHeaderRow};
use crate::storage::{MessageStatus, StorageState};
use crate::system::cache::SystemFactsCache;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceReportDto {
    pub summary: PerformanceSummaryDto,
    pub rule: SpeedRuleDto,
    /// Los reconocidos primero; dentro, de más a menos rápido, y al final los
    /// que aún no tienen respuestas suficientes.
    pub models: Vec<ModelSpeedDto>,
    /// Con alguna respuesta completa o fallida, de la más nueva a la más antigua.
    pub conversations: Vec<ConversationSpeedDto>,
    /// Respuestas completas de otro equipo, o de otra tarjeta: no cuentan para la
    /// velocidad.
    pub elsewhere: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceSummaryDto {
    /// Respuestas completas.
    pub answers: usize,
    /// De ellas, las que traen velocidad.
    pub measured: usize,
    /// Con error o cortadas.
    pub failed: usize,
    /// Detenidas por el usuario.
    pub cancelled: usize,
    /// Lo que tarda el motor en leer la pregunta: mediana de las últimas
    /// [`MEASURED_WINDOW`], con [`MEASURED_MIN_ANSWERS`] como mínimo. NO es el
    /// tiempo hasta la primera palabra, que no se guarda (D5).
    pub prompt_read_ms_median: Option<f64>,
}

/// Con qué regla se calcula la velocidad (la del recomendador).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedRuleDto {
    pub min_answers: usize,
    pub window: usize,
    pub min_tokens: i64,
}

/// Velocidad de un grupo de respuestas.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSpeedDto {
    /// Respuestas completas.
    pub answers: usize,
    /// Las usadas para la velocidad.
    pub counted: usize,
    /// Mediana de `counted` (tokens/s, un decimal).
    pub tokens_per_second: Option<f64>,
    /// ¿Llega al mínimo? Si no, la cifra es solo informativa.
    pub enough: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSpeedDto {
    pub key: String,
    /// El del catálogo («gpt-oss 20B»); si no se reconoce, el que dio el
    /// motor, tal cual. `None` = la respuesta no dice con qué modelo se hizo.
    pub name: Option<String>,
    /// La versión exacta del catálogo («gpt-oss 20B MXFP4»), para Avanzado.
    pub label: Option<&'static str>,
    /// ¿Es un modelo del catálogo?
    pub recognized: bool,
    pub engine: Option<&'static str>,
    #[serde(flatten)]
    pub speed: GroupSpeedDto,
    pub profiles: Vec<ProfileSpeedDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSpeedDto {
    /// `None` = la respuesta no guarda con qué perfil se hizo.
    pub id: Option<String>,
    /// `None` con `id` = el perfil ya no existe.
    pub name: Option<String>,
    #[serde(flatten)]
    pub speed: GroupSpeedDto,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSpeedDto {
    pub id: String,
    pub title: String,
    /// Los que contestaron, del que más al que menos. Vacío = no se guardó cuál fue.
    pub models: Vec<ConversationModelDto>,
    pub created_at_ms: i64,
    pub answers: usize,
    pub failed: usize,
    pub completion_tokens: Option<i64>,
    /// Mediana de sus respuestas con velocidad (sin mínimo: describe lo que
    /// pasó en ella, no lo que cabe esperar).
    pub tokens_per_second: Option<f64>,
    /// Lectura + escritura de sus respuestas.
    pub duration_ms: Option<f64>,
}

/// Un modelo, con los mismos nombres que en [`ModelSpeedDto`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationModelDto {
    pub name: String,
    pub label: Option<&'static str>,
}

/// De qué modelo es una respuesta: el del catálogo o el nombre que dio el motor.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ModelKey {
    Known(&'static str),
    Other(Option<String>),
}

fn model_key(profile: Option<&str>, model: Option<&str>, variants: &[ProfileVariant]) -> ModelKey {
    match recommender::row_variant(profile, model, variants) {
        Some(id) => ModelKey::Known(id),
        None => ModelKey::Other(model.map(str::to_string)),
    }
}

impl ModelKey {
    fn variant(&self) -> Option<&'static Variant> {
        match self {
            Self::Known(id) => VARIANTS.iter().find(|variant| variant.id == *id),
            Self::Other(_) => None,
        }
    }

    fn name(&self) -> Option<String> {
        let base = self.variant().and_then(|variant| base_by_id(variant.base));
        match (base, self) {
            (Some(base), _) => Some(base.name.to_string()),
            (None, Self::Other(name)) => name.clone(),
            (None, Self::Known(_)) => None,
        }
    }
}

/// Respuestas de un grupo: cuántas completas y las que traen velocidad.
#[derive(Default)]
struct Group<'a> {
    answers: usize,
    samples: Vec<&'a SpeedSample>,
}

impl Group<'_> {
    fn speed(&self) -> GroupSpeedDto {
        let speed = recommender::habitual_speed(self.samples.iter().copied());
        GroupSpeedDto {
            answers: self.answers,
            counted: speed.map_or(0, |s| s.answers),
            tokens_per_second: speed.map(|s| s.tokens_per_second),
            enough: speed.is_some_and(|s| s.counts),
        }
    }
}

/// Perfil guardado: `(id, nombre, motor)`.
type ProfileName<'a> = (&'a str, &'a str, &'static str);

fn profile_names(profiles: &SavedProfiles) -> Vec<ProfileName<'_>> {
    use crate::engines::{basalt, llama, strata};
    let basalt = profiles
        .basalt
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str(), basalt::ENGINE_ID));
    let strata = profiles
        .strata
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str(), strata::ENGINE_ID));
    let llama = profiles
        .llama
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str(), llama::ENGINE_ID));
    basalt.chain(strata).chain(llama).collect()
}

/// Lo de este equipo: `answers` y `samples` ya vienen sin lo de los demás.
fn models(
    answers: &[&AnswerMetricsRow],
    samples: &[SpeedSample],
    profiles: &SavedProfiles,
) -> Vec<ModelSpeedDto> {
    let variants = profiles.variants();
    let names = profile_names(profiles);
    // Modelo → perfil → sus respuestas.
    let mut groups: BTreeMap<ModelKey, BTreeMap<Option<&str>, Group<'_>>> = BTreeMap::new();
    for row in answers {
        let profile = row.profile_id.as_deref();
        let key = model_key(profile, row.model_id.as_deref(), &variants);
        groups
            .entry(key)
            .or_default()
            .entry(profile)
            .or_default()
            .answers += 1;
    }
    for sample in samples {
        let profile = sample.profile_id.as_deref();
        let key = model_key(profile, sample.model_id.as_deref(), &variants);
        // Una respuesta que terminó entre las dos lecturas: la próxima vez.
        if let Some(group) = groups.get_mut(&key).and_then(|by| by.get_mut(&profile)) {
            group.samples.push(sample);
        }
    }

    let mut models: Vec<ModelSpeedDto> = groups
        .into_iter()
        .map(|(key, by_profile)| {
            let whole = Group {
                answers: by_profile.values().map(|group| group.answers).sum(),
                samples: by_profile
                    .values()
                    .flat_map(|group| group.samples.iter().copied())
                    .collect(),
            };
            let saved = |id: &str| names.iter().find(|(known, _, _)| *known == id);
            let mut engines: Vec<&'static str> = by_profile
                .keys()
                .filter_map(|id| id.and_then(saved).map(|(_, _, engine)| *engine))
                .collect();
            engines.dedup();
            let mut profiles: Vec<ProfileSpeedDto> = by_profile
                .iter()
                .map(|(id, group)| ProfileSpeedDto {
                    id: id.map(str::to_string),
                    name: id.and_then(saved).map(|(_, name, _)| name.to_string()),
                    speed: group.speed(),
                })
                .collect();
            profiles.sort_by(|a, b| faster_first(&a.speed, &b.speed));
            let variant = key.variant();
            ModelSpeedDto {
                key: match &key {
                    ModelKey::Known(id) => id.to_string(),
                    ModelKey::Other(name) => {
                        format!("other:{}", name.as_deref().unwrap_or_default())
                    }
                },
                name: key.name(),
                label: variant.map(|v| v.label),
                recognized: variant.is_some(),
                engine: match (variant, engines.as_slice()) {
                    (Some(variant), _) => Some(recommender::engine_of(variant).0),
                    (None, [engine]) => Some(*engine),
                    // Sin perfil guardado, o con motores distintos: no se sabe.
                    (None, _) => None,
                },
                speed: whole.speed(),
                profiles,
            }
        })
        .collect();
    models.sort_by(|a, b| {
        b.recognized
            .cmp(&a.recognized)
            .then_with(|| faster_first(&a.speed, &b.speed))
    });
    models
}

/// Con respuestas suficientes delante; dentro, de más a menos rápido; a
/// igualdad, con más respuestas.
fn faster_first(a: &GroupSpeedDto, b: &GroupSpeedDto) -> std::cmp::Ordering {
    let speed = |group: &GroupSpeedDto| group.tokens_per_second.unwrap_or(0.0);
    b.enough
        .cmp(&a.enough)
        .then_with(|| speed(b).total_cmp(&speed(a)))
        .then_with(|| b.answers.cmp(&a.answers))
}

fn completed(row: &AnswerMetricsRow) -> bool {
    row.status == MessageStatus::Completed
}

/// Con error o cortada (lo que el chat llama «No se completó» y «Se cortó»).
fn failed(row: &AnswerMetricsRow) -> bool {
    matches!(
        row.status,
        MessageStatus::Failed | MessageStatus::Disconnected
    )
}

/// Un tiempo que se puede sumar.
fn elapsed(ms: Option<f64>) -> Option<f64> {
    ms.filter(|ms| ms.is_finite() && *ms >= 0.0)
}

fn speed_of(row: &AnswerMetricsRow) -> Option<f64> {
    row.tokens_per_second
        .filter(|speed| speed.is_finite() && *speed > 0.0)
}

fn summary(answers: &[AnswerMetricsRow], here: &MeasuredHere) -> PerformanceSummaryDto {
    let count =
        |of: &dyn Fn(&AnswerMetricsRow) -> bool| answers.iter().filter(|row| of(row)).count();
    // `answers` va de la más reciente a la más antigua.
    let reads: Vec<f64> = answers
        .iter()
        .filter(|row| completed(row) && here.includes(row.created_at_ms))
        .filter_map(|row| elapsed(row.prompt_ms))
        .take(MEASURED_WINDOW)
        .collect();
    PerformanceSummaryDto {
        answers: count(&completed),
        measured: count(&|row| completed(row) && speed_of(row).is_some()),
        failed: count(&failed),
        cancelled: count(&|row| row.status == MessageStatus::Cancelled),
        prompt_read_ms_median: if reads.len() >= MEASURED_MIN_ANSWERS {
            recommender::median(reads).map(one_decimal)
        } else {
            None
        },
    }
}

fn one_decimal(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// Los modelos de unas respuestas, del que más contestó al que menos; a igualdad, por orden de
/// llegada. De la que no dice cuál fue no se pone nada.
fn answered_by(
    answers: &[&AnswerMetricsRow],
    variants: &[ProfileVariant],
) -> Vec<ConversationModelDto> {
    let mut count: Vec<(ModelKey, usize)> = Vec::new();
    for row in answers.iter().filter(|row| completed(row) || failed(row)) {
        let key = model_key(row.profile_id.as_deref(), row.model_id.as_deref(), variants);
        match count.iter_mut().find(|(known, _)| *known == key) {
            Some((_, times)) => *times += 1,
            None => count.push((key, 1)),
        }
    }
    count.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
    let named = count.iter().filter_map(|(key, _)| {
        Some(ConversationModelDto {
            name: key.name()?,
            label: key.variant().map(|variant| variant.label),
        })
    });
    named.collect()
}

/// `None` sin respuestas completas ni fallidas: no hay nada que contar.
fn conversation(
    header: &ConversationHeaderRow,
    answers: &[&AnswerMetricsRow],
    variants: &[ProfileVariant],
) -> Option<ConversationSpeedDto> {
    let done: Vec<&AnswerMetricsRow> = answers.iter().copied().filter(|r| completed(r)).collect();
    let failures = answers.iter().filter(|row| failed(row)).count();
    if done.is_empty() && failures == 0 {
        return None;
    }
    // Con una sola respuesta sin el dato, no hay total. Sin respuestas, tampoco.
    let tokens: Option<Vec<i64>> = done.iter().map(|row| row.completion_tokens).collect();
    let times: Option<Vec<f64>> = done
        .iter()
        .map(|row| Some(elapsed(row.prompt_ms)? + elapsed(row.predicted_ms)?))
        .collect();
    Some(ConversationSpeedDto {
        id: header.id.clone(),
        title: header.title.clone(),
        models: answered_by(answers, variants),
        created_at_ms: header.created_at_ms,
        answers: done.len(),
        failed: failures,
        completion_tokens: tokens
            .filter(|all| !all.is_empty())
            .map(|all| all.iter().sum()),
        tokens_per_second: recommender::median(done.iter().filter_map(|r| speed_of(r)).collect())
            .map(one_decimal),
        duration_ms: times
            .filter(|all| !all.is_empty())
            .map(|all| one_decimal(all.iter().sum())),
    })
}

/// Las conversaciones con algo que contar, con su cabecera.
fn conversations<'a>(
    rows: &'a PerformanceRows,
    profiles: &SavedProfiles,
) -> Vec<(&'a ConversationHeaderRow, ConversationSpeedDto)> {
    let variants = profiles.variants();
    let mut answers: BTreeMap<&str, Vec<&AnswerMetricsRow>> = BTreeMap::new();
    for row in &rows.answers {
        answers
            .entry(row.conversation_id.as_str())
            .or_default()
            .push(row);
    }
    rows.conversations
        .iter()
        .filter_map(|header| {
            let answers = answers.get(header.id.as_str())?;
            Some((header, conversation(header, answers, &variants)?))
        })
        .collect()
}

/// Núcleo puro del informe.
fn compose(
    rows: &PerformanceRows,
    profiles: &SavedProfiles,
    here: &MeasuredHere,
) -> PerformanceReportDto {
    let samples: Vec<SpeedSample> = rows
        .speeds
        .iter()
        .filter(|row| here.includes(row.created_at_ms))
        .cloned()
        .map(SpeedSample::from)
        .collect();
    let (own, elsewhere): (Vec<_>, Vec<_>) = rows
        .answers
        .iter()
        .filter(|row| completed(row))
        .partition(|row| here.includes(row.created_at_ms));
    PerformanceReportDto {
        elsewhere: elsewhere.len(),
        summary: summary(&rows.answers, here),
        rule: SpeedRuleDto {
            min_answers: MEASURED_MIN_ANSWERS,
            window: MEASURED_WINDOW,
            min_tokens: MEASURED_MIN_TOKENS,
        },
        models: models(&own, &samples, profiles),
        conversations: conversations(rows, profiles)
            .into_iter()
            .map(|(_, dto)| dto)
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// CSV
// ---------------------------------------------------------------------------

/// Idioma del archivo: decide los separadores que espera la hoja de cálculo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CsvLanguage {
    Es,
    En,
}

/// Cómo se escribe el archivo. Los rótulos los pone la interfaz, que es la
/// que sabe de idiomas (T3b, D6).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvRequestDto {
    pub language: CsvLanguage,
    pub dialog_title: String,
    pub file_name: String,
    pub file_type: String,
    pub columns: CsvColumnsDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvColumnsDto {
    pub title: String,
    pub model: String,
    pub date: String,
    pub answers: String,
    pub failed: String,
    pub tokens: String,
    pub speed: String,
    pub seconds: String,
}

/// Archivo guardado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvSavedDto {
    pub path: String,
    pub conversations: usize,
}

/// Celda de texto, siempre entre comillas. Una hoja de cálculo ejecuta como
/// fórmula lo que empieza por `=`, `+`, `-` o `@` (también tras un espacio o
/// un tabulador, y en sus formas anchas): el apóstrofo la deja en texto.
fn text_cell(text: &str) -> String {
    let formula = text.trim_start().starts_with([
        '=', '+', '-', '@', '\u{FF1D}', '\u{FF0B}', '\u{FF0D}', '\u{FF20}',
    ]) || text.starts_with(['\t', '\r', '\n']);
    format!(
        "\"{}{}\"",
        if formula { "'" } else { "" },
        text.replace('"', "\"\"")
    )
}

fn compose_csv(
    rows: &PerformanceRows,
    profiles: &SavedProfiles,
    request: &CsvRequestDto,
) -> (String, usize) {
    let separator = match request.language {
        CsvLanguage::Es => ";",
        CsvLanguage::En => ",",
    };
    // Sin dato, la celda queda vacía.
    let decimal = |value: Option<f64>| {
        let text = value.map_or_else(String::new, |value| format!("{value:.1}"));
        match request.language {
            CsvLanguage::Es => text.replace('.', ","),
            CsvLanguage::En => text,
        }
    };
    let columns = &request.columns;
    let mut lines = vec![
        [
            &columns.title,
            &columns.model,
            &columns.date,
            &columns.answers,
            &columns.failed,
            &columns.tokens,
            &columns.speed,
            &columns.seconds,
        ]
        .map(|name| text_cell(name))
        .join(separator),
    ];
    let conversations = conversations(rows, profiles);
    lines.extend(conversations.iter().map(|(header, row)| {
        let models: Vec<&str> = row
            .models
            .iter()
            .map(|model| model.label.unwrap_or(&model.name))
            .collect();
        [
            text_cell(&row.title),
            text_cell(&models.join(", ")),
            header.created_local.clone(),
            row.answers.to_string(),
            row.failed.to_string(),
            row.completion_tokens
                .map_or_else(String::new, |tokens| tokens.to_string()),
            decimal(row.tokens_per_second),
            decimal(row.duration_ms.map(|ms| ms / 1000.0)),
        ]
        .join(separator)
    }));
    // La marca inicial es la que hace que Excel lea bien las tildes.
    (
        format!("\u{FEFF}{}\r\n", lines.join("\r\n")),
        conversations.len(),
    )
}

fn write_csv(path: &Path, text: &str) -> Result<(), UiText> {
    std::fs::write(path, text)
        .map_err(|error| UiText::new("performance.error.write").text("error", error.to_string()))
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

fn read_rows(storage: &StorageState) -> Result<PerformanceRows, UiText> {
    storage
        .performance_rows(recommender::SPEED_SAMPLES_READ)
        .map_err(|error| UiText::new("performance.error.storage").text("code", error.code))
}

fn task_failed(error: impl std::fmt::Display) -> UiText {
    UiText::new("performance.error.failed").text("error", error.to_string())
}

/// Los perfiles guardados: dicen de qué modelo es una respuesta que solo guarda su perfil.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
fn all_profiles(app: &impl Manager<tauri::Wry>) -> SavedProfiles {
    saved_profiles(
        &app.state::<crate::engines::store::ProfileStore>(),
        &app.state::<crate::engines::strata_service::StrataProfileStore>(),
        &app.state::<crate::engines::llama::LlamaProfileStore>(),
    )
}

/// Comando IPC: el informe. Solo lectura.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn performance_report(
    app: tauri::AppHandle,
    storage: State<'_, Arc<StorageState>>,
    facts_cache: State<'_, SystemFactsCache>,
) -> Result<PerformanceReportDto, UiText> {
    let storage = Arc::clone(&storage);
    // Sin saber qué equipo es, cuenta todo.
    let facts = crate::system::ipc::resolve_system_facts(&app, &facts_cache, false).await;
    tauri::async_runtime::spawn_blocking(move || {
        let here = facts.map_or_else(
            |_| MeasuredHere::default(),
            |found| measured_here(&app, &found.facts),
        );
        Ok(compose(&read_rows(&storage)?, &all_profiles(&app), &here))
    })
    .await
    .map_err(task_failed)?
}

/// Comando IPC: pregunta dónde guardar el CSV de las conversaciones y lo
/// escribe. `None` = se canceló. La ruta solo puede salir del diálogo nativo,
/// que abre Rust: la interfaz no elige rutas ni necesita permisos nuevos.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn performance_export_csv(
    window: tauri::WebviewWindow,
    storage: State<'_, Arc<StorageState>>,
    request: CsvRequestDto,
) -> Result<Option<CsvSavedDto>, UiText> {
    use tauri_plugin_dialog::DialogExt;
    let storage = Arc::clone(&storage);
    tauri::async_runtime::spawn_blocking(move || {
        // Antes de preguntar: si no se puede leer, no se hace elegir en balde.
        let (text, conversations) =
            compose_csv(&read_rows(&storage)?, &all_profiles(&window), &request);
        let Some(chosen) = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(&request.dialog_title)
            .set_file_name(&request.file_name)
            .add_filter(&request.file_type, &["csv"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let path = chosen.into_path().map_err(task_failed)?;
        write_csv(&path, &text)?;
        Ok(Some(CsvSavedDto {
            path: path.to_string_lossy().into_owned(),
            conversations,
        }))
    })
    .await
    .map_err(task_failed)?
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("performance.error.storage", &[("code", ParamKind::Text)]),
    UiCode::new("performance.error.write", &[("error", ParamKind::Text)]),
    UiCode::new("performance.error.failed", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests;
