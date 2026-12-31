//! Tabla de conocimiento de modelos (T2, fase 1): qué modelo es, qué sabe
//! hacer, con qué motor se ejecuta, de dónde se descarga y con qué licencia.
//!
//! # Qué es
//!
//! Datos DECLARATIVOS embebidos y versionados ([`KNOWLEDGE_VERSION`]) que
//! unen los modelos documentados de Basalt 0.7.2 (paquetes `.basalt` de
//! [`super::model_families::DOCUMENTED_PACKS`]) y de Strata 0.2.29 (filas de
//! [`super::strata_models::CATALOG`]). La consume el recomendador (fase 3) y
//! la descarga de Basalt (fase 2). Módulo PURO: no toca la red ni el disco.
//!
//! # Regla de oro
//!
//! Cada dato lleva su FUENTE. Una capacidad que la fuente no afirma es
//! [`Evidence::NoData`] («sin dato») y NUNCA cuenta como «sí»
//! ([`Evidence::counts_as_yes`]). Fuentes admitidas, todas de solo lectura:
//!
//! - documentación EMPAQUETADA de Basalt 0.7.2 (`docs/models/index.md`,
//!   `docs/models/models.json`, guías `docs/models/*.md`);
//! - `docs/MODELS.md` de la release v0.2.29 del repositorio oficial de
//!   Strata (`Niko1221/Strata`) y el código instalado de Strata 0.2.29
//!   (`setup.py`, `strata_control/*_family.py`), igual que `strata_models`;
//! - fichas oficiales (README) y metadatos públicos (API pública de Hugging
//!   Face `api/models/<repo>`: commit, tamaño y SHA-256 LFS de cada archivo,
//!   licencia declarada, `gated`) de los repositorios que esas
//!   documentaciones enlazan, leídos el [`GATHERED_ON`] SIN credenciales.
//!
//! Criterio de capacidad (declarado, uniforme): «sí» solo si la fuente lo
//! AFIRMA en texto (una fila de tabla de pruebas sin afirmación no basta);
//! «no» solo si la fuente lo NIEGA; en otro caso «sin dato».
//!
//! # Descargas fijadas
//!
//! Los paquetes de Basalt fijan repositorio + COMMIT + archivo + tamaño +
//! SHA-256 publicados por la fuente (API de HF; contrastados además con las
//! cabeceras `X-Linked-Size`/`X-Linked-ETag` de la URL de descarga: las 24
//! cifras publicadas coinciden). En ejecución la app no consulta la API: pide
//! el archivo fijado. Límite declarado: si el autor republica un paquete, la
//! tabla lo ignora hasta una nueva versión de la tabla.

#[cfg(test)]
use super::model_families::{ModelFamily, family_by_id};
use crate::ui_text::Cite;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Versión de la tabla (fecha de recogida de los datos).
pub const KNOWLEDGE_VERSION: &str = "t12-2026-12-26";

/// Fecha en la que se leyeron las fuentes remotas (API y fichas de HF) de los
/// modelos de Basalt y Strata. Las de llama.cpp se leyeron el 2026-12-22.
pub const GATHERED_ON: &str = "2026-12-13";

/// ¿Qué dice la fuente de una capacidad?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// La fuente lo afirma.
    Yes,
    /// La fuente lo niega.
    No,
    /// La fuente no lo dice: «sin dato». Nunca cuenta como «sí».
    NoData,
}

impl Evidence {
    /// Solo una afirmación documentada cuenta como «sí».
    pub fn counts_as_yes(self) -> bool {
        matches!(self, Evidence::Yes)
    }
}

/// Un dato con su fuente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fact {
    pub value: Evidence,
    /// Documento, sección y, si procede, cita corta de la fuente.
    pub source: Cite,
}

/// Licencia declarada por la fuente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct License {
    /// Identificador tal como lo declara la fuente (`apache-2.0`, `mit`,
    /// `qwen-community-1.0`…).
    pub id: &'static str,
    /// Nombre legible.
    pub name: &'static str,
    /// Dónde leer el texto de la licencia.
    pub url: &'static str,
    pub source: Cite,
}

impl License {
    /// ¿Licencia abierta estándar (Apache 2.0 o MIT)? Cualquier otra es una
    /// licencia propia del autor que la interfaz pide leer antes de usar.
    pub fn is_standard_open(&self) -> bool {
        matches!(self.id, "apache-2.0" | "mit")
    }
}

/// Motor que ejecuta una variante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Basalt,
    Strata,
    LlamaCpp,
}

/// Modelo base: lo que el modelo ES, con independencia del motor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BaseModel {
    /// Id estable. Para los modelos de Basalt coincide con el id de familia
    /// de `model_families` (se prueba).
    pub id: &'static str,
    pub name: &'static str,
    /// Ficha oficial del modelo (`owner/repo@commit` en Hugging Face).
    pub model_card: &'static str,
    /// Programar (la ficha lo afirma en texto).
    pub coding: Fact,
    /// Especialista en código (versión hecha para programar).
    pub code_specialist: Fact,
    /// Herramientas / agente (llamadas a herramientas documentadas).
    pub tools: Fact,
    /// Razonamiento (modo de pensar documentado).
    pub reasoning: Fact,
    /// Contexto máximo documentado (posiciones); `None` = sin dato.
    pub max_context: Option<u32>,
    pub max_context_source: Cite,
    /// Advertencia documentada (vacía si no hay).
    pub caveat: &'static str,
    /// Licencia del modelo original.
    pub license: License,
}

/// Sección de un paquete `.basalt` según su cabecera PUBLICADA (leída por
/// rango de bytes del archivo oficial; ver [`BasaltPackDownload::sections`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedSection {
    pub name: &'static str,
    pub size_bytes: u64,
}

/// Paquete `.basalt` descargable desde su fuente oficial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BasaltPackDownload {
    /// Nombre del paquete SIN extensión (∈ `DOCUMENTED_PACKS`).
    pub file_stem: &'static str,
    pub owner: &'static str,
    pub repo: &'static str,
    /// Commit fijado (40 hex).
    pub revision: &'static str,
    /// Archivo dentro del repositorio (`<file_stem>.basalt`).
    pub file: &'static str,
    /// Tamaño publicado (bytes exactos).
    pub size_bytes: u64,
    /// SHA-256 publicado (64 hex en minúsculas).
    pub sha256: &'static str,
    /// ¿El repositorio exige aceptar condiciones o identificarse? (`gated`).
    pub gated: bool,
    /// Tabla de secciones de la cabecera del archivo OFICIAL (primeros
    /// 64 KiB leídos por `Range` el [`GATHERED_ON`]). Solo se guarda para
    /// familias con roles de sección documentados (hoy Qwen4-35B-A3B): así el
    /// evaluador de T1.6B da veredicto ANTES de descargar. Vacía en el resto.
    pub sections: &'static [PublishedSection],
    /// Versiones ANTERIORES del mismo archivo publicadas en el mismo
    /// repositorio oficial (historial de commits leído de la API pública el
    /// [`GATHERED_ON`]). Un archivo ya presente con el nombre del paquete,
    /// cabecera válida y el tamaño de una de ellas cuenta como «ya
    /// descargado» (versión anterior, declarada). Solo se registran las
    /// investigadas; vacía en el resto.
    pub earlier_versions: &'static [PublishedVersion],
    pub source: Cite,
}

/// Una versión anterior publicada de un archivo de paquete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedVersion {
    /// Commit en el que se publicó (40 hex).
    pub revision: &'static str,
    /// Fecha del commit (AAAA-MM-DD).
    pub date: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
    pub source: Cite,
}

impl BasaltPackDownload {
    /// URL de descarga fijada (la construye Rust; el frontend nunca la envía).
    pub fn download_url(&self) -> String {
        format!(
            "https://huggingface.co/{}/{}/resolve/{}/{}",
            self.owner, self.repo, self.revision, self.file
        )
    }

    /// Ficha del paquete (para la interfaz).
    pub fn card_url(&self) -> String {
        format!("https://huggingface.co/{}/{}", self.owner, self.repo)
    }
}

/// GGUF de un solo archivo que la app descarga para llama.cpp (T7, fase 2b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GgufDownload {
    /// Nombre del archivo SIN extensión: es el nombre del paquete, y también
    /// el que llama-server anuncia (`--alias`).
    pub file_stem: &'static str,
    pub owner: &'static str,
    pub repo: &'static str,
    /// Commit fijado (40 hex).
    pub revision: &'static str,
    /// Archivo dentro del repositorio (`<file_stem>.gguf`).
    pub file: &'static str,
    pub size_bytes: u64,
    /// SHA-256 publicado (64 hex en minúsculas).
    pub sha256: &'static str,
    /// `<arquitectura>.block_count` de la cabecera del archivo publicado.
    pub layers: u64,
    /// `<arquitectura>.attention.head_count_kv`.
    pub kv_heads: u64,
    /// `<arquitectura>.attention.key_length` (igual a `value_length` en
    /// todos los de la tabla).
    pub kv_head_size: u64,
    /// Con cuántas capas se cuenta la conversación, si se sabe que las demás solo
    /// guardan una ventana corta, o lo mismo por larga que sea (las recurrentes). `None` = con
    /// todas. Contado en la lista de tensores del archivo publicado y contrastado con lo
    /// que reserva llama.cpp b13368 (T12).
    pub whole_layers: Option<u64>,
    /// De `size_bytes`, las tablas que llama.cpp deja siempre en la RAM, si pesan lo
    /// bastante para cambiar si cabe (T12). 0 = no se ha mirado: cuenta todo como si
    /// fuera a la tarjeta.
    pub ram_tables_bytes: u64,
    /// De `size_bytes`, lo que se lee para escribir cada palabra (T12): todo menos las tablas que
    /// solo se consultan y los expertos que no intervienen. Sumado de la lista de tensores
    /// del archivo publicado. Es lo que decide a qué velocidad escribe cuando está en la RAM.
    pub read_per_word_bytes: u64,
    /// Lo que se descarga con él, a su misma carpeta (T12).
    pub companions: &'static [GgufCompanion],
    /// Con qué ve imágenes. `None` = no ve, o no pasó la prueba (T13).
    pub vision: Option<GgufVision>,
    pub source: Cite,
}

/// Para qué sirve un archivo que acompaña a un modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompanionRole {
    /// Adelanta palabras, y el modelo las comprueba (`--spec-draft-model`).
    Draft,
}

/// Un archivo que el modelo no trae dentro y que su autor publica al lado: mismo
/// repositorio y mismo commit (T12). Sin él, el modelo funciona igual, sin lo que aporta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GgufCompanion {
    pub role: CompanionRole,
    pub file: &'static str,
    pub size_bytes: u64,
    /// SHA-256 publicado (64 hex en minúsculas).
    pub sha256: &'static str,
}

/// El archivo con el que un modelo ve imágenes (T13): en llama.cpp, `--mmproj`. Lo publica su
/// autor en el mismo repositorio y commit. Va aparte del modelo y se baja solo si se quiere usar.
///
/// Solo están los que leyeron bien las imágenes de prueba, con llama.cpp b13368 en una RTX 3060
/// (2026-12-27). Qwen3.8 27B no: tardaba de 13 a 27 segundos en cada una, leyó mal un nombre y falló
/// con una captura de pantalla completa. Ornith 1.5 35B también publica el suyo, sin probar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GgufVision {
    pub file: &'static str,
    pub size_bytes: u64,
    /// SHA-256 publicado (64 hex en minúsculas).
    pub sha256: &'static str,
    /// Tokens que gasta en cada imagen, si el motor de fábrica se queda corto. Con más, ve mejor la
    /// letra pequeña y tarda más.
    pub detail_tokens: Option<u32>,
    /// Lee bien la letra pequeña: las trece capturas de pantalla completa de la prueba.
    pub small_print: bool,
}

impl GgufVision {
    /// La memoria que pide para ver.
    pub fn memory_bytes(&self) -> u64 {
        memory_to_see(self.size_bytes)
    }
}

/// Lo que ocupa en la memoria un archivo de los que hacen ver, trabajando: 1,1 GB el de 0,9 de
/// Ornith 9B (medido, T13).
pub fn memory_to_see(file_bytes: u64) -> u64 {
    file_bytes.saturating_add(file_bytes / 4)
}

/// Cómo se llama la descarga de lo que le hace ver a un modelo: el nombre del modelo y esto.
const VISION_SUFFIX: &str = "+vision";

impl GgufDownload {
    /// URL de descarga fijada (la construye Rust; el frontend nunca la envía).
    pub fn download_url(&self) -> String {
        self.url_of(self.file)
    }

    fn url_of(&self, file: &str) -> String {
        format!(
            "https://huggingface.co/{}/{}/resolve/{}/{}",
            self.owner, self.repo, self.revision, file
        )
    }

    pub fn vision_url(&self, vision: &GgufVision) -> String {
        self.url_of(vision.file)
    }

    /// Con este nombre se pide la descarga de lo que le hace ver.
    pub fn vision_id(&self) -> String {
        format!("{}{VISION_SUFFIX}", self.file_stem)
    }

    pub fn card_url(&self) -> String {
        format!("https://huggingface.co/{}/{}", self.owner, self.repo)
    }

    /// La URL de un archivo que lo acompaña.
    pub fn companion_url(&self, companion: &GgufCompanion) -> String {
        self.url_of(companion.file)
    }

    /// Todo lo que se descarga: el modelo y lo que lo acompaña.
    pub fn total_bytes(&self) -> u64 {
        let extra: u64 = self.companions.iter().map(|it| it.size_bytes).sum();
        self.size_bytes + extra
    }

    /// TOPE de lo que ocupa cada token de la conversación: claves y valores en
    /// 16 bits (lo que usa llama.cpp si no se le pide otra cosa), como si
    /// TODAS las capas la guardaran entera, salvo que se sepa cuántas lo hacen.
    /// Los modelos híbridos y los de ventana deslizante gastan menos.
    pub fn max_conversation_bytes_per_token(&self) -> u64 {
        self.whole_layers.unwrap_or(self.layers) * self.kv_heads * self.kv_head_size * 2 * 2
    }
}

