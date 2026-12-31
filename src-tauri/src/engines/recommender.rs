//! T2 (fase 3) — Recomendador de UN motor + UN modelo.
//!
//! Núcleo PURO ([`recommend`]): hechos del equipo + respuestas del
//! cuestionario + tabla de conocimiento ([`super::model_knowledge`]) + lo ya
//! instalado y descargado → recomendación, alternativas, porqués llanos y
//! criterios con su evidencia (Avanzado). Sin red, sin disco: la capa IPC
//! ([`model_recommend`]) reúne los hechos y llama al núcleo.
//!
//! Reglas DECLARADAS (deterministas; se listan también en el resultado,
//! [`RULES`]):
//! 1. Filtros duros — una variante queda FUERA de la recomendación (sale en
//!    el ranking de Avanzado con su motivo) si: el motor no es compatible
//!    con el equipo o no se pudo comprobar (requisitos del manifiesto: SO,
//!    CPU, disco mínimo y acelerador; las dependencias que el instalador y la
//!    preparación resuelven no cuentan); el evaluador de encaje existente
//!    (Basalt: T1.6B, con los tamaños de sección publicados cuando la tabla
//!    los trae; Strata: T1.7B; llama.cpp: [`llama_fit`]) dice que no cabe o no puede estimarlo; o se
//!    SABE que su descarga no cabe en el disco (salvo que ya esté
//!    descargada). Nunca se recomienda algo que no cabe.
//! 2. Encaje con los usos — por cada uso elegido: programar (+2 si la ficha
//!    AFIRMA que sirve para programar o, si ForJalAI lo ha probado con sus
//!    encargos ([`super::model_knowledge::PROVEN`], T12), si acaba bien al
//!    menos la mitad; +1 más si es un modelo especializado
//!    en código), documentos largos (+2 si el contexto máximo DOCUMENTADO es
//!    de al menos 131.072), herramientas y tareas por pasos (+2 si «sí»),
//!    razonar (+2 si «sí»). Conversar no suma (todos conversan). «Sin dato»
//!    suma 0: nunca cuenta como «sí». Un modelo especializado en código con
//!    advertencia documentada fuera del código resta 1 si se eligió algún uso
//!    distinto de programar. Sin usos elegidos = «para todo» (todos los
//!    usos menos las imágenes: pocos modelos las ven, y pedirlas dejaría fuera a los demás).
//!    Entender imágenes (T16) no suma: se exige. Solo se propone un modelo que las vea EN FORJAL
//!    y que quepa, en la memoria y en el disco, con lo que le hace ver; de los que ven, +1 el que
//!    leyó bien la letra pequeña en las pruebas de ForJalAI. Los demás siguen en la lista, detrás, y
//!    se dice por qué.
//! 3. Rapidez — prioridad: medido aquí > publicado por el autor > regla
//!    relativa. Velocidad PUBLICADA ([`super::model_knowledge::PUBLISHED_SPEEDS`]):
//!    nunca es una cifra para este equipo; ordena entre sí los modelos que la
//!    tienen solo si una tarjeta NVIDIA del equipo es de la misma familia que
//!    la de la medición y la comprobación COMPLETA (pesos + caché de
//!    conversación) dice que el modelo cabe entero en sus tarjetas (como en
//!    la medición); va por delante de los que solo tienen la regla relativa.
//!    Lo MEDIDO en este equipo manda: la velocidad de escritura
//!    que AI Workspace guarda por respuesta (mediana de las últimas
//!    [`MEASURED_WINDOW`] respuestas completas de al menos
//!    [`MEASURED_MIN_TOKENS`] tokens de esa variante; con menos de
//!    [`MEASURED_MIN_ANSWERS`] no cuenta: solo se informa en Avanzado). Las
//!    opciones con velocidad medida van delante, de más a menos rápida;
//!    después, las demás por la regla RELATIVA declarada, que decide DÓNDE
//!    VIVEN núcleo, expertos y caché de conversación: todo en las tarjetas
//!    (3) > tarjetas + memoria del equipo (2) > sobre todo memoria del equipo
//!    (1) > con lecturas de disco (0). La tabla n-gram (o el shard Engram)
//!    que el motor lee del disco por diseño es NEUTRA. Basalt: colocación
//!    por secciones del evaluador T1.6B (sin expertos ni caché en RAM = 3;
//!    con ellos = 2); solo sin colocación conocida en una familia que lee
//!    del disco queda en 0 (prudente). Strata: forma documentada del
//!    criterio de memoria de la fila (solo tarjeta = 3; RAM + VRAM, RAM + GPU
//!    o una tarjeta menor ayudada por la RAM = 2; RAM = 1), que no incluye lo
//!    que se lee del SSD.
//!    llama.cpp: cabe entero en las tarjetas que usa ([`llama_cards`]) = 3;
//!    repartido = 2; sin una tarjeta cuya memoria se pueda leer = 1. De estos se
//!    sabe además cuánto leen de la RAM para escribir cada palabra (T12): el que
//!    irá más despacio de lo que se tarda en leerlo ([`SLOW_RAM_READ`]) no suma
//!    nada en «equilibrado» y va detrás de todos en las otras dos, y se avisa. Y de
//!    los que se han probado en el equipo de ForJalAI
//!    ([`super::model_knowledge::TRIED_SPEEDS`]) el nivel sale de lo que corren
//!    allí repartidos igual ([`pace`]), no de dónde viven. El que, cargado, dejaría
//!    libre menos de [`ROOMY_RAM`] pierde un punto en «equilibrado», y se avisa.
//! 4. Calidad — SOLO entre variantes del MISMO modelo y del mismo motor,
//!    y solo con un orden documentado en la misma tabla de la fuente
//!    ([`QUALITY_ORDERS`]); nunca entre modelos distintos.
//! 5. Elección de la variante dentro de cada modelo (por motor): «rápido»:
//!    mayor rapidez, después el orden de velocidad documentado
//!    ([`SPEED_ORDERS`]); «equilibrado»: mayor rapidez, después mayor calidad
//!    documentada; «calidad»: la mayor calidad documentada DENTRO del mejor
//!    nivel de rapidez que alcanza el modelo (nunca una versión que baje de
//!    nivel). Empates: ya descargada > más respuestas en este equipo >
//!    tamaño según la preferencia («calidad»: el archivo mayor; si no, la
//!    descarga menor) > identificador.
//! 6. Orden entre modelos: «rápido»: rapidez, después encaje con los usos;
//!    «equilibrado»: la SUMA de la puntuación de usos + el nivel de rapidez
//!    (0–3, regla 3) y, a igual suma, la rapidez (medido > publicado > regla
//!    relativa); «calidad»: encaje
//!    con los usos, después SOLO el nivel de rapidez (las cifras exactas no
//!    deciden: el desempate es el mayor que cabe). Entre los probados que se leen
//!    según escriben ([`COMFORTABLE_SPEED`]), ni el nivel decide (T12).
//!    Empates: («calidad») a igual tamaño DECLARADO, el ya descargado (no
//!    se propone descargar otro modelo del mismo tamaño) > encaje comprobado
//!    del todo (Basalt: modelo + memoria de la conversación; Strata:
//!    requisito de memoria documentado por su autor) frente a «solo el
//!    modelo» > motor hecho SOLO para la arquitectura de la tarjeta del
//!    equipo (manifiesto: rango de una sola capacidad de cómputo que
//!    coincide con la tarjeta; Basalt = 12.0, Blackwell) > ya descargado >
//!    más respuestas en este equipo > motor ya instalado > tamaño según la
//!    preferencia («rápido»: el que más corre en el equipo de pruebas de ForJalAI;
//!    «equilibrado» y «calidad»: más
//!    parámetros DECLARADOS — regla general «más parámetros suele dar más
//!    calidad», no medida; sin dato, detrás — y después la descarga menor o el archivo mayor) >
//!    identificador.
//!    El ranking de Avanzado sigue este mismo orden: primero la versión
//!    elegida de cada modelo (puesto 1 = la recomendada), después las demás
//!    versiones elegibles sin puesto y al final las excluidas.
//! 7. Recomendación = el primero; alternativas = los dos siguientes (otro
//!    modelo u otro motor), con su diferencia en palabras llanas. Si la
//!    recomendación exige descargar y hay una opción YA DESCARGADA elegible
//!    (aunque sea otra versión del mismo modelo), la primera de ellas en el
//!    orden del ranking aparece siempre entre las alternativas (ocupa el
//!    segundo hueco), y su diferencia empieza por «Ya lo tienes descargado:
//!    puedes empezar ahora».

use serde::{Deserialize, Serialize};

use crate::ui_text::{Cite, UiText};
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

use super::gguf::{GgufInfo, GgufProblem};
use super::guided::{FitVerdict as BasaltVerdict, GuidedProposalInput, PlanLevel, propose};
use super::manifest::{EngineManifest, RequirementKind};
use super::model_knowledge::{
    BaseModel, Download, EXCLUDED, Engine, Evidence, Fact, GATHERED_ON, GgufDownload,
    KNOWLEDGE_VERSION, PROVEN, Proven, VARIANTS, Variant,
};
use super::requirements::RequirementStatus;
use super::strata_models::{FitVerdict as StrataVerdict, MemoryCriterion, StrataModelRow};
use super::system_facts::{
    ModelHeaderCheck, ModelHeaderEvidence, ModelSection, SystemFacts, VolumeKind,
};

// ---------------------------------------------------------------------------
// Entradas
// ---------------------------------------------------------------------------

/// Usos del cuestionario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Use {
    /// Conversar y escribir.
    Chat,
    /// Programar.
    Coding,
    /// Leer documentos largos.
    Documents,
    /// Herramientas y tareas por pasos.
    Agents,
    /// Razonar y resolver problemas.
    Reasoning,
    /// Entender imágenes: fotos, capturas y papeles escaneados (T16).
    Images,
}

/// Los usos de «para todo». Las imágenes no están: hay que pedirlas.
pub const ALL_USES: [Use; 5] = [
    Use::Chat,
    Use::Coding,
    Use::Documents,
    Use::Agents,
    Use::Reasoning,
];

/// Preferencia del cuestionario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Preference {
    Fast,
    Balanced,
    Quality,
}

/// Respuestas del cuestionario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answers {
    /// Usos elegidos; vacío = «para todo».
    pub uses: Vec<Use>,
    pub preference: Preference,
}

impl Answers {
    /// Sin cuestionario: «para todo», equilibrado.
    pub fn for_everything() -> Self {
        Self {
            uses: Vec::new(),
            preference: Preference::Balanced,
        }
    }

    /// Usos efectivos: ordenados, sin repetidos; vacío → todos.
    pub fn effective_uses(&self) -> Vec<Use> {
        let mut uses = self.uses.clone();
        uses.sort();
        uses.dedup();
        if uses.is_empty() {
            ALL_USES.to_vec()
        } else {
            uses
        }
    }
}

/// Paquete `.basalt` ya presente en el equipo (escaneo de T1.6: carpetas de
/// los perfiles y `models/` de la app).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentBasalt {
    /// Nombre del archivo sin extensión.
    pub stem: String,
    pub size_bytes: Option<u64>,
    pub path: String,
    /// Cabecera comprobada (magia `BASALTMF` + versión 2).
    pub header_verified: bool,
    /// Tamaños de sección leídos de SU cabecera (`None` = no legibles).
    pub sections: Option<Vec<ModelSection>>,
}

/// Un `.gguf` encontrado y lo que dice su cabecera (T7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GgufFile {
    pub file: super::guided::ScannedModel,
    pub header: Result<GgufInfo, GgufProblem>,
}

impl GgufFile {
    /// ¿Es este archivo de la tabla, entero? (Nombre, tamaño publicado y
    /// cabecera, como con los de Basalt.)
    pub fn is(&self, pack: &GgufDownload) -> bool {
        self.header.is_ok()
            && self.file.size_bytes == Some(pack.size_bytes)
            && has_name(&self.file.path, pack.file)
    }
}

/// ¿Se llama así el archivo? (Windows no distingue mayúsculas.)
pub(crate) fn has_name(path: &std::path::Path, name: &str) -> bool {
    path.file_name()
        .and_then(|found| found.to_str())
        .is_some_and(|found| found.eq_ignore_ascii_case(name))
}

/// Una respuesta con velocidad medida (fila de la base de conversaciones).
#[derive(Debug, Clone, PartialEq)]
pub struct SpeedSample {
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    /// Velocidad de escritura que devolvió el motor (tokens/s).
    pub tokens_per_second: f64,
    pub completion_tokens: Option<i64>,
    pub created_at_ms: i64,
}

impl From<crate::storage::store::SpeedSampleRow> for SpeedSample {
    fn from(row: crate::storage::store::SpeedSampleRow) -> Self {
        Self {
            profile_id: row.profile_id,
            model_id: row.model_id,
            tokens_per_second: row.tokens_per_second,
            completion_tokens: row.completion_tokens,
            created_at_ms: row.created_at_ms,
        }
    }
}

/// Perfil guardado → variante de la tabla A (lo resuelve la capa IPC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileVariant {
    pub profile_id: String,
    pub variant_id: String,
}

/// Respuestas mínimas para que cuente lo medido.
pub const MEASURED_MIN_ANSWERS: usize = 3;
/// Respuestas más recientes que se tienen en cuenta.
pub const MEASURED_WINDOW: usize = 20;
/// Tokens mínimos de una respuesta para que su velocidad cuente (las muy
/// cortas dan cifras poco representativas).
pub const MEASURED_MIN_TOKENS: i64 = 16;

/// Velocidad medida en este equipo para una variante.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuredSpeedDto {
    pub variant_id: String,
    /// Mediana (tokens/s, un decimal).
    pub tokens_per_second: f64,
    /// Respuestas usadas.
    pub answers: usize,
    /// Mínimo para que cuente ([`MEASURED_MIN_ANSWERS`]).
    pub min_answers: usize,
    /// ¿Llega al mínimo? Si no, solo se informa (Avanzado) y no cambia nada.
    pub counts: bool,
    pub first_at_ms: i64,
    pub last_at_ms: i64,
}

fn normalize_model_id(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// El nombre con el que cada variante aparece como `model_id` en las respuestas:
/// Basalt y llama.cpp, el del archivo; Strata, `familia-modelo` en minúsculas.
fn served_name(variant: &Variant) -> String {
    match &variant.download {
        Download::BasaltPack(pack) => pack.file_stem.to_string(),
        Download::Gguf(pack) => pack.file_stem.to_string(),
        Download::StrataInstaller { family, model, .. } => {
            format!("{family}-{model}").to_lowercase()
        }
    }
}

/// Variante de una respuesta: por su perfil (si sigue guardado) o, si no,
/// por el `model_id` (solo si no hay duda). Sin variante: no cuenta.
fn sample_variant(sample: &SpeedSample, profiles: &[ProfileVariant]) -> Option<&'static str> {
    row_variant(
        sample.profile_id.as_deref(),
        sample.model_id.as_deref(),
        profiles,
    )
}

pub(crate) fn row_variant(
    profile_id: Option<&str>,
    model_id: Option<&str>,
    profiles: &[ProfileVariant],
) -> Option<&'static str> {
    if let Some(profile) = profile_id
        && let Some(found) = profiles.iter().find(|p| p.profile_id == profile)
    {
        return VARIANTS
            .iter()
            .find(|v| v.id == found.variant_id)
            .map(|v| v.id);
    }
    let model_id = model_id?;
    let key = normalize_model_id(model_id);
    let matches: Vec<&Variant> = VARIANTS
        .iter()
        .filter(|v| normalize_model_id(&served_name(v)) == key)
        .collect();
    match matches[..] {
        [only] => Some(only.id),
        // El mismo archivo en dos motores: cada uno lo llama a su manera.
        _ => matches
            .into_iter()
            .find(|v| served_name(v) == model_id)
            .map(|v| v.id),
    }
}

/// Respuestas completas guardadas con una variante (uso en este equipo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantUsage {
    pub variant_id: String,
    pub answers: u32,
}

/// Fila agregada de la base: `(perfil, modelo, respuestas completas)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRow {
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    pub answers: u32,
}

/// Respuestas por variante (misma correspondencia que lo medido: perfil
/// guardado o, si ya no existe, `model_id` con coincidencia única).
pub fn answer_usage(rows: &[UsageRow], profiles: &[ProfileVariant]) -> Vec<VariantUsage> {
    let mut out: Vec<VariantUsage> = Vec::new();
    for row in rows {
        let Some(id) = row_variant(row.profile_id.as_deref(), row.model_id.as_deref(), profiles)
        else {
            continue;
        };
        match out.iter_mut().find(|u| u.variant_id == id) {
            Some(usage) => usage.answers = usage.answers.saturating_add(row.answers),
            None => out.push(VariantUsage {
                variant_id: id.to_string(),
                answers: row.answers,
            }),
        }
    }
    out.sort_by(|a, b| a.variant_id.cmp(&b.variant_id));
    out
}

/// Mediana de lo medido en un grupo de respuestas (regla 3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HabitualSpeed {
    /// Tokens/s, un decimal.
    pub tokens_per_second: f64,
    /// Respuestas usadas (como mucho [`MEASURED_WINDOW`]).
    pub answers: usize,
    /// ¿Llega a [`MEASURED_MIN_ANSWERS`]?
    pub counts: bool,
    pub first_at_ms: i64,
    pub last_at_ms: i64,
}

/// Mediana; `None` sin valores.
pub(crate) fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    match values.len() {
        0 => None,
        n if n % 2 == 1 => Some(values[n / 2]),
        n => Some((values[n / 2 - 1] + values[n / 2]) / 2.0),
    }
}

/// La ÚNICA cuenta de la velocidad de un grupo de respuestas: la usan el
/// recomendador ([`measured_speeds`]) y Rendimiento (T6, D3). Deja fuera las
/// cortas, las que no dicen cuántos tokens escribieron y las de velocidad no
/// válida; de las demás, la mediana de las más recientes. `None` = ninguna.
pub fn habitual_speed<'a>(
    samples: impl IntoIterator<Item = &'a SpeedSample>,
) -> Option<HabitualSpeed> {
    let mut window: Vec<&SpeedSample> = samples
        .into_iter()
        .filter(|s| {
            s.tokens_per_second.is_finite()
                && s.tokens_per_second > 0.0
                && s.completion_tokens.unwrap_or(0) >= MEASURED_MIN_TOKENS
        })
        .collect();
    // Más recientes primero (desempate estable por velocidad).
    window.sort_by(|a, b| {
        b.created_at_ms
            .cmp(&a.created_at_ms)
            .then(a.tokens_per_second.total_cmp(&b.tokens_per_second))
    });
    window.truncate(MEASURED_WINDOW);
    let speed = median(window.iter().map(|s| s.tokens_per_second).collect())?;
    Some(HabitualSpeed {
        tokens_per_second: (speed * 10.0).round() / 10.0,
        answers: window.len(),
        counts: window.len() >= MEASURED_MIN_ANSWERS,
        first_at_ms: window.last().map_or(0, |s| s.created_at_ms),
        last_at_ms: window.first().map_or(0, |s| s.created_at_ms),
    })
}

/// Mediana por variante de lo medido (regla 3). Puro y determinista.
pub fn measured_speeds(
    samples: &[SpeedSample],
    profiles: &[ProfileVariant],
) -> Vec<MeasuredSpeedDto> {
    let mut groups: std::collections::BTreeMap<&'static str, Vec<&SpeedSample>> =
        std::collections::BTreeMap::new();
    for sample in samples {
        if let Some(id) = sample_variant(sample, profiles) {
            groups.entry(id).or_default().push(sample);
        }
    }
    groups
        .into_iter()
        .filter_map(|(id, group)| {
            let speed = habitual_speed(group)?;
            Some(MeasuredSpeedDto {
                variant_id: id.to_string(),
                tokens_per_second: speed.tokens_per_second,
                answers: speed.answers,
                min_answers: MEASURED_MIN_ANSWERS,
                counts: speed.counts,
                first_at_ms: speed.first_at_ms,
                last_at_ms: speed.last_at_ms,
            })
        })
        .collect()
}

/// Hechos de entrada del núcleo puro.
#[derive(Debug, Clone)]
pub struct RecommendInput<'a> {
    /// `(familia, modelo, contexto)` de las configuraciones de Strata ya
    /// presentes: su contexto manda sobre el de la app.
    pub strata_contexts: &'a [(String, String, u32)],
    pub facts: &'a SystemFacts,
    pub answers: &'a Answers,
    /// Manifiesto de Basalt / Strata (`None` = no disponible: el motor queda
    /// «sin comprobar»).
    pub basalt_manifest: Option<&'a EngineManifest>,
    pub strata_manifest: Option<&'a EngineManifest>,
    /// Volumen de `models/basalt` (donde se descargará).
    pub basalt_disk_free_bytes: Option<u64>,
    pub basalt_disk_kind: Option<VolumeKind>,
    /// Volumen de la carpeta de datos de Strata.
    pub strata_disk_free_bytes: Option<u64>,
    pub present_basalt: &'a [PresentBasalt],
    /// T7: manifiesto de llama.cpp y los `.gguf` encontrados. Se descargan en
    /// el mismo volumen que los de Basalt.
    pub llama_manifest: Option<&'a EngineManifest>,
    pub gguf_files: &'a [GgufFile],
    /// Los modelos (`file_stem`) que ya tienen lo que les hace ver ([`can_see`]).
    pub can_see: &'a [String],
    /// `(familia, modelo)` de Strata ya descargados.
    pub present_strata: &'a [(String, String)],
    /// Motores con instalación hecha por la app (`basalt`, `strata`).
    pub installed_engines: &'a [String],
    /// Velocidades medidas en este equipo ([`measured_speeds`]).
    pub measured: &'a [MeasuredSpeedDto],
    /// Respuestas guardadas por variante ([`answer_usage`]).
    pub usage: &'a [VariantUsage],
}

// ---------------------------------------------------------------------------
// Órdenes documentados entre variantes del MISMO modelo
// ---------------------------------------------------------------------------

/// Orden documentado: `(escala, variante, rango, fuente)`. Solo se comparan
/// rangos de la MISMA escala (una tabla de la fuente); mayor = mejor.
pub type DocumentedOrder = (&'static str, &'static str, u8, Cite);

const SMD: Cite = Cite::with(
    "common.data.literal",
    &[("text", "Strata docs/MODELS.md v0.2.29")],
);
const BQWEN4: Cite = Cite::with(
    "common.data.literal",
    &[(
        "text",
        "Basalt 0.7.2 docs/models/qwen4-35b-a3b.md: MXFP8 «closer to BF16 (KLD 0.0390 against 0.0711) and slower»",
    )],
);
const BDS: Cite = Cite::with(
    "common.data.literal",
    &[(
        "text",
        "Basalt 0.7.2 docs/models/deepseek41.md: IQ2_XXS «closer to BF16, slower when experts spill to disk»",
    )],
);

/// Calidad documentada (mayor = mejor), por escala.
pub const QUALITY_ORDERS: &[DocumentedOrder] = &[
    ("strata-qwen-ista", "strata:qwen/Q2_0", 0, SMD),
    ("strata-qwen-ista", "strata:qwen/IQ2_XS", 1, SMD),
    ("strata-qwen-ista", "strata:qwen/IQ3_XXS", 2, SMD),
    ("strata-qwen-ista", "strata:qwen/IQ3_S", 3, SMD),
    ("strata-qwen36", "strata:qwen36/UD-Q4_K_XL", 0, SMD),
    ("strata-qwen36", "strata:qwen36/UD-Q6_K_XL", 1, SMD),
    ("strata-qwen36", "strata:qwen36/Q8_0", 2, SMD),
    ("strata-gyro", "strata:gyro/Gyro-S", 0, SMD),
    ("strata-gyro", "strata:gyro/Gyro-M", 1, SMD),
    ("strata-nvfp4", "strata:nvfp4/NVFP4", 1, SMD),
    ("strata-nvfp4", "strata:nvfp4/NVFP4-NVIDIA", 0, SMD),
    ("strata-nvfp4", "strata:nvfp4/NVFP4-QAD", 0, SMD),
    ("strata-inkling", "strata:inkling-2-mini/SQ-20", 1, SMD),
    ("strata-inkling", "strata:inkling-2-mini/SQ-15", 0, SMD),
    ("strata-inkling", "strata:inkling-2-mini/SQ-10", 0, SMD),
    (
        "strata-inkling",
        "strata:inkling-2-mini/GSQ-RCO-IQ3_S",
        0,
        SMD,
    ),
    ("strata-inkling", "strata:inkling-2-mini/UD-Q4_K_XL", 0, SMD),
    ("basalt-qwen4", "basalt:Qwen4-35B-A3B-MXFP8", 1, BQWEN4),
    ("basalt-qwen4", "basalt:Qwen4-35B-A3B-NVFP4", 0, BQWEN4),
    (
        "basalt-deepseek41",
        "basalt:DeepSeek-V4.1-Flash-1017-UD-IQ2_XXS",
        1,
        BDS,
    ),
    (
        "basalt-deepseek41",
        "basalt:DeepSeek-V4.1-Flash-1017-UD-IQ1_M",
        0,
        BDS,
    ),
];

/// Velocidad documentada (mayor = más rápida), por escala.
pub const SPEED_ORDERS: &[DocumentedOrder] = &[
    ("strata-qwen-ista", "strata:qwen/Q2_0", 3, SMD),
    ("strata-qwen-ista", "strata:qwen/IQ2_XS", 2, SMD),
    ("strata-qwen-ista", "strata:qwen/IQ3_XXS", 1, SMD),
    ("strata-qwen-ista", "strata:qwen/IQ3_S", 0, SMD),
    ("strata-nvfp4", "strata:nvfp4/NVFP4-QAD", 1, SMD),
    ("strata-nvfp4", "strata:nvfp4/NVFP4", 0, SMD),
    ("strata-nvfp4", "strata:nvfp4/NVFP4-NVIDIA", 0, SMD),
    ("basalt-qwen4", "basalt:Qwen4-35B-A3B-NVFP4", 1, BQWEN4),
    ("basalt-qwen4", "basalt:Qwen4-35B-A3B-MXFP8", 0, BQWEN4),
    (
        "basalt-deepseek41",
        "basalt:DeepSeek-V4.1-Flash-1017-UD-IQ1_M",
        1,
        BDS,
    ),
    (
        "basalt-deepseek41",
        "basalt:DeepSeek-V4.1-Flash-1017-UD-IQ2_XXS",
        0,
        BDS,
    ),
];

fn order_of(orders: &[DocumentedOrder], id: &str) -> Option<(&'static str, u8, Cite)> {
    orders
        .iter()
        .find(|(_, variant, _, _)| *variant == id)
        .map(|(scale, _, rank, source)| (*scale, *rank, *source))
}

/// ¿`a` supera a `b` en el orden documentado (misma escala)?
fn beats(orders: &[DocumentedOrder], a: &str, b: &str) -> bool {
    match (order_of(orders, a), order_of(orders, b)) {
        (Some((sa, ra, _)), Some((sb, rb, _))) => sa == sb && ra > rb,
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Salida
// ---------------------------------------------------------------------------

/// Rapidez relativa declarada (regla 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SpeedTier {
    WithDiskReads,
    MostlyRam,
    CardsAndRam,
    AllInCards,
}

impl SpeedTier {
    fn plain(self) -> UiText {
        UiText::new(match self {
            Self::AllInCards => "recommender.speed.allInCards",
            Self::CardsAndRam => "recommender.speed.cardsAndRam",
            Self::MostlyRam => "recommender.speed.mostlyRam",
            Self::WithDiskReads => "recommender.speed.withDiskReads",
        })
    }
}

/// Estado del motor frente al equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineStatus {
    Compatible,
    Incompatible,
    Unverified,
}

/// Qué hacer para obtener el modelo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum ModelAction {
    /// Descarga de Basalt de la fase 2 (`basalt_model_download`).
    BasaltPack { pack_id: String },
    /// Descarga de Strata de T1.7B (`strata_model_download`).
    StrataModel { family: String, model: String },
    /// GGUF para llama.cpp (mismo comando que los de Basalt).
    GgufModel {
        pack_id: String,
        /// Lo que le falta para ver, si se le van a enseñar imágenes: se baja con él (T16).
        vision_pack_id: Option<String>,
    },
}

/// Un criterio con su valor y su fuente (Avanzado). T3b (4b-1): nombre y
/// valor son códigos de la interfaz; la fuente es una cita (dato).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Criterion {
    pub criterion: UiText,
    pub value: UiText,
    pub source: UiText,
}

/// Velocidad publicada por el autor de la ficha.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedSpeedDto {
    pub tokens_per_second: f64,
    /// Prueba de la ficha (código de la interfaz).
    pub test: UiText,
    /// Equipo y condición de la medición (código de la interfaz).
    pub hardware: UiText,
    pub source: UiText,
    /// ¿Sirve para ordenar en este equipo? (tarjeta de la misma familia y
    /// modelo entero en las tarjetas). Si no, solo se informa.
    pub applies: bool,
    /// Motivo cuando no sirve (código de la interfaz).
    pub not_applied_reason: Option<UiText>,
}

/// Una variante evaluada.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateDto {
    pub variant_id: String,
    pub engine_id: String,
    pub engine_name: String,
    pub base_id: String,
    pub model_name: String,
    pub label: String,
    pub action: ModelAction,
    /// Bytes a descargar (`None` = sin dato).
    pub download_bytes: Option<u64>,
    /// Parte de `download_bytes` que son archivos adicionales al modelo
    /// (`None` = la fuente no los separa o no hay). El resto es el modelo: la
    /// cifra que enseña el progreso de su descarga.
    pub extra_download_bytes: Option<u64>,
    /// Ya descargado (ruta, si se sabe).
    pub present: bool,
    pub present_path: Option<String>,
    /// Avanzado: dónde está y con qué versión publicada coincide.
    pub present_note: Option<UiText>,
    pub engine_installed: bool,
    pub engine_status: EngineStatus,
    pub license_name: String,
    pub license_url: String,
    pub license_standard_open: bool,
    pub model_card: String,
    /// Puede recomendarse (pasa los filtros duros).
    pub eligible: bool,
    /// Motivo llano de la exclusión (si no es elegible).
    pub exclusion: Option<UiText>,
    pub speed_tier: Option<SpeedTier>,
    pub speed_plain: Option<UiText>,
    /// Velocidad medida en este equipo (manda sobre la regla relativa).
    pub measured: Option<MeasuredSpeedDto>,
    /// Velocidad publicada por el autor (no medida aquí).
    pub published: Option<PublishedSpeedDto>,
    /// ¿El motor está hecho solo para la arquitectura de la tarjeta?
    pub engine_for_card: bool,
    /// Tamaño declarado (miles de millones de parámetros); `None` = sin dato.
    pub declared_billions: Option<f64>,
    /// Respuestas completas guardadas con esta variante en este equipo.
    pub answers_here: u32,
    /// ¿El encaje está comprobado DEL TODO? Basalt: pesos + memoria de la
    /// conversación (cifra documentada por token); Strata: requisito de
    /// memoria documentado por su autor para ejecutarlo. `false` = solo el
    /// modelo (Basalt sin cifra de la memoria de la conversación).
    pub fit_complete: bool,
    /// Puesto entre las opciones (1 = la recomendada) si es la versión
    /// elegida de su modelo con ese motor; `None` = otra versión del mismo
    /// modelo que no compite (o excluida).
    pub rank: Option<u32>,
    pub uses_score: i32,
    /// Porqués llanos (Sencillo).
    pub reasons: Vec<UiText>,
    /// Avisos llanos (lo que no se sabe o hay que revisar).
    pub cautions: Vec<UiText>,
    /// T6: memoria que pide, en llano (Basalt: estimación del reparto
    /// propuesto para este equipo; Strata: la cifra de su autor). `None` =
    /// sin cifra.
    pub memory_plain: Option<UiText>,
    /// T6: contexto con el que se pondrá en marcha (tokens). `None` = no se
    /// sabe.
    pub context_tokens: Option<u32>,
    /// El mismo contexto en páginas aproximadas (Sencillo).
    pub context_pages: Option<u32>,
    /// Diferencia frente a la recomendación (solo alternativas): sus partes,
    /// en orden. Si la primera es `recommender.difference.alreadyDownloaded`,
    /// el front la redacta como una sola frase con el resto detrás.
    pub difference: Option<Vec<UiText>>,
    /// Criterios y evidencia (Avanzado).
    pub evidence: Vec<Criterion>,
    /// Lo que lee de la RAM para escribir cada palabra (T12). Solo ordena: no viaja.
    #[serde(skip)]
    pub ram_read_bytes: Option<u64>,
    /// A cuánto escribe en el equipo de pruebas de ForJalAI, repartido como irá aquí (T12). Solo
    /// ordena; Avanzado la enseña entre los criterios.
    #[serde(skip)]
    pub tried_speed: Option<f64>,
    /// Cargado, deja poca RAM para los demás programas (T12). Ordena, y se dice en un aviso.
    #[serde(skip)]
    pub tight: bool,
    /// Se le van a enseñar imágenes y no podrá verlas (T16): no se propone, y se dice en un aviso.
    #[serde(skip)]
    pub blind: bool,
}