/// Cómo se obtiene una variante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Download {
    /// La app descarga el paquete (fase 2).
    BasaltPack(BasaltPackDownload),
    /// Lo descarga el instalador oficial de Strata (`strata install`,
    /// T1.7B), que fija repositorio, revisión y SHA-256 en su `setup.py`.
    StrataInstaller {
        family: &'static str,
        model: &'static str,
        /// Repositorio del que descarga el instalador (documentado).
        source_repo: &'static str,
    },
    /// La app descarga el GGUF, igual que un paquete de Basalt.
    Gguf(GgufDownload),
}

/// Una forma concreta de ejecutar un modelo con un motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant {
    /// `basalt:<paquete>`, `strata:<familia>/<modelo>` o
    /// `llama-cpp:<archivo sin extensión>`.
    pub id: &'static str,
    /// Id del [`BaseModel`].
    pub base: &'static str,
    pub engine: Engine,
    pub label: &'static str,
    /// El modelo admite imágenes con este motor SEGÚN su documentación (se
    /// conserva para la tarea futura en la que el chat admita imágenes).
    pub images_documented: Fact,
    /// ¿La app permite HOY usar imágenes con esta variante? Siempre «no»
    /// en T2, con su motivo: el recomendador NO usa imágenes.
    pub images_in_app: Fact,
    /// Licencia declarada por el repositorio de descarga.
    pub license: License,
    pub download: Download,
}

/// Modelo documentado que NO entra en la tabla, con su motivo.
///
/// T3b (4b): el motivo es un código estable de la interfaz
/// (`recommender.excluded.*`); su texto, en los dos idiomas, vive en el
/// diccionario del front. `what` son nombres de modelos y paquetes (datos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Excluded {
    pub what: &'static str,
    pub reason_code: &'static str,
    pub source: Cite,
}

// ---------------------------------------------------------------------------
// Fuentes
// ---------------------------------------------------------------------------

macro_rules! bdoc {
    ($resto:expr) => {
        Cite::with("cite.basalt.at", &[("ref", $resto)])
    };
}

macro_rules! smd {
    ($resto:expr) => {
        Cite::with("cite.strata.at", &[("ref", $resto)])
    };
}

macro_rules! ssetup {
    ($resto:expr) => {
        Cite::with("cite.setup.at", &[("ref", $resto)])
    };
}

macro_rules! hfapi {
    ($repo:expr) => {
        Cite::with("cite.hf.api", &[("repo", $repo)])
    };
}

/// Lo de llama.cpp, leído más tarde (T7).
macro_rules! hfapi26 {
    ($repo:expr) => {
        Cite::with("cite.hf.apiOn", &[("repo", $repo), ("date", "2026-12-26")])
    };
}
macro_rules! hfapi22 {
    ($repo:expr) => {
        Cite::with("cite.hf.apiOn", &[("repo", $repo), ("date", "2026-12-22")])
    };
}

const TOOLS_BASALT: Cite = Cite::new("cite.basalt.toolsRow");
const REASONING_BASALT: Cite = Cite::new("cite.basalt.reasoningRow");
const NO_SPECIALIST: Cite = Cite::new("cite.noData.noSpecialist");
const APP_NO_IMAGES_BASALT: Cite = Cite::new("cite.app.noImagesBasalt");
const APP_NO_IMAGES_STRATA: Cite = Cite::new("cite.app.noImagesStrata");
const APP_NO_IMAGES_LLAMA: Cite = Cite::new("cite.app.noImagesLlama");
const APP_IMAGES_LLAMA: Cite = Cite::new("cite.app.imagesLlama");
const IMG_LLAMA: Cite = Cite::new("cite.noData.llamaImages");
const IMG_STRATA: Cite = Cite::new("cite.strata.images");

// ---------------------------------------------------------------------------
// Licencias
// ---------------------------------------------------------------------------

const fn lic(id: &'static str, name: &'static str, url: &'static str, source: Cite) -> License {
    License {
        id,
        name,
        url,
        source,
    }
}

const fn yes(source: Cite) -> Fact {
    Fact {
        value: Evidence::Yes,
        source,
    }
}

const fn no(source: Cite) -> Fact {
    Fact {
        value: Evidence::No,
        source,
    }
}

const fn nodata(source: Cite) -> Fact {
    Fact {
        value: Evidence::NoData,
        source,
    }
}

// ---------------------------------------------------------------------------
// Modelos base
// ---------------------------------------------------------------------------

pub const BASE_MODELS: &[BaseModel] = &[
    BaseModel {
        id: "qwen38-flash-next",
        name: "Qwen3.8 Flash-Next",
        model_card: "Qwen/Qwen3.8-Flash-Next@812d96e10a0d",
        coding: nodata(Cite::with(
            "cite.card.onlyTestRows",
            &[
                ("repo", "Qwen/Qwen3.8-Flash-Next"),
                ("commit", "812d96e10a0d"),
                ("rows", "«Coding»/«Agentic coding»"),
                ("lines", "124–134"),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(262_144),
        max_context_source: bdoc!("docs/models/models.json (maxContext 262144)"),
        caveat: "",
        license: lic(
            "qwen-community-1.0",
            "Qwen Community License 1.0",
            "https://huggingface.co/Qwen/Qwen3.8-Flash-Next",
            hfapi!("Qwen/Qwen3.8-Flash-Next"),
        ),
    },
    BaseModel {
        id: "deepseek41",
        name: "DeepSeek V4.1 Flash",
        model_card: "deepseek-ai/DeepSeek-V4.1-Flash-1017@08c8657f0229",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "deepseek-ai/DeepSeek-V4.1-Flash-1017"),
                ("commit", "08c8657f0229"),
                ("line", "45"),
                (
                    "quote",
                    "substantial improvements across reasoning, coding, agentic tasks",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(1_048_576),
        max_context_source: bdoc!("docs/models/models.json (maxContext 1048576)"),
        caveat: "",
        license: lic(
            "mit",
            "MIT",
            "https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash-1017",
            hfapi!("deepseek-ai/DeepSeek-V4.1-Flash-1017"),
        ),
    },
    BaseModel {
        id: "qwen38-27b",
        name: "Qwen3.8 27B",
        model_card: "Qwen/Qwen3.8-27B@37561816e66b",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "Qwen/Qwen3.8-27B"),
                ("commit", "37561816e66b"),
                ("line", "25"),
                (
                    "quote",
                    "Comprehensive improvements across coding, professional work, research, and long-horizon agentic tasks",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(262_144),
        max_context_source: bdoc!("docs/models/models.json (maxContext 262144)"),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/Qwen/Qwen3.8-27B",
            hfapi!("Qwen/Qwen3.8-27B"),
        ),
    },
    BaseModel {
        id: "qwen4-35b-a3b",
        name: "Qwen4 35B A3B",
        model_card: "Qwen/Qwen4-35B-A3B@c93e56b88723",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "Qwen/Qwen4-35B-A3B"),
                ("commit", "c93e56b88723"),
                ("line", "34"),
                (
                    "quote",
                    "stronger performance in coding for visual and creative deliverables",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(1_048_576),
        max_context_source: bdoc!("docs/models/models.json (maxContext 1048576)"),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/Qwen/Qwen4-35B-A3B",
            hfapi!("Qwen/Qwen4-35B-A3B"),
        ),
    },
    BaseModel {
        id: "qwen36-35b-a3b",
        name: "Qwen3.6 35B A3B",
        model_card: "Qwen/Qwen3.6-35B-A3B@345d467b117d",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "Qwen/Qwen3.6-35B-A3B"),
                ("commit", "345d467b117d"),
                ("line", "25"),
                (
                    "quote",
                    "Agentic Coding: the model now handles frontend workflows and repository-level reasoning",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(262_144),
        max_context_source: bdoc!("docs/models/models.json (maxContext 262144)"),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/Qwen/Qwen3.6-35B-A3B",
            hfapi!("Qwen/Qwen3.6-35B-A3B"),
        ),
    },
    BaseModel {
        id: "hy4-flash",
        name: "Hy4-flash",
        model_card: "tencent/Hy4-flash@1e3e4005da28",
        coding: nodata(Cite::with(
            "cite.card.onlyTestRow",
            &[
                ("repo", "tencent/Hy4-flash"),
                ("commit", "1e3e4005da28"),
                ("rows", "«Code»"),
                ("lines", "163"),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(1_048_576),
        max_context_source: bdoc!("docs/models/models.json (maxContext 1048576)"),
        caveat: "",
        license: lic(
            "tencent-hy-license",
            "Tencent Hy License",
            "https://huggingface.co/tencent/Hy4-flash",
            hfapi!("tencent/Hy4-flash"),
        ),
    },
    BaseModel {
        id: "inkling2",
        name: "Inkling 2 Mini",
        model_card: "thinkingmachines/Inkling-2-Mini@5703cc202c34",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "thinkingmachines/Inkling-2-Mini"),
                ("commit", "5703cc202c34"),
                ("line", "25"),
                (
                    "quote",
                    "designed to be used by developers building … coding assistants",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(1_048_576),
        max_context_source: bdoc!("docs/models/models.json (maxContext 1048576)"),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/thinkingmachines/Inkling-2-Mini",
            hfapi!("thinkingmachines/Inkling-2-Mini"),
        ),
    },
    BaseModel {
        id: "ernie55",
        name: "ERNIE 5.5 Flash",
        model_card: "baidu/ERNIE-5.5-Flash-Preview@32b76b6af107",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "baidu/ERNIE-5.5-Flash-Preview"),
                ("commit", "32b76b6af107"),
                ("line", "47"),
                (
                    "quote",
                    "Handles coding work that ranges from fixes in real codebases to building complex applications",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(1_048_576),
        max_context_source: bdoc!("docs/models/models.json (maxContext 1048576)"),
        caveat: "Versión preliminar («Preview») según su propio nombre.",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/baidu/ERNIE-5.5-Flash-Preview",
            hfapi!("baidu/ERNIE-5.5-Flash-Preview"),
        ),
    },
    BaseModel {
        id: "gemma4-26b-a4b",
        name: "Gemma 4 26B A4B",
        model_card: "google/gemma-4-26B-A4B-it@4d7ae4984b7d",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "google/gemma-4-26B-A4B-it"),
                ("commit", "4d7ae4984b7d"),
                ("line", "27"),
                (
                    "quote",
                    "well-suited for tasks like text generation, coding, and reasoning",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(262_144),
        max_context_source: bdoc!("docs/models/models.json (maxContext 262144)"),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/google/gemma-4-26B-A4B-it",
            hfapi!("google/gemma-4-26B-A4B-it"),
        ),
    },
    BaseModel {
        id: "gemma4-31b",
        name: "Gemma 4 31B",
        model_card: "google/gemma-4-31B-it@842da3794eaa",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "google/gemma-4-31B-it"),
                ("commit", "842da3794eaa"),
                ("line", "27"),
                (
                    "quote",
                    "well-suited for tasks like text generation, coding, and reasoning",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(262_144),
        max_context_source: bdoc!("docs/models/models.json (maxContext 262144)"),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/google/gemma-4-31B-it",
            hfapi!("google/gemma-4-31B-it"),
        ),
    },
    BaseModel {
        id: "gemma4-12b",
        name: "Gemma 4 12B",
        model_card: "google/gemma-4-12B-it@43c9d014b231",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "google/gemma-4-12B-it"),
                ("commit", "43c9d014b231"),
                ("line", "27"),
                (
                    "quote",
                    "well-suited for tasks like text generation, coding, and reasoning",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(TOOLS_BASALT),
        reasoning: yes(REASONING_BASALT),
        max_context: Some(262_144),
        max_context_source: bdoc!("docs/models/models.json (maxContext 262144)"),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/google/gemma-4-12B-it",
            hfapi!("google/gemma-4-12B-it"),
        ),
    },
    BaseModel {
        id: "ornith-1.5-35b-a3b",
        name: "Ornith 1.5 35B A3B",
        model_card: "ornith-ai/Ornith-1.5-35B-A3B@10fbf86fed7e",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "ornith-ai/Ornith-1.5-35B-A3B"),
                ("commit", "10fbf86fed7e"),
                ("line", "25"),
                (
                    "quote",
                    "significantly outperforms its similar-sized peer Qwen 3.6-35B across all coding and agentic benchmarks",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: nodata(Cite::with(
            "cite.card.toolsOnlyInTests",
            &[
                ("repo", "ornith-ai/Ornith-1.5-35B-A3B"),
                ("commit", "10fbf86fed7e"),
            ],
        )),
        reasoning: yes(Cite::with(
            "cite.card.thinkingMode",
            &[
                ("repo", "ornith-ai/Ornith-1.5-35B-A3B"),
                ("commit", "10fbf86fed7e"),
            ],
        )),
        max_context: None,
        max_context_source: Cite::new("cite.noData.contextOnlyInTests"),
        caveat: "",
        license: lic(
            "mit",
            "MIT",
            "https://huggingface.co/ornith-ai/Ornith-1.5-35B-A3B/blob/main/LICENSE",
            Cite::new("cite.setup.licenceOrnith"),
        ),
    },
    BaseModel {
        id: "qwen38-flash-next-coder",
        name: "Qwen3.8 Flash-Next Coder",
        model_card: "ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-Coder-GGUF@bba88856f8c3",
        coding: yes(smd!("§Coder: «ISTA-DASLab's coding version»")),
        code_specialist: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-Coder-GGUF"),
                ("commit", "bba88856f8c3"),
                ("line", "28"),
                ("quote", "half of its experts removed, targeted at code"),
            ],
        )),
        tools: yes(ssetup!(
            "setup.py FAMILIES[\"coder\"]: «half the experts (code, tools, images kept)»"
        )),
        reasoning: nodata(Cite::new("cite.noData.coder")),
        max_context: None,
        max_context_source: Cite::new("cite.noData.coderOwn"),
        caveat: "Más débil fuera del código y en idiomas distintos del inglés y el chino (MODELS.md §Coder: «It is weaker outside code and in languages other than English, Chinese»).",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-Coder-GGUF",
            hfapi!("ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-Coder-GGUF"),
        ),
    },
    BaseModel {
        id: "swift-1.5",
        name: "Swift 1.5",
        model_card: "ukisai/Swift-1.5-Qwen3.8-Flash-Next-GSQ-RCO-GGUF@8bfdd064e2e6",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "ukisai/Swift-1.5-Qwen3.8-Flash-Next-GSQ-RCO-GGUF"),
                ("commit", "8bfdd064e2e6"),
                ("line", "31"),
                (
                    "quote",
                    "post-training targets shorter reasoning traces and coding, agentic and long-horizon tasks",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: nodata(Cite::new("cite.noData.swiftTools")),
        reasoning: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "ukisai/Swift-1.5-Qwen3.8-Flash-Next-GSQ-RCO-GGUF"),
                ("commit", "8bfdd064e2e6"),
                ("line", "31"),
                (
                    "quote",
                    "reasoning-efficient derivative of Qwen3.8-Flash-Next",
                ),
            ],
        )),
        max_context: None,
        max_context_source: Cite::new("cite.noData.swiftOwn"),
        caveat: "Piensa mucho menos antes de responder, con calidad similar (MODELS.md §Swift 1.5).",
        license: lic(
            "swift-open-license-1.0",
            "Swift Open License 1.0",
            "https://huggingface.co/ukisai/Swift-1.5-Qwen3.8-Flash-Next-GSQ-RCO-GGUF",
            Cite::new("cite.setup.licenceSwift"),
        ),
    },
    // ── Modelos de llama.cpp (T7, fase 2b; fichas leídas el 2026-12-22) ──
    BaseModel {
        id: "minicpm5-2b",
        name: "MiniCPM5 2B",
        model_card: "openbmb/MiniCPM5-2B@d51d4c66ed66",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "openbmb/MiniCPM5-2B"),
                ("commit", "d51d4c66ed66"),
                ("line", "200"),
                (
                    "quote",
                    "designed for local assistants, coding agents, tool-use workflows, and reasoning scenarios",
                ),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "openbmb/MiniCPM5-2B"),
                ("commit", "d51d4c66ed66"),
                ("line", "200"),
                (
                    "quote",
                    "designed for local assistants, coding agents, tool-use workflows, and reasoning scenarios",
                ),
            ],
        )),
        reasoning: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "openbmb/MiniCPM5-2B"),
                ("commit", "d51d4c66ed66"),
                ("line", "200"),
                (
                    "quote",
                    "designed for local assistants, coding agents, tool-use workflows, and reasoning scenarios",
                ),
            ],
        )),
        max_context: Some(131_072),
        max_context_source: Cite::with(
            "cite.card.line",
            &[
                ("repo", "openbmb/MiniCPM5-2B"),
                ("commit", "d51d4c66ed66"),
                ("line", "196"),
                ("quote", "Context Length: 131,072"),
            ],
        ),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/openbmb/MiniCPM5-2B",
            hfapi22!("openbmb/MiniCPM5-2B"),
        ),
    },
    BaseModel {
        id: "ornith-1.5-9b",
        name: "Ornith 1.5 9B",
        model_card: "ornith-ai/Ornith-1.5-9B@489cb97981b8",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "ornith-ai/Ornith-1.5-9B"),
                ("commit", "489cb97981b8"),
                ("line", "381"),
                ("quote", "optimized for terminal-based coding agents"),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "ornith-ai/Ornith-1.5-9B"),
                ("commit", "489cb97981b8"),
                ("line", "283"),
                ("quote", "emits well-formed function calls"),
            ],
        )),
        reasoning: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "ornith-ai/Ornith-1.5-9B"),
                ("commit", "489cb97981b8"),
                ("line", "185"),
                ("quote", "reasoning model"),
            ],
        )),
        max_context: Some(262_144),
        max_context_source: Cite::with(
            "cite.card.line",
            &[
                ("repo", "ornith-ai/Ornith-1.5-9B"),
                ("commit", "489cb97981b8"),
                ("line", "218"),
                ("quote", "context windows of up to 262,144 tokens"),
            ],
        ),
        caveat: "",
        license: lic(
            "mit",
            "MIT",
            "https://huggingface.co/ornith-ai/Ornith-1.5-9B",
            hfapi22!("ornith-ai/Ornith-1.5-9B"),
        ),
    },
    BaseModel {
        id: "gemma4-e4b",
        name: "Gemma 4 E4B",
        model_card: "google/gemma-4-E4B-it@4ecc2ba63bca",
        coding: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "google/gemma-4-E4B-it"),
                ("commit", "4ecc2ba63bca"),
                ("line", "123"),
                ("quote", "Code generation, completion, and correction"),
            ],
        )),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "google/gemma-4-E4B-it"),
                ("commit", "4ecc2ba63bca"),
                ("line", "122"),
                ("quote", "Native support for structured tool use"),
            ],
        )),
        reasoning: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "google/gemma-4-E4B-it"),
                ("commit", "4ecc2ba63bca"),
                ("line", "117"),
                ("quote", "Built-in reasoning mode"),
            ],
        )),
        max_context: Some(131_072),
        max_context_source: Cite::with(
            "cite.gguf.contextLength",
            &[("file", "gemma-4-E4B-it-Q4_0.gguf")],
        ),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://ai.google.dev/gemma/docs/gemma_4_license",
            hfapi26!("google/gemma-4-E4B-it"),
        ),
    },
    BaseModel {
        id: "gpt-oss-20b",
        name: "gpt-oss 20B",
        model_card: "openai/gpt-oss-20b@6cee5e81ee83",
        coding: nodata(Cite::new("cite.noData.codingNotStated")),
        code_specialist: nodata(NO_SPECIALIST),
        tools: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "openai/gpt-oss-20b"),
                ("commit", "6cee5e81ee83"),
                ("line", "40"),
                ("quote", "native capabilities for function calling"),
            ],
        )),
        reasoning: yes(Cite::with(
            "cite.card.line",
            &[
                ("repo", "openai/gpt-oss-20b"),
                ("commit", "6cee5e81ee83"),
                ("line", "22"),
                (
                    "quote",
                    "powerful reasoning, agentic tasks, and versatile developer use cases",
                ),
            ],
        )),
        max_context: Some(131_072),
        max_context_source: Cite::with(
            "cite.gguf.contextLength",
            &[("file", "gpt-oss-20b-MXFP4.gguf")],
        ),
        caveat: "",
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/openai/gpt-oss-20b",
            hfapi22!("openai/gpt-oss-20b"),
        ),
    },
];