/// Con menos RAM libre que esto, abrir el navegador ya se nota. Criterio propio (T12).
const ROOMY_RAM: u64 = 4_000_000_000;

/// Por debajo se espera al modelo: es más o menos lo que se tarda en leer.
const READING_SPEED: f64 = 5.0;
/// A partir de aquí no llega a eso. Medido: una RAM DDR4-3200 de dos módulos da unos 40 GB por
/// segundo con gpt-oss 20B, Ornith 9B y MiniCPM5 2B (T12).
const SLOW_RAM_READ: u64 = 8_000_000_000;
/// Desde aquí se lee según escribe, y más rápido ya no cambia la espera.
const COMFORTABLE_SPEED: f64 = 8.0;

impl CandidateDto {
    /// Va, o irá, más despacio de lo que se tarda en leerlo. Lo medido aquí manda.
    fn is_slow(&self) -> bool {
        match self.measured.as_ref().filter(|it| it.counts) {
            Some(here) => here.tokens_per_second < READING_SPEED,
            None => self
                .ram_read_bytes
                .is_some_and(|bytes| bytes > SLOW_RAM_READ),
        }
    }
}

/// Modelo que la app no ofrece, con su motivo y su fuente (Avanzado).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedModelDto {
    pub what: String,
    pub reason: UiText,
    pub source: UiText,
}

/// Resultado del recomendador.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationDto {
    pub knowledge_version: String,
    /// Fecha en que se tomaron los datos de la tabla.
    pub knowledge_gathered_on: String,
    pub answers: Answers,
    pub effective_uses: Vec<Use>,
    pub recommended: Option<CandidateDto>,
    pub alternatives: Vec<CandidateDto>,
    /// Si no hay recomendación: por qué, en llano.
    pub none_reason: Option<UiText>,
    /// Todas las variantes (elegibles primero, en orden de ranking; después
    /// las excluidas por identificador), para Avanzado.
    pub ranking: Vec<CandidateDto>,
    /// Reglas declaradas (códigos; el texto vive en el diccionario).
    pub rules: Vec<UiText>,
    /// Modelos fuera de la tabla, con su motivo (sin descarga oficial…).
    pub excluded_models: Vec<ExcludedModelDto>,
}

/// Reglas declaradas (las muestra Avanzado). T3b (4b-1): el texto de cada
/// regla vive en el diccionario del front con estos códigos; la redacción
/// en español que estaba aquí se conserva allí palabra por palabra.
pub const RULES: &[&str] = &[
    "recommender.rule.filters",
    "recommender.rule.uses",
    "recommender.rule.speed",
    "recommender.rule.quality",
    "recommender.rule.variant",
    "recommender.rule.order",
    "recommender.rule.alternatives",
];

/// Registro de los textos del recomendador (T3b, 4b-1): cada código con sus
/// datos. Las pruebas exigen que todo lo emitido esté aquí.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &{
    const fn c(code: &'static str) -> UiCode {
        UiCode { code, params: &[] }
    }
    const fn p(code: &'static str, params: &'static [(&'static str, ParamKind)]) -> UiCode {
        UiCode { code, params }
    }
    use ParamKind::{Int, Number, Text, UiText, UiTextList};
    [
        c("recommender.reason.coding"),
        c("recommender.reason.codeSpecialist"),
        p("recommender.reason.longDocuments", &[("pages", Int)]),
        c("recommender.reason.tools"),
        c("recommender.reason.reasoning"),
        c("recommender.reason.tableFromDisk"),
        c("recommender.reason.downloaded"),
        p("recommender.reason.downloadSize", &[("gb", Number)]),
        p("recommender.reason.engineInstalled", &[("engine", Text)]),
        p("recommender.reason.engineForCard", &[("engine", Text)]),
        c("recommender.reason.topPublished"),
        p(
            "recommender.speed.measured",
            &[("tokensPerSecond", Int), ("answers", Int)],
        ),
        c("recommender.speed.allInCards"),
        c("recommender.speed.cardsAndRam"),
        c("recommender.speed.mostlyRam"),
        c("recommender.speed.withDiskReads"),
        p("recommender.memory.cards", &[("cardsGb", Number)]),
        p(
            "recommender.memory.cardsAndRam",
            &[("cardsGb", Number), ("ramGb", Number)],
        ),
        p("recommender.memory.ram", &[("ramGb", Number)]),
        p("recommender.memory.authorTotal", &[("totalGb", Number)]),
        p("recommender.memory.authorRam", &[("ramGb", Number)]),
        p("recommender.memory.authorCards", &[("cardsGb", Number)]),
        p(
            "recommender.memory.authorCardsAndRam",
            &[("cardsGb", Number), ("ramGb", Number)],
        ),
        c("recommender.caution.codingNoData"),
        c("recommender.caution.mediumDocuments"),
        c("recommender.caution.contextNoData"),
        c("recommender.caution.toolsNoData"),
        c("recommender.caution.reasoningNoData"),
        c("recommender.reason.images"),
        c("recommender.caution.noImages"),
        c("recommender.caution.noRoomForImages"),
        c("recommender.caution.smallPrint"),
        c("recommender.caution.imagesWithoutCard"),
        p("recommender.caution.visionMissing", &[("gb", Number)]),
        c("recommender.caution.codeSpecialistOtherUses"),
        c("recommender.caution.earlierVersion"),
        p("recommender.caution.ownLicence", &[("licence", Text)]),
        c("recommender.caution.conversationMemoryUndocumented"),
        c("recommender.caution.noCardMemory"),
        c("recommender.caution.partlyInRam"),
        p("recommender.caution.slowHere", &[("ramGb", Number)]),
        p("recommender.caution.tightRam", &[("leftGb", Number)]),
        p(
            "recommender.caution.codingProven",
            &[("done", Int), ("of", Int), ("better", Text)],
        ),
        p(
            "recommender.caution.spanishProven",
            &[("done", Int), ("of", Int)],
        ),
        p(
            "recommender.reason.codingProven",
            &[("done", Int), ("of", Int)],
        ),
        c("recommender.criterion.codingProven"),
        c("recommender.criterion.spanishProven"),
        p("recommender.value.proven", &[("done", Int), ("of", Int)]),
        c("recommender.source.proven"),
        c("recommender.criterion.triedSpeed"),
        p(
            "recommender.value.triedSpeed",
            &[("tokensPerSecond", Number), ("place", UiText)],
        ),
        c("recommender.tried.inCard"),
        c("recommender.tried.shared"),
        c("recommender.tried.processor"),
        c("recommender.source.triedSpeed"),
        p("recommender.caution.lowRamCopy", &[("gb", Number)]),
        p(
            "recommender.exclusion.engineIncompatible",
            &[("engine", Text)],
        ),
        p(
            "recommender.exclusion.engineUnverified",
            &[("engine", Text)],
        ),
        c("recommender.exclusion.noCard"),
        c("recommender.exclusion.cannotEstimate"),
        c("recommender.exclusion.doesNotFit"),
        UiCode::new(
            "recommender.exclusion.needsRoom",
            &[("missingGb", ParamKind::Number)],
        ),
        c("recommender.exclusion.diskFull"),
        p(
            "recommender.presentNote.pinned",
            &[("path", Text), ("commit", Text)],
        ),
        p(
            "recommender.presentNote.earlier",
            &[
                ("path", Text),
                ("commit", Text),
                ("date", Text),
                ("sha256", Text),
                ("pinnedCommit", Text),
                // T3b 4b-4: la fuente es una cita con código.
                ("source", UiText),
            ],
        ),
        c("recommender.difference.fitIncomplete"),
        p("recommender.difference.otherEngine", &[("engine", Text)]),
        c("recommender.difference.engineNotForCard"),
        c("recommender.difference.fasterByAuthor"),
        c("recommender.difference.slowerByAuthor"),
        c("recommender.difference.faster"),
        c("recommender.difference.slower"),
        c("recommender.difference.lessQuality"),
        c("recommender.difference.moreQuality"),
        c("recommender.difference.betterUses"),
        c("recommender.difference.worseUses"),
        c("recommender.difference.alreadyDownloaded"),
        p(
            "recommender.difference.smallerDownload",
            &[("gb", Number), ("recommendedGb", Number)],
        ),
        p(
            "recommender.difference.largerDownload",
            &[("gb", Number), ("recommendedGb", Number)],
        ),
        c("recommender.difference.similar"),
        c("recommender.none.noEngine"),
        c("recommender.none.nothingFits"),
        c("recommender.none.noImages"),
        c("recommender.rule.filters"),
        c("recommender.rule.uses"),
        c("recommender.rule.speed"),
        c("recommender.rule.quality"),
        c("recommender.rule.variant"),
        c("recommender.rule.order"),
        c("recommender.rule.alternatives"),
        c("recommender.notApplied.otherFamily"),
        c("recommender.notApplied.notAllInCards"),
        c("recommender.notApplied.fitIncomplete"),
        // Prueba y equipo de cada velocidad publicada (`PUBLISHED_SPEEDS`).
        c("recommender.publishedTest.conversationMtpDefault"),
        c("recommender.publishedTest.conversationDflash2Default"),
        c("recommender.publishedTest.explanationDrafting"),
        c("recommender.publishedTest.conversationDrafting"),
        c("recommender.publishedTest.conversationDrafted"),
        c("recommender.publishedHardware.rtx5090At400W"),
        c("recommender.excluded.glmFlash"),
        c("recommender.excluded.inklingNvfp4"),
        c("recommender.excluded.qwen38Variants"),
        c("recommender.excluded.deepseekFlash"),
        c("recommender.excluded.basaltCommunity"),
        c("recommender.excluded.splitGguf"),
        c("recommender.excluded.strataUndocumented"),
        c("recommender.criterion.engineCompatible"),
        c("recommender.criterion.memoryFit"),
        c("recommender.criterion.coding"),
        c("recommender.criterion.codeSpecialist"),
        c("recommender.criterion.maxContext"),
        c("recommender.criterion.tools"),
        c("recommender.criterion.reasoning"),
        c("recommender.criterion.measuredSpeed"),
        c("recommender.criterion.licence"),
        c("recommender.criterion.documentedQuality"),
        c("recommender.criterion.documentedSpeed"),
        c("recommender.criterion.imagesInApp"),
        c("recommender.criterion.fitChecked"),
        c("recommender.criterion.engineForCard"),
        c("recommender.criterion.publishedSpeed"),
        c("recommender.criterion.declaredSize"),
        c("recommender.criterion.usageHere"),
        c("recommender.value.compatible"),
        c("recommender.value.incompatible"),
        c("recommender.value.unverified"),
        c("recommender.value.yes"),
        c("recommender.value.no"),
        c("recommender.value.noData"),
        p("recommender.value.tokens", &[("tokens", Int)]),
        p(
            "recommender.value.basaltFit",
            &[("verdict", Text), ("estimate", UiText)],
        ),
        p(
            "recommender.value.basaltFitWeightsOnly",
            &[("verdict", Text), ("estimate", UiText)],
        ),
        c("recommender.value.noEligibleCards"),
        p("recommender.value.noMemoryPlan", &[("estimate", UiText)]),
        p(
            "recommender.value.strataFit",
            &[("fit", UiText), ("space", UiText)],
        ),
        p(
            "recommender.value.measuredCounts",
            &[("tokensPerSecond", Number), ("answers", Int)],
        ),
        p(
            "recommender.value.measuredNotCounted",
            &[
                ("tokensPerSecond", Number),
                ("answers", Int),
                ("minAnswers", Int),
            ],
        ),
        p("recommender.value.text", &[("text", Text)]),
        p(
            "recommender.value.documentedOrder",
            &[("scale", Text), ("rank", Int)],
        ),
        c("recommender.value.fitBasaltComplete"),
        c("recommender.value.fitStrataComplete"),
        c("recommender.value.fitLlamaComplete"),
        p(
            "recommender.value.llamaFit",
            &[
                ("modelGb", Number),
                ("tokens", Int),
                ("conversationGb", Number),
                ("cardsGb", Number),
                ("ramGb", Number),
            ],
        ),
        c("recommender.value.ramUnknown"),
        c("recommender.value.fitModelOnly"),
        p(
            "recommender.value.publishedApplies",
            &[
                ("tokensPerSecond", Number),
                ("test", UiText),
                ("hardware", UiText),
            ],
        ),
        p(
            "recommender.value.publishedOtherFamily",
            &[
                ("tokensPerSecond", Number),
                ("test", UiText),
                ("hardware", UiText),
            ],
        ),
        p(
            "recommender.value.publishedNotAllInCards",
            &[
                ("tokensPerSecond", Number),
                ("test", UiText),
                ("hardware", UiText),
            ],
        ),
        p(
            "recommender.value.publishedFitIncomplete",
            &[
                ("tokensPerSecond", Number),
                ("test", UiText),
                ("hardware", UiText),
            ],
        ),
        p("recommender.value.declaredSize", &[("billions", Number)]),
        p("recommender.value.usageHere", &[("answers", Int)]),
        UiCode::new(
            "recommender.source.requirement",
            &[("id", Text), ("detail", UiText)],
        ),
        UiCode::new("recommender.source.requirements", &[("items", UiTextList)]),
        UiCode::new(
            "recommender.source.engineForCard",
            &[("capability", Text), ("source", UiText)],
        ),
        UiCode::new("recommender.source.manifest", &[]),
        UiCode::new("recommender.source.noManifest", &[]),
        UiCode::new("recommender.source.card", &[("detail", UiText)]),
        UiCode::new("recommender.source.requirementsMet", &[]),
        UiCode::new("recommender.source.basaltFit", &[]),
        UiCode::new("recommender.source.strataFit", &[]),
        UiCode::new("recommender.source.llamaFit", &[]),
        UiCode::new("recommender.source.measuredSpeed", &[]),
        UiCode::new("recommender.source.usage", &[]),
    ]
};

// ---------------------------------------------------------------------------
// Evaluación de motores
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct EngineCheck {
    status: EngineStatus,
    detail: UiText,
    /// Evidencia cuando el motor está hecho SOLO para la arquitectura de la
    /// tarjeta del equipo (rango documentado de una sola capacidad de
    /// cómputo que coincide con la de una tarjeta NVIDIA del equipo).
    for_card: Option<UiText>,
}

/// Regla 3: ¿por qué NO ordena una cifra publicada en este equipo? `None` =
/// sí ordena (tarjeta NVIDIA de la misma familia que la de la medición y
/// comprobación COMPLETA de que el modelo cabe entero en las tarjetas).
fn published_not_applied(
    published: &super::model_knowledge::PublishedSpeed,
    facts: &SystemFacts,
    tier: Option<SpeedTier>,
    fit_complete: bool,
) -> Option<&'static str> {
    // Códigos `recommender.notApplied.*` (el texto, en el diccionario).
    let same_family = facts.gpus.iter().any(|gpu| {
        gpu.vendor == super::system_facts::GpuVendor::Nvidia
            && gpu
                .compute_capability
                .as_deref()
                .and_then(|cc| cc.split('.').next())
                .and_then(|major| major.parse::<u32>().ok())
                == Some(published.gpu_cc_major)
    });
    if !same_family {
        Some("recommender.notApplied.otherFamily")
    } else if tier != Some(SpeedTier::AllInCards) {
        Some("recommender.notApplied.notAllInCards")
    } else if !fit_complete {
        Some("recommender.notApplied.fitIncomplete")
    } else {
        None
    }
}