// ---------------------------------------------------------------------------
// Variantes de Basalt (paquetes descargables)
// ---------------------------------------------------------------------------

const IMG_BASALT: Cite = Cite::new("cite.basalt.images");

/// Tabla de secciones publicada de `Qwen4-35B-A3B-NVFP4.basalt` (commit
/// `fde27ca9…`), leída de los primeros 64 KiB del archivo oficial por `Range`
/// el 2026-12-13 (respuesta 206, magia `BASALTMF` v2, 20 secciones, tamaño
/// declarado = tamaño publicado).
const QWEN4_NVFP4_SECTIONS: &[PublishedSection] = &[
    PublishedSection {
        name: "tokenizer/merges.txt",
        size_bytes: 6_749_772,
    },
    PublishedSection {
        name: "tokenizer/token_type.json",
        size_bytes: 744_960,
    },
    PublishedSection {
        name: "tokenizer/tokenizer.json",
        size_bytes: 530,
    },
    PublishedSection {
        name: "tokenizer/vocab.json",
        size_bytes: 5_740_407,
    },
    PublishedSection {
        name: "dense",
        size_bytes: 130_175_488,
    },
    PublishedSection {
        name: "dense.index",
        size_bytes: 61_383,
    },
    PublishedSection {
        name: "experts",
        size_bytes: 18_119_557_120,
    },
    PublishedSection {
        name: "experts.layout",
        size_bytes: 1_257,
    },
    PublishedSection {
        name: "gguf",
        size_bytes: 12_060_602_368,
    },
    PublishedSection {
        name: "mtp/dense",
        size_bytes: 43_940_864,
    },
    PublishedSection {
        name: "mtp/dense.index",
        size_bytes: 1_343,
    },
    PublishedSection {
        name: "mtp/experts",
        size_bytes: 226_492_416,
    },
    PublishedSection {
        name: "mtp/draft_vocab",
        size_bytes: 424_224,
    },
    PublishedSection {
        name: "vision/mmproj",
        size_bytes: 902_821_632,
    },
    PublishedSection {
        name: "vision/text_vocab",
        size_bytes: 16_107_360,
    },
    PublishedSection {
        name: "dense_i8",
        size_bytes: 1_420_887_040,
    },
    PublishedSection {
        name: "dflash2",
        size_bytes: 549_472_768,
    },
    PublishedSection {
        name: "head_i8",
        size_bytes: 509_552_640,
    },
    PublishedSection {
        name: "hc_fp8",
        size_bytes: 353_740_800,
    },
    PublishedSection {
        name: "meta",
        size_bytes: 11_945_233,
    },
];

/// Tabla de secciones publicada de `Qwen4-35B-A3B-MXFP8.basalt` (mismo
/// commit y método; 19 secciones). `hc8` no tiene rol documentado en la tabla
/// de roles de T1.6B: el evaluador la cuenta prudentemente en tarjetas y lo
/// declara (comportamiento existente).
const QWEN4_MXFP8_SECTIONS: &[PublishedSection] = &[
    PublishedSection {
        name: "tokenizer/merges.txt",
        size_bytes: 6_749_772,
    },
    PublishedSection {
        name: "tokenizer/token_type.json",
        size_bytes: 744_960,
    },
    PublishedSection {
        name: "tokenizer/tokenizer.json",
        size_bytes: 530,
    },
    PublishedSection {
        name: "tokenizer/vocab.json",
        size_bytes: 5_740_407,
    },
    PublishedSection {
        name: "dense",
        size_bytes: 809_652_736,
    },
    PublishedSection {
        name: "dense.index",
        size_bytes: 77_042,
    },
    PublishedSection {
        name: "experts",
        size_bytes: 33_218_887_680,
    },
    PublishedSection {
        name: "experts.layout",
        size_bytes: 1_268,
    },
    PublishedSection {
        name: "gguf",
        size_bytes: 25_144_217_600,
    },
    PublishedSection {
        name: "mtp/dense",
        size_bytes: 69_106_688,
    },
    PublishedSection {
        name: "mtp/dense.index",
        size_bytes: 1_831,
    },
    PublishedSection {
        name: "mtp/experts",
        size_bytes: 226_492_416,
    },
    PublishedSection {
        name: "mtp/draft_vocab",
        size_bytes: 424_224,
    },
    PublishedSection {
        name: "vision/mmproj",
        size_bytes: 902_821_632,
    },
    PublishedSection {
        name: "vision/text_vocab",
        size_bytes: 16_107_360,
    },
    PublishedSection {
        name: "hc8",
        size_bytes: 377_236_736,
    },
    PublishedSection {
        name: "head_i8",
        size_bytes: 509_552_640,
    },
    PublishedSection {
        name: "dflash2",
        size_bytes: 549_472_768,
    },
    PublishedSection {
        name: "meta",
        size_bytes: 11_995_966,
    },
];

const FN_REV: &str = "04e6599c57eb043058f1514ce4491f0b730601f3";
const DS_REV: &str = "d62c217ee28330fa0ed71d932009d30bec97052b";
const Q27_REV: &str = "d89106229ea784e484389b2ee17b1b174d32a271";
const Q4_REV: &str = "fde27ca96fb02865c677d689a453ae23e826ddfb";
const Q36_REV: &str = "7f9640da348d8cdc02ecb985b4757de5a035c7e1";
const HY4_REV: &str = "30edc03f71e9b1a5ed34cc44f265f130388b5730";
const INK_REV: &str = "c6ce792ccd1c7a6e7732e08e346189699e5dd4c9";
const ERNIE_REV: &str = "adaa16efa97d400925c449eb5f6a6bdb1f362b67";
const GEMMA_REV: &str = "cb6c5e5d400c0a0640bc64974449ac3cb367bb8e";

/// Versiones anteriores de `Qwen4-35B-A3B-NVFP4.basalt` desde el empaquetado
/// actual (commit `1b30702`, «New pack: calibrated NVFP4 experts, int8 dense
/// and head, FP8 hyper-connections»). La anterior a ese empaquetado (pack de
/// Basalt 0.7.0, 46,2 GB) NO se registra: es otro empaquetado.
const QWEN4_NVFP4_EARLIER: &[PublishedVersion] = &[
    PublishedVersion {
        revision: "1b3070221a6b6d8fd40a591049c0db298378ed5f",
        date: "2026-12-05",
        size_bytes: 34_384_266_479,
        sha256: "bf3508be2b110236fe6142182821ef774a7dce3fa18f0c5dc94cd7c49d2531fb",
        source: Cite::new("cite.hf.earlierPacks"),
    },
    PublishedVersion {
        revision: "ff5ac569eecf0e0e34831afd0f73b654289efa6e",
        date: "2026-12-06",
        size_bytes: 34_384_266_513,
        sha256: "82d6bdee6ec49ecf56ba38c55265d698d0954070ca8089c368820c14bfdd9371",
        source: Cite::new("cite.hf.earlierPacks"),
    },
];

const LIC_APACHE_PACK: Cite = Cite::new("cite.hf.packLicence");