/// Regla 6 (desempate): motor hecho solo para la arquitectura de la tarjeta.
fn engine_for_card(manifest: &EngineManifest, facts: &SystemFacts) -> Option<UiText> {
    let accelerator = super::guided::platform_accelerator(manifest)?;
    let min = accelerator.min_compute_capability.as_deref()?;
    let max = accelerator.max_compute_capability.as_deref()?;
    if min != max {
        return None;
    }
    facts
        .gpus
        .iter()
        .any(|gpu| {
            gpu.vendor == super::system_facts::GpuVendor::Nvidia
                && gpu.compute_capability.as_deref() == Some(min)
        })
        .then(|| {
            UiText::new("recommender.source.engineForCard")
                .text("capability", min.to_string())
                .ui(
                    "source",
                    accelerator
                        .evidence
                        .as_ref()
                        .map(|e| super::manifest::manifest_text(&e.source))
                        .unwrap_or_else(|| UiText::new("recommender.source.manifest")),
                )
        })
}

/// Requisitos del manifiesto que dependen del EQUIPO (no los que el
/// instalador o la preparación resuelven) + acelerador de esta plataforma.
fn check_engine(manifest: Option<&EngineManifest>, facts: &SystemFacts) -> EngineCheck {
    let Some(manifest) = manifest else {
        return EngineCheck {
            status: EngineStatus::Unverified,
            detail: UiText::new("recommender.source.noManifest"),
            for_card: None,
        };
    };
    let mut not_met: Vec<UiText> = Vec::new();
    let mut unknown: Vec<UiText> = Vec::new();
    for evaluation in super::requirements::evaluate_requirements(manifest, facts, &[]) {
        if evaluation.kind == RequirementKind::RuntimeDependency {
            continue;
        }
        match evaluation.status {
            RequirementStatus::NotMet => not_met.push(
                UiText::new("recommender.source.requirement")
                    .text("id", evaluation.id)
                    .ui("detail", evaluation.detail),
            ),
            RequirementStatus::Unknown => unknown.push(
                UiText::new("recommender.source.requirement")
                    .text("id", evaluation.id)
                    .ui("detail", evaluation.detail),
            ),
            _ => {}
        }
    }
    // Con un paquete que no pide tarjeta (los de llama.cpp para Vulkan y para
    // el procesador), no tenerla no impide usar el motor.
    let package = super::guided::platform_package(manifest)
        .filter(|_| super::guided::platform_needs_card(manifest));
    match package.and_then(|package| super::requirements::evaluate_card(package, facts)) {
        Some((RequirementStatus::NotMet, detail)) => {
            not_met.push(UiText::new("recommender.source.card").ui("detail", detail))
        }
        Some((RequirementStatus::Unknown, detail)) => {
            unknown.push(UiText::new("recommender.source.card").ui("detail", detail))
        }
        _ => {}
    }
    if !not_met.is_empty() {
        EngineCheck {
            status: EngineStatus::Incompatible,
            detail: UiText::new("recommender.source.requirements").list("items", not_met),
            for_card: None,
        }
    } else if !unknown.is_empty() {
        EngineCheck {
            status: EngineStatus::Unverified,
            detail: UiText::new("recommender.source.requirements").list("items", unknown),
            for_card: None,
        }
    } else {
        EngineCheck {
            status: EngineStatus::Compatible,
            detail: UiText::new("recommender.source.requirementsMet"),
            for_card: engine_for_card(manifest, facts),
        }
    }
}

// ---------------------------------------------------------------------------
// Encaje por variante
// ---------------------------------------------------------------------------

struct Fit {
    tier: Option<SpeedTier>,
    /// Aviso llano cuando la comprobación es parcial.
    caution: Option<UiText>,
    /// Motivo llano de «no cabe / no se sabe» (None si cabe).
    blocked: Option<UiText>,
    /// Nota llana informativa (no es un aviso).
    note: Option<UiText>,
    /// ¿La comprobación de encaje es completa (pesos + caché de
    /// conversación)? Basalt sin cifra documentada de la caché: no.
    complete: bool,
    /// Memoria que pide, en llano.
    memory: Option<UiText>,
    /// Contexto con el que se pondrá en marcha.
    context_tokens: Option<u32>,
    /// Lo que hay que leer de la RAM para escribir cada palabra (T12). `None` = no se sabe.
    ram_read_bytes: Option<u64>,
    /// La RAM que quedaría libre con el modelo cargado (T12). `None` = no se sabe.
    ram_left_bytes: Option<u64>,
    /// El sitio que sobra, entre las tarjetas y la RAM, para lo que le hace ver (T16).
    spare_bytes: u64,
    detail: UiText,
    source: UiText,
}

fn basalt_fit(
    pack: &super::model_knowledge::BasaltPackDownload,
    input: &RecommendInput<'_>,
    present: Option<&PresentBasalt>,
) -> Fit {
    let gpus = super::guided::gpu_inputs_from_facts(input.facts);
    let accelerator = input
        .basalt_manifest
        .and_then(super::guided::platform_accelerator);
    // Ya presente: los tamaños de SU cabecera (puede ser una versión
    // anterior publicada); si no, los publicados en la tabla.
    let sections = match present.and_then(|p| p.sections.clone()) {
        Some(read) => Some(read),
        None => (!pack.sections.is_empty()).then(|| {
            pack.sections
                .iter()
                .map(|section| ModelSection {
                    name: section.name.to_string(),
                    size_bytes: section.size_bytes,
                })
                .collect::<Vec<_>>()
        }),
    };
    let sections_note = sections
        .is_none()
        .then(|| UiText::new("guided.header.notPublished"));
    let model_size = present
        .and_then(|p| p.size_bytes)
        .unwrap_or(pack.size_bytes);
    let proposal = propose(&GuidedProposalInput {
        engine_display_name: "Basalt",
        exe_path: std::path::Path::new("basalt.exe"),
        model_path: std::path::Path::new(pack.file),
        model_name: pack.file_stem,
        model_size_bytes: Some(model_size),
        model_header: ModelHeaderEvidence {
            check: ModelHeaderCheck::Verified,
            sections,
            sections_note,
        },
        model_disk_kind: input.basalt_disk_kind,
        model_disk_free_bytes: input.basalt_disk_free_bytes,
        engine_version: Some("0.7.2"),
        python_path: None,
        python_exists: false,
        gpus: &gpus,
        nvidia_conclusive: input.facts.nvidia_detection_conclusive,
        ram_available_bytes: input.facts.ram_available_bytes,
        accelerator,
        port: 8080,
    });
    let source = UiText::new("recommender.source.basaltFit");
    if proposal.gpu.selected.is_empty() {
        return Fit {
            tier: None,
            caution: None,
            note: None,
            complete: true,
            memory: None,
            context_tokens: None,
            ram_read_bytes: None,
            ram_left_bytes: None,
            spare_bytes: 0,
            blocked: Some(UiText::new("recommender.exclusion.noCard")),
            detail: UiText::new("recommender.value.noEligibleCards"),
            source: source.clone(),
        };
    }
    let Some(plan) = proposal.memory_plan else {
        return Fit {
            tier: None,
            caution: None,
            note: None,
            complete: true,
            memory: None,
            context_tokens: None,
            ram_read_bytes: None,
            ram_left_bytes: None,
            spare_bytes: 0,
            blocked: Some(UiText::new("recommender.exclusion.cannotEstimate")),
            detail: UiText::new("recommender.value.noMemoryPlan")
                .ui("estimate", proposal.fit.estimate.clone()),
            source: source.clone(),
        };
    };
    // Rapidez relativa: decide dónde viven núcleo, expertos y caché de
    // conversación. La tabla n-gram leída del disco (`ple-io direct`) es el
    // modo normal documentado de esas familias y es NEUTRA: con la
    // colocación por secciones conocida, sin expertos ni caché en la memoria
    // del equipo = todo en las tarjetas. Sin colocación conocida, se queda en
    // el nivel prudente (con lecturas de disco).
    let disk_family_tier = match plan.model_in_ram_bytes {
        Some(0) => SpeedTier::AllInCards,
        Some(_) => SpeedTier::CardsAndRam,
        None => SpeedTier::WithDiskReads,
    };
    let (tier, blocked) = match plan.verdict {
        BasaltVerdict::Cards => (Some(SpeedTier::AllInCards), None),
        // RAM solo por la tabla n-gram fijada (disco mecánico): también neutra.
        BasaltVerdict::CardsRam => match plan.model_in_ram_bytes {
            Some(0) => (Some(SpeedTier::AllInCards), None),
            _ => (Some(SpeedTier::CardsAndRam), None),
        },
        BasaltVerdict::CardsRamDisk => (Some(disk_family_tier), None),
        BasaltVerdict::DoesNotFit => (None, Some(UiText::new("recommender.exclusion.doesNotFit"))),
        BasaltVerdict::Unknown => (
            None,
            Some(UiText::new("recommender.exclusion.cannotEstimate")),
        ),
    };
    // Sin cifra documentada de la memoria de la conversación para la
    // familia, el evaluador de T1.6B comprueba solo los pesos (declarado en
    // su estimación): se avisa, nunca se calla.
    let table_note = match plan.verdict {
        BasaltVerdict::CardsRamDisk if plan.model_in_ram_bytes.is_some() => {
            Some(UiText::new("recommender.reason.tableFromDisk"))
        }
        _ => None,
    };
    let caution = (!proposal.fit.kv_per_token_known)
        .then(|| UiText::new("recommender.caution.conversationMemoryUndocumented"));
    Fit {
        tier,
        caution,
        note: table_note,
        complete: proposal.fit.kv_per_token_known,
        memory: basalt_memory(&plan),
        context_tokens: Some(proposal.profile.max_context),
        ram_read_bytes: None,
        ram_left_bytes: None,
        spare_bytes: 0,
        blocked,
        // Veredicto (identificador, dato) + estimación del evaluador guiado.
        detail: UiText::new(if proposal.fit.kv_per_token_known {
            "recommender.value.basaltFit"
        } else {
            "recommender.value.basaltFitWeightsOnly"
        })
        .text("verdict", format!("{:?}", plan.verdict))
        .ui("estimate", plan.estimate.clone()),
        source: source.clone(),
    }
}

/// Memoria del reparto propuesto: el modelo y la conversación, en las tarjetas
/// y en la memoria del equipo, SIN las reservas que se dejan libres. Si falta
/// una de las dos cifras no se da ninguna.
fn basalt_memory(plan: &super::guided::GuidedMemoryPlan) -> Option<UiText> {
    let level = |wanted: PlanLevel| {
        plan.levels
            .iter()
            .find(|level| level.level == wanted)
            .and_then(|level| level.bytes)
    };
    let reserved = (super::guided::CHECKPOINT_POOL_MIB as u64
        + super::guided::RAM_RESERVE_PROPOSED_MIB as u64)
        * 1024
        * 1024;
    let cards = level(PlanLevel::Vram)?;
    let ram = level(PlanLevel::Ram)?.saturating_sub(reserved);
    Some(if ram == 0 {
        UiText::new("recommender.memory.cards").num("cardsGb", gb(cards))
    } else {
        UiText::new("recommender.memory.cardsAndRam")
            .num("cardsGb", gb(cards))
            .num("ramGb", gb(ram))
    })
}

/// Memoria que pide un modelo de Strata según su autor (la misma cifra con la
/// que se comprueba si cabe).
fn strata_memory(row: &StrataModelRow) -> UiText {
    let ram = |gb: f64| UiText::new("recommender.memory.authorRam").num("ramGb", gb);
    match row.memory {
        MemoryCriterion::RamPlusVram(total) => {
            UiText::new("recommender.memory.authorTotal").num("totalGb", total)
        }
        MemoryCriterion::Ram(needed) | MemoryCriterion::RamOrUnified(needed, _) => ram(needed),
        MemoryCriterion::RamExperts(experts) => {
            ram(experts + super::strata_models::EXPERTS_HEADROOM_GB)
        }
        MemoryCriterion::RamGpu(needed, cards) => {
            UiText::new("recommender.memory.authorCardsAndRam")
                .num("cardsGb", cards)
                .num("ramGb", needed)
        }
        MemoryCriterion::GpuOrUnified(cards, _) => {
            UiText::new("recommender.memory.authorCards").num("cardsGb", cards)
        }
    }
}

/// Contexto de un modelo de Strata: el de su configuración si ya está en el
/// equipo; si hay que descargarlo, el que pone la app.
fn strata_context(row: &StrataModelRow, present: bool, input: &RecommendInput<'_>) -> Option<u32> {
    if !present {
        return Some(super::strata_models::DEFAULT_CONTEXT_TOKENS);
    }
    input
        .strata_contexts
        .iter()
        .find(|(family, model, _)| family == row.family && model == row.model)
        .map(|(_, _, tokens)| *tokens)
}

fn strata_fit(
    row: &StrataModelRow,
    present: bool,
    input: &RecommendInput<'_>,
) -> (Fit, Option<UiText>) {
    let mut facts = super::strata_models::fit_facts_from_system(input.facts);
    facts.disk_free_bytes = input.strata_disk_free_bytes;
    let fit = super::strata_models::evaluate_fit(row, &facts);
    let source = UiText::new("recommender.source.strataFit");
    // Lo que ya está en el equipo se usa aunque la tarjeta sea menor de la que
    // pide (T11). Va por detrás de lo que reparte llama.cpp: con el mismo archivo
    // y una RX 6650 XT escribe a 8,5 tokens por segundo, y llama.cpp a 12,7.
    let shared = fit.shared.clone().filter(|_| present);
    let tier = match row.memory {
        _ if shared.is_some() => SpeedTier::MostlyRam,
        MemoryCriterion::GpuOrUnified(..) => SpeedTier::AllInCards,
        MemoryCriterion::RamPlusVram(_) | MemoryCriterion::RamGpu(..) => SpeedTier::CardsAndRam,
        MemoryCriterion::Ram(_)
        | MemoryCriterion::RamExperts(_)
        | MemoryCriterion::RamOrUnified(..) => SpeedTier::MostlyRam,
    };
    let blocked = match fit.fit {
        _ if shared.is_some() => None,
        StrataVerdict::Fits => None,
        StrataVerdict::DoesNotFit => Some(UiText::new("recommender.exclusion.doesNotFit")),
        StrataVerdict::Unverified => Some(UiText::new("recommender.exclusion.cannotEstimate")),
    };
    let space_blocked = (fit.space == StrataVerdict::DoesNotFit)
        .then(|| UiText::new("recommender.exclusion.diskFull"));
    (
        Fit {
            tier: blocked.is_none().then_some(tier),
            caution: shared
                .as_ref()
                .map(|_| UiText::new("recommender.caution.partlyInRam")),
            note: None,
            complete: true,
            memory: Some(strata_memory(row)),
            context_tokens: strata_context(row, present, input),
            ram_read_bytes: None,
            ram_left_bytes: None,
            spare_bytes: 0,
            blocked,
            detail: UiText::new("recommender.value.strataFit")
                .ui("fit", shared.unwrap_or_else(|| fit.fit_detail.clone()))
                .ui("space", fit.space_detail.clone()),
            source: source.clone(),
        },
        space_blocked,
    )
}

/// Margen que llama.cpp deja libre en cada tarjeta al repartir el modelo
/// (`--fit-target`, 1024 MiB por defecto).
const LLAMA_CARD_MARGIN: u64 = 1024 * 1024 * 1024;
/// Y en las que no son NVIDIA, contando lo que ocupan Windows y los demás
/// programas ([`super::llama`]): en una RX 6650 XT de 8 GB, de 700 a 900 MiB.
const LLAMA_OTHER_CARD_MARGIN: u64 = 1536 * 1024 * 1024;
/// Contexto con el que se pone en marcha un modelo de llama.cpp: el mayor de
/// estos que cabe entero en las tarjetas. Si el modelo no cabe entero en ellas,
/// el primero, que es el que ForJalAI usa con los demás motores.
const LLAMA_CONTEXTS: [u32; 5] = [8_192, 16_384, 32_768, 65_536, 131_072];
/// Límites del contexto de un modelo que no cabe entero en la tarjeta (criterio
/// propio): 8.192 se llenan en tres o cuatro respuestas largas.
const LLAMA_SPLIT_CONTEXT_MAX: u32 = 32_768;
/// La conversación, como mucho, una sexta parte de lo que pesa el modelo.
const LLAMA_SPLIT_CONVERSATION_SHARE: u64 = 6;

/// Memoria de las tarjetas que puede usar llama.cpp, ya sin su margen. Cada
/// paquete es para las de un fabricante: las NVIDIA si las hay, si no las AMD, y
/// si no cualquier otra con memoria propia (T11).
fn llama_cards(facts: &SystemFacts) -> u64 {
    use super::system_facts::{GpuMemoryKind, GpuVendor};
    let usable = |vendor: Option<GpuVendor>, margin: u64| -> Option<u64> {
        facts
            .gpus
            .iter()
            .filter(|gpu| gpu.memory_kind == GpuMemoryKind::Vram)
            .filter(|gpu| vendor.is_none_or(|vendor| vendor == gpu.vendor))
            .filter_map(|gpu| gpu.memory_total_bytes)
            .map(|total| total.saturating_sub(margin))
            .reduce(|sum, next| sum + next)
    };
    usable(Some(GpuVendor::Nvidia), LLAMA_CARD_MARGIN)
        .or_else(|| usable(Some(GpuVendor::Amd), LLAMA_OTHER_CARD_MARGIN))
        .or_else(|| usable(None, LLAMA_OTHER_CARD_MARGIN))
        .unwrap_or(0)
}

/// Encaje de un GGUF (T7, fase 2b): pesos (el tamaño del archivo) + tope de lo
/// que ocupa la conversación + el margen de llama.cpp, contra la memoria TOTAL
/// de las tarjetas que usa y la DISPONIBLE del equipo (como con Basalt).
///
/// llama.cpp no publica cuánta memoria pide cada modelo, así que se calcula. No
/// cuenta la memoria de trabajo del motor (unos cientos de MB): la cubre lo que
/// el tope de la conversación tiene de más, y si aun así faltara, el motor pasa
/// capas a la memoria del equipo en vez de fallar.
///
/// `eyes`: lo que pide además para ver, si se le van a enseñar imágenes (T16).
fn llama_fit(pack: &GgufDownload, input: &RecommendInput<'_>, eyes: u64) -> Fit {
    let cards = llama_cards(input.facts);
    // Para lo que gasta el motor al trabajar y lo que se abra después. En un equipo con poca, los
    // 2 GiB de siempre no dejaban sitio ni al modelo más pequeño, que ahí funciona (T12).
    let margin = super::guided::RAM_RESERVE_PROPOSED_MIB as u64 * 1024 * 1024;
    let usable = |bytes: u64| bytes - margin.min(bytes / 4);
    let ram = input.facts.ram_available_bytes.map(usable);
    // La que habría sin los programas que el usuario puede cerrar (T12).
    let cleared = input.facts.ram_total_bytes.map(|all| {
        let system = super::strata_models::Reserve::of(input.facts.system_ram_bytes).gb();
        usable(all.saturating_sub((system * super::strata_models::GB) as u64))
    });
    let conversation = |tokens: u32| u64::from(tokens) * pack.max_conversation_bytes_per_token();
    let needed = |tokens: u32| pack.size_bytes + conversation(tokens);
    // Las tablas que nunca van a la tarjeta: con ella entera ocupada por lo demás, el
    // modelo está todo donde se calcula (T12).
    let tables = pack.ram_tables_bytes;
    let in_cards = LLAMA_CONTEXTS.into_iter().rev().find(|tokens| {
        needed(*tokens) - tables <= cards && (tables == 0 || ram.is_none_or(|ram| tables <= ram))
    });
    // Repartido con la RAM, cada token de más saca un poco de modelo de la
    // tarjeta: solo se amplía mientras la conversación pese poco a su lado.
    let split = |more: u64| {
        LLAMA_CONTEXTS
            .into_iter()
            .rev()
            .filter(|tokens| *tokens <= LLAMA_SPLIT_CONTEXT_MAX)
            .find(|tokens| {
                conversation(*tokens) <= pack.size_bytes / LLAMA_SPLIT_CONVERSATION_SHARE
                    && ram.is_some_and(|ram| needed(*tokens) + more <= cards + ram)
            })
    };
    // Antes recordar menos que no poder ver.
    let tokens = in_cards
        .or_else(|| split(eyes))
        .or_else(|| split(0))
        .unwrap_or(LLAMA_CONTEXTS[0]);
    let total = needed(tokens);
    let (tier, blocked) = match (in_cards, ram) {
        (Some(_), _) => (Some(SpeedTier::AllInCards), None),
        (None, None) => (
            None,
            Some(UiText::new("recommender.exclusion.cannotEstimate")),
        ),
        (None, Some(ram)) if total <= cards + ram => (
            Some(if cards > 0 {
                SpeedTier::CardsAndRam
            } else {
                SpeedTier::MostlyRam
            }),
            None,
        ),
        // Puede haber una tarjeta que no se ha podido leer.
        (None, Some(_)) if !input.facts.nvidia_detection_conclusive => (
            None,
            Some(UiText::new("recommender.exclusion.cannotEstimate")),
        ),
        // Falta sitio, no equipo: cerrando programas cabría.
        (None, Some(ram)) if cleared.is_some_and(|cleared| total <= cards + cleared) => (
            None,
            Some(
                UiText::new("recommender.exclusion.needsRoom")
                    .num("missingGb", gb(total - cards - ram)),
            ),
        ),
        (None, Some(_)) => (None, Some(UiText::new("recommender.exclusion.doesNotFit"))),
    };
    let memory = match tier {
        Some(SpeedTier::AllInCards) if tables > 0 => UiText::new("recommender.memory.cardsAndRam")
            .num("cardsGb", gb(total - tables))
            .num("ramGb", gb(tables)),
        Some(SpeedTier::AllInCards) => {
            UiText::new("recommender.memory.cards").num("cardsGb", gb(total))
        }
        Some(SpeedTier::CardsAndRam) => UiText::new("recommender.memory.cardsAndRam")
            .num("cardsGb", gb(cards))
            .num("ramGb", gb(total - cards)),
        _ => UiText::new("recommender.memory.ram").num("ramGb", gb(total)),
    };
    // Lo que va a la RAM se lee en la proporción de todo el modelo: con expertos, una parte
    // pequeña, porque a la RAM se van ellos y solo intervienen unos pocos.
    let ram_read_bytes = match tier {
        Some(SpeedTier::AllInCards) => Some(0),
        Some(SpeedTier::CardsAndRam) => {
            let share = pack.read_per_word_bytes as f64 / (pack.size_bytes - tables) as f64;
            Some(((total - cards) as f64 * share) as u64)
        }
        _ => tier.map(|_| pack.read_per_word_bytes),
    };
    let in_ram = match tier {
        Some(SpeedTier::AllInCards) => tables,
        _ => total.saturating_sub(cards),
    };
    let ram_left_bytes = input
        .facts
        .ram_available_bytes
        .filter(|_| tier.is_some())
        .map(|free| free.saturating_sub(in_ram));
    Fit {
        tier,
        ram_read_bytes,
        ram_left_bytes,
        spare_bytes: (cards + ram.unwrap_or(0)).saturating_sub(total),
        caution: match tier {
            Some(SpeedTier::CardsAndRam) => Some(UiText::new("recommender.caution.partlyInRam")),
            Some(SpeedTier::MostlyRam) => Some(UiText::new("recommender.caution.noCardMemory")),
            _ => None,
        },
        blocked,
        note: None,
        complete: true,
        memory: Some(memory),
        context_tokens: Some(tokens),
        detail: match ram {
            None if in_cards.is_none() => UiText::new("recommender.value.ramUnknown"),
            _ => UiText::new("recommender.value.llamaFit")
                .num("modelGb", gb(pack.size_bytes))
                .int("tokens", tokens)
                .num("conversationGb", gb(conversation(tokens)))
                .num("cardsGb", gb(cards))
                .num("ramGb", gb(ram.unwrap_or(0))),
        },
        source: UiText::new("recommender.source.llamaFit"),
    }
}

// ---------------------------------------------------------------------------
// Usos
// ---------------------------------------------------------------------------

/// Tokens por página para las frases llanas (aproximación DECLARADA de
/// legibilidad, la misma que usa la propuesta guiada de T1.6).
const TOKENS_PER_PAGE: u32 = 640;
/// Contexto mínimo para «documentos largos» (regla 2).
const LONG_CONTEXT_TOKENS: u32 = 131_072;

fn yes(fact: &Fact) -> bool {
    fact.value.counts_as_yes()
}

/// ¿Sirve para programar? Si ForJalAI lo ha probado, si acabó bien al menos la mitad de los encargos;
/// si no, lo que diga su ficha (T12).
fn can_code(base: &BaseModel, proven: Option<&Proven>) -> bool {
    proven.map_or_else(
        || yes(&base.coding),
        |Proven { coding, .. }| coding.0 * 2 >= coding.1,
    )
}

/// Para qué sirve un modelo (T5, filtro del catálogo), con las MISMAS reglas
/// que puntúan los usos: lo que dice su ficha y, para programar, lo que ForJalAI
/// haya probado (T12). «Sin dato» nunca cuenta como sí. Conversar lo hacen todos.
pub fn known_uses(base: &BaseModel) -> Vec<Use> {
    let mut uses = vec![Use::Chat];
    if can_code(base, super::model_knowledge::proven(base.id)) {
        uses.push(Use::Coding);
    }
    if base
        .max_context
        .is_some_and(|tokens| tokens >= LONG_CONTEXT_TOKENS)
    {
        uses.push(Use::Documents);
    }
    if yes(&base.tools) {
        uses.push(Use::Agents);
    }
    if yes(&base.reasoning) {
        uses.push(Use::Reasoning);
    }
    uses
}

/// Lo mismo de una versión con su motor: que vea imágenes depende también de él (T16).
pub fn uses_of(variant: &Variant) -> Vec<Use> {
    let base = super::model_knowledge::base_by_id(variant.base);
    let mut uses = base.map(known_uses).unwrap_or_default();
    if yes(&variant.images_in_app) {
        uses.push(Use::Images);
    }
    uses
}

fn evidence_word(value: Evidence) -> UiText {
    UiText::new(match value {
        Evidence::Yes => "recommender.value.yes",
        Evidence::No => "recommender.value.no",
        Evidence::NoData => "recommender.value.noData",
    })
}

/// Puntuación de usos + porqués + avisos + evidencia.
///
/// Lo que ForJalAI ha medido de un modelo manda sobre lo que dice su ficha (T12).
fn score_uses(
    base: &BaseModel,
    proven: Option<&Proven>,
    uses: &[Use],
    reasons: &mut Vec<UiText>,
    cautions: &mut Vec<UiText>,
    evidence: &mut Vec<Criterion>,
) -> i32 {
    let mut score = 0;
    fn push(evidence: &mut Vec<Criterion>, criterion: &'static str, fact: &Fact) {
        evidence.push(Criterion {
            criterion: UiText::new(criterion),
            value: evidence_word(fact.value),
            source: fact.source.text(),
        });
    }
    for use_ in uses {
        match use_ {
            Use::Chat => {}
            Use::Coding => {
                push(evidence, "recommender.criterion.coding", &base.coding);
                push(
                    evidence,
                    "recommender.criterion.codeSpecialist",
                    &base.code_specialist,
                );
                if can_code(base, proven) {
                    score += 2;
                }
                if let Some((done, of)) = proven.map(|it| it.coding) {
                    let say = |code| UiText::new(code).int("done", done).int("of", of);
                    evidence.push(Criterion {
                        criterion: UiText::new("recommender.criterion.codingProven"),
                        value: say("recommender.value.proven"),
                        source: UiText::new("recommender.source.proven"),
                    });
                    if codes_well((done, of)) {
                        reasons.push(say("recommender.reason.codingProven"));
                    } else {
                        cautions.push(
                            say("recommender.caution.codingProven").text("better", best_coders()),
                        );
                    }
                } else if yes(&base.coding) {
                    reasons.push(UiText::new("recommender.reason.coding"));
                } else if base.coding.value == Evidence::NoData {
                    cautions.push(UiText::new("recommender.caution.codingNoData"));
                }
                if yes(&base.code_specialist) {
                    score += 1;
                    reasons.push(UiText::new("recommender.reason.codeSpecialist"));
                }
            }
            Use::Documents => {
                evidence.push(Criterion {
                    criterion: UiText::new("recommender.criterion.maxContext"),
                    value: base.max_context.map_or_else(
                        || UiText::new("recommender.value.noData"),
                        |tokens| UiText::new("recommender.value.tokens").int("tokens", tokens),
                    ),
                    source: base.max_context_source.text(),
                });
                match base.max_context {
                    Some(tokens) if tokens >= LONG_CONTEXT_TOKENS => {
                        score += 2;
                        reasons.push(
                            UiText::new("recommender.reason.longDocuments")
                                .int("pages", tokens / TOKENS_PER_PAGE),
                        );
                    }
                    Some(_) => cautions.push(UiText::new("recommender.caution.mediumDocuments")),
                    None => cautions.push(UiText::new("recommender.caution.contextNoData")),
                }
            }
            Use::Agents => {
                push(evidence, "recommender.criterion.tools", &base.tools);
                if yes(&base.tools) {
                    score += 2;
                    reasons.push(UiText::new("recommender.reason.tools"));
                } else if base.tools.value == Evidence::NoData {
                    cautions.push(UiText::new("recommender.caution.toolsNoData"));
                }
            }
            // No es del modelo, sino de cómo se usa aquí: lo mira `evaluate_variant`.
            Use::Images => {}
            Use::Reasoning => {
                push(evidence, "recommender.criterion.reasoning", &base.reasoning);
                if yes(&base.reasoning) {
                    score += 2;
                    reasons.push(UiText::new("recommender.reason.reasoning"));
                } else if base.reasoning.value == Evidence::NoData {
                    cautions.push(UiText::new("recommender.caution.reasoningNoData"));
                }
            }
        }
    }
    if let Some((right, of)) = proven.map(|it| it.spanish) {
        let say = |code| UiText::new(code).int("done", right).int("of", of);
        evidence.push(Criterion {
            criterion: UiText::new("recommender.criterion.spanishProven"),
            value: say("recommender.value.proven"),
            source: UiText::new("recommender.source.proven"),
        });
        if right * 4 < of * 3 {
            cautions.push(say("recommender.caution.spanishProven"));
        }
    }
    if yes(&base.code_specialist) && uses.iter().any(|u| *u != Use::Coding) {
        score -= 1;
        if !base.caveat.is_empty() {
            cautions.push(UiText::new("recommender.caution.codeSpecialistOtherUses"));
        }
    }
    score
}

/// ¿Se le puede recomendar para programar? Siete de cada diez encargos. Con la mitad suma lo
/// mismo, pero se dice que otros lo hacen mejor.
fn codes_well((done, of): (u32, u32)) -> bool {
    done * 10 >= of * 7
}

/// Los dos que mejor lo hacen, para decir cuál usar en su lugar.
fn best_coders() -> String {
    let share = |it: &Proven| f64::from(it.coding.0) / f64::from(it.coding.1);
    let mut good: Vec<&Proven> = PROVEN.iter().filter(|it| codes_well(it.coding)).collect();
    good.sort_by(|a, b| share(b).total_cmp(&share(a)));
    let names = good.iter().take(2);
    let names: Vec<&str> = names
        .filter_map(|it| super::model_knowledge::base_by_id(it.base_id))
        .map(|base| base.name)
        .collect();
    names.join(" / ")
}

// ---------------------------------------------------------------------------
// Núcleo
// ---------------------------------------------------------------------------

/// Gigabytes con un decimal (el front los escribe en el idioma de la
/// interfaz, siempre con un decimal).
fn gb(bytes: u64) -> f64 {
    (bytes as f64 / 100_000_000.0).round() / 10.0
}

pub(crate) fn engine_of(variant: &Variant) -> (&'static str, &'static str) {
    match variant.engine {
        Engine::Basalt => ("basalt", "Basalt"),
        Engine::Strata => ("strata", "Strata"),
        Engine::LlamaCpp => (super::llama::ENGINE_ID, "llama.cpp"),
    }
}