pub const VARIANTS: &[Variant] = &[
    // ── Basalt ──────────────────────────────────────────────────────────
    Variant {
        id: "basalt:Qwen3.8-FN-NVFP4-DQ6_K",
        base: "qwen38-flash-next",
        engine: Engine::Basalt,
        label: "Qwen3.8 Flash-Next NVFP4-DQ6_K",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "qwen-community-1.0",
            "Qwen Community License 1.0",
            "https://huggingface.co/jesdga/Qwen3.8-Flash-Next-Basalt/blob/main/LICENSE",
            hfapi22!("jesdga/Qwen3.8-Flash-Next-Basalt"),
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Qwen3.8-FN-NVFP4-DQ6_K",
            owner: "jesdga",
            repo: "Qwen3.8-Flash-Next-Basalt",
            revision: FN_REV,
            file: "Qwen3.8-FN-NVFP4-DQ6_K.basalt",
            size_bytes: 131_681_979_197,
            sha256: "177f9b70c63ecd7efd17fc705ad85a8c8253d59e4f04dd10a001b556d15fad33",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: Cite::new("cite.basalt.defaultPack"),
        }),
    },
    Variant {
        id: "basalt:DeepSeek-V4.1-Flash-1017-UD-IQ1_M",
        base: "deepseek41",
        engine: Engine::Basalt,
        label: "DeepSeek V4.1 Flash UD-IQ1_M",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "mit",
            "MIT",
            "https://huggingface.co/jesdga/DeepSeek-V4.1-Flash-1017-Basalt/blob/main/LICENSE",
            hfapi22!("jesdga/DeepSeek-V4.1-Flash-1017-Basalt"),
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "DeepSeek-V4.1-Flash-1017-UD-IQ1_M",
            owner: "jesdga",
            repo: "DeepSeek-V4.1-Flash-1017-Basalt",
            revision: DS_REV,
            file: "DeepSeek-V4.1-Flash-1017-UD-IQ1_M.basalt",
            size_bytes: 259_973_824_987,
            sha256: "1cd706a3de0dca2623e7461c9eb2f4c916aa26a3ad9e3d90ee10e5730f8ae942",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: Cite::new("cite.basalt.defaultPackDeepseek"),
        }),
    },
    Variant {
        id: "basalt:DeepSeek-V4.1-Flash-1017-UD-IQ2_XXS",
        base: "deepseek41",
        engine: Engine::Basalt,
        label: "DeepSeek V4.1 Flash UD-IQ2_XXS",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "mit",
            "MIT",
            "https://huggingface.co/jesdga/DeepSeek-V4.1-Flash-1017-Basalt/blob/main/LICENSE",
            hfapi22!("jesdga/DeepSeek-V4.1-Flash-1017-Basalt"),
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "DeepSeek-V4.1-Flash-1017-UD-IQ2_XXS",
            owner: "jesdga",
            repo: "DeepSeek-V4.1-Flash-1017-Basalt",
            revision: DS_REV,
            file: "DeepSeek-V4.1-Flash-1017-UD-IQ2_XXS.basalt",
            size_bytes: 285_468_901_981,
            sha256: "eabdab67fbd95bac0880df91f463914b60d32902bbf95260f4fa0f6a252b7394",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: bdoc!(
                "docs/models/deepseek41.md §Pack («-UD-IQ2_XXS (about 285 GB, closer to BF16, slower when experts spill to disk)»)"
            ),
        }),
    },
    Variant {
        id: "basalt:Qwen3.8-27B-QUASAR-NVFP4",
        base: "qwen38-27b",
        engine: Engine::Basalt,
        label: "Qwen3.8 27B QUASAR-NVFP4",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/jesdga/Qwen3.8-27B-Basalt/blob/main/LICENSE",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Qwen3.8-27B-QUASAR-NVFP4",
            owner: "jesdga",
            repo: "Qwen3.8-27B-Basalt",
            revision: Q27_REV,
            file: "Qwen3.8-27B-QUASAR-NVFP4.basalt",
            size_bytes: 21_149_505_930,
            sha256: "5ec89e71b4bd461a5abf607825d3cd99e74d2476b8ba087fd690f09a067919ba",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: bdoc!(
                "docs/models/qwen38-27b.md §Pack («hf download jesdga/Qwen3.8-27B-Basalt Qwen3.8-27B-QUASAR-NVFP4.basalt»)"
            ),
        }),
    },
    Variant {
        id: "basalt:Qwen4-35B-A3B-NVFP4",
        base: "qwen4-35b-a3b",
        engine: Engine::Basalt,
        label: "Qwen4 35B A3B NVFP4",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/jesdga/Qwen4-35B-A3B-Basalt/blob/main/LICENSE",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Qwen4-35B-A3B-NVFP4",
            owner: "jesdga",
            repo: "Qwen4-35B-A3B-Basalt",
            revision: Q4_REV,
            file: "Qwen4-35B-A3B-NVFP4.basalt",
            size_bytes: 34_384_266_513,
            sha256: "09bc931b1a7b8e2544fcc2b9d8c567f72e778fd4b4cbad0d7c21f7a74e3d07c0",
            gated: false,
            sections: QWEN4_NVFP4_SECTIONS,
            earlier_versions: QWEN4_NVFP4_EARLIER,
            source: bdoc!(
                "docs/models/qwen4-35b-a3b.md §Pack («hf download jesdga/Qwen4-35B-A3B-Basalt Qwen4-35B-A3B-NVFP4.basalt»)"
            ),
        }),
    },
    Variant {
        id: "basalt:Qwen4-35B-A3B-MXFP8",
        base: "qwen4-35b-a3b",
        engine: Engine::Basalt,
        label: "Qwen4 35B A3B MXFP8",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/jesdga/Qwen4-35B-A3B-Basalt/blob/main/LICENSE",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Qwen4-35B-A3B-MXFP8",
            owner: "jesdga",
            repo: "Qwen4-35B-A3B-Basalt",
            revision: Q4_REV,
            file: "Qwen4-35B-A3B-MXFP8.basalt",
            size_bytes: 61_871_688_510,
            sha256: "70435cdeaa6df633b8244d4b0ae115926338e8c713f7007f22d8def74e6b73c6",
            gated: false,
            sections: QWEN4_MXFP8_SECTIONS,
            earlier_versions: &[],
            source: bdoc!(
                "docs/models/qwen4-35b-a3b.md §Pack («Qwen4-35B-A3B-MXFP8.basalt in the same repository … closer to BF16 … and slower»)"
            ),
        }),
    },
    Variant {
        id: "basalt:Qwen3.6-35B-A3B-NVFP4",
        base: "qwen36-35b-a3b",
        engine: Engine::Basalt,
        label: "Qwen3.6 35B A3B NVFP4",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/Qwen/Qwen3.6-35B-A3B",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Qwen3.6-35B-A3B-NVFP4",
            owner: "jesdga",
            repo: "Qwen3.6-35B-A3B-Basalt",
            revision: Q36_REV,
            file: "Qwen3.6-35B-A3B-NVFP4.basalt",
            size_bytes: 22_642_604_981,
            sha256: "57fca1e920fce077e917c5a9d3b9e9f7052a2d94c627d67a8c26ef6472bbd536",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: bdoc!(
                "docs/models/qwen36-35b-a3b.md §Pack («hf download jesdga/Qwen3.6-35B-A3B-Basalt Qwen3.6-35B-A3B-NVFP4.basalt»)"
            ),
        }),
    },
    Variant {
        id: "basalt:Hy4-flash-NVFP4",
        base: "hy4-flash",
        engine: Engine::Basalt,
        label: "Hy4-flash NVFP4",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "tencent-hy-license-1.0",
            "Tencent Hy License 1.0",
            "https://huggingface.co/jesdga/Hy4-flash-Basalt/blob/main/LICENSE",
            hfapi22!("jesdga/Hy4-flash-Basalt"),
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Hy4-flash-NVFP4",
            owner: "jesdga",
            repo: "Hy4-flash-Basalt",
            revision: HY4_REV,
            file: "Hy4-flash-NVFP4.basalt",
            size_bytes: 158_746_168_309,
            sha256: "f719c779ed92235e74c40cbb5b1555d6007cf51c073d43ca8ff4eb7e9b340178",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: bdoc!(
                "docs/models/hy4-flash.md §Pack («Hy4-flash-NVFP4.basalt (158.7 GB) … Tencent Hy License 1.0»)"
            ),
        }),
    },
    Variant {
        id: "basalt:Inkling-2-Mini-NVFP4-MX8",
        base: "inkling2",
        engine: Engine::Basalt,
        label: "Inkling 2 Mini NVFP4-MX8",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/jesdga/Inkling-2-Mini-Basalt/blob/main/LICENSE",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Inkling-2-Mini-NVFP4-MX8",
            owner: "jesdga",
            repo: "Inkling-2-Mini-Basalt",
            revision: INK_REV,
            file: "Inkling-2-Mini-NVFP4-MX8.basalt",
            size_bytes: 19_606_374_189,
            sha256: "28ec70723feaa037942a02f55b9d5e898276f3e62a3b1fa083745f932a041b99",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: Cite::new("cite.basalt.packInkling"),
        }),
    },
    Variant {
        id: "basalt:ERNIE-5.5-Flash-Preview-MXFP4",
        base: "ernie55",
        engine: Engine::Basalt,
        label: "ERNIE 5.5 Flash MXFP4",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: no(Cite::new("cite.basalt.imagesErnie")),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/florian862-art/ERNIE-5.5-Flash-Preview-Basalt/blob/main/LICENSE",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "ERNIE-5.5-Flash-Preview-MXFP4",
            owner: "florian862-art",
            repo: "ERNIE-5.5-Flash-Preview-Basalt",
            revision: ERNIE_REV,
            file: "ERNIE-5.5-Flash-Preview-MXFP4.basalt",
            size_bytes: 166_719_235_602,
            sha256: "7af8cd7a90ce86c269c4fbe5a24f0b5f40266d5f72d054ba9999a7edda088728",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: Cite::new("cite.basalt.packErnie"),
        }),
    },
    Variant {
        id: "basalt:Gemma-4-26B-A4B-it-NVFP4-F8",
        base: "gemma4-26b-a4b",
        engine: Engine::Basalt,
        label: "Gemma 4 26B A4B NVFP4-F8",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/jesdga/Gemma-4-Basalt/blob/main/LICENSE",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Gemma-4-26B-A4B-it-NVFP4-F8",
            owner: "jesdga",
            repo: "Gemma-4-Basalt",
            revision: GEMMA_REV,
            file: "Gemma-4-26B-A4B-it-NVFP4-F8.basalt",
            size_bytes: 18_425_226_881,
            sha256: "47b5c5a4fcabee663544a4a6b1f7551bfe780b4925b02b6f1cd0ff5ae8e2db9d",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: bdoc!(
                "docs/models/index.md §Packs + docs/models/gemma4.md §Pack (26B A4B: «17.2 GiB with vision»)"
            ),
        }),
    },
    Variant {
        id: "basalt:Gemma-4-31B-it-NVFP4-F8",
        base: "gemma4-31b",
        engine: Engine::Basalt,
        label: "Gemma 4 31B NVFP4-F8",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: yes(IMG_BASALT),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/jesdga/Gemma-4-Basalt/blob/main/LICENSE",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Gemma-4-31B-it-NVFP4-F8",
            owner: "jesdga",
            repo: "Gemma-4-Basalt",
            revision: GEMMA_REV,
            file: "Gemma-4-31B-it-NVFP4-F8.basalt",
            size_bytes: 26_128_119_876,
            sha256: "acafc6548e0ce2ca604c5940c961d114fa126100c2a74376312ced42b0040e2c",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: bdoc!(
                "docs/models/index.md §Packs + docs/models/gemma4.md §Pack (31B: «24.3 GiB with --mlp-nvfp4, vision included»)"
            ),
        }),
    },
    Variant {
        id: "basalt:Gemma-4-12B-it-F8",
        base: "gemma4-12b",
        engine: Engine::Basalt,
        label: "Gemma 4 12B F8",
        images_in_app: no(APP_NO_IMAGES_BASALT),
        images_documented: no(Cite::new("cite.basalt.imagesGemma12")),
        license: lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/jesdga/Gemma-4-Basalt/blob/main/LICENSE",
            LIC_APACHE_PACK,
        ),
        download: Download::BasaltPack(BasaltPackDownload {
            file_stem: "Gemma-4-12B-it-F8",
            owner: "jesdga",
            repo: "Gemma-4-Basalt",
            revision: GEMMA_REV,
            file: "Gemma-4-12B-it-F8.basalt",
            size_bytes: 14_386_134_288,
            sha256: "d6d9f4bcf403670d2de631fb151ddc48d4d4dc3308c34c98248938675188d2b8",
            gated: false,
            sections: &[],
            earlier_versions: &[],
            source: bdoc!(
                "docs/models/index.md §Packs + docs/models/gemma4.md §Pack (12B: «13.4 GiB, text only»)"
            ),
        }),
    },
    // ── Strata (los descarga su instalador oficial) ─────────────────────
    strata(
        "strata:qwen/Q2_0",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next Q2_0",
        "qwen",
        "Q2_0",
        ISTA_QWEN,
        LIC_ISTA_QWEN,
    ),
    strata(
        "strata:qwen/IQ2_XS",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next IQ2_XS",
        "qwen",
        "IQ2_XS",
        ISTA_QWEN,
        LIC_ISTA_QWEN,
    ),
    strata(
        "strata:qwen/IQ3_XXS",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next IQ3_XXS",
        "qwen",
        "IQ3_XXS",
        ISTA_QWEN,
        LIC_ISTA_QWEN,
    ),
    strata(
        "strata:qwen/IQ3_S",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next IQ3_S",
        "qwen",
        "IQ3_S",
        ISTA_QWEN,
        LIC_ISTA_QWEN,
    ),
    strata(
        "strata:coder/IQ1_M",
        "qwen38-flash-next-coder",
        "Qwen3.8 Flash-Next Coder IQ1_M",
        "coder",
        "IQ1_M",
        ISTA_CODER,
        LIC_ISTA_CODER,
    ),
    strata(
        "strata:swift/IQ2_XS",
        "swift-1.5",
        "Swift 1.5 IQ2_XS",
        "swift",
        "IQ2_XS",
        SWIFT_REPO,
        LIC_SWIFT,
    ),
    strata(
        "strata:unsloth/UD-IQ4_XS",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next UD-IQ4_XS (Unsloth)",
        "unsloth",
        "UD-IQ4_XS",
        UNSLOTH_QWEN,
        LIC_UNSLOTH_QWEN,
    ),
    strata(
        "strata:unsloth/UD-Q4_K_XL",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next UD-Q4_K_XL (Unsloth)",
        "unsloth",
        "UD-Q4_K_XL",
        UNSLOTH_QWEN,
        LIC_UNSLOTH_QWEN,
    ),
    strata(
        "strata:unsloth/UD-Q5_K_XL",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next UD-Q5_K_XL (Unsloth)",
        "unsloth",
        "UD-Q5_K_XL",
        UNSLOTH_QWEN,
        LIC_UNSLOTH_QWEN,
    ),
    strata(
        "strata:unsloth/UD-Q6_K_XL",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next UD-Q6_K_XL (Unsloth)",
        "unsloth",
        "UD-Q6_K_XL",
        UNSLOTH_QWEN,
        LIC_UNSLOTH_QWEN,
    ),
    strata(
        "strata:unsloth/Q8_0",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next Q8_0 (Unsloth)",
        "unsloth",
        "Q8_0",
        UNSLOTH_QWEN,
        LIC_UNSLOTH_QWEN,
    ),
    strata(
        "strata:gyro/Gyro-S",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next Gyro-S",
        "gyro",
        "Gyro-S",
        GYRO_REPO,
        LIC_GYRO,
    ),
    strata(
        "strata:gyro/Gyro-M",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next Gyro-M",
        "gyro",
        "Gyro-M",
        GYRO_REPO,
        LIC_GYRO,
    ),
    strata(
        "strata:nvfp4/NVFP4",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next NVFP4 (versión de Strata)",
        "nvfp4",
        "NVFP4",
        NVFP4_GPTQ_REPO,
        LIC_NVFP4,
    ),
    strata(
        "strata:nvfp4/NVFP4-NVIDIA",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next NVFP4 (versión de NVIDIA)",
        "nvfp4",
        "NVFP4-NVIDIA",
        NVFP4_NVIDIA_REPO,
        LIC_NVFP4_NVIDIA,
    ),
    strata(
        "strata:nvfp4/NVFP4-QAD",
        "qwen38-flash-next",
        "Qwen3.8 Flash-Next NVFP4 (NVIDIA, entrenada para FP4)",
        "nvfp4",
        "NVFP4-QAD",
        NVFP4_QAD_REPO,
        LIC_NVFP4_QAD,
    ),
    strata(
        "strata:qwen36/UD-Q4_K_XL",
        "qwen36-35b-a3b",
        "Qwen3.6 35B A3B UD-Q4_K_XL",
        "qwen36",
        "UD-Q4_K_XL",
        QWEN36_REPO,
        LIC_QWEN36,
    ),
    strata(
        "strata:qwen36/UD-Q6_K_XL",
        "qwen36-35b-a3b",
        "Qwen3.6 35B A3B UD-Q6_K_XL",
        "qwen36",
        "UD-Q6_K_XL",
        QWEN36_REPO,
        LIC_QWEN36,
    ),
    strata(
        "strata:qwen36/Q8_0",
        "qwen36-35b-a3b",
        "Qwen3.6 35B A3B Q8_0",
        "qwen36",
        "Q8_0",
        QWEN36_REPO,
        LIC_QWEN36,
    ),
    strata(
        "strata:ornith/Q4_K_M",
        "ornith-1.5-35b-a3b",
        "Ornith 1.5 35B A3B Q4_K_M",
        "ornith",
        "Q4_K_M",
        ORNITH_REPO,
        LIC_ORNITH,
    ),
    strata(
        "strata:ornith/Q5_K_M",
        "ornith-1.5-35b-a3b",
        "Ornith 1.5 35B A3B Q5_K_M",
        "ornith",
        "Q5_K_M",
        ORNITH_REPO,
        LIC_ORNITH,
    ),
    strata(
        "strata:ornith/Q6_K",
        "ornith-1.5-35b-a3b",
        "Ornith 1.5 35B A3B Q6_K",
        "ornith",
        "Q6_K",
        ORNITH_REPO,
        LIC_ORNITH,
    ),
    strata(
        "strata:ornith/Q8_0",
        "ornith-1.5-35b-a3b",
        "Ornith 1.5 35B A3B Q8_0",
        "ornith",
        "Q8_0",
        ORNITH_REPO,
        LIC_ORNITH,
    ),
    strata(
        "strata:hy4-flash/SQ-64",
        "hy4-flash",
        "Hy4-flash SQ-64",
        "hy4-flash",
        "SQ-64",
        HY4_STRATA_REPO,
        LIC_HY4_STRATA,
    ),
    strata(
        "strata:hy4-flash/SQ-96",
        "hy4-flash",
        "Hy4-flash SQ-96",
        "hy4-flash",
        "SQ-96",
        HY4_STRATA_REPO,
        LIC_HY4_STRATA,
    ),
    strata(
        "strata:hy4-flash/SQ-128",
        "hy4-flash",
        "Hy4-flash SQ-128",
        "hy4-flash",
        "SQ-128",
        HY4_STRATA_REPO,
        LIC_HY4_STRATA,
    ),
    strata(
        "strata:inkling-2-mini/SQ-20",
        "inkling2",
        "Inkling 2 Mini SQ-20",
        "inkling-2-mini",
        "SQ-20",
        INK_STRATA_REPO,
        LIC_INK_STRATA,
    ),
    strata(
        "strata:inkling-2-mini/SQ-15",
        "inkling2",
        "Inkling 2 Mini SQ-15",
        "inkling-2-mini",
        "SQ-15",
        INK_STRATA_REPO,
        LIC_INK_STRATA,
    ),
    strata(
        "strata:inkling-2-mini/SQ-10",
        "inkling2",
        "Inkling 2 Mini SQ-10",
        "inkling-2-mini",
        "SQ-10",
        INK_STRATA_REPO,
        LIC_INK_STRATA,
    ),
    strata(
        "strata:inkling-2-mini/GSQ-RCO-IQ3_S",
        "inkling2",
        "Inkling 2 Mini GSQ-RCO-IQ3_S",
        "inkling-2-mini",
        "GSQ-RCO-IQ3_S",
        INK_GSQ_REPO,
        LIC_INK_GSQ,
    ),
    strata(
        "strata:inkling-2-mini/UD-Q4_K_XL",
        "inkling2",
        "Inkling 2 Mini UD-Q4_K_XL (Unsloth)",
        "inkling-2-mini",
        "UD-Q4_K_XL",
        INK_UNSLOTH_REPO,
        LIC_INK_UNSLOTH,
    ),
    // ── llama.cpp (T7, fase 2b): GGUF de un solo archivo ──
    gguf(
        "minicpm5-2b",
        "MiniCPM5 2B Q4_K_M",
        GgufDownload {
            file_stem: "MiniCPM5-2B-Q4_K_M",
            owner: "openbmb",
            repo: "MiniCPM5-2B-GGUF",
            revision: "8ad02b786ab81e33d465e1c80562640c55ab2877",
            file: "MiniCPM5-2B-Q4_K_M.gguf",
            size_bytes: 1_561_318_368,
            sha256: "ec2d5801640099e97d8d7e8003ad4d81f336e757811f03a26173dddf386602fd",
            layers: 42,
            kv_heads: 2,
            kv_head_size: 128,
            whole_layers: None,
            ram_tables_bytes: 0,
            read_per_word_bytes: 1_405_767_680,
            companions: &[],
            vision: None,
            source: hfapi22!("openbmb/MiniCPM5-2B-GGUF"),
        },
        "llama-cpp:MiniCPM5-2B-Q4_K_M",
        lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/openbmb/MiniCPM5-2B-GGUF",
            hfapi22!("openbmb/MiniCPM5-2B-GGUF"),
        ),
    ),
    gguf(
        "ornith-1.5-9b",
        "Ornith 1.5 9B Q4_K_M",
        GgufDownload {
            file_stem: "Ornith-1.5-9B-Q4_K_M",
            owner: "ornith-ai",
            repo: "Ornith-1.5-9B-GGUF",
            revision: "abdd624b12ebf020b767fff532ff44fe552b28c3",
            file: "Ornith-1.5-9B-Q4_K_M.gguf",
            size_bytes: 5_780_090_816,
            sha256: "70c112196e0b7023803c9762752e46d29e612a92c83f995bc3ba1ceb07e8fab6",
            layers: 33,
            kv_heads: 4,
            kv_head_size: 256,
            // 24 de las 33 son recurrentes (`ssm_*`), y no guardan más por hablar más.
            whole_layers: Some(9),
            ram_tables_bytes: 0,
            read_per_word_bytes: 5_196_992_512,
            companions: &[],
            // Medido: trece capturas de pantalla completa seguidas, las trece bien leídas.
            vision: Some(GgufVision {
                file: "mmproj-Ornith-1.5-9B-BF16.gguf",
                size_bytes: 921_704_672,
                sha256: "626f9f90627402a6bf4a999111d0fbd69b5fcca7aa8ba089d69e5f10e8858e1d",
                detail_tokens: None,
                small_print: true,
            }),
            source: hfapi22!("ornith-ai/Ornith-1.5-9B-GGUF"),
        },
        "llama-cpp:Ornith-1.5-9B-Q4_K_M",
        lic(
            "mit",
            "MIT",
            "https://huggingface.co/ornith-ai/Ornith-1.5-9B-GGUF",
            hfapi22!("ornith-ai/Ornith-1.5-9B-GGUF"),
        ),
    ),
    // Con el archivo que le adelanta palabras (T12).
    gguf(
        "gemma4-e4b",
        "Gemma 4 E4B Q4_0",
        GgufDownload {
            file_stem: "gemma-4-E4B-it-Q4_0",
            owner: "ggml-org",
            repo: "gemma-4-E4B-it-GGUF",
            revision: "8903cb408c7df39cde2ed15fac397e6d7be92951",
            file: "gemma-4-E4B-it-Q4_0.gguf",
            size_bytes: 4_590_807_392,
            sha256: "a555b900214b477d8880e7832e0b8925e139b0159640036b09fe472b6f2097f2",
            layers: 42,
            kv_heads: 2,
            kv_head_size: 512,
            // De las 42, 18 usan la conversación de otras y 20 solo guardan los últimos 512
            // tokens (`shared_kv_layers` y `sliding_window_pattern` de su cabecera).
            whole_layers: Some(4),
            // `per_layer_token_embd`. La otra tabla, `token_embd`, es también la de salida: va a la
            // tarjeta y se lee entera en cada palabra.
            ram_tables_bytes: 1_585_446_912,
            read_per_word_bytes: 2_989_536_424,
            companions: &[GgufCompanion {
                role: CompanionRole::Draft,
                file: "mtp-gemma-4-E4B-it-Q4_0.gguf",
                size_bytes: 59_678_240,
                sha256: "d19a11e4fd5019967d9296f77f4d3e139c8903909f70c3a9cf009c9af4b9b88d",
            }],
            // Medido con capturas de pantalla completa: 3 de 13 con el detalle de fábrica, y 10 con
            // este. Aún confunde alguna cifra.
            vision: Some(GgufVision {
                file: "mmproj-gemma-4-E4B-it-Q8_0.gguf",
                size_bytes: 559_874_848,
                sha256: "9257f21a0f5358204b4a612cff83fad2e56412f4f607f0049331ce60c0cf9d34",
                detail_tokens: Some(1_120),
                small_print: false,
            }),
            source: hfapi26!("ggml-org/gemma-4-E4B-it-GGUF"),
        },
        "llama-cpp:gemma-4-E4B-it-Q4_0",
        lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF",
            hfapi26!("ggml-org/gemma-4-E4B-it-GGUF"),
        ),
    ),
    gguf(
        "gpt-oss-20b",
        "gpt-oss 20B MXFP4",
        GgufDownload {
            file_stem: "gpt-oss-20b-MXFP4",
            owner: "ggml-org",
            repo: "gpt-oss-20b-GGUF",
            revision: "41e8a94d15d62070b36cf4553a0250717ecf46b8",
            file: "gpt-oss-20b-MXFP4.gguf",
            size_bytes: 12_109_566_624,
            sha256: "27cd6c432c7672cb812a92f611cf3ba7bbc35928262bb1e1253ff4ee6ae35901",
            layers: 24,
            kv_heads: 8,
            kv_head_size: 64,
            // La mitad solo guarda los últimos 128 tokens, y se cuentan todas a propósito: lo que
            // sobra hace de margen para lo que ocupa calcular, que en este es mucho.
            whole_layers: None,
            ram_tables_bytes: 0,
            read_per_word_bytes: 2_574_702_336,
            companions: &[],
            vision: None,
            source: hfapi22!("ggml-org/gpt-oss-20b-GGUF"),
        },
        "llama-cpp:gpt-oss-20b-MXFP4",
        lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/ggml-org/gpt-oss-20b-GGUF",
            hfapi22!("ggml-org/gpt-oss-20b-GGUF"),
        ),
    ),
    // El mismo archivo que baja Strata. En las tarjetas de 8 GB, llama.cpp lo reparte
    // con la RAM y va más rápido que él (T11).
    gguf(
        "inkling2",
        "Inkling 2 Mini GSQ-RCO-IQ3_S",
        GgufDownload {
            file_stem: "Inkling-2-Mini-GSQ-RCO-IQ3_S",
            owner: "ISTA-DASLab",
            repo: "Inkling-2-Mini-GSQ-RCO-GGUF",
            revision: "8b0c21abbd86a247864dfe7053506a0cd05441bb",
            file: "Inkling-2-Mini-GSQ-RCO-IQ3_S.gguf",
            size_bytes: 11_425_259_648,
            sha256: "8a3515374c3cd9b65a1677b17e805bb1e32df8e98756e5f0d2fe1837d62aa4cb",
            layers: 24,
            kv_heads: 8,
            kv_head_size: 128,
            // La guardan entera 8 de sus 48 pasadas (repite las capas centrales); las
            // otras 40, los últimos 1.024 tokens. Con 32.768, llama.cpp b13368 reserva
            // 1.024 + 320 MiB: lo que darían 10,5.
            whole_layers: Some(12),
            ram_tables_bytes: 0,
            read_per_word_bytes: 1_558_861_824,
            companions: &[],
            vision: None,
            source: hfapi26!("ISTA-DASLab/Inkling-2-Mini-GSQ-RCO-GGUF"),
        },
        "llama-cpp:Inkling-2-Mini-GSQ-RCO-IQ3_S",
        lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/ISTA-DASLab/Inkling-2-Mini-GSQ-RCO-GGUF",
            hfapi26!("ISTA-DASLab/Inkling-2-Mini-GSQ-RCO-GGUF"),
        ),
    ),
    gguf(
        "qwen38-27b",
        "Qwen3.8 27B UD-Q4_K_M (Unsloth)",
        GgufDownload {
            file_stem: "Qwen3.8-27B-UD-Q4_K_M",
            owner: "unsloth",
            repo: "Qwen3.8-27B-GGUF",
            revision: "4af51b3542f775b0a8e4b310bfb3f17e01c306c9",
            file: "Qwen3.8-27B-UD-Q4_K_M.gguf",
            size_bytes: 16_564_259_744,
            sha256: "1bce504dfecd84153666928a41d8a66706f0158d3a317bc5196b72819d7dc529",
            layers: 65,
            kv_heads: 4,
            kv_head_size: 256,
            // 48 de las 65 son recurrentes.
            whole_layers: Some(17),
            ram_tables_bytes: 0,
            read_per_word_bytes: 15_838_101_504,
            companions: &[],
            vision: None,
            source: hfapi22!("unsloth/Qwen3.8-27B-GGUF"),
        },
        "llama-cpp:Qwen3.8-27B-UD-Q4_K_M",
        lic(
            "apache-2.0",
            "Apache 2.0",
            "https://huggingface.co/unsloth/Qwen3.8-27B-GGUF",
            hfapi22!("unsloth/Qwen3.8-27B-GGUF"),
        ),
    ),
    gguf(
        "ornith-1.5-35b-a3b",
        "Ornith 1.5 35B Q4_K_M",
        GgufDownload {
            file_stem: "Ornith-1.5-35B-Q4_K_M",
            owner: "ornith-ai",
            repo: "Ornith-1.5-35B-A3B-GGUF",
            revision: "12393612fd4f730ff5aadc23e9b8f9648aa49ceb",
            file: "Ornith-1.5-35B-Q4_K_M.gguf",
            size_bytes: 21_713_463_040,
            sha256: "42739874cc2ccfdb8523b23fbe52e29b2a7555c8176737ca9ca0b5d59859d41f",
            layers: 41,
            kv_heads: 2,
            kv_head_size: 256,
            // 30 de las 41 son recurrentes.
            whole_layers: Some(11),
            ram_tables_bytes: 0,
            read_per_word_bytes: 2_016_506_368,
            companions: &[],
            vision: None,
            source: hfapi22!("ornith-ai/Ornith-1.5-35B-A3B-GGUF"),
        },
        "llama-cpp:Ornith-1.5-35B-Q4_K_M",
        lic(
            "mit",
            "MIT",
            "https://huggingface.co/ornith-ai/Ornith-1.5-35B-A3B-GGUF",
            hfapi22!("ornith-ai/Ornith-1.5-35B-A3B-GGUF"),
        ),
    ),
];