fn evaluate_variant(
    variant: &Variant,
    input: &RecommendInput<'_>,
    uses: &[Use],
    basalt: &EngineCheck,
    strata: &EngineCheck,
    llama: &EngineCheck,
) -> CandidateDto {
    let base = super::model_knowledge::base_by_id(variant.base)
        .expect("toda variante apunta a un modelo base (prueba de la tabla A)");
    let (engine_id, engine_name) = engine_of(variant);
    let engine = match variant.engine {
        Engine::Basalt => basalt,
        Engine::Strata => strata,
        Engine::LlamaCpp => llama,
    };
    let mut evidence = vec![Criterion {
        criterion: UiText::new("recommender.criterion.engineCompatible"),
        value: UiText::new(match engine.status {
            EngineStatus::Compatible => "recommender.value.compatible",
            EngineStatus::Incompatible => "recommender.value.incompatible",
            EngineStatus::Unverified => "recommender.value.unverified",
        }),
        source: engine.detail.clone(),
    }];
    let mut reasons = Vec::new();
    let mut cautions = Vec::new();
    let mut present_note: Option<UiText> = None;
    let mut extra_download_bytes = None;
    let looks = uses.contains(&Use::Images);
    // Con qué verá las imágenes, si puede. `true`: y cabe.
    let mut eyes: Option<(&super::model_knowledge::GgufVision, bool)> = None;

    let (action, download_bytes, present, present_path, fit, space_blocked) = match &variant
        .download
    {
        Download::BasaltPack(pack) => {
            // Ya descargado: nombre del paquete + cabecera válida +
            // tamaño de la versión fijada o de una anterior publicada.
            let found = input.present_basalt.iter().find_map(|model| {
                if model.stem != pack.file_stem || !model.header_verified {
                    return None;
                }
                let size = model.size_bytes?;
                if size == pack.size_bytes {
                    return Some((model, None));
                }
                pack.earlier_versions
                    .iter()
                    .find(|version| version.size_bytes == size)
                    .map(|version| (model, Some(version)))
            });
            if let Some((model, version)) = found {
                let short = |rev: &str| rev.chars().take(7).collect::<String>();
                present_note = Some(match version {
                    None => UiText::new("recommender.presentNote.pinned")
                        .text("path", model.path.clone())
                        .text("commit", short(pack.revision)),
                    Some(version) => UiText::new("recommender.presentNote.earlier")
                        .text("path", model.path.clone())
                        .text("commit", short(version.revision))
                        .text("date", version.date)
                        .text("sha256", version.sha256)
                        .text("pinnedCommit", short(pack.revision))
                        .ui("source", version.source.text()),
                });
                if version.is_some() {
                    cautions.push(UiText::new("recommender.caution.earlierVersion"));
                }
            }
            let fit = basalt_fit(pack, input, found.map(|(model, _)| model));
            let found = found.map(|(model, _)| model);
            let space_blocked = match input.basalt_disk_free_bytes {
                Some(free)
                    if found.is_none()
                        && free
                            < pack.size_bytes
                                + super::basalt_model_download::SPACE_MARGIN_BYTES =>
                {
                    Some(UiText::new("recommender.exclusion.diskFull"))
                }
                _ => None,
            };
            (
                ModelAction::BasaltPack {
                    pack_id: pack.file_stem.to_string(),
                },
                Some(pack.size_bytes),
                found.is_some(),
                found.map(|model| model.path.clone()),
                fit,
                space_blocked,
            )
        }
        Download::StrataInstaller { family, model, .. } => {
            let row = StrataModelRow::find(family, model)
                .expect("toda variante de Strata está en el catálogo (prueba de la tabla A)");
            let present = input
                .present_strata
                .iter()
                .any(|(f, m)| f == family && m == model);
            let (fit, space_blocked) = strata_fit(row, present, input);
            let bytes = |gb: f64| (gb * super::strata_models::GB).round() as u64;
            if !present {
                if let Some(copy) = row.low_ram_copy_gb(input.facts.ram_total_bytes) {
                    cautions.push(UiText::new("recommender.caution.lowRamCopy").num("gb", copy));
                }
            }
            extra_download_bytes = row.download_gb.and(row.extra_download_gb).map(bytes);
            (
                ModelAction::StrataModel {
                    family: family.to_string(),
                    model: model.to_string(),
                },
                row.download_total_gb().map(bytes),
                present,
                None,
                fit,
                space_blocked.filter(|_| !present),
            )
        }
        Download::Gguf(pack) => {
            let found = input.gguf_files.iter().find(|file| file.is(pack));
            let path = found.map(|found| found.file.path.to_string_lossy().into_owned());
            present_note = path.clone().map(|path| {
                UiText::new("recommender.presentNote.pinned")
                    .text("path", path)
                    .text("commit", pack.revision.chars().take(7).collect::<String>())
            });
            let sight = pack.vision.as_ref().filter(|_| looks);
            let fit = llama_fit(pack, input, sight.map_or(0, |vision| vision.memory_bytes()));
            let no_disk_for = |bytes: u64| {
                let needed = bytes + super::basalt_model_download::SPACE_MARGIN_BYTES;
                bytes > 0
                    && input
                        .basalt_disk_free_bytes
                        .is_some_and(|free| free < needed)
            };
            let own = if found.is_some() {
                0
            } else {
                pack.total_bytes()
            };
            let has_eyes = input.can_see.iter().any(|stem| stem == pack.file_stem);
            eyes = sight.map(|vision| {
                let missing = if has_eyes { 0 } else { vision.size_bytes };
                let room = vision.memory_bytes() <= fit.spare_bytes;
                (vision, room && !no_disk_for(own + missing))
            });
            // Lo que se baja con él. Sin sitio para verlas, sirve para todo lo demás.
            let more = eyes.filter(|(_, fits)| *fits && !has_eyes).map(|it| it.0);
            extra_download_bytes = more.map(|vision| vision.size_bytes);
            (
                ModelAction::GgufModel {
                    pack_id: pack.file_stem.to_string(),
                    vision_pack_id: more.map(|_| pack.vision_id()),
                },
                Some(pack.total_bytes() + extra_download_bytes.unwrap_or(0)),
                found.is_some(),
                path,
                fit,
                no_disk_for(own).then(|| UiText::new("recommender.exclusion.diskFull")),
            )
        }
    };
    evidence.push(Criterion {
        criterion: UiText::new("recommender.criterion.memoryFit"),
        value: fit.detail.clone(),
        source: fit.source.clone(),
    });
    let engine_installed = input.installed_engines.iter().any(|id| id == engine_id);

    let exclusion = if engine.status == EngineStatus::Incompatible {
        Some(UiText::new("recommender.exclusion.engineIncompatible").text("engine", engine_name))
    } else if engine.status == EngineStatus::Unverified {
        Some(UiText::new("recommender.exclusion.engineUnverified").text("engine", engine_name))
    } else if let Some(blocked) = &fit.blocked {
        Some(blocked.clone())
    } else {
        space_blocked
    };
    let proven = super::model_knowledge::proven(base.id);
    let mut uses_score = score_uses(
        base,
        proven,
        uses,
        &mut reasons,
        &mut cautions,
        &mut evidence,
    );
    // Si se le van a enseñar imágenes, que las vea (T16).
    let blind = looks && !eyes.is_some_and(|(_, fits)| fits);
    if looks && exclusion.is_none() {
        match eyes {
            None => cautions.push(UiText::new("recommender.caution.noImages")),
            Some((_, false)) => {
                cautions.push(UiText::new("recommender.caution.noRoomForImages"));
            }
            Some((vision, true)) => {
                uses_score += 2;
                reasons.push(UiText::new("recommender.reason.images"));
                if vision.small_print {
                    uses_score += 1;
                } else {
                    cautions.push(UiText::new("recommender.caution.smallPrint"));
                }
                if fit.tier == Some(SpeedTier::MostlyRam) {
                    cautions.push(UiText::new("recommender.caution.imagesWithoutCard"));
                }
                if let Some(bytes) = extra_download_bytes.filter(|_| present) {
                    cautions.push(
                        UiText::new("recommender.caution.visionMissing").num("gb", gb(bytes)),
                    );
                }
            }
        }
    }
    if let Some(caution) = &fit.caution {
        cautions.push(caution.clone());
    }

    if let Some(note) = &fit.note {
        reasons.push(note.clone());
    }
    let measured = input
        .measured
        .iter()
        .find(|m| m.variant_id == variant.id)
        .cloned();
    let counted = measured.as_ref().filter(|m| m.counts);
    if let Some(bytes) = fit.ram_read_bytes.filter(|bytes| *bytes > SLOW_RAM_READ)
        && counted.is_none()
    {
        cautions.push(UiText::new("recommender.caution.slowHere").num("ramGb", gb(bytes)));
    }
    let left = fit.ram_left_bytes.filter(|left| *left < ROOMY_RAM);
    if let Some(left) = left {
        cautions.push(UiText::new("recommender.caution.tightRam").num("leftGb", gb(left)));
    }
    let tried_speed = super::model_knowledge::tried_speed(variant.id).and_then(|tried| {
        let (speed, place) = match fit.tier? {
            SpeedTier::AllInCards => (tried.in_card, "recommender.tried.inCard"),
            SpeedTier::CardsAndRam => (tried.shared, "recommender.tried.shared"),
            SpeedTier::MostlyRam => (tried.processor, "recommender.tried.processor"),
            SpeedTier::WithDiskReads => return None,
        };
        let speed = speed?;
        evidence.push(Criterion {
            criterion: UiText::new("recommender.criterion.triedSpeed"),
            value: UiText::new("recommender.value.triedSpeed")
                .num("tokensPerSecond", speed)
                .ui("place", UiText::new(place)),
            source: UiText::new("recommender.source.triedSpeed"),
        });
        Some(speed)
    });
    let speed_plain = match (counted, fit.tier) {
        (Some(m), _) => Some(
            UiText::new("recommender.speed.measured")
                .int("tokensPerSecond", m.tokens_per_second.round() as i64)
                .int("answers", m.answers),
        ),
        (None, Some(tier)) => Some(tier.plain()),
        (None, None) => None,
    };
    if let Some(plain) = &speed_plain {
        reasons.insert(0, plain.clone());
    }
    if let Some(m) = &measured {
        evidence.push(Criterion {
            criterion: UiText::new("recommender.criterion.measuredSpeed"),
            value: if m.counts {
                UiText::new("recommender.value.measuredCounts")
                    .num("tokensPerSecond", m.tokens_per_second)
                    .int("answers", m.answers)
            } else {
                UiText::new("recommender.value.measuredNotCounted")
                    .num("tokensPerSecond", m.tokens_per_second)
                    .int("answers", m.answers)
                    .int("minAnswers", m.min_answers)
            },
            source: UiText::new("recommender.source.measuredSpeed"),
        });
    }
    if present {
        reasons.push(UiText::new("recommender.reason.downloaded"));
    } else if let Some(bytes) = download_bytes {
        reasons.push(UiText::new("recommender.reason.downloadSize").num("gb", gb(bytes)));
    }
    if engine_installed {
        reasons.push(UiText::new("recommender.reason.engineInstalled").text("engine", engine_name));
    }
    if !variant.license.is_standard_open() {
        cautions.push(
            UiText::new("recommender.caution.ownLicence").text("licence", variant.license.name),
        );
    }
    evidence.push(Criterion {
        criterion: UiText::new("recommender.criterion.licence"),
        value: UiText::new("recommender.value.text").text("text", variant.license.name),
        source: variant.license.source.text(),
    });
    for (label, orders) in [
        ("recommender.criterion.documentedQuality", QUALITY_ORDERS),
        ("recommender.criterion.documentedSpeed", SPEED_ORDERS),
    ] {
        if let Some((scale, rank, source)) = order_of(orders, variant.id) {
            evidence.push(Criterion {
                criterion: UiText::new(label),
                value: UiText::new("recommender.value.documentedOrder")
                    .text("scale", scale)
                    .int("rank", rank),
                source: source.text(),
            });
        }
    }
    evidence.push(Criterion {
        criterion: UiText::new("recommender.criterion.imagesInApp"),
        value: evidence_word(variant.images_in_app.value),
        source: variant.images_in_app.source.text(),
    });

    // Motor hecho para la tarjeta (regla 6).
    let engine_for_card = engine.status == EngineStatus::Compatible && engine.for_card.is_some();
    // Encaje comprobado del todo (regla 6, primer desempate).
    let fit_complete = fit.complete;
    if fit.blocked.is_none() {
        evidence.push(Criterion {
            criterion: UiText::new("recommender.criterion.fitChecked"),
            value: UiText::new(if fit_complete {
                match variant.engine {
                    Engine::Basalt => "recommender.value.fitBasaltComplete",
                    Engine::Strata => "recommender.value.fitStrataComplete",
                    Engine::LlamaCpp => "recommender.value.fitLlamaComplete",
                }
            } else {
                "recommender.value.fitModelOnly"
            }),
            source: fit.source.clone(),
        });
    }
    if let Some(detail) = engine.for_card.as_ref().filter(|_| engine_for_card) {
        reasons.push(UiText::new("recommender.reason.engineForCard").text("engine", engine_name));
        evidence.push(Criterion {
            criterion: UiText::new("recommender.criterion.engineForCard"),
            value: UiText::new("recommender.value.yes"),
            source: detail.clone(),
        });
    }
    // Velocidad publicada por el autor (regla 3): ordena solo con tarjeta de
    // la misma familia y el modelo entero en las tarjetas.
    let published = super::model_knowledge::published_speed(variant.id).map(|p| {
        let not_applied_reason =
            published_not_applied(p, input.facts, fit.tier, fit.complete).map(UiText::new);
        PublishedSpeedDto {
            tokens_per_second: p.tokens_per_second,
            test: UiText::new(p.test_code),
            hardware: UiText::new(p.hardware_code),
            source: p.source.text(),
            applies: not_applied_reason.is_none(),
            not_applied_reason,
        }
    });
    if let Some(p) = &published {
        evidence.push(Criterion {
            criterion: UiText::new("recommender.criterion.publishedSpeed"),
            // `test` y `hardware` vienen de la tabla de conocimiento como
            // códigos: el front los redacta en el idioma de la interfaz.
            value: UiText::new(match p.not_applied_reason.as_ref().map(|r| r.code) {
                None => "recommender.value.publishedApplies",
                Some("recommender.notApplied.otherFamily") => {
                    "recommender.value.publishedOtherFamily"
                }
                Some("recommender.notApplied.notAllInCards") => {
                    "recommender.value.publishedNotAllInCards"
                }
                Some(_) => "recommender.value.publishedFitIncomplete",
            })
            .num("tokensPerSecond", p.tokens_per_second)
            .ui("test", p.test.clone())
            .ui("hardware", p.hardware.clone()),
            source: p.source.clone(),
        });
    }
    let declared = super::model_knowledge::declared_size(base.id);
    if let Some(size) = declared {
        evidence.push(Criterion {
            criterion: UiText::new("recommender.criterion.declaredSize"),
            value: UiText::new("recommender.value.declaredSize").num("billions", size.billions),
            source: size.source.text(),
        });
    }
    let answers_here = input
        .usage
        .iter()
        .find(|u| u.variant_id == variant.id)
        .map(|u| u.answers)
        .unwrap_or(0);
    if answers_here > 0 {
        evidence.push(Criterion {
            criterion: UiText::new("recommender.criterion.usageHere"),
            value: UiText::new("recommender.value.usageHere").int("answers", answers_here),
            source: UiText::new("recommender.source.usage"),
        });
    }

    CandidateDto {
        variant_id: variant.id.to_string(),
        engine_id: engine_id.to_string(),
        engine_name: engine_name.to_string(),
        base_id: base.id.to_string(),
        model_name: base.name.to_string(),
        label: variant.label.to_string(),
        action,
        download_bytes,
        extra_download_bytes,
        present,
        present_path,
        present_note,
        engine_installed,
        engine_status: engine.status,
        license_name: variant.license.name.to_string(),
        license_url: variant.license.url.to_string(),
        license_standard_open: variant.license.is_standard_open(),
        model_card: base.model_card.to_string(),
        eligible: exclusion.is_none(),
        exclusion,
        speed_tier: fit.tier,
        speed_plain,
        measured,
        published,
        engine_for_card,
        declared_billions: declared.map(|s| s.billions),
        answers_here,
        fit_complete,
        rank: None,
        uses_score,
        reasons,
        cautions,
        memory_plain: fit.memory,
        context_tokens: fit.context_tokens,
        context_pages: fit.context_tokens.map(|tokens| tokens / TOKENS_PER_PAGE),
        difference: None,
        evidence,
        ram_read_bytes: fit.ram_read_bytes,
        tried_speed,
        tight: left.is_some(),
        blind,
    }
}