// ── Repositorios y licencias de las variantes de Strata ─────────────────

const ISTA_QWEN: &str = "ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-GGUF";
const ISTA_CODER: &str = "ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-Coder-GGUF";
const SWIFT_REPO: &str = "ukisai/Swift-1.5-Qwen3.8-Flash-Next-GSQ-RCO-GGUF";
const UNSLOTH_QWEN: &str = "unsloth/Qwen3.8-Flash-Next-GGUF";
const GYRO_REPO: &str = "agentionai/Qwen3.8-Flash-Next-Gyro-GGUF";
const NVFP4_GPTQ_REPO: &str = "Maximilian228/Qwen3.8-Flash-Next-NVFP4-GPTQ-Strata";
const NVFP4_NVIDIA_REPO: &str = "Maximilian228/Qwen3.8-Flash-Next-NVIDIA-NVFP4-Strata";
const NVFP4_QAD_REPO: &str = "nvidia/Qwen3.8-Flash-Next-FP4-Local";
const QWEN36_REPO: &str = "unsloth/Qwen3.6-35B-A3B-MTP-GGUF";
const ORNITH_REPO: &str = "ornith-ai/Ornith-1.5-35B-A3B-GGUF";
const HY4_STRATA_REPO: &str = "strata-engine/Hy4-Flash-Strata";
const INK_STRATA_REPO: &str = "strata-engine/Inkling-2-Mini-Strata";
const INK_GSQ_REPO: &str = "ISTA-DASLab/Inkling-2-Mini-GSQ-RCO-GGUF";
const INK_UNSLOTH_REPO: &str = "unsloth/Inkling-2-Mini-GGUF";

const LIC_ISTA_QWEN: License = lic(
    "apache-2.0",
    "Apache 2.0",
    "https://huggingface.co/ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-GGUF",
    hfapi22!("ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-GGUF"),
);
const LIC_ISTA_CODER: License = lic(
    "apache-2.0",
    "Apache 2.0",
    "https://huggingface.co/ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-Coder-GGUF",
    hfapi22!("ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-Coder-GGUF"),
);
const LIC_SWIFT: License = lic(
    "swift-open-license-1.0",
    "Swift Open License 1.0",
    "https://huggingface.co/ukisai/Swift-1.5-Qwen3.8-Flash-Next-GSQ-RCO-GGUF",
    ssetup!("setup.py FAMILIES[\"swift\"].license («Swift Open License 1.0»)"),
);
const LIC_UNSLOTH_QWEN: License = lic(
    "qwen-community-1.0",
    "Qwen Community License 1.0",
    "https://huggingface.co/unsloth/Qwen3.8-Flash-Next-GGUF",
    hfapi22!("unsloth/Qwen3.8-Flash-Next-GGUF"),
);
const LIC_GYRO: License = lic(
    "qwen-community-1.0",
    "Qwen Community License 1.0",
    "https://huggingface.co/agentionai/Qwen3.8-Flash-Next-Gyro-GGUF",
    ssetup!(
        "setup.py FAMILIES[\"gyro\"].license («Qwen Community License 1.0 … the Gyro files are agentionai's quantization»)"
    ),
);
const LIC_NVFP4: License = lic(
    "qwen-community-1.0",
    "Qwen Community License 1.0",
    "https://huggingface.co/Qwen/Qwen3.8-Flash-Next",
    ssetup!(
        "setup.py MODELS[\"NVFP4\"].license («Qwen Community License 1.0 (Qwen3.8-Flash-Next's)»)"
    ),
);
const LIC_NVFP4_NVIDIA: License = lic(
    "nvidia-open-model-license",
    "NVIDIA Open Model License + Qwen Community License 1.0",
    "https://huggingface.co/nvidia/Qwen3.8-Flash-Next-NVFP4",
    ssetup!(
        "setup.py MODELS[\"NVFP4-NVIDIA\"].license («NVIDIA Open Model License … with Qwen3.8-Flash-Next's Qwen Community License 1.0»)"
    ),
);
const LIC_NVFP4_QAD: License = lic(
    "nvidia-open-model-agreement",
    "NVIDIA Open Model Agreement + Qwen Community License 1.0",
    "https://huggingface.co/nvidia/Qwen3.8-Flash-Next-FP4-Local",
    ssetup!(
        "setup.py MODELS[\"NVFP4-QAD\"].license («NVIDIA Open Model Agreement … with Qwen3.8-Flash-Next's Qwen Community License 1.0»)"
    ),
);
const LIC_QWEN36: License = lic(
    "apache-2.0",
    "Apache 2.0",
    "https://huggingface.co/Qwen/Qwen3.6-35B-A3B",
    ssetup!("setup.py FAMILIES[\"qwen36\"].license («Apache 2.0»)"),
);
const LIC_ORNITH: License = lic(
    "mit",
    "MIT",
    "https://huggingface.co/ornith-ai/Ornith-1.5-35B-A3B/blob/main/LICENSE",
    ssetup!("setup.py FAMILIES[\"ornith\"].license («MIT»)"),
);
const LIC_HY4_STRATA: License = lic(
    "tencent-hy-license",
    "Tencent Hy License",
    "https://huggingface.co/tencent/Hy4-flash",
    Cite::new("cite.setup.licenceHy4"),
);
const LIC_INK_STRATA: License = lic(
    "apache-2.0",
    "Apache 2.0",
    "https://huggingface.co/thinkingmachines/Inkling-2-Mini",
    Cite::new("cite.setup.licenceInkling"),
);
const LIC_INK_GSQ: License = lic(
    "apache-2.0",
    "Apache 2.0",
    "https://huggingface.co/ISTA-DASLab/Inkling-2-Mini-GSQ-RCO-GGUF",
    smd!("§Inkling-2-Mini («ISTA-DASLab/Inkling-2-Mini-GSQ-RCO-GGUF, Apache-2.0»)"),
);
const LIC_INK_UNSLOTH: License = lic(
    "apache-2.0",
    "Apache 2.0",
    "https://huggingface.co/unsloth/Inkling-2-Mini-GGUF",
    smd!("§Inkling-2-Mini («unsloth/Inkling-2-Mini-GGUF, Apache-2.0»)"),
);

/// Constructor de una variante de Strata (todas comparten motor, lector de
/// imágenes documentado que la app hoy no usa y descarga por el instalador
/// oficial).
const fn strata(
    id: &'static str,
    base: &'static str,
    label: &'static str,
    family: &'static str,
    model: &'static str,
    source_repo: &'static str,
    license: License,
) -> Variant {
    Variant {
        id,
        base,
        engine: Engine::Strata,
        label,
        images_documented: yes(IMG_STRATA),
        images_in_app: no(APP_NO_IMAGES_STRATA),
        license,
        download: Download::StrataInstaller {
            family,
            model,
            source_repo,
        },
    }
}

/// Constructor de una variante de llama.cpp.
const fn gguf(
    base: &'static str,
    label: &'static str,
    download: GgufDownload,
    id: &'static str,
    license: License,
) -> Variant {
    let (documented, in_app) = match download.vision {
        Some(_) => (yes(APP_IMAGES_LLAMA), yes(APP_IMAGES_LLAMA)),
        None => (nodata(IMG_LLAMA), no(APP_NO_IMAGES_LLAMA)),
    };
    Variant {
        id,
        base,
        engine: Engine::LlamaCpp,
        label,
        images_documented: documented,
        images_in_app: in_app,
        license,
        download: Download::Gguf(download),
    }
}

// ---------------------------------------------------------------------------
// Excluidos (declarados)
// ---------------------------------------------------------------------------

/// T2 — Velocidad PUBLICADA por el autor del motor (no medida aquí). Solo
/// una cifra comparable por variante: la prueba de conversación (o la
/// primera petición de chat) de la ficha, en UNA tarjeta RTX 5090 a 400 W
/// con todo el modelo en ella y el borrador por defecto. Nunca es una cifra
/// para el equipo del usuario: solo ORDENA modelos entre sí cuando la
/// tarjeta del equipo es de la misma familia ([`PublishedSpeed::gpu_cc_major`])
/// y el modelo cabe entero en sus tarjetas. Quedan fuera las cifras con otra
/// condición (dos tarjetas, expertos en RAM: ERNIE, DeepSeek, Hy4) y las de
/// Strata (`MODELS.md` las publica «para comparar los tamaños entre sí», y
/// para Inkling no publica ninguna).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PublishedSpeed {
    pub variant_id: &'static str,
    /// tok/s publicados.
    pub tokens_per_second: f64,
    /// Prueba de la ficha: código de la interfaz (T3b 4b-1, D6 A; el front
    /// lo redacta en su idioma). Antes era la frase en español, que queda en
    /// el comentario de cada fila.
    pub test_code: &'static str,
    /// Equipo y condición de la medición: código de la interfaz.
    pub hardware_code: &'static str,
    /// Familia de la tarjeta de la medición (versión mayor de la capacidad de
    /// cómputo: 12 = Blackwell).
    pub gpu_cc_major: u32,
    pub source: Cite,
}

/// «una RTX 5090 a 400 W (Blackwell, capacidad de cómputo 12.0), todo el
/// modelo en la tarjeta».
const RTX5090: &str = "recommender.publishedHardware.rtx5090At400W";

pub const PUBLISHED_SPEEDS: &[PublishedSpeed] = &[
    PublishedSpeed {
        variant_id: "basalt:Qwen3.6-35B-A3B-NVFP4",
        tokens_per_second: 544.0,
        // conversación, borrador MTP por defecto.
        test_code: "recommender.publishedTest.conversationMtpDefault",
        hardware_code: RTX5090,
        gpu_cc_major: 12,
        source: bdoc!(
            "docs/models/qwen36-35b-a3b.md §Speed («Decode, conversation | 544», basalt-bench, RTX 5090 at 400 W, --kv int8)"
        ),
    },
    PublishedSpeed {
        variant_id: "basalt:Qwen4-35B-A3B-NVFP4",
        tokens_per_second: 445.0,
        // conversación, DFlash 2 (el valor por defecto en una tarjeta).
        test_code: "recommender.publishedTest.conversationDflash2Default",
        hardware_code: RTX5090,
        gpu_cc_major: 12,
        source: Cite::new("cite.basalt.speedQwen4"),
    },
    PublishedSpeed {
        variant_id: "basalt:Gemma-4-26B-A4B-it-NVFP4-F8",
        tokens_per_second: 438.0,
        // explicación (primera petición de chat), borrador activo.
        test_code: "recommender.publishedTest.explanationDrafting",
        hardware_code: RTX5090,
        gpu_cc_major: 12,
        source: Cite::new("cite.basalt.speedGemma26"),
    },
    PublishedSpeed {
        variant_id: "basalt:Inkling-2-Mini-NVFP4-MX8",
        tokens_per_second: 347.0,
        // conversación, borrador activo.
        test_code: "recommender.publishedTest.conversationDrafting",
        hardware_code: RTX5090,
        gpu_cc_major: 12,
        source: bdoc!(
            "docs/models/inkling2.md §Speed («Decode: conversation | 347 tok/s», basalt-bench, RTX 5090 alone at 400 W, the pack above, drafting on)"
        ),
    },
    PublishedSpeed {
        variant_id: "basalt:Qwen3.8-27B-QUASAR-NVFP4",
        tokens_per_second: 262.0,
        // conversación, con borrador.
        test_code: "recommender.publishedTest.conversationDrafted",
        hardware_code: RTX5090,
        gpu_cc_major: 12,
        source: bdoc!(
            "docs/models/qwen38-27b.md §Speed («Decode, drafted (conversation, struct, prose) | 262, 776, 194 tok/s», basalt-bench, RTX 5090 at 400 W, one card)"
        ),
    },
    PublishedSpeed {
        variant_id: "basalt:Gemma-4-12B-it-F8",
        tokens_per_second: 259.0,
        // explicación (primera petición de chat), borrador activo.
        test_code: "recommender.publishedTest.explanationDrafting",
        hardware_code: RTX5090,
        gpu_cc_major: 12,
        source: Cite::new("cite.basalt.speedGemma12"),
    },
    PublishedSpeed {
        variant_id: "basalt:Gemma-4-31B-it-NVFP4-F8",
        tokens_per_second: 165.0,
        // explicación (primera petición de chat), borrador activo.
        test_code: "recommender.publishedTest.explanationDrafting",
        hardware_code: RTX5090,
        gpu_cc_major: 12,
        source: Cite::new("cite.basalt.speedGemma31"),
    },
];