/// Rapidez comparada (regla 3): `Greater` = `a` más rápida. Lo medido manda;
/// sin medida, la regla relativa.
fn cmp_speed(a: &CandidateDto, b: &CandidateDto) -> std::cmp::Ordering {
    cmp_known_speed(a, b, |c| speed_level(c.speed_tier))
}

/// Lo mismo, con otra manera de ordenar los que no tienen cifra.
fn cmp_known_speed(
    a: &CandidateDto,
    b: &CandidateDto,
    level: impl Fn(&CandidateDto) -> i32,
) -> std::cmp::Ordering {
    // Prioridad: medido aquí > publicado por el autor (misma familia de
    // tarjeta, entero en las tarjetas) > regla relativa.
    let counted = |c: &CandidateDto| c.measured.clone().filter(|m| m.counts);
    let published = |c: &CandidateDto| c.published.clone().filter(|p| p.applies);
    match (counted(a), counted(b)) {
        (Some(x), Some(y)) => x.tokens_per_second.total_cmp(&y.tokens_per_second),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => match (published(a), published(b)) {
            (Some(x), Some(y)) => x.tokens_per_second.total_cmp(&y.tokens_per_second),
            (Some(_), None) => std::cmp::Ordering::Greater,
            (None, Some(_)) => std::cmp::Ordering::Less,
            (None, None) => level(a).cmp(&level(b)),
        },
    }
}

/// Mejor variante de un grupo (mismo modelo, mismo motor) según la
/// preferencia (regla 5).
fn best_in_group<'c>(group: &[&'c CandidateDto], preference: Preference) -> &'c CandidateDto {
    let not_beaten =
        |orders: &[DocumentedOrder], set: &[&'c CandidateDto]| -> Vec<&'c CandidateDto> {
            set.iter()
                .copied()
                .filter(|c| {
                    !set.iter()
                        .any(|o| beats(orders, &o.variant_id, &c.variant_id))
                })
                .collect()
        };
    let top_tier = |set: &[&'c CandidateDto]| -> Vec<&'c CandidateDto> {
        let Some(best) = set.iter().copied().max_by(|a, b| cmp_speed(a, b)) else {
            return Vec::new();
        };
        set.iter()
            .copied()
            .filter(|c| cmp_speed(c, best) == std::cmp::Ordering::Equal)
            .collect()
    };
    let top_level = |set: &[&'c CandidateDto]| -> Vec<&'c CandidateDto> {
        let best = set.iter().map(|c| c.speed_tier).max().flatten();
        set.iter()
            .copied()
            .filter(|c| c.speed_tier == best)
            .collect()
    };
    let narrowed = match preference {
        Preference::Fast => not_beaten(SPEED_ORDERS, &top_tier(group)),
        Preference::Balanced => not_beaten(QUALITY_ORDERS, &top_tier(group)),
        // «Más calidad»: la mejor versión documentada DENTRO del mejor nivel
        // de rapidez que alcanza el modelo (nunca una que baje de nivel).
        Preference::Quality => not_beaten(QUALITY_ORDERS, &top_level(group)),
    };
    narrowed
        .into_iter()
        .min_by(|a, b| {
            b.present
                .cmp(&a.present)
                .then(b.answers_here.cmp(&a.answers_here))
                .then(by_download(a, b, preference))
                .then(a.variant_id.cmp(&b.variant_id))
        })
        .expect("un grupo nunca está vacío")
}

/// Desempate por tamaño según la preferencia (regla 5): «más calidad» = el
/// archivo mayor que cabe dentro del mismo modelo; si no, la descarga menor.
fn by_download(a: &CandidateDto, b: &CandidateDto, preference: Preference) -> std::cmp::Ordering {
    let smaller = a
        .download_bytes
        .unwrap_or(u64::MAX)
        .cmp(&b.download_bytes.unwrap_or(u64::MAX));
    match preference {
        Preference::Quality => b
            .download_bytes
            .unwrap_or(0)
            .cmp(&a.download_bytes.unwrap_or(0)),
        Preference::Fast | Preference::Balanced => smaller,
    }
}

/// Desempate por tamaño entre modelos (regla 6): «más calidad» y «equilibrado» = más
/// parámetros DECLARADOS (sin dato, detrás; regla general no medida) y, a igualdad, el archivo
/// mayor o la descarga menor; «rápido» = el que más corre en el equipo de pruebas de ForJalAI (T12).
///
/// Hasta T12, «equilibrado» era la descarga menor: con sitio de sobra proponía el modelo más
/// pequeño de todos.
fn by_size(a: &CandidateDto, b: &CandidateDto, preference: Preference) -> std::cmp::Ordering {
    let smaller = a
        .download_bytes
        .unwrap_or(u64::MAX)
        .cmp(&b.download_bytes.unwrap_or(u64::MAX));
    let more_parameters = match (a.declared_billions, b.declared_billions) {
        (Some(x), Some(y)) => y.total_cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };
    // De los que no se han probado no se sabe: detrás.
    let tried = |c: &CandidateDto| c.tried_speed.unwrap_or(0.0);
    match preference {
        Preference::Quality => more_parameters.then(
            b.download_bytes
                .unwrap_or(0)
                .cmp(&a.download_bytes.unwrap_or(0)),
        ),
        Preference::Balanced => more_parameters.then(smaller),
        Preference::Fast => tried(b).total_cmp(&tried(a)).then(smaller),
    }
}

/// Nivel de rapidez como número (regla 6, «equilibrado»): con lecturas de
/// disco = 0, sobre todo memoria del equipo = 1, tarjetas + memoria = 2,
/// todo en las tarjetas = 3. Sin nivel (no elegible) = 0.
fn speed_level(tier: Option<SpeedTier>) -> i32 {
    match tier {
        Some(SpeedTier::AllInCards) => 3,
        Some(SpeedTier::CardsAndRam) => 2,
        Some(SpeedTier::MostlyRam) => 1,
        Some(SpeedTier::WithDiskReads) | None => 0,
    }
}

/// Con qué soltura escribe, en la misma escala de 0 a 3 (T12). De los que se han probado en el
/// equipo de ForJalAI, por lo que corren allí repartidos igual: uno con expertos, repartido con la
/// RAM, puede ir como otro que cabe entero. De los demás, por dónde viven.
fn pace(c: &CandidateDto) -> i32 {
    match (c.speed_tier, c.tried_speed) {
        _ if c.is_slow() => 0,
        (Some(SpeedTier::AllInCards), _) | (_, None) => speed_level(c.speed_tier),
        (_, Some(speed)) if speed >= 30.0 => 3,
        (_, Some(speed)) if speed >= 15.0 => 2,
        (_, Some(_)) => 1,
    }
}

/// Puntuación de «equilibrado» entre modelos (regla 6): usos + nivel de
/// rapidez.
fn balanced_sum(c: &CandidateDto) -> i32 {
    // Uno que se queda con casi toda la RAM no es un equilibrio (T12).
    c.uses_score + pace(c) - i32::from(c.tight)
}

/// Nivel de rapidez para «más calidad» (T12): entre los que se leen según escriben, la rapidez no
/// decide; y uno que irá más despacio de lo que se lee va detrás de todos.
fn quality_level(c: &CandidateDto) -> i32 {
    match c.tried_speed {
        _ if c.is_slow() => -1,
        Some(speed) if speed >= COMFORTABLE_SPEED => speed_level(Some(SpeedTier::AllInCards)),
        _ => speed_level(c.speed_tier),
    }
}

/// Orden entre modelos (regla 6): `Less` = `a` va antes.
fn cross_order(a: &CandidateDto, b: &CandidateDto, preference: Preference) -> std::cmp::Ordering {
    let by_tier = cmp_speed(b, a);
    let by_uses = b.uses_score.cmp(&a.uses_score);
    // «Más calidad»: la rapidez solo separa por NIVEL (regla relativa); las
    // cifras exactas (medidas o publicadas) no deciden: el desempate es el
    // mayor que cabe.
    let by_level = quality_level(b).cmp(&quality_level(a));
    // «Equilibrado»: la SUMA de usos + nivel de rapidez (0–3) pesa ambos a la
    // vez; dentro de la misma suma ordena la rapidez (medido > publicado >
    // regla relativa).
    let by_sum = balanced_sum(b).cmp(&balanced_sum(a));
    let primary = match preference {
        Preference::Fast => a.is_slow().cmp(&b.is_slow()).then(by_tier).then(by_uses),
        Preference::Balanced => by_sum.then(cmp_known_speed(b, a, pace)),
        Preference::Quality => by_uses.then(by_level),
    };
    // «Más calidad»: a igual tamaño declarado, lo ya descargado va antes
    // (nunca se propone descargar otro modelo del mismo tamaño declarado).
    let keep_same_size = match preference {
        Preference::Quality
            if a.declared_billions.is_some() && a.declared_billions == b.declared_billions =>
        {
            b.present.cmp(&a.present)
        }
        _ => std::cmp::Ordering::Equal,
    };
    primary
        .then(keep_same_size)
        .then(b.fit_complete.cmp(&a.fit_complete))
        .then(b.engine_for_card.cmp(&a.engine_for_card))
        .then(b.present.cmp(&a.present))
        .then(b.answers_here.cmp(&a.answers_here))
        .then(b.engine_installed.cmp(&a.engine_installed))
        .then(by_size(a, b, preference))
        .then(a.variant_id.cmp(&b.variant_id))
}

/// Diferencia llana de una alternativa frente a la recomendación.
fn difference(alt: &CandidateDto, rec: &CandidateDto) -> Vec<UiText> {
    let mut parts: Vec<UiText> = Vec::new();
    if rec.fit_complete && !alt.fit_complete {
        parts.push(UiText::new("recommender.difference.fitIncomplete"));
    }
    if alt.engine_id != rec.engine_id {
        parts.push(
            UiText::new("recommender.difference.otherEngine")
                .text("engine", alt.engine_name.clone()),
        );
        if rec.engine_for_card && !alt.engine_for_card {
            parts.push(UiText::new("recommender.difference.engineNotForCard"));
        }
    }
    // Si la comparación sale de las cifras publicadas (ninguno tiene medida
    // propia que cuente), se dice así: no es una cifra de este equipo.
    let counted = |c: &CandidateDto| c.measured.as_ref().is_some_and(|m| m.counts);
    let by_author = !counted(alt)
        && !counted(rec)
        && alt.published.as_ref().is_some_and(|p| p.applies)
        && rec.published.as_ref().is_some_and(|p| p.applies);
    let (faster, slower) = if by_author {
        (
            "recommender.difference.fasterByAuthor",
            "recommender.difference.slowerByAuthor",
        )
    } else {
        (
            "recommender.difference.faster",
            "recommender.difference.slower",
        )
    };
    let applies = |c: &CandidateDto| c.published.as_ref().is_some_and(|p| p.applies);
    let mixed = !counted(alt) && !counted(rec) && applies(alt) != applies(rec);
    // Uno con cifra publicada y otro sin ella: la frase solo usa la regla
    // relativa (lo publicado de uno no dice nada del otro en este equipo).
    let speed = if mixed {
        alt.speed_tier.cmp(&rec.speed_tier)
    } else {
        cmp_speed(alt, rec)
    };
    match speed {
        std::cmp::Ordering::Greater => parts.push(UiText::new(faster)),
        std::cmp::Ordering::Less => parts.push(UiText::new(slower)),
        std::cmp::Ordering::Equal => {}
    }
    // Misma familia y motor (otra versión del mismo modelo): calidad
    // documentada (regla 4; entre modelos distintos no se compara).
    if alt.base_id == rec.base_id && alt.engine_id == rec.engine_id {
        if beats(QUALITY_ORDERS, &rec.variant_id, &alt.variant_id) {
            parts.push(UiText::new("recommender.difference.lessQuality"));
        } else if beats(QUALITY_ORDERS, &alt.variant_id, &rec.variant_id) {
            parts.push(UiText::new("recommender.difference.moreQuality"));
        }
    }
    match alt.uses_score.cmp(&rec.uses_score) {
        std::cmp::Ordering::Greater => parts.push(UiText::new("recommender.difference.betterUses")),
        std::cmp::Ordering::Less => parts.push(UiText::new("recommender.difference.worseUses")),
        std::cmp::Ordering::Equal => {}
    }
    if alt.present && !rec.present {
        // La recomendación exige descargar y esta ya está: se dice primero y
        // el resto va detrás; el front lo redacta como una sola frase («Ya
        // lo tienes descargado: puedes empezar ahora; algo menos de calidad
        // según su documentación.»).
        parts.insert(0, UiText::new("recommender.difference.alreadyDownloaded"));
        return parts;
    } else if let (Some(a), Some(r)) = (alt.download_bytes, rec.download_bytes)
        && !alt.present
    {
        let code = match a.cmp(&r) {
            std::cmp::Ordering::Less => Some("recommender.difference.smallerDownload"),
            std::cmp::Ordering::Greater => Some("recommender.difference.largerDownload"),
            std::cmp::Ordering::Equal => None,
        };
        if let Some(code) = code {
            parts.push(
                UiText::new(code)
                    .num("gb", gb(a))
                    .num("recommendedGb", gb(r)),
            );
        }
    }
    if parts.is_empty() {
        parts.push(UiText::new("recommender.difference.similar"));
    }
    parts
}

/// Cuántas cifras publicadas se llaman «de las más rápidas» en Sencillo.
const PUBLISHED_TOP: usize = 3;

/// Recomendador PURO (reglas declaradas en la cabecera del módulo).
pub fn recommend(input: &RecommendInput<'_>) -> RecommendationDto {
    let uses = input.answers.effective_uses();
    let basalt = check_engine(input.basalt_manifest, input.facts);
    let strata = check_engine(input.strata_manifest, input.facts);
    let llama = check_engine(input.llama_manifest, input.facts);
    let mut candidates: Vec<CandidateDto> = VARIANTS
        .iter()
        .map(|variant| evaluate_variant(variant, input, &uses, &basalt, &strata, &llama))
        .collect();
    // «De los más rápidos según su autor»: las 3 cifras publicadas más altas
    // entre las opciones elegibles en las que la cifra sirve (sin medida
    // propia que cuente).
    let mut figures: Vec<f64> = candidates
        .iter()
        .filter(|c| c.eligible && c.measured.as_ref().is_none_or(|m| !m.counts))
        .filter_map(|c| c.published.as_ref().filter(|p| p.applies))
        .map(|p| p.tokens_per_second)
        .collect();
    figures.sort_by(|a, b| b.total_cmp(a));
    figures.dedup();
    let threshold = figures.get(PUBLISHED_TOP - 1).or(figures.last()).copied();
    for c in candidates.iter_mut() {
        let top = c.eligible
            && c.measured.as_ref().is_none_or(|m| !m.counts)
            && c.published
                .as_ref()
                .is_some_and(|p| p.applies && threshold.is_some_and(|t| p.tokens_per_second >= t));
        if top {
            c.reasons.insert(
                1.min(c.reasons.len()),
                UiText::new("recommender.reason.topPublished"),
            );
        }
    }

    // Grupos (motor, modelo) de elegibles → mejor variante de cada uno.
    let mut groups: Vec<(String, String)> = candidates
        .iter()
        .filter(|c| c.eligible)
        .map(|c| (c.engine_id.clone(), c.base_id.clone()))
        .collect();
    groups.sort();
    groups.dedup();
    let mut winners: Vec<&CandidateDto> = groups
        .iter()
        .map(|(engine, base)| {
            let group: Vec<&CandidateDto> = candidates
                .iter()
                .filter(|c| c.eligible && &c.engine_id == engine && &c.base_id == base)
                .collect();
            best_in_group(&group, input.answers.preference)
        })
        .collect();
    // Los que no verán las imágenes que se les quiere enseñar, detrás de todos.
    let order = |a: &&CandidateDto, b: &&CandidateDto| {
        a.blind
            .cmp(&b.blind)
            .then_with(|| cross_order(a, b, input.answers.preference))
    };
    winners.sort_by(order);
    // Puesto entre las opciones: solo la versión elegida de cada modelo.
    let ranked: Vec<CandidateDto> = winners
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut c = (*c).clone();
            c.rank = Some(u32::try_from(i + 1).unwrap_or(u32::MAX));
            c
        })
        .collect();

    let any = !ranked.is_empty();
    let mut useful = ranked.iter().filter(|c| !c.blind).cloned();
    let recommended = useful.next();
    let mut alternatives: Vec<CandidateDto> = useful.take(2).collect();

    // Ranking completo para Avanzado, coherente con la recomendación: primero
    // la versión elegida de cada modelo en el orden de la recomendación (el 1
    // es la recomendada; el 2 y el 3, las alternativas, salvo la ya
    // descargada que se añade abajo); después las demás
    // versiones elegibles (sin puesto: no compiten), y al final las excluidas.
    let mut others: Vec<&CandidateDto> = candidates
        .iter()
        .filter(|c| c.eligible && !winners.iter().any(|w| w.variant_id == c.variant_id))
        .collect();
    others.sort_by(order);
    let mut excluded: Vec<&CandidateDto> = candidates.iter().filter(|c| !c.eligible).collect();
    excluded.sort_by(|a, b| a.variant_id.cmp(&b.variant_id));
    let ranking: Vec<CandidateDto> = ranked
        .into_iter()
        .chain(others.into_iter().chain(excluded).cloned())
        .collect();

    // Si la recomendación exige descargar y hay una opción YA DESCARGADA
    // elegible (aunque sea otra versión del mismo modelo), esa opción aparece
    // siempre entre las alternativas: la primera ya descargada en el orden
    // del ranking ocupa el último hueco (o se añade si hay menos de dos).
    if let Some(rec) = &recommended
        && !rec.present
        && !alternatives.iter().any(|a| a.present)
        && let Some(ready) = ranking
            .iter()
            .find(|c| c.eligible && !c.blind && c.present && c.variant_id != rec.variant_id)
    {
        if alternatives.len() < 2 {
            alternatives.push(ready.clone());
        } else {
            alternatives[1] = ready.clone();
        }
    }
    if let Some(rec) = &recommended {
        for alt in &mut alternatives {
            alt.difference = Some(difference(alt, rec));
        }
    }

    let none_reason = recommended.is_none().then(|| {
        if any {
            // Algo cabe, pero nada que vea imágenes.
            UiText::new("recommender.none.noImages")
        } else if [&basalt, &strata, &llama]
            .iter()
            .all(|engine| engine.status != EngineStatus::Compatible)
        {
            UiText::new("recommender.none.noEngine")
        } else {
            UiText::new("recommender.none.nothingFits")
        }
    });

    RecommendationDto {
        knowledge_version: KNOWLEDGE_VERSION.to_string(),
        knowledge_gathered_on: GATHERED_ON.to_string(),
        answers: input.answers.clone(),
        effective_uses: uses,
        recommended,
        alternatives,
        none_reason,
        ranking,
        rules: RULES.iter().map(|rule| UiText::new(rule)).collect(),
        excluded_models: EXCLUDED
            .iter()
            .map(|excluded| ExcludedModelDto {
                what: excluded.what.to_string(),
                reason: UiText::new(excluded.reason_code),
                source: excluded.source.text(),
            })
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Comando IPC
// ---------------------------------------------------------------------------

/// Error IPC del recomendador.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendCommandError {
    pub code: String,
    pub message: UiText,
}

/// Comando IPC: recomienda motor + modelo para las respuestas dadas. Solo
/// lectura: hechos del equipo (caché T1.4B), manifiestos incorporados,
/// escaneo de modelos de Basalt (T1.6) y de Strata (T1.7B) y recibos de
/// instalación de la app (T1.5A). No descarga ni ejecuta nada.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_recommend(
    app: tauri::AppHandle,
    cache: tauri::State<'_, crate::system::cache::SystemFactsCache>,
    store: tauri::State<'_, super::store::ProfileStore>,
    strata_store: tauri::State<'_, super::strata_service::StrataProfileStore>,
    storage: tauri::State<'_, std::sync::Arc<crate::storage::StorageState>>,
    folders_store: tauri::State<'_, super::model_folders::ModelFoldersStore>,
    answers: Answers,
) -> Result<RecommendationDto, RecommendCommandError> {
    super::model_inventory::evaluate_here(
        &app,
        &cache,
        &store,
        &strata_store,
        &storage,
        &folders_store,
        &answers,
    )
    .await
    .map(|evaluation| evaluation.recommendation)
    .map_err(|error| RecommendCommandError {
        code: error.code,
        message: error.message,
    })
}