pub fn published_speed(variant_id: &str) -> Option<&'static PublishedSpeed> {
    PUBLISHED_SPEEDS.iter().find(|p| p.variant_id == variant_id)
}

/// T2 — Tamaño DECLARADO por el autor (miles de millones de parámetros
/// totales), solo para el desempate «más calidad» (regla general declarada:
/// más parámetros suele dar más calidad; NO medido). Fuente: el nombre
/// oficial del modelo o la documentación; sin cifra declarada = sin dato
/// (nunca se estima por el tamaño del archivo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeclaredSize {
    pub base_id: &'static str,
    pub billions: f64,
    pub source: Cite,
}

pub const DECLARED_SIZES: &[DeclaredSize] = &[
    DeclaredSize {
        base_id: "qwen4-35b-a3b",
        billions: 35.0,
        source: Cite::with(
            "cite.size.officialName",
            &[("model", "Qwen/Qwen4-35B-A3B"), ("size", "35B")],
        ),
    },
    DeclaredSize {
        base_id: "qwen36-35b-a3b",
        billions: 35.0,
        source: Cite::new("cite.size.qwen36"),
    },
    DeclaredSize {
        base_id: "ornith-1.5-35b-a3b",
        billions: 35.0,
        source: Cite::new("cite.size.ornith"),
    },
    DeclaredSize {
        base_id: "gemma4-31b",
        billions: 31.0,
        source: Cite::with(
            "cite.size.officialName",
            &[("model", "google/gemma-4-31B-it"), ("size", "31B")],
        ),
    },
    DeclaredSize {
        base_id: "qwen38-27b",
        billions: 27.0,
        source: Cite::with(
            "cite.size.officialName",
            &[("model", "Qwen/Qwen3.8-27B"), ("size", "27B")],
        ),
    },
    DeclaredSize {
        base_id: "gemma4-26b-a4b",
        billions: 26.0,
        source: Cite::with(
            "cite.size.officialName",
            &[("model", "google/gemma-4-26B-A4B-it"), ("size", "26B")],
        ),
    },
    DeclaredSize {
        base_id: "gemma4-12b",
        billions: 12.0,
        source: Cite::with(
            "cite.size.officialName",
            &[("model", "google/gemma-4-12B-it"), ("size", "12B")],
        ),
    },
    DeclaredSize {
        base_id: "gpt-oss-20b",
        billions: 21.0,
        source: Cite::with(
            "cite.card.line",
            &[
                ("repo", "openai/gpt-oss-20b"),
                ("commit", "6cee5e81ee83"),
                ("line", "26"),
                ("quote", "21B parameters with 3.6B active parameters"),
            ],
        ),
    },
    DeclaredSize {
        base_id: "gemma4-e4b",
        billions: 4.5,
        source: Cite::with(
            "cite.card.line",
            &[
                ("repo", "google/gemma-4-E4B-it"),
                ("commit", "4ecc2ba63bca"),
                ("line", "55"),
                ("quote", "4.5B effective (8B with embeddings)"),
            ],
        ),
    },
    DeclaredSize {
        base_id: "ornith-1.5-9b",
        billions: 9.0,
        source: Cite::with(
            "cite.size.officialName",
            &[("model", "ornith-ai/Ornith-1.5-9B"), ("size", "9B")],
        ),
    },
    DeclaredSize {
        base_id: "minicpm5-2b",
        billions: 2.5,
        source: Cite::with(
            "cite.card.line",
            &[
                ("repo", "openbmb/MiniCPM5-2B"),
                ("commit", "d51d4c66ed66"),
                ("line", "192"),
                ("quote", "Number of Parameters: 2,516,756,480"),
            ],
        ),
    },
];

/// Lo que ha demostrado un modelo en las pruebas de ForJalAI (T12). No depende del equipo: el mismo
/// archivo acierta y falla lo mismo en todos. Manda sobre lo que dice su ficha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proven {
    pub base_id: &'static str,
    /// Encargos de Programar con las herramientas de ForJalAI: los que acabó bien, de cuántos.
    pub coding: (u32, u32),
    /// Preguntas de examen en español: las que acertó, de cuántas.
    pub spanish: (u32, u32),
}

/// Los de la tabla de llama.cpp que se han probado, con el archivo que se descarga. Los demás no
/// están: no se sabe, y se dice lo de su ficha.
pub const PROVEN: &[Proven] = &[
    Proven {
        base_id: "gpt-oss-20b",
        coding: (10, 12),
        spanish: (86, 90),
    },
    Proven {
        base_id: "ornith-1.5-9b",
        coding: (7, 10),
        spanish: (79, 90),
    },
    Proven {
        base_id: "gemma4-e4b",
        coding: (5, 10),
        spanish: (81, 90),
    },
    Proven {
        base_id: "minicpm5-2b",
        coding: (0, 5),
        spanish: (62, 90),
    },
];

/// A qué velocidad escribe un modelo en el equipo de pruebas de ForJalAI, tal como lo arranca ForJalAI
/// (T12): un Ryzen 5 5600X con DDR4-3200 y una Radeon RX 6650 XT de 8 GB, con llama.cpp b13368.
/// Mediana de tres textos normales. Nunca es una cifra para otro equipo: ordena entre sí los que van
/// igual de repartidos, y Avanzado la enseña diciendo de dónde es.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TriedSpeed {
    pub variant_id: &'static str,
    /// Todo en la tarjeta.
    pub in_card: Option<f64>,
    /// Entre la tarjeta y la RAM.
    pub shared: Option<f64>,
    /// Solo con el procesador.
    pub processor: Option<f64>,
}

pub const TRIED_SPEEDS: &[TriedSpeed] = &[
    TriedSpeed {
        variant_id: "llama-cpp:gpt-oss-20b-MXFP4",
        in_card: None,
        shared: Some(29.4),
        processor: Some(14.8),
    },
    TriedSpeed {
        variant_id: "llama-cpp:Ornith-1.5-9B-Q4_K_M",
        in_card: Some(51.8),
        shared: None,
        processor: Some(8.2),
    },
    TriedSpeed {
        variant_id: "llama-cpp:gemma-4-E4B-it-Q4_0",
        in_card: Some(95.6),
        shared: None,
        processor: Some(20.0),
    },
    TriedSpeed {
        variant_id: "llama-cpp:MiniCPM5-2B-Q4_K_M",
        in_card: Some(128.8),
        shared: None,
        processor: Some(26.6),
    },
    TriedSpeed {
        variant_id: "llama-cpp:Qwen3.8-27B-UD-Q4_K_M",
        in_card: None,
        shared: Some(4.3),
        processor: None,
    },
    TriedSpeed {
        variant_id: "llama-cpp:Inkling-2-Mini-GSQ-RCO-IQ3_S",
        in_card: None,
        shared: Some(12.7),
        processor: None,
    },
];

pub fn tried_speed(variant_id: &str) -> Option<&'static TriedSpeed> {
    TRIED_SPEEDS.iter().find(|it| it.variant_id == variant_id)
}

pub fn proven(base_id: &str) -> Option<&'static Proven> {
    PROVEN.iter().find(|it| it.base_id == base_id)
}

pub fn declared_size(base_id: &str) -> Option<&'static DeclaredSize> {
    DECLARED_SIZES.iter().find(|s| s.base_id == base_id)
}

pub const EXCLUDED: &[Excluded] = &[
    Excluded {
        what: "GLM-5.3-Flash (GLM5.3-Flash-UD-IQ1_S, GLM5.3-Flash-UD-IQ2_XXS) — Basalt",
        reason_code: "recommender.excluded.glmFlash",
        source: bdoc!("docs/models/index.md §Packs + docs/models/models.json (pack: null)"),
    },
    Excluded {
        what: "Inkling-2-Mini-NVFP4-DQ8 — Basalt",
        reason_code: "recommender.excluded.inklingNvfp4",
        source: hfapi22!("jesdga/Inkling-2-Mini-Basalt"),
    },
    Excluded {
        what: "Qwen3.8-FN-NVFP4-DQ8, -Q8_0, -UD-IQ1_S, -UD-IQ1_M, -UD-IQ2_XS, -UD-IQ3_XXS, -UD-IQ4_XS, -UD-Q4_K_XL, -UD-Q5_K_XL, -UD-Q6_K_XL — Basalt",
        reason_code: "recommender.excluded.qwen38Variants",
        source: Cite::new("cite.basalt.packsQwen38"),
    },
    Excluded {
        what: "DeepSeek-V4.1-Flash-1017-NVFP4 — Basalt",
        reason_code: "recommender.excluded.deepseekFlash",
        source: bdoc!(
            "docs/models/deepseek41.md §Pack («meant for machines whose RAM holds most of its experts (about 320 GB or more)»)"
        ),
    },
    Excluded {
        what: "DeepSeek STQ, Hy4-flash Hybrid, EXL3 — Basalt",
        reason_code: "recommender.excluded.basaltCommunity",
        source: bdoc!(
            "docs/models/deepseek41.md §Community STQ packs + docs/models/hy4-flash.md §Community hybrid packs"
        ),
    },
    Excluded {
        what: "ling-3.2-air, qwen4-35b-a3b, OrcaRouter Uncensored — Strata",
        reason_code: "recommender.excluded.strataUndocumented",
        source: Cite::new("cite.strata.orcaRouter"),
    },
    Excluded {
        what: "Qwen4-35B-A3B (GGUF) — llama.cpp",
        reason_code: "recommender.excluded.splitGguf",
        source: hfapi22!("unsloth/Qwen4-35B-A3B-GGUF"),
    },
];

// ---------------------------------------------------------------------------
// Consultas
// ---------------------------------------------------------------------------

pub fn base_by_id(id: &str) -> Option<&'static BaseModel> {
    BASE_MODELS.iter().find(|base| base.id == id)
}

#[cfg(test)]
pub fn variant_by_id(id: &str) -> Option<&'static Variant> {
    VARIANTS.iter().find(|variant| variant.id == id)
}

/// Paquete de Basalt descargable por su nombre (`file_stem`): única vía por
/// la que la descarga resuelve qué pedir (la interfaz solo envía el nombre).
pub fn basalt_pack(file_stem: &str) -> Option<&'static BasaltPackDownload> {
    VARIANTS.iter().find_map(|variant| match &variant.download {
        Download::BasaltPack(pack) if pack.file_stem == file_stem => Some(pack),
        _ => None,
    })
}

/// GGUF descargable por su nombre (`file_stem`), como [`basalt_pack`].
pub fn gguf_pack(file_stem: &str) -> Option<&'static GgufDownload> {
    VARIANTS.iter().find_map(|variant| match &variant.download {
        Download::Gguf(pack) if pack.file_stem == file_stem => Some(pack),
        _ => None,
    })
}

/// El modelo al que le hace ver esa descarga, y con qué.
pub fn gguf_vision(id: &str) -> Option<(&'static GgufDownload, &'static GgufVision)> {
    let pack = gguf_pack(id.strip_suffix(VISION_SUFFIX)?)?;
    Some((pack, pack.vision.as_ref()?))
}

/// Familia de T1.6B de un paquete de Basalt (para el evaluador de encaje).
#[cfg(test)]
pub fn basalt_family(pack: &BasaltPackDownload) -> Option<&'static ModelFamily> {
    super::model_families::recognize_pack(pack.file_stem).and_then(|p| family_by_id(p.family))
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("cite.basalt.at", &[("ref", ParamKind::Text)]),
    UiCode::new("cite.strata.at", &[("ref", ParamKind::Text)]),
    UiCode::new("cite.setup.at", &[("ref", ParamKind::Text)]),
    UiCode::new("cite.hf.api", &[("repo", ParamKind::Text)]),
    UiCode::new(
        "cite.hf.apiOn",
        &[("repo", ParamKind::Text), ("date", ParamKind::Text)],
    ),
    UiCode::new(
        "cite.card.line",
        &[
            ("repo", ParamKind::Text),
            ("commit", ParamKind::Text),
            ("line", ParamKind::Text),
            ("quote", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "cite.card.onlyTestRows",
        &[
            ("repo", ParamKind::Text),
            ("commit", ParamKind::Text),
            ("rows", ParamKind::Text),
            ("lines", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "cite.card.onlyTestRow",
        &[
            ("repo", ParamKind::Text),
            ("commit", ParamKind::Text),
            ("rows", ParamKind::Text),
            ("lines", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "cite.card.toolsOnlyInTests",
        &[("repo", ParamKind::Text), ("commit", ParamKind::Text)],
    ),
    UiCode::new(
        "cite.card.thinkingMode",
        &[("repo", ParamKind::Text), ("commit", ParamKind::Text)],
    ),
    UiCode::new(
        "cite.size.officialName",
        &[("model", ParamKind::Text), ("size", ParamKind::Text)],
    ),
    UiCode::new("cite.basalt.toolsRow", &[]),
    UiCode::new("cite.basalt.reasoningRow", &[]),
    UiCode::new("cite.noData.noSpecialist", &[]),
    UiCode::new("cite.app.noImagesBasalt", &[]),
    UiCode::new("cite.app.noImagesStrata", &[]),
    UiCode::new("cite.app.noImagesLlama", &[]),
    UiCode::new("cite.app.imagesLlama", &[]),
    UiCode::new("cite.noData.llamaImages", &[]),
    UiCode::new("cite.noData.codingNotStated", &[]),
    UiCode::new("cite.gguf.contextLength", &[("file", ParamKind::Text)]),
    UiCode::new("cite.strata.images", &[]),
    UiCode::new("cite.noData.contextOnlyInTests", &[]),
    UiCode::new("cite.setup.licenceOrnith", &[]),
    UiCode::new("cite.noData.coder", &[]),
    UiCode::new("cite.noData.coderOwn", &[]),
    UiCode::new("cite.noData.swiftTools", &[]),
    UiCode::new("cite.noData.swiftOwn", &[]),
    UiCode::new("cite.setup.licenceSwift", &[]),
    UiCode::new("cite.basalt.images", &[]),
    UiCode::new("cite.hf.earlierPacks", &[]),
    UiCode::new("cite.hf.packLicence", &[]),
    UiCode::new("cite.basalt.defaultPack", &[]),
    UiCode::new("cite.basalt.defaultPackDeepseek", &[]),
    UiCode::new("cite.basalt.packInkling", &[]),
    UiCode::new("cite.basalt.imagesErnie", &[]),
    UiCode::new("cite.basalt.packErnie", &[]),
    UiCode::new("cite.basalt.imagesGemma12", &[]),
    UiCode::new("cite.setup.licenceHy4", &[]),
    UiCode::new("cite.setup.licenceInkling", &[]),
    UiCode::new("cite.basalt.speedQwen4", &[]),
    UiCode::new("cite.basalt.speedGemma26", &[]),
    UiCode::new("cite.basalt.speedGemma12", &[]),
    UiCode::new("cite.basalt.speedGemma31", &[]),
    UiCode::new("cite.size.qwen36", &[]),
    UiCode::new("cite.size.ornith", &[]),
    UiCode::new("cite.basalt.packsQwen38", &[]),
    UiCode::new("cite.strata.orcaRouter", &[]),
];

#[cfg(test)]
mod tests {
    #[test]
    fn velocidades_publicadas_y_tamanos_apuntan_a_la_tabla() {
        for p in super::PUBLISHED_SPEEDS {
            let variant = super::VARIANTS.iter().find(|v| v.id == p.variant_id);
            assert!(variant.is_some(), "{}", p.variant_id);
            assert_eq!(variant.unwrap().engine, super::Engine::Basalt);
            assert!(
                p.tokens_per_second > 0.0 && !p.source.is_blank() && !p.hardware_code.is_empty()
            );
            assert_eq!(
                super::PUBLISHED_SPEEDS
                    .iter()
                    .filter(|o| o.variant_id == p.variant_id)
                    .count(),
                1,
                "una sola cifra comparable por variante"
            );
        }
        for s in super::DECLARED_SIZES {
            assert!(super::base_by_id(s.base_id).is_some(), "{}", s.base_id);
            assert!(s.billions > 0.0 && !s.source.is_blank());
        }
    }

    use super::super::model_families::{DOCUMENTED_PACKS, classify_section};
    use super::super::strata_models::{CATALOG, StrataModelRow};
    use super::*;
    use std::collections::HashSet;

    fn basalt_packs() -> Vec<(&'static Variant, &'static BasaltPackDownload)> {
        VARIANTS
            .iter()
            .filter_map(|v| match &v.download {
                Download::BasaltPack(p) => Some((v, p)),
                Download::StrataInstaller { .. } | Download::Gguf(_) => None,
            })
            .collect()
    }

    fn is_hex(s: &str, len: usize) -> bool {
        s.len() == len
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }

    fn is_url_segment(s: &str) -> bool {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    }

    #[test]
    fn los_identificadores_son_unicos_y_las_variantes_apuntan_a_un_modelo_existente() {
        let mut bases = HashSet::new();
        for base in BASE_MODELS {
            assert!(bases.insert(base.id), "modelo base repetido: {}", base.id);
        }
        let mut ids = HashSet::new();
        for variant in VARIANTS {
            assert!(ids.insert(variant.id), "variante repetida: {}", variant.id);
            assert!(
                base_by_id(variant.base).is_some(),
                "{} apunta a un modelo inexistente",
                variant.id
            );
        }
        for base in BASE_MODELS {
            assert!(
                VARIANTS.iter().any(|v| v.base == base.id),
                "el modelo {} no tiene ninguna variante descargable",
                base.id
            );
        }
    }

    #[test]
    fn todo_dato_lleva_fuente_y_sin_dato_nunca_cuenta_como_si() {
        assert!(Evidence::Yes.counts_as_yes());
        assert!(!Evidence::No.counts_as_yes());
        assert!(!Evidence::NoData.counts_as_yes());
        for base in BASE_MODELS {
            for fact in [
                base.coding,
                base.code_specialist,
                base.tools,
                base.reasoning,
            ] {
                assert!(!fact.source.is_blank(), "{}: capacidad sin fuente", base.id);
            }
            assert!(
                !base.max_context_source.is_blank(),
                "{}: contexto sin fuente",
                base.id
            );
            assert!(
                !base.license.source.is_blank(),
                "{}: licencia sin fuente",
                base.id
            );
            assert!(base.license.url.starts_with("https://"), "{}", base.id);
            // Un especialista en código tiene que programar.
            if base.code_specialist.value.counts_as_yes() {
                assert!(base.coding.value.counts_as_yes(), "{}", base.id);
            }
        }
        for variant in VARIANTS {
            assert!(
                !variant.images_documented.source.is_blank(),
                "{}",
                variant.id
            );
            // Solo con llama.cpp, y con los modelos que leyeron bien las imágenes de prueba (T13).
            let sees = matches!(&variant.download, Download::Gguf(pack) if pack.vision.is_some());
            let (value, source) = match sees {
                true => (Evidence::Yes, "cite.app.images"),
                false => (Evidence::No, "cite.app.noImages"),
            };
            assert_eq!(variant.images_in_app.value, value, "{}", variant.id);
            let code = variant.images_in_app.source.text().code;
            assert!(code.starts_with(source), "{}: {code}", variant.id);
            assert!(!variant.license.source.is_blank(), "{}", variant.id);
            assert!(
                variant.license.url.starts_with("https://"),
                "{}",
                variant.id
            );
        }
    }

    #[test]
    fn los_paquetes_de_basalt_son_documentados_y_reconocidos_por_su_familia() {
        let packs = basalt_packs();
        assert_eq!(packs.len(), 13, "paquetes de Basalt en la tabla");
        for (variant, pack) in &packs {
            assert_eq!(variant.engine, Engine::Basalt);
            assert_eq!(variant.id, format!("basalt:{}", pack.file_stem));
            let documented = DOCUMENTED_PACKS
                .iter()
                .find(|p| p.file_stem == pack.file_stem)
                .unwrap_or_else(|| panic!("{} no está en DOCUMENTED_PACKS", pack.file_stem));
            assert_eq!(
                documented.family, variant.base,
                "{}: familia ≠ modelo base",
                pack.file_stem
            );
            assert!(basalt_family(pack).is_some(), "{}", pack.file_stem);
        }
    }

    #[test]
    fn todo_paquete_documentado_esta_en_la_tabla_o_excluido_con_motivo() {
        let included: HashSet<&str> = basalt_packs().iter().map(|(_, p)| p.file_stem).collect();
        for pack in DOCUMENTED_PACKS {
            let excluded = EXCLUDED.iter().any(|e| e.what.contains(pack.file_stem));
            assert!(
                included.contains(pack.file_stem) ^ excluded,
                "{} debe estar en la tabla O en EXCLUDED (exactamente uno)",
                pack.file_stem
            );
        }
        for excluded in EXCLUDED {
            assert!(!excluded.reason_code.trim().is_empty() && !excluded.source.is_blank());
        }
    }

    #[test]
    fn la_descarga_fijada_tiene_forma_estricta() {
        for (variant, pack) in basalt_packs() {
            assert!(is_hex(pack.revision, 40), "{}: commit", variant.id);
            assert!(is_hex(pack.sha256, 64), "{}: sha256", variant.id);
            assert!(pack.size_bytes > 0, "{}", variant.id);
            assert!(
                !pack.gated,
                "{}: un repositorio con acceso restringido no se descarga",
                variant.id
            );
            for segment in [pack.owner, pack.repo, pack.revision, pack.file] {
                assert!(
                    is_url_segment(segment),
                    "{}: segmento {segment:?}",
                    variant.id
                );
            }
            assert_eq!(
                pack.file,
                format!("{}.basalt", pack.file_stem),
                "{}",
                variant.id
            );
            assert_eq!(
                pack.download_url(),
                format!(
                    "https://huggingface.co/{}/{}/resolve/{}/{}",
                    pack.owner, pack.repo, pack.revision, pack.file
                )
            );
            assert!(!pack.source.is_blank(), "{}", variant.id);
        }
    }

    #[test]
    fn las_familias_con_roles_de_seccion_traen_la_tabla_publicada() {
        for (variant, pack) in basalt_packs() {
            let family = basalt_family(pack).expect("familia");
            if family.section_roles.is_empty() {
                assert!(
                    pack.sections.is_empty(),
                    "{}: secciones sin roles documentados",
                    variant.id
                );
                continue;
            }
            assert!(
                !pack.sections.is_empty(),
                "{}: faltan las secciones publicadas",
                variant.id
            );
            let total: u64 = pack.sections.iter().map(|s| s.size_bytes).sum();
            assert!(
                total < pack.size_bytes,
                "{}: las secciones superan el archivo",
                variant.id
            );
            let mut names = HashSet::new();
            for section in pack.sections {
                assert!(
                    names.insert(section.name),
                    "{}: sección repetida",
                    variant.id
                );
            }
            // Las secciones grandes del pack tienen rol documentado.
            for name in ["experts", "gguf", "dflash2", "vision/mmproj", "head_i8"] {
                assert!(names.contains(name), "{}: falta {name}", variant.id);
                assert_ne!(
                    classify_section(family.section_roles, name),
                    super::super::model_families::SectionRole::Unclassified,
                    "{}: {name} sin rol",
                    variant.id
                );
            }
        }
    }

    #[test]
    fn cada_fila_del_catalogo_de_strata_tiene_su_variante_y_viceversa() {
        let mut seen: HashSet<(&str, &str)> = HashSet::new();
        for variant in VARIANTS {
            if let Download::StrataInstaller {
                family,
                model,
                source_repo,
            } = variant.download
            {
                assert_eq!(variant.engine, Engine::Strata);
                assert_eq!(variant.id, format!("strata:{family}/{model}"));
                assert!(
                    StrataModelRow::find(family, model).is_some(),
                    "{}: no existe en el catálogo de Strata",
                    variant.id
                );
                assert!(source_repo.contains('/'), "{}", variant.id);
                assert!(seen.insert((family, model)), "{}: repetida", variant.id);
                // Lector de imágenes documentado en todas las familias.
                assert_eq!(
                    variant.images_documented.value,
                    Evidence::Yes,
                    "{}",
                    variant.id
                );
            }
        }
        for row in CATALOG {
            assert!(
                seen.contains(&(row.family, row.model)),
                "fila {}/{} del catálogo de Strata sin variante en la tabla",
                row.family,
                row.model
            );
        }
    }

    #[test]
    fn los_gguf_tienen_descarga_fijada_y_un_nombre_que_no_choca() {
        let mut found = 0;
        for variant in VARIANTS {
            let Download::Gguf(pack) = &variant.download else {
                assert_ne!(variant.engine, Engine::LlamaCpp, "{}", variant.id);
                continue;
            };
            found += 1;
            assert_eq!(variant.engine, Engine::LlamaCpp);
            assert_eq!(variant.id, format!("llama-cpp:{}", pack.file_stem));
            assert_eq!(pack.file, format!("{}.gguf", pack.file_stem));
            assert!(is_hex(pack.revision, 40), "{}: commit", variant.id);
            assert!(is_hex(pack.sha256, 64), "{}: sha256", variant.id);
            for segment in [pack.owner, pack.repo, pack.file] {
                assert!(is_url_segment(segment), "{}: {segment}", variant.id);
            }
            assert!(!pack.source.is_blank());
            assert!(pack.size_bytes > 0 && pack.max_conversation_bytes_per_token() > 0);
            // El descargador trata un archivo: nada de modelos divididos.
            assert!(!pack.file.contains("-of-"), "{}", variant.id);
            // El nombre decide la carpeta y el motor: no puede ser de los dos.
            assert!(basalt_pack(pack.file_stem).is_none(), "{}", variant.id);
            // Lo que le hace ver (T13): del mismo sitio, y se encuentra por el nombre de su descarga.
            if let Some(vision) = &pack.vision {
                assert!(is_hex(vision.sha256, 64), "{}: sha256", variant.id);
                assert!(is_url_segment(vision.file) && vision.file.ends_with(".gguf"));
                assert!(vision.file != pack.file && vision.size_bytes > 0);
                assert_eq!(gguf_vision(&pack.vision_id()), Some((pack, vision)));
            }
            assert_eq!(gguf_vision(pack.file_stem), None);
            // Lo que lo acompaña (T12): del mismo sitio, y uno de cada como mucho.
            assert!(pack.ram_tables_bytes < pack.size_bytes, "{}", variant.id);
            let read = pack.read_per_word_bytes;
            assert!(
                read > 0 && read <= pack.size_bytes - pack.ram_tables_bytes,
                "{}",
                variant.id
            );
            for (at, companion) in pack.companions.iter().enumerate() {
                assert!(is_hex(companion.sha256, 64), "{}: sha256", variant.id);
                assert!(
                    pack.vision
                        .is_none_or(|vision| vision.file != companion.file)
                );
                assert!(is_url_segment(companion.file) && companion.file.ends_with(".gguf"));
                assert!(companion.file != pack.file && companion.size_bytes > 0);
                let same = |other: &GgufCompanion| other.role == companion.role;
                assert!(
                    !pack.companions[at + 1..].iter().any(same),
                    "{}",
                    variant.id
                );
            }
        }
        assert_eq!(found, 7, "GGUF en la tabla");
        // MiniCPM5 2B: 42 capas × 2 cabezas × 128 × (clave + valor) × 2 bytes.
        let pack = gguf_pack("MiniCPM5-2B-Q4_K_M").expect("en la tabla");
        assert_eq!(pack.max_conversation_bytes_per_token(), 43_008);
    }

    #[test]
    fn las_licencias_estandar_se_distinguen_de_las_propias() {
        const S: Cite = Cite::with("common.data.literal", &[("text", "s")]);
        assert!(lic("apache-2.0", "Apache 2.0", "https://x", S).is_standard_open());
        assert!(lic("mit", "MIT", "https://x", S).is_standard_open());
        assert!(!lic("qwen-community-1.0", "Q", "https://x", S).is_standard_open());
        assert!(!lic("other", "O", "https://x", S).is_standard_open());
    }
}