/// Lo que la capa IPC lee del equipo (fuera del núcleo puro).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
pub(crate) struct GatherRequest {
    /// `(id, ruta del modelo)` de los perfiles de Basalt.
    pub basalt_profiles: Vec<(String, std::path::PathBuf)>,
    /// `(id, familia, modelo)` de los perfiles de Strata.
    pub strata_profiles: Vec<(String, String, String)>,
    /// `(id, ruta del modelo)` de los perfiles de llama.cpp.
    pub llama_profiles: Vec<(String, std::path::PathBuf)>,
    pub app_local_data: Option<std::path::PathBuf>,
    pub engines_root: Option<std::path::PathBuf>,
    pub speed_rows: Vec<crate::storage::store::SpeedSampleRow>,
    /// `(perfil, modelo, respuestas completas)`.
    pub usage_rows: Vec<(Option<String>, Option<String>, i64)>,
    /// T5: carpetas recordadas por el usuario (ya validadas) donde buscar
    /// también `.basalt` y `.gguf`.
    pub user_folders: Vec<std::path::PathBuf>,
}

/// Hechos locales reunidos (bloqueante: disco).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
pub(crate) struct Gathered {
    pub basalt_free: Option<u64>,
    pub basalt_kind: Option<VolumeKind>,
    pub strata_free: Option<u64>,
    pub present_basalt: Vec<PresentBasalt>,
    pub present_strata: Vec<(String, String)>,
    pub strata_contexts: Vec<(String, String, u32)>,
    pub installed: Vec<String>,
    pub measured: Vec<MeasuredSpeedDto>,
    pub usage: Vec<VariantUsage>,
    /// T5: la búsqueda de `.basalt` tal cual (el inventario la reutiliza).
    pub basalt_scan: super::guided::ModelScanReport,
    /// T5: el escaneo de Strata tal cual (el inventario lo reutiliza).
    pub strata_scan: super::strata_models::StrataModelsScanReportDto,
    /// T7: los `.gguf` que son un modelo (sin los complementos ni las demás
    /// partes de uno dividido).
    pub gguf_files: Vec<GgufFile>,
    /// T16: los que ya tienen lo que les hace ver.
    pub can_see: Vec<String>,
    /// Avisos de su búsqueda que no estaban ya en `basalt_scan`.
    pub gguf_warnings: Vec<UiText>,
    pub gguf_truncated: bool,
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
impl Gathered {
    /// Añade los `.gguf` que bajó Strata y que también abre llama.cpp.
    pub fn with_strata_ggufs(mut self) -> Self {
        let found = strata_ggufs(
            std::path::Path::new(&self.strata_scan.data_folder.path),
            &self.gguf_files,
        );
        self.gguf_files.extend(found);
        self
    }

    pub fn input<'a>(
        &'a self,
        facts: &'a SystemFacts,
        answers: &'a Answers,
        basalt_manifest: Option<&'a EngineManifest>,
        strata_manifest: Option<&'a EngineManifest>,
        llama_manifest: Option<&'a EngineManifest>,
    ) -> RecommendInput<'a> {
        RecommendInput {
            facts,
            answers,
            basalt_manifest,
            strata_manifest,
            llama_manifest,
            gguf_files: &self.gguf_files,
            can_see: &self.can_see,
            basalt_disk_free_bytes: self.basalt_free,
            basalt_disk_kind: self.basalt_kind,
            strata_disk_free_bytes: self.strata_free,
            present_basalt: &self.present_basalt,
            present_strata: &self.present_strata,
            strata_contexts: &self.strata_contexts,
            installed_engines: &self.installed,
            measured: &self.measured,
            usage: &self.usage,
        }
    }
}

/// Reúne los hechos locales: escaneo de `.basalt` (carpetas de los perfiles
/// + `models/` de la app; cabecera de 64 KiB SOLO de los que tienen nombre
/// de paquete de la tabla A), modelos de Strata, recibos de instalación y
/// velocidades medidas.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
pub(crate) fn gather_local(request: GatherRequest) -> Gathered {
    let mut by_file = request.basalt_profiles.clone();
    by_file.extend(request.llama_profiles.iter().cloned());
    let profile_variants = profile_variants(&by_file, &request.strata_profiles);
    let models_dir = request.app_local_data.as_ref().map(|b| b.join("models"));
    let basalt_dir = models_dir.as_ref().map(|m| m.join("basalt"));
    let basalt_volume = basalt_dir
        .as_ref()
        .map(|dir| crate::system::real::probe_volume_at(dir));
    let gguf_scan = super::guided::scan_models_with(
        &super::guided::ModelScanRequest {
            profile_model_paths: request
                .llama_profiles
                .into_iter()
                .map(|(_, path)| path)
                .collect(),
            user_folders: request.user_folders.clone(),
            app_models_dir: models_dir.clone(),
            clock: super::guided::ScanClock::default(),
        },
        "gguf",
    );
    let gguf_files: Vec<GgufFile> = gguf_scan
        .models
        .into_iter()
        .filter_map(|mut file| {
            let header = super::gguf::read(&file.path);
            match &header {
                Err(GgufProblem::NotAModel | GgufProblem::NotFirstShard) => return None,
                // Con todas sus partes, si está dividido.
                Ok(info) => file.size_bytes = Some(info.size_bytes),
                Err(_) => {}
            }
            Some(GgufFile { file, header })
        })
        .collect();
    let gguf_dir = models_dir.as_ref().map(|models| models.join("gguf"));
    let can_see = can_see(&gguf_files, gguf_dir.as_deref());
    let scan = super::guided::scan_models(&super::guided::ModelScanRequest {
        profile_model_paths: request
            .basalt_profiles
            .into_iter()
            .map(|(_, path)| path)
            .collect(),
        user_folders: request.user_folders,
        app_models_dir: models_dir,
        clock: super::guided::ScanClock::default(),
    });
    let present_basalt: Vec<PresentBasalt> = scan
        .models
        .iter()
        .filter_map(|model| {
            let stem = model.path.file_stem()?.to_string_lossy().into_owned();
            if !VARIANTS.iter().any(|variant| {
                matches!(&variant.download, Download::BasaltPack(pack) if pack.file_stem == stem)
            }) {
                return None;
            }
            let header = super::guided::read_model_header(&model.path);
            Some(PresentBasalt {
                stem,
                size_bytes: model.size_bytes,
                path: model.path.to_string_lossy().into_owned(),
                header_verified: header.check == ModelHeaderCheck::Verified,
                sections: header.sections,
            })
        })
        .collect();
    let samples: Vec<SpeedSample> = request
        .speed_rows
        .into_iter()
        .map(SpeedSample::from)
        .collect();
    let measured = measured_speeds(&samples, &profile_variants);
    let usage_rows: Vec<UsageRow> = request
        .usage_rows
        .into_iter()
        .map(|(profile_id, model_id, answers)| UsageRow {
            profile_id,
            model_id,
            answers: u32::try_from(answers).unwrap_or(0),
        })
        .collect();
    let usage = answer_usage(&usage_rows, &profile_variants);
    let strata_scan = super::strata_models::scan_models();
    let strata_free =
        crate::system::real::probe_volume_at(std::path::Path::new(&strata_scan.data_folder.path))
            .free_bytes;
    let found_strata: Vec<_> = super::strata_models::CATALOG
        .iter()
        .filter_map(|row| {
            super::strata_models::find_run_config_for_row(&strata_scan.run_configs, row)
                .map(|config| (row, config))
        })
        .collect();
    let present_strata: Vec<(String, String)> = found_strata
        .iter()
        .map(|(row, _)| (row.family.to_string(), row.model.to_string()))
        .collect();
    // Ilegible o sin contexto: no se sabe (no se supone el de la app).
    let strata_contexts: Vec<(String, String, u32)> = found_strata
        .iter()
        .filter_map(|(row, config)| {
            let info =
                super::strata_models::read_config_info(std::path::Path::new(&config.path)).ok()?;
            Some((
                row.family.to_string(),
                row.model.to_string(),
                info.context_tokens,
            ))
        })
        .collect();
    let mut installed: Vec<String> = request
        .engines_root
        .map(|root| {
            super::install::scan_receipts(&root)
                .receipts
                .into_iter()
                .map(|receipt| receipt.engine_id)
                .collect()
        })
        .unwrap_or_default();
    installed.sort();
    installed.dedup();
    // Las dos búsquedas miran las mismas carpetas: cada aviso, una vez.
    let gguf_warnings = gguf_scan
        .warnings
        .into_iter()
        .filter(|warning| !scan.warnings.contains(warning))
        .map(|warning| warning.message)
        .collect();
    Gathered {
        gguf_files,
        can_see,
        gguf_warnings,
        gguf_truncated: gguf_scan.truncated,
        basalt_free: basalt_volume.as_ref().and_then(|v| v.free_bytes),
        basalt_kind: basalt_volume.and_then(|v| v.kind),
        strata_free,
        present_basalt,
        present_strata,
        strata_contexts,
        installed,
        measured,
        usage,
        basalt_scan: scan,
        strata_scan,
    }
}

/// Los modelos de la tabla (`file_stem`) que ya tienen lo que les hace ver (T16): entero, junto al
/// modelo o donde lo baja ForJalAI (`own`), aunque el modelo aún no esté.
fn can_see(files: &[GgufFile], own: Option<&std::path::Path>) -> Vec<String> {
    let packs = VARIANTS
        .iter()
        .filter_map(|variant| match &variant.download {
            Download::Gguf(pack) => Some((pack, pack.vision.as_ref()?)),
            _ => None,
        });
    packs
        .filter(|(pack, vision)| {
            let beside = files
                .iter()
                .filter(|found| found.is(pack))
                .map(|found| found.file.path.with_file_name(vision.file));
            own.map(|own| own.join(pack.file_stem).join(vision.file))
                .into_iter()
                .chain(beside)
                .any(|path| super::companions::is_whole(&path, vision.size_bytes))
        })
        .map(|(pack, _)| pack.file_stem.to_string())
        .collect()
}

/// Los `.gguf` que bajó Strata y que también abre llama.cpp (T11): los de la tabla.
/// De los demás no se sabe si los conoce.
fn strata_ggufs(data_folder: &std::path::Path, known: &[GgufFile]) -> Vec<GgufFile> {
    let key = |path: &std::path::Path| super::model_folders::path_key(&path.to_string_lossy());
    super::guided::scan_models_with(
        &super::guided::ModelScanRequest {
            profile_model_paths: Vec::new(),
            user_folders: vec![data_folder.join("models")],
            app_models_dir: None,
            clock: super::guided::ScanClock::default(),
        },
        "gguf",
    )
    .models
    .into_iter()
    .filter(|file| {
        known
            .iter()
            .all(|one| key(&one.file.path) != key(&file.path))
    })
    .filter_map(|file| {
        let pack = VARIANTS
            .iter()
            .find_map(|variant| match &variant.download {
                Download::Gguf(pack) if has_name(&file.path, pack.file) => Some(pack),
                _ => None,
            })?;
        let header = super::gguf::read(&file.path);
        Some(GgufFile { file, header }).filter(|found| found.is(pack))
    })
    .collect()
}

/// Respuestas guardadas que se leen como mucho (las más recientes).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
pub(crate) const SPEED_SAMPLES_READ: u32 = 2_000;

/// Perfiles guardados → variante de la tabla A. Basalt y llama.cpp: nombre del
/// archivo del modelo; Strata: familia y modelo del catálogo.
pub fn profile_variants(
    by_file: &[(String, std::path::PathBuf)],
    strata: &[(String, String, String)],
) -> Vec<ProfileVariant> {
    let mut out = Vec::new();
    for (id, path) in by_file {
        let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        if let Some(variant) = VARIANTS.iter().find(|variant| match &variant.download {
            Download::BasaltPack(pack) => pack.file_stem == stem,
            Download::Gguf(pack) => has_name(path, pack.file),
            Download::StrataInstaller { .. } => false,
        }) {
            out.push(ProfileVariant {
                profile_id: id.clone(),
                variant_id: variant.id.to_string(),
            });
        }
    }
    for (id, family, model) in strata {
        if let Some(variant) = VARIANTS.iter().find(|variant| {
            matches!(&variant.download, Download::StrataInstaller { family: f, model: m, .. } if f == family && m == model)
        }) {
            out.push(ProfileVariant {
                profile_id: id.clone(),
                variant_id: variant.id.to_string(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests;
