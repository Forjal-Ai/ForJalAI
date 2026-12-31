//! Strata (T1.7B-1): catálogo de modelos documentado, encaje puro y
//! descubrimiento de solo lectura de modelos ya presentes.
//!
//! # Qué es
//!
//! - [`CATALOG`]: tabla DECLARATIVA embebida de los modelos que la fuente
//!   documenta para Strata, con FUENTE POR FILA (sección de `docs/MODELS.md`
//!   de la release v0.2.29 —repositorio oficial `Niko1221/Strata`, verificada
//!   el 2026-12-12— y, donde MODELS.md no fija cifra por fila, del código
//!   instalado de solo lectura: `setup.py` `MODELS`/`GYRO_FILES`/
//!   `QWEN36_FILES`/`ORNITH_FILES`, `hy4_family.FILES`, `inkling_family.FILES`
//!   con bytes exactos por archivo). Las cifras se citan TAL CUAL las
//!   documenta la fuente (GB decimales).
//! - Evaluación PURA de encaje ([`evaluate_fit`]) frente a hechos del
//!   equipo (VRAM, RAM, disco): `fits`/`doesNotFit`/`unverified` («sin
//!   verificar»). Sin cifra documentada → `unverified`; hecho desconocido →
//!   `unverified` (nunca rechazo por ausencia).
//! - Descubrimiento de SOLO LECTURA de modelos ya presentes
//!   ([`scan_models`]): run configs `strata-<tag>.json` en los lugares
//!   documentados de `strata_control/discovery.py` + resolución de la carpeta
//!   de datos destino como la resuelve Strata. Jamás se modifica nada ajeno.
//!
//! # Alcance declarado (fail-closed)
//!
//! El catálogo incluye SOLO los modelos que `docs/MODELS.md` (release
//! v0.2.29) documenta. El `--family` del setup instalado acepta además
//! familias NO documentadas en MODELS.md (`ling-3.2-air`, `qwen4-35b-a3b`):
//! NO entran al catálogo (no se improvisan cifras). El bundle instalado NO
//! incluye `docs/MODELS.md` (sus docs son `MANAGEMENT_PROTOCOL.md` y
//! `TERMINAL_LAUNCH.md`): las cifras de MODELS.md se verificaron contra la
//! release v0.2.29 del repositorio oficial el 2026-12-12 (todas coinciden con
//! las citadas en la decisión 73 de docs/ARCHITECTURE.md).
//!
//! Este módulo NO lanza procesos ni toca la red. Comandos IPC
//! `strata_models_scan`/`strata_model_catalog` (solo lectura).

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ui_text::{Cite, UiText};
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};
use serde::Serialize;
use tauri::State;

/// Epoch ms (misma fuente que el resto de módulos).
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Criterios de encaje documentados (conjunto cerrado)
// ---------------------------------------------------------------------------

/// Criterio de encaje de memoria de una fila del catálogo. Cada variante
/// corresponde a UNA forma documentada de expresar el encaje (fuente por
/// fila): no se inventan criterios.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MemoryCriterion {
    /// La cifra documentada es la memoria del modelo entre RAM y VRAM
    /// (MODELS.md «Pick by memory»: «the model's weights in RAM plus VRAM»;
    /// la memoria unificada cuenta una sola vez). Compara contra
    /// RAM + VRAM dedicada total del equipo.
    RamPlusVram(f64),
    /// La cifra documentada es RAM (planificada, «todos los expertos en
    /// RAM» o «alrededor de X GB de RAM»). Compara contra la RAM total.
    Ram(f64),
    /// Regla normativa de MODELS.md «Will it fit?»: el modelo encaja cuando
    /// «RAM es al menos la de los expertos más unos 10 GB» (expertos del
    /// shard 1 + 10 GB de margen para el SO).
    RamExperts(f64),
    /// Documentado como «X GB de RAM + Y+ GB de GPU» (hy4-flash SQ-64).
    RamGpu(f64, f64),
    /// Documentado como «X GB de RAM o Y GB de memoria unificada»
    /// (hy4-flash SQ-96/SQ-128). En Windows (sin memoria unificada) solo
    /// aplica la alternativa de RAM.
    RamOrUnified(f64, f64),
    /// Documentado como «X GB de GPU o Y GB de memoria unificada»
    /// (inkling-2-mini; `None` = la fuente solo documenta GPU/híbrida).
    GpuOrUnified(f64, Option<f64>),
}

/// Tarjeta con la que basta si el resto del modelo va en la RAM (GB decimales).
/// MODELS.md §Inkling-2-Mini: SQ-15, «12 GB hybrid»; SQ-10, «4–8 GB hybrid»; los
/// GGUF, «or hybrid RAM», sin cifra. Para esos se pide la de 8, que es con la que
/// se ha comprobado IQ3_S (RX 6650 XT, T11).
fn hybrid_card_gb(row: &StrataModelRow) -> Option<f64> {
    match (row.family, row.model) {
        ("inkling-2-mini", "SQ-15") => Some(12.0),
        ("inkling-2-mini", "SQ-10" | "GSQ-RCO-IQ3_S" | "UD-Q4_K_XL") => Some(8.0),
        _ => None,
    }
}

/// Margen documentado de la regla «expertos + ~10 GB» (MODELS.md «Will it
/// fit?»: «RAM is at least the experts plus about 10 GB for the OS and other
/// programs»).
pub const EXPERTS_HEADROOM_GB: f64 = 10.0;

/// Memoria que se queda el sistema cuando la cifra documentada es la de los
/// PESOS repartidos entre RAM y VRAM (setup.py 0.2.34, `TIER_SYSTEM_RESERVE_GB`:
/// «which Windows and the system keep for themselves»). Sin ella se daba por
/// bueno un modelo de 27,6 GB en un equipo de 29,8 GB (caso real, 2026-12-18).
pub const SYSTEM_RESERVE_GB: f64 = 5.0;

/// Lo mínimo que se le deja a Windows aunque ahora use menos: al rato pide más. Criterio propio.
const LEAST_RESERVE_GB: f64 = 4.0;

/// La RAM que se queda Windows, para aconsejar un modelo (T12): la que usa de verdad en este
/// equipo, sin contar los programas que el usuario puede cerrar. Si no se ha podido medir, la que
/// supone Strata. El arranque no la usa: mira la memoria libre de ese momento (decisión 106).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reserve {
    measured_gb: Option<f64>,
}

impl Reserve {
    /// `system_ram_bytes` = [`super::system_facts::SystemFacts::system_ram_bytes`].
    pub fn of(system_ram_bytes: Option<u64>) -> Self {
        Self {
            measured_gb: system_ram_bytes.map(|bytes| bytes as f64 / GB),
        }
    }

    pub fn gb(self) -> f64 {
        self.measured_gb
            .map_or(SYSTEM_RESERVE_GB, |gb| gb.max(LEAST_RESERVE_GB))
    }

    /// La cifra, y de dónde sale.
    fn text(self) -> UiText {
        let with = |code| UiText::new(code).num("gb", self.gb());
        match self.measured_gb {
            None => with("strata.reserve.assumed"),
            Some(gb) if gb < LEAST_RESERVE_GB => with("strata.reserve.least").num("measuredGb", gb),
            Some(_) => with("strata.reserve.measured"),
        }
    }
}

/// Contexto con el que la app prepara un modelo de Strata recién descargado
/// (decisión 73). La interfaz usa el mismo (`STRATA_DEFAULT_CONTEXT_TOKENS`;
/// una prueba los compara).
pub const DEFAULT_CONTEXT_TOKENS: u32 = 32_768;

/// Un GB decimal (las cifras de MODELS.md/setup.py son GB decimales).
pub const GB: f64 = 1_000_000_000.0;

/// Hechos del equipo para la evaluación PURA de encaje (todo `None` es
/// desconocido declarado: nunca rechazo por ausencia).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FitFacts {
    /// RAM total en bytes (`None` = no legible).
    pub ram_total_bytes: Option<u64>,
    /// La que usan Windows, sus servicios y los controladores (`None` = sin medir).
    #[serde(skip)]
    pub system_ram_bytes: Option<u64>,
    /// Suma de la VRAM DEDICADA de las GPUs detectadas en bytes (Strata
    /// reparte entre tarjetas: MULTI_GPU.md «Setup splits across two cards
    /// by itself»); `None` = sin VRAM dedicada conocida o detección no
    /// concluyente sin GPUs.
    pub vram_total_bytes: Option<u64>,
    /// Suma de memoria unificada (Apple Silicon) en bytes; `None` en
    /// Windows (no existe memoria unificada dedicada).
    pub unified_total_bytes: Option<u64>,
    /// ¿Esta equipo tiene un pool de memoria unificada (Apple Silicon)? En
    /// Windows NO existe memoria unificada dedicada (las GPUs reportan VRAM):
    /// las alternativas «memoria unificada» que documenta la fuente NO
    /// aplican a este equipo (hecho de máquina, no duda).
    pub unified_available: bool,
    /// ¿Hay GPUs NVIDIA verificadas en el equipo?
    pub nvidia_gpus: bool,
    /// ¿La detección de GPUs NVIDIA CONCLUYÓ? (NVML respondió: la ausencia
    /// de GPUs NVIDIA es un hecho definitivo; sin concluir, la ausencia NO
    /// prueba que no existan).
    pub nvidia_detection_conclusive: bool,
    /// Espacio libre en bytes del volumen de la carpeta de datos destino de
    /// Strata (resuelta como Strata la resuelve); `None` = no determinable.
    pub disk_free_bytes: Option<u64>,
}

/// Veredicto de encaje (códigos estables serializados en camelCase).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FitVerdict {
    /// El requisito documentado cabe en los hechos del equipo.
    Fits,
    /// El requisito documentado NO cabe en los hechos conocdos del equipo.
    DoesNotFit,
    /// Sin cifra documentada o sin hecho verificable («sin verificar»: nunca
    /// se afirma encaje ni rechazo sin evidencia).
    Unverified,
}

/// Una fila del catálogo documentado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrataModelRow {
    /// Selector `--family` exacto del setup instalado.
    pub family: &'static str,
    /// Selector `--model` exacto del setup instalado.
    pub model: &'static str,
    /// Nombre visible.
    pub label: &'static str,
    /// Quién publica/cuantiza el modelo (MODELS.md).
    pub provider: &'static str,
    /// Descarga documentada del archivo del modelo (GB decimales);
    /// `None` = la fuente no fija cifra por fila.
    pub download_gb: Option<f64>,
    /// Archivos adicionales documentados que se descargan con el modelo
    /// (GB decimales; p. ej. capa MTP, shard Engram, Vision, DFlash2, disco
    /// de preparación); `None` = ninguno documentado.
    pub extra_download_gb: Option<f64>,
    /// Criterio de encaje de memoria documentado.
    pub memory: MemoryCriterion,
    /// ¿Solo tarjetas NVIDIA? (MODELS.md: «run on NVIDIA cards only»).
    pub nvidia_only: bool,
    /// Advertencias documentadas (SSD streaming, modo de poca RAM, tabla
    /// n-gram incluida, rangos de hardware…): código de su texto
    /// (T3b 4b-2; lo redacta el front en el idioma de la interfaz).
    pub note_code: &'static str,
    /// Fuente POR FILA (sección de MODELS.md + código instalado cuando se
    /// usa cifra del código).
    pub source: Cite,
}

impl StrataModelRow {
    /// ¿La fila existe en el catálogo? (búsqueda exacta familia+modelo; el
    /// comando de descarga valida fail-closed contra esto).
    pub fn find(family: &str, model: &str) -> Option<&'static StrataModelRow> {
        CATALOG
            .iter()
            .find(|row| row.family == family && row.model == model)
    }

    /// Tamaño de descarga TOTAL documentado (modelo + adicionales) en GB
    /// decimales; `None` = sin cifras documentadas que sumar.
    pub fn download_total_gb(&self) -> Option<f64> {
        match (self.download_gb, self.extra_download_gb) {
            (Some(model), Some(extra)) => Some(model + extra),
            (Some(model), None) => Some(model),
            _ => None,
        }
    }

    /// Expertos del modelo en GB decimales (setup.py 0.2.34, `arena_gb`);
    /// `None` = la fila no lleva esa cifra.
    fn experts_gb(&self) -> Option<f64> {
        match (self.memory, self.family, self.model) {
            (MemoryCriterion::RamExperts(experts), _, _) => Some(experts),
            (_, "gyro", "Gyro-S") => Some(25.8),
            (_, "gyro", "Gyro-M") => Some(32.1),
            _ => None,
        }
    }

    /// Copia de los expertos que el instalador ESCRIBE en el disco, además de
    /// la descarga, cuando la RAM no los guarda con 10 GiB de margen (setup.py
    /// 0.2.34, `low_ram_needed` y `copy_gb`). `None` = no la escribe, o no se
    /// sabe (RAM ilegible o fila sin la cifra).
    pub fn low_ram_copy_gb(&self, ram_total_bytes: Option<u64>) -> Option<f64> {
        const GIB: f64 = 1_073_741_824.0;
        let experts = self.experts_gb()?;
        let ram_gib = ram_total_bytes? as f64 / GIB;
        (ram_gib < experts * GB / GIB + EXPERTS_HEADROOM_GB).then_some(experts)
    }

    /// Memoria que ocupan los pesos al cargarse, entre RAM y VRAM (GB
    /// decimales). `None` = la cifra documentada es la de un equipo entero, o
    /// la de una tarjeta que se ayuda de la RAM: no dice cuánto se carga.
    pub fn loaded_weights_gb(&self) -> Option<f64> {
        match self.memory {
            MemoryCriterion::RamPlusVram(gb) | MemoryCriterion::RamExperts(gb) => Some(gb),
            _ => None,
        }
    }
}

/// Tabla DECLARATIVA del catálogo documentado (orden = orden de MODELS.md:
/// qwen, coder, swift, unsloth, gyro, nvfp4, qwen36, ornith, hy4-flash,
/// inkling-2-mini). Solo modelos documentados por MODELS.md (ver cabecera del
/// módulo: las familias `ling-3.2-air` y `qwen4-35b-a3b` del setup instalado
/// NO están documentadas en MODELS.md y NO entran —fail-closed—).
pub const CATALOG: &[StrataModelRow] = &[
    // ── qwen (Qwen3.8-Flash-Next, packs ISTA-DASLab) ─────────────────────
    StrataModelRow {
        family: "qwen",
        model: "Q2_0",
        label: "Qwen3.8-Flash-Next Q2_0",
        provider: "Qwen; cuantizaciones GSQ-RCO de ISTA-DASLab",
        download_gb: Some(66.4),
        extra_download_gb: Some(5.2),
        memory: MemoryCriterion::RamExperts(34.0),
        nvidia_only: false,
        note_code: "strata.note.qwenQ20",
        source: Cite::new("cite.strataModel.qwenQ2"),
    },
    StrataModelRow {
        family: "qwen",
        model: "IQ2_XS",
        label: "Qwen3.8-Flash-Next IQ2_XS",
        provider: "Qwen; cuantizaciones GSQ-RCO de ISTA-DASLab",
        download_gb: Some(68.0),
        extra_download_gb: Some(5.2),
        memory: MemoryCriterion::RamExperts(35.5),
        nvidia_only: false,
        note_code: "strata.note.qwenIQ2XS",
        source: Cite::new("cite.strataModel.qwenIq2"),
    },
    StrataModelRow {
        family: "qwen",
        model: "IQ3_XXS",
        label: "Qwen3.8-Flash-Next IQ3_XXS",
        provider: "Qwen; cuantizaciones GSQ-RCO de ISTA-DASLab",
        download_gb: Some(75.8),
        extra_download_gb: Some(5.2),
        memory: MemoryCriterion::RamExperts(43.0),
        nvidia_only: false,
        note_code: "strata.note.qwenIQ3XXS",
        source: Cite::new("cite.strataModel.qwenIq3Xxs"),
    },
    StrataModelRow {
        family: "qwen",
        model: "IQ3_S",
        label: "Qwen3.8-Flash-Next IQ3_S",
        provider: "Qwen; cuantizaciones GSQ-RCO de ISTA-DASLab",
        download_gb: Some(83.6),
        extra_download_gb: Some(5.2),
        memory: MemoryCriterion::RamExperts(50.0),
        nvidia_only: false,
        note_code: "strata.note.qwenIQ3S",
        source: Cite::new("cite.strataModel.qwenIq3S"),
    },
    // ── coder (versión de código de Qwen3.8-Flash-Next) ──────────────────
    StrataModelRow {
        family: "coder",
        model: "IQ1_M",
        label: "Qwen3.8-Flash-Next Coder IQ1_M",
        provider: "ISTA-DASLab (versión de código)",
        download_gb: Some(58.4),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(32.0),
        nvidia_only: false,
        note_code: "strata.note.coderIQ1M",
        source: Cite::new("cite.strataModel.coder"),
    },
    // ── swift (fine-tune de Qwen3.8-Flash-Next) ──────────────────────────
    StrataModelRow {
        family: "swift",
        model: "IQ2_XS",
        label: "Swift 1.5 IQ2_XS",
        provider: "UkisAI (fine-tune de Qwen3.8-Flash-Next)",
        download_gb: Some(68.0),
        extra_download_gb: None,
        memory: MemoryCriterion::RamExperts(35.5),
        nvidia_only: false,
        note_code: "strata.note.swiftIQ2XS",
        source: Cite::new("cite.strataModel.swift"),
    },
    // ── unsloth (cuantizaciones de Qwen3.8-Flash-Next) ───────────────────
    StrataModelRow {
        family: "unsloth",
        model: "UD-IQ4_XS",
        label: "Qwen3.8-Flash-Next (Unsloth) UD-IQ4_XS",
        provider: "Unsloth",
        download_gb: Some(94.0),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(72.0),
        nvidia_only: false,
        note_code: "strata.note.unslothUDIQ4XS",
        source: Cite::new("cite.strataModel.unslothIq4"),
    },
    StrataModelRow {
        family: "unsloth",
        model: "UD-Q4_K_XL",
        label: "Qwen3.8-Flash-Next (Unsloth) UD-Q4_K_XL",
        provider: "Unsloth",
        download_gb: Some(111.0),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(88.0),
        nvidia_only: false,
        note_code: "strata.note.unslothUDQ4KXL",
        source: Cite::new("cite.strataModel.unslothQ4"),
    },
    StrataModelRow {
        family: "unsloth",
        model: "UD-Q5_K_XL",
        label: "Qwen3.8-Flash-Next (Unsloth) UD-Q5_K_XL",
        provider: "Unsloth",
        download_gb: Some(158.0),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(108.0),
        nvidia_only: false,
        note_code: "strata.note.unslothUDQ5KXL",
        source: Cite::new("cite.strataModel.unslothQ5"),
    },
    StrataModelRow {
        family: "unsloth",
        model: "UD-Q6_K_XL",
        label: "Qwen3.8-Flash-Next (Unsloth) UD-Q6_K_XL",
        provider: "Unsloth",
        download_gb: Some(169.0),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(118.0),
        nvidia_only: false,
        note_code: "strata.note.unslothUDQ6KXL",
        source: Cite::new("cite.strataModel.unslothQ6"),
    },
    StrataModelRow {
        family: "unsloth",
        model: "Q8_0",
        label: "Qwen3.8-Flash-Next (Unsloth) Q8_0",
        provider: "Unsloth",
        download_gb: Some(188.0),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(136.0),
        nvidia_only: false,
        note_code: "strata.note.unslothQ80",
        source: Cite::new("cite.strataModel.unslothQ8"),
    },
    // ── gyro (cuantizaciones Gyro de Qwen3.8-Flash-Next) ─────────────────
    StrataModelRow {
        family: "gyro",
        model: "Gyro-S",
        label: "Qwen3.8-Flash-Next (Gyro) Gyro-S",
        provider: "agentionai (cuantizaciones Gyro)",
        download_gb: Some(58.5),
        // El acelerador DFlash2 (setup.py 0.2.34, `fetch_dflash2_drafter`:
        // «about 1.2 GB»; 1 206 140 008 bytes en la descarga real).
        extra_download_gb: Some(1.2),
        memory: MemoryCriterion::RamPlusVram(27.6),
        nvidia_only: false,
        note_code: "strata.note.gyroGyroS",
        source: Cite::new("cite.strataModel.gyroS"),
    },
    StrataModelRow {
        family: "gyro",
        model: "Gyro-M",
        label: "Qwen3.8-Flash-Next (Gyro) Gyro-M",
        provider: "agentionai (cuantizaciones Gyro)",
        download_gb: Some(92.0),
        extra_download_gb: Some(1.2),
        memory: MemoryCriterion::RamPlusVram(35.0),
        nvidia_only: false,
        note_code: "strata.note.gyroGyroM",
        source: Cite::new("cite.strataModel.gyroM"),
    },
    // ── nvfp4 (packs NVFP4, solo NVIDIA) ─────────────────────────────────
    StrataModelRow {
        family: "nvfp4",
        model: "NVFP4",
        label: "Qwen3.8-Flash-Next (NVFP4)",
        provider: "sergqwer (pack strata-nvfp4, conversión de Strata)",
        download_gb: Some(128.0),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(80.0),
        nvidia_only: true,
        note_code: "strata.note.nvfp4NVFP4",
        source: Cite::new("cite.strataModel.nvfp4"),
    },
    StrataModelRow {
        family: "nvfp4",
        model: "NVFP4-NVIDIA",
        label: "Qwen3.8-Flash-Next (NVFP4, versión NVIDIA)",
        provider: "NVIDIA (checkpoint propio, convertido por sergqwer)",
        download_gb: Some(128.0),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(80.0),
        nvidia_only: true,
        note_code: "strata.note.nvfp4NVFP4NVIDIA",
        source: Cite::new("cite.strataModel.nvfp4Nvidia"),
    },
    StrataModelRow {
        family: "nvfp4",
        model: "NVFP4-QAD",
        label: "Qwen3.8-Flash-Next (NVFP4-QAD)",
        provider: "NVIDIA (reentrenado para FP4)",
        download_gb: Some(102.0),
        extra_download_gb: Some(110.0),
        memory: MemoryCriterion::Ram(80.0),
        nvidia_only: true,
        note_code: "strata.note.nvfp4NVFP4QAD",
        source: Cite::new("cite.strataModel.nvfp4Qad"),
    },
    // ── qwen36 (Qwen3.6-35B-A3B, GGUF de Unsloth con capa MTP) ───────────
    StrataModelRow {
        family: "qwen36",
        model: "UD-Q4_K_XL",
        label: "Qwen3.6-35B-A3B UD-Q4_K_XL",
        provider: "Qwen; GGUF con la capa MTP por Unsloth",
        download_gb: Some(22.9),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(32.0),
        nvidia_only: false,
        note_code: "strata.note.qwen36UDQ4KXL",
        source: Cite::new("cite.strataModel.qwen36Q4"),
    },
    StrataModelRow {
        family: "qwen36",
        model: "UD-Q6_K_XL",
        label: "Qwen3.6-35B-A3B UD-Q6_K_XL",
        provider: "Qwen; GGUF con la capa MTP por Unsloth",
        download_gb: Some(32.6),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(44.0),
        nvidia_only: false,
        note_code: "strata.note.qwen36UDQ6KXL",
        source: Cite::new("cite.strataModel.qwen36Q6"),
    },
    StrataModelRow {
        family: "qwen36",
        model: "Q8_0",
        label: "Qwen3.6-35B-A3B Q8_0",
        provider: "Qwen; GGUF con la capa MTP por Unsloth",
        download_gb: Some(37.8),
        extra_download_gb: None,
        memory: MemoryCriterion::Ram(52.0),
        nvidia_only: false,
        note_code: "strata.note.qwen36Q80",
        source: Cite::new("cite.strataModel.qwen36Q8"),
    },
    // ── ornith (Ornith-1.5-35B-A3B, misma ruta de motor que qwen36) ──────
    StrataModelRow {
        family: "ornith",
        model: "Q4_K_M",
        label: "Ornith-1.5-35B-A3B Q4_K_M",
        provider: "Ornith AI; GGUF con la capa MTP",
        download_gb: Some(21.7),
        extra_download_gb: Some(0.9),
        memory: MemoryCriterion::Ram(21.7),
        nvidia_only: false,
        note_code: "strata.note.ornithQ4KM",
        source: Cite::new("cite.strataModel.ornithQ4"),
    },
    StrataModelRow {
        family: "ornith",
        model: "Q5_K_M",
        label: "Ornith-1.5-35B-A3B Q5_K_M",
        provider: "Ornith AI; GGUF con la capa MTP",
        download_gb: Some(25.3),
        extra_download_gb: Some(0.9),
        memory: MemoryCriterion::Ram(25.3),
        nvidia_only: false,
        note_code: "strata.note.ornithQ5KM",
        source: Cite::new("cite.strataModel.ornithQ5"),
    },
    StrataModelRow {
        family: "ornith",
        model: "Q6_K",
        label: "Ornith-1.5-35B-A3B Q6_K",
        provider: "Ornith AI; GGUF con la capa MTP",
        download_gb: Some(29.2),
        extra_download_gb: Some(0.9),
        memory: MemoryCriterion::Ram(29.2),
        nvidia_only: false,
        note_code: "strata.note.ornithQ6K",
        source: Cite::new("cite.strataModel.ornithQ6"),
    },
    StrataModelRow {
        family: "ornith",
        model: "Q8_0",
        label: "Ornith-1.5-35B-A3B Q8_0",
        provider: "Ornith AI; GGUF con la capa MTP",
        download_gb: Some(37.8),
        extra_download_gb: Some(0.9),
        memory: MemoryCriterion::Ram(37.8),
        nvidia_only: false,
        note_code: "strata.note.ornithQ80",
        source: Cite::new("cite.strataModel.ornithQ8"),
    },
    // ── hy4-flash (Tencent Hy4-Flash, motor propio de Strata) ────────────
    StrataModelRow {
        family: "hy4-flash",
        model: "SQ-64",
        label: "Tencent Hy4-Flash SQ-64",
        provider: "Strata (cuantización propia de Tencent, `.strata`)",
        download_gb: Some(62.0),
        extra_download_gb: Some(67.6),
        memory: MemoryCriterion::RamGpu(64.0, 8.0),
        nvidia_only: false,
        note_code: "strata.note.hy4FlashSQ64",
        source: Cite::new("cite.strataModel.hy4Sq64"),
    },
    StrataModelRow {
        family: "hy4-flash",
        model: "SQ-96",
        label: "Tencent Hy4-Flash SQ-96",
        provider: "Strata (cuantización propia de Tencent, `.strata`)",
        download_gb: Some(89.6),
        extra_download_gb: Some(67.6),
        memory: MemoryCriterion::RamOrUnified(96.0, 128.0),
        nvidia_only: false,
        note_code: "strata.note.hy4FlashSQ96",
        source: Cite::new("cite.strataModel.hy4Sq96"),
    },
    StrataModelRow {
        family: "hy4-flash",
        model: "SQ-128",
        label: "Tencent Hy4-Flash SQ-128",
        provider: "Strata (cuantización propia de Tencent, `.strata`)",
        download_gb: Some(113.7),
        extra_download_gb: Some(67.6),
        memory: MemoryCriterion::RamOrUnified(128.0, 128.0),
        nvidia_only: false,
        note_code: "strata.note.hy4FlashSQ128",
        source: Cite::new("cite.strataModel.hy4Sq128"),
    },
    // ── inkling-2-mini (Thinking Machines, motor propio de Strata) ───────
    StrataModelRow {
        family: "inkling-2-mini",
        model: "SQ-20",
        label: "Inkling-2-Mini SQ-20",
        provider: "Thinking Machines; packs `.strata` de Strata",
        download_gb: Some(19.4),
        extra_download_gb: Some(1.19),
        memory: MemoryCriterion::GpuOrUnified(24.0, Some(32.0)),
        nvidia_only: false,
        note_code: "strata.note.inkling2MiniSQ20",
        source: Cite::new("cite.strataModel.inklingSq20"),
    },
    StrataModelRow {
        family: "inkling-2-mini",
        model: "SQ-15",
        label: "Inkling-2-Mini SQ-15",
        provider: "Thinking Machines; packs `.strata` de Strata",
        download_gb: Some(14.3),
        extra_download_gb: Some(1.19),
        memory: MemoryCriterion::GpuOrUnified(16.0, Some(24.0)),
        nvidia_only: false,
        note_code: "strata.note.inkling2MiniSQ15",
        source: Cite::new("cite.strataModel.inklingSq15"),
    },
    StrataModelRow {
        family: "inkling-2-mini",
        model: "SQ-10",
        label: "Inkling-2-Mini SQ-10",
        provider: "Thinking Machines; packs `.strata` de Strata",
        download_gb: Some(10.5),
        extra_download_gb: Some(1.19),
        memory: MemoryCriterion::GpuOrUnified(12.0, Some(16.0)),
        nvidia_only: false,
        note_code: "strata.note.inkling2MiniSQ10",
        source: Cite::new("cite.strataModel.inklingSq10"),
    },
    StrataModelRow {
        family: "inkling-2-mini",
        model: "GSQ-RCO-IQ3_S",
        label: "Inkling-2-Mini GSQ-RCO-IQ3_S",
        provider: "ISTA-DASLab (GGUF GSQ-RCO)",
        download_gb: Some(11.4),
        extra_download_gb: Some(1.19),
        memory: MemoryCriterion::GpuOrUnified(12.0, None),
        nvidia_only: false,
        note_code: "strata.note.inkling2MiniGSQRCOIQ3S",
        source: Cite::new("cite.strataModel.inklingGsq"),
    },
    StrataModelRow {
        family: "inkling-2-mini",
        model: "UD-Q4_K_XL",
        label: "Inkling-2-Mini UD-Q4_K_XL",
        provider: "Unsloth (GGUF Dynamic)",
        download_gb: Some(17.6),
        extra_download_gb: Some(1.19),
        memory: MemoryCriterion::GpuOrUnified(16.0, None),
        nvidia_only: false,
        note_code: "strata.note.inkling2MiniUDQ4KXL",
        source: Cite::new("cite.strataModel.inklingUnsloth"),
    },
];

// ---------------------------------------------------------------------------
// Evaluación PURA de encaje (sin disco, sin red, sin procesos)
// ---------------------------------------------------------------------------

/// Veredicto de encaje de una fila frente a los hechos del equipo, con el
/// detalle legible de por qué.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataModelFitDto {
    /// Veredicto de ENCAJE (criterio de memoria documentado + restricción
    /// NVIDIA si la fila la tiene).
    pub fit: FitVerdict,
    /// Por qué de la memoria (cifra documentada vs hechos del equipo).
    pub fit_detail: UiText,
    /// No cabe entero en la tarjeta, pero si ya está en el equipo se puede usar
    /// con el resto en la RAM ([`shared_fit`]). `None` = cabe, o ni así.
    pub shared: Option<UiText>,
    /// Veredicto del ESPACIO para la descarga documentada (oferta de
    /// descarga): `fits` = hay espacio documentado; `doesNotFit` = el
    /// espacio libre documentado no alcanza; `unverified` = sin cifra de
    /// descarga o sin espacio libre determinable (se declara, nunca se
    /// bloquea por ausencia —misma política que T1.5A/T1.5B).
    pub space: FitVerdict,
    /// Por qué del espacio.
    pub space_detail: UiText,
    /// Descarga TOTAL documentada (GB decimales; `None` = sin cifras).
    pub download_total_gb: Option<f64>,
}

/// Evalúa el ENCAJE de memoria de una fila (puro). Toda cifra proviene del
/// criterio documentado de la fila; todo hecho `None` produce `Unverified`
/// (nunca rechazo por ausencia).
pub fn evaluate_memory(row: &StrataModelRow, facts: &FitFacts) -> (FitVerdict, UiText) {
    // Restricción NVIDIA documentada («run on NVIDIA cards only»).
    if row.nvidia_only {
        if !facts.nvidia_gpus {
            if facts.nvidia_detection_conclusive {
                return (
                    FitVerdict::DoesNotFit,
                    UiText::new("strata.fit.nvidiaMissing"),
                );
            }
            return (
                FitVerdict::Unverified,
                UiText::new("strata.fit.nvidiaUnverified"),
            );
        }
    }
    let gb = |bytes: Option<u64>| bytes.map(|b| b as f64 / GB);
    match row.memory {
        MemoryCriterion::RamPlusVram(needed) => {
            let (Some(ram), Some(vram)) = (gb(facts.ram_total_bytes), gb(facts.vram_total_bytes))
            else {
                return (
                    FitVerdict::Unverified,
                    UiText::new("strata.fit.ramVramUnknown").num("neededGb", needed),
                );
            };
            let total = ram + vram;
            let reserve = Reserve::of(facts.system_ram_bytes);
            let (verdict, code) = if total >= needed + reserve.gb() {
                (FitVerdict::Fits, "strata.fit.ramVramFits")
            } else {
                (FitVerdict::DoesNotFit, "strata.fit.ramVramLacks")
            };
            (
                verdict,
                UiText::new(code)
                    .num("neededGb", needed)
                    .ui("reserve", reserve.text())
                    .num("totalGb", total),
            )
        }
        MemoryCriterion::Ram(needed) => {
            let Some(ram) = gb(facts.ram_total_bytes) else {
                return (
                    FitVerdict::Unverified,
                    UiText::new("strata.fit.ramUnknown").num("neededGb", needed),
                );
            };
            let (verdict, code) = if ram >= needed {
                (FitVerdict::Fits, "strata.fit.ramFits")
            } else {
                (FitVerdict::DoesNotFit, "strata.fit.ramLacks")
            };
            (
                verdict,
                UiText::new(code).num("neededGb", needed).num("ramGb", ram),
            )
        }
        MemoryCriterion::RamExperts(experts) => {
            let rule = |code| {
                UiText::new(code)
                    .num("expertsGb", experts)
                    .num("headroomGb", EXPERTS_HEADROOM_GB)
            };
            let Some(ram) = gb(facts.ram_total_bytes) else {
                return (FitVerdict::Unverified, rule("strata.fit.expertsUnknown"));
            };
            let needed = experts + EXPERTS_HEADROOM_GB;
            let (verdict, code) = if ram >= needed {
                (FitVerdict::Fits, "strata.fit.expertsFits")
            } else {
                (FitVerdict::DoesNotFit, "strata.fit.expertsLacks")
            };
            (
                verdict,
                rule(code).num("neededGb", needed).num("ramGb", ram),
            )
        }
        MemoryCriterion::RamGpu(ram_needed, gpu_needed) => {
            let requirement = |code| {
                UiText::new(code)
                    .num("ramNeededGb", ram_needed)
                    .num("gpuNeededGb", gpu_needed)
            };
            let (Some(ram), Some(vram)) = (gb(facts.ram_total_bytes), gb(facts.vram_total_bytes))
            else {
                return (
                    FitVerdict::Unverified,
                    requirement("strata.fit.ramGpuUnknown"),
                );
            };
            let (verdict, code) = if ram >= ram_needed && vram >= gpu_needed {
                (FitVerdict::Fits, "strata.fit.ramGpuFits")
            } else {
                (FitVerdict::DoesNotFit, "strata.fit.ramGpuLacks")
            };
            (
                verdict,
                requirement(code).num("ramGb", ram).num("vramGb", vram),
            )
        }
        MemoryCriterion::RamOrUnified(ram_needed, unified_needed) => {
            let requirement = |code| {
                UiText::new(code)
                    .num("ramNeededGb", ram_needed)
                    .num("unifiedNeededGb", unified_needed)
            };
            let ram = gb(facts.ram_total_bytes);
            // La alternativa unificada solo aplica a equipos CON pool
            // unificado (en Windows no existe: hecho de máquina).
            let unified = if facts.unified_available {
                gb(facts.unified_total_bytes)
            } else {
                None
            };
            let unified_applicable = facts.unified_available;
            if let Some(ram) = ram.filter(|r| *r >= ram_needed) {
                return (
                    FitVerdict::Fits,
                    requirement("strata.fit.ramOrUnifiedRamFits").num("ramGb", ram),
                );
            }
            if let Some(unified) = unified.filter(|u| *u >= unified_needed) {
                return (
                    FitVerdict::Fits,
                    requirement("strata.fit.ramOrUnifiedFits").num("unifiedGb", unified),
                );
            }
            if let Some(ram) = ram.filter(|_| !unified_applicable || unified.is_some()) {
                return (
                    FitVerdict::DoesNotFit,
                    requirement(if unified_applicable {
                        "strata.fit.ramOrUnifiedLacks"
                    } else {
                        "strata.fit.ramOrUnifiedLacksNoUnified"
                    })
                    .num("ramGb", ram),
                );
            }
            (
                FitVerdict::Unverified,
                requirement("strata.fit.ramOrUnifiedUnknown"),
            )
        }
        MemoryCriterion::GpuOrUnified(gpu_needed, unified_needed) => {
            // «X GB de GPU» u «X GB de GPU o Y GB de memoria unificada».
            let requirement = |code| {
                UiText::new(code).ui(
                    "requirement",
                    match unified_needed {
                        Some(unified) => UiText::new("strata.requirement.gpuOrUnified")
                            .num("gpuGb", gpu_needed)
                            .num("unifiedGb", unified),
                        None => UiText::new("strata.requirement.gpu").num("gpuGb", gpu_needed),
                    },
                )
            };
            let vram = gb(facts.vram_total_bytes);
            let unified = if facts.unified_available {
                gb(facts.unified_total_bytes)
            } else {
                None
            };
            if let Some(vram) = vram.filter(|v| *v >= gpu_needed) {
                return (
                    FitVerdict::Fits,
                    requirement("strata.fit.gpuFits").num("vramGb", vram),
                );
            }
            if let (Some(u), Some(also)) = (unified, unified_needed) {
                if u >= also {
                    return (
                        FitVerdict::Fits,
                        requirement("strata.fit.gpuUnifiedFits").num("unifiedGb", u),
                    );
                }
            }
            // Sin VRAM suficiente: ¿la alternativa unificada aplica y es
            // conocida? En Windows (sin pool unificado) la alternativa no
            // aplica: veredicto definitivo con la VRAM conocida.
            if let Some(vram) = vram.filter(|_| {
                unified_needed.is_none() || !facts.unified_available || unified.is_some()
            }) {
                return (
                    FitVerdict::DoesNotFit,
                    requirement(if facts.unified_available {
                        "strata.fit.gpuLacks"
                    } else {
                        "strata.fit.gpuLacksNoUnified"
                    })
                    .num("vramGb", vram),
                );
            }
            (FitVerdict::Unverified, requirement("strata.fit.gpuUnknown"))
        }
    }
}

/// Evalúa el ESPACIO para la descarga documentada de una fila (puro): el
/// tamaño de descarga TOTAL documentado, más la copia que escribe el
/// instalador en equipos con poca RAM, frente al espacio libre del volumen
/// de la carpeta de datos destino. Sin cifra de descarga o sin espacio
/// libre determinable → `unverified` (se declara; nunca se bloquea por
/// ausencia —misma política que la preparación de T1.5B).
pub fn evaluate_space(row: &StrataModelRow, facts: &FitFacts) -> (FitVerdict, UiText) {
    let Some(total_gb) = row.download_total_gb() else {
        return (
            FitVerdict::Unverified,
            UiText::new("strata.space.undocumented"),
        );
    };
    let Some(free_bytes) = facts.disk_free_bytes else {
        return (
            FitVerdict::Unverified,
            UiText::new("strata.space.unknown").num("totalGb", total_gb),
        );
    };
    let free_gb = free_bytes as f64 / GB;
    let copy_gb = row.low_ram_copy_gb(facts.ram_total_bytes);
    let fits = free_gb >= total_gb + copy_gb.unwrap_or(0.0);
    let (verdict, code) = match (fits, copy_gb.is_some()) {
        (true, false) => (FitVerdict::Fits, "strata.space.fits"),
        (true, true) => (FitVerdict::Fits, "strata.space.fitsWithCopy"),
        (false, false) => (FitVerdict::DoesNotFit, "strata.space.lacks"),
        (false, true) => (FitVerdict::DoesNotFit, "strata.space.lacksWithCopy"),
    };
    let detail = UiText::new(code)
        .num("totalGb", total_gb)
        .num("freeGb", free_gb);
    (
        verdict,
        match copy_gb {
            Some(copy) => detail.num("copyGb", copy),
            None => detail,
        },
    )
}

/// Evalúa una fila completa (memoria + espacio + descarga total) frente a
/// los hechos del equipo (puro: sin disco, sin red, sin procesos).
pub fn evaluate_fit(row: &StrataModelRow, facts: &FitFacts) -> StrataModelFitDto {
    let (fit, fit_detail) = evaluate_memory(row, facts);
    let (space, space_detail) = evaluate_space(row, facts);
    StrataModelFitDto {
        fit,
        shared: (fit == FitVerdict::DoesNotFit)
            .then(|| shared_fit(row, facts))
            .flatten(),
        fit_detail,
        space,
        space_detail,
        download_total_gb: row.download_total_gb(),
    }
}

// ---------------------------------------------------------------------------
// Descubrimiento de SOLO LECTURA de modelos ya presentes
// (strata_control/discovery.py, release v0.2.29, lectura del 2026-12-12)
// ---------------------------------------------------------------------------

/// ¿Va con una tarjeta menor de la que pide entero, con el resto en la RAM? La
/// misma cuenta que `RamPlusVram`. Solo para lo que ya está en el equipo: Strata
/// lo reparte, pero no dice a qué velocidad, y no se propone bajar un modelo así.
pub fn shared_fit(row: &StrataModelRow, facts: &FitFacts) -> Option<UiText> {
    let MemoryCriterion::GpuOrUnified(needed, _) = row.memory else {
        return None;
    };
    let vram = facts.vram_total_bytes? as f64 / GB;
    let ram = facts.ram_total_bytes? as f64 / GB;
    let reserve = Reserve::of(facts.system_ram_bytes).gb();
    (vram >= hybrid_card_gb(row)? && ram + vram >= row.download_gb? + reserve).then(|| {
        UiText::new("strata.fit.gpuShared")
            .num("neededGb", needed)
            .num("vramGb", vram)
            .num("ramGb", ram)
    })
}

/// Tabla de variables de entorno del escaneo: en producción, el entorno real
/// (`std::env::vars()`); en las pruebas, una tabla FICTICIA sobre árboles
/// temporales (el escaneo NUNCA lee el equipo real en pruebas).
pub type EnvTable = BTreeMap<String, String>;

/// Versión de esquema del informe de escaneo.
pub const SCAN_SCHEMA_VERSION: u32 = 1;

/// Tope de lectura de UNA run config (son archivos pequeños; más allá hay
/// daño o un ataque: se declara y no se lista).
pub const MAX_CONFIG_BYTES: u64 = 256 * 1024;

/// Run configs listadas POR LUGAR (más allá: aviso de truncamiento declarado;
/// el conteo del lugar sigue siendo el real).
pub const MAX_CONFIGS_LISTED_PER_PLACE: usize = 64;

/// Tope total de run configs listadas (acotación de la lectura; más allá:
/// aviso declarado).
pub const MAX_CONFIGS_LISTED_TOTAL: usize = 256;

/// Lugar de run configs (`strata-<tag>.json`) en el orden documentado de
/// `discovery.places`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataConfigPlaceDto {
    pub path: String,
    /// Fuente del lugar (discovery.py: `explicit`, `datadir`, `remembered`,
    /// `app`; `default` = el lugar por defecto cuando no hay ninguno con run
    /// configs —«where a new model is installed», el de la app compartida).
    pub source: String,
    /// Run configs encontradas en el lugar (conteo real).
    pub config_count: usize,
}

/// Run config ya presente (SOLO LECTURA; lo ilegible se declara en
/// `warnings` y NO se lista).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataRunConfigDto {
    /// `<tag>` del archivo `strata-<tag>.json`.
    pub tag: String,
    pub path: String,
    /// Fuente del lugar donde se encontró.
    pub place_source: String,
    /// `model_name` del JSON (None = sin esa clave o JSON ilegible).
    pub model_name: Option<String>,
    /// `arch` del JSON (None = sin esa clave).
    pub arch: Option<String>,
    /// `port` del JSON (None = sin esa clave o valor fuera de rango).
    pub port: Option<u16>,
    /// `gpu` del JSON (CORRECCIÓN 2 T1.7B): las tarjetas que la run config
    /// usa (numeración nvidia-smi). Se acepta la lista de números (la forma
    /// que escribe el setup) o un número suelto; cualquier otra forma o su
    /// ausencia → `None` (no legible, declarado: nunca se adivina).
    pub gpu: Option<Vec<u32>>,
}

/// Carpeta de datos destino (resuelta como la resuelve Strata:
/// `discovery.data_dir`, SIN la sincronización que escribe ajustes —el
/// escaneo es de solo lectura—).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataDataFolderDto {
    pub path: String,
    /// Fuente (discovery.py: `settings`, `app`, `documents`, `default`).
    pub source: String,
}

/// Informe de `strata_models_scan` (DTO público).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataModelsScanReportDto {
    pub schema_version: u32,
    /// Lugares con run configs, en el orden documentado de discovery.py.
    pub places: Vec<StrataConfigPlaceDto>,
    /// Run configs listadas (tope declarado; lo ilegible se declara).
    pub run_configs: Vec<StrataRunConfigDto>,
    /// Lugar principal (el primero con run configs; si no hay ninguno, el
    /// lugar por defecto donde se instala un modelo nuevo).
    pub main_install: StrataConfigPlaceDto,
    /// Carpeta de datos destino (resuelta como Strata la resuelve).
    pub data_folder: StrataDataFolderDto,
    /// Avisos parciales DECLARADOS (lecturas fallidas, truncamientos,
    /// limitaciones). Nunca derrumban el informe.
    pub warnings: Vec<UiText>,
    pub scanned_at_ms: u64,
}

// ---------------------------------------------------------------------------
// Auxiliares del escaneo (réplica de solo lectura de discovery.py)
// ---------------------------------------------------------------------------

/// Valor de entorno no vacío (recortado).
fn env_str<'a>(env: &'a EnvTable, key: &str) -> Option<&'a str> {
    env.get(key).map(|s| s.trim()).filter(|s| !s.is_empty())
}

/// ¿Es un nombre de run config? (discovery.py `_is_config`: empieza por
/// `strata-`, acaba en `.json`, NO acaba en `.shared-settings.json` y es más
/// largo que `strata-.json` —el `<tag>` no puede ir vacío).
fn is_config_name(name: &str) -> bool {
    name.starts_with("strata-")
        && name.ends_with(".json")
        && !name.ends_with(".shared-settings.json")
        && name.len() > "strata-.json".len()
}

/// Archivos de run config de un directorio, ordenados (discovery.py
/// `config_files`; los errores de lectura producen una lista vacía).
fn config_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_config_name(name) && path.is_file() {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// ¿La ruta cae dentro de la papelera de reciclaje? (discovery.py `in_trash`
/// #3410: una carpeta de Strata borrada con el gestor de archivos sigue
/// siendo una carpeta allí, y quedó recordada como instalación).
fn in_trash(path: &Path) -> bool {
    let parts: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    for (i, part) in parts.iter().enumerate() {
        if part == ".trash"
            || part == "$recycle.bin"
            || part == "recycler"
            || part == "$recycle.bin.old"
            || part.starts_with(".trash-")
        {
            return true;
        }
        if part == "trash"
            && parts
                .get(i + 1)
                .is_some_and(|next| next == "files" || next == "info" || next == "expunged")
        {
            return true;
        }
    }
    false
}

/// Clave de deduplicación de rutas (discovery.py: `os.path.normcase` tras
/// `resolve`; en Windows, minúsculas + ruta canónica si existe).
fn place_key(path: &Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    canonical.to_string_lossy().to_lowercase()
}

/// Expansion conservadora de `~` (discovery.py `expanduser`): el hogar del
/// usuario tal cual lo declara el entorno (USERPROFILE en Windows).
fn expand_user(raw: &str, env: &EnvTable) -> PathBuf {
    if let Some(rest) = raw.strip_prefix('~') {
        if let Some(home) = env_str(env, "USERPROFILE").or_else(|| env_str(env, "HOME")) {
            return Path::new(home).join(rest.trim_start_matches(['/', '\\']));
        }
    }
    Path::new(raw).to_path_buf()
}

/// JSON limitado de un archivo de ajustes (discovery.py `_read_json`: tope
/// 1 MiB, UTF-8 con BOM opcional, solo objetos; cualquier fallo = sin dato).
fn read_settings_json(path: &Path) -> Option<serde_json::Value> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    (&mut file)
        .take(1024 * 1024 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > 1024 * 1024 {
        return None;
    }
    // utf-8-sig: un BOM inicial no invalida el JSON.
    let text =
        std::str::from_utf8(buf.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&buf)).ok()?;
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value.is_object().then_some(value)
}

/// Carpetas recordadas en `installs` de un JSON de ajustes (discovery.py
/// `_installs_in`: máximo 20, cadenas absolutas, fuera de la papelera, sin
/// duplicados, en orden).
fn installs_in(settings: &serde_json::Value) -> Vec<PathBuf> {
    let Some(items) = settings.get("installs").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = Vec::new();
    for raw in items.iter().take(20) {
        let Some(text) = raw.as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let path = Path::new(text);
        if path.is_absolute() && !in_trash(path) && !found.contains(&path.to_path_buf()) {
            found.push(path.to_path_buf());
        }
    }
    found
}

/// Archivo de ajustes del propio Terminal de Strata (discovery.py
/// `own_settings_file`: el de la app desktop si fija `STRATA_SETTINGS_FILE`;
/// si no, `%APPDATA%\Strata\settings.json` en Windows).
fn own_settings_file(env: &EnvTable) -> PathBuf {
    if let Some(explicit) = env_str(env, "STRATA_SETTINGS_FILE") {
        return Path::new(explicit).to_path_buf();
    }
    match env_str(env, "APPDATA") {
        Some(appdata) => Path::new(appdata).join("Strata").join("settings.json"),
        None => env_str(env, "USERPROFILE")
            .map(|home| {
                Path::new(home)
                    .join("AppData")
                    .join("Roaming")
                    .join("Strata")
                    .join("settings.json")
            })
            .unwrap_or_else(|| PathBuf::from("Strata").join("settings.json")),
    }
}

/// Carpeta de componentes de Strata (discovery.py →
/// `engine_component.components_dir`: `STRATA_COMPONENTS_DIR` manda; en
/// Windows, `%LOCALAPPDATA%\Strata\components`).
fn components_dir(env: &EnvTable) -> Option<PathBuf> {
    if let Some(explicit) = env_str(env, "STRATA_COMPONENTS_DIR") {
        return Some(Path::new(explicit).to_path_buf());
    }
    let local = env_str(env, "LOCALAPPDATA")?;
    Some(Path::new(local).join("Strata").join("components"))
}

/// [`components_dir`] de este equipo.
pub(crate) fn components_folder() -> Option<PathBuf> {
    components_dir(&std::env::vars().collect())
}

/// Carpeta de instalación que la app de escritorio de Strata comparte con el
/// Terminal (discovery.py `app_install_dir`: junto a la de componentes,
/// `%LOCALAPPDATA%\Strata\install`).
fn app_install_dir(env: &EnvTable) -> Option<PathBuf> {
    let components = components_dir(env)?;
    let parent = components.parent()?;
    Some(parent.join("install"))
}

/// Archivo de ajustes de la app de escritorio de Strata (discovery.py
/// `app_settings_file`: junto a la de componentes).
fn app_settings_file(env: &EnvTable) -> Option<PathBuf> {
    let components = components_dir(env)?;
    let parent = components.parent()?;
    Some(parent.join("app-settings.json"))
}

/// ¿El equipo está en «modo app» de Strata (discovery.py `in_app_mode`:
/// `STRATA_SETTINGS_FILE` fijado)? En ese caso los lugares recordados de
/// ajustes ajenos NO se adoptan.
fn in_app_mode(env: &EnvTable) -> bool {
    env_str(env, "STRATA_SETTINGS_FILE").is_some()
}

/// Lugares de run configs CON run configs, en el orden documentado de
/// `discovery.places` (explícito manda y es el único; el lugar propio del
/// Terminal —«here»— NO aplica a esta app: sus descargas escriben en el
/// lugar principal del descubrimiento, declarado en la decisión 73).
fn places_with_configs(env: &EnvTable, warnings: &mut Vec<UiText>) -> Vec<StrataConfigPlaceDto> {
    // Explícito (STRATA_INSTALL_DIR): el único lugar que se mira.
    if let Some(raw) = env_str(env, "STRATA_INSTALL_DIR") {
        let path = expand_user(raw, env);
        let count = config_files(&path).len();
        return vec![StrataConfigPlaceDto {
            path: path.to_string_lossy().into_owned(),
            source: "explicit".to_string(),
            config_count: count,
        }];
    }
    // Deduplicación en el orden de discovery.py (normcase tras resolve) y
    // solo lugares CON run configs.
    let mut out: Vec<StrataConfigPlaceDto> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (path, source) in candidate_places(env) {
        let key = place_key(&path);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let configs = config_files(&path);
        if !configs.is_empty() {
            out.push(StrataConfigPlaceDto {
                path: path.to_string_lossy().into_owned(),
                source: source.to_string(),
                config_count: configs.len(),
            });
        }
    }
    if out.is_empty() && app_install_dir(env).is_none() {
        warnings.push(UiText::new("strata.scan.noLocalAppData"));
    }
    out
}

/// Carpetas donde Strata guarda sus run configs (tengan o no alguna): es
/// donde escriben las descargas de ForJalAI.
pub(crate) fn config_folders() -> Vec<PathBuf> {
    let env: EnvTable = std::env::vars().collect();
    match env_str(&env, "STRATA_INSTALL_DIR") {
        Some(raw) => vec![expand_user(raw, &env)],
        None => candidate_places(&env)
            .into_iter()
            .map(|(path, _)| path)
            .collect(),
    }
}

/// Lugares candidatos de run configs sin el explícito, en el orden
/// documentado.
fn candidate_places(env: &EnvTable) -> Vec<(PathBuf, &'static str)> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    // La carpeta propia del instalador (install.sh/install.ps1): una
    // instalación dentro de ella va primero (discovery.py `datadir`).
    if let Some(data_root) = env_str(env, "STRATA_DATA_DIR") {
        candidates.push((expand_user(data_root, env).join("install"), "datadir"));
    }
    // Recordadas: carpetas que instalaciones anteriores escribieron en los
    // ajustes del usuario (discovery.py `remembered`).
    if let Some(settings) = read_settings_json(&own_settings_file(env)) {
        for path in installs_in(&settings) {
            candidates.push((path, "remembered"));
        }
    }
    // La app: la carpeta de instalación compartida + las recordadas en sus
    // ajustes (solo fuera del modo app de Strata).
    if let Some(app_dir) = app_install_dir(env) {
        candidates.push((app_dir, "app"));
        if !in_app_mode(env) {
            if let Some(app_settings) = app_settings_file(env) {
                if let Some(settings) = read_settings_json(&app_settings) {
                    for path in installs_in(&settings) {
                        candidates.push((path, "app"));
                    }
                }
            }
        }
    }
    candidates
}

/// Carpetas Documents del usuario (discovery.py `documents_dirs`:
/// `STRATA_DOCUMENTS_DIR` + `%USERPROFILE%\Documents` + variantes OneDrive
/// en Windows; `XDG_DOCUMENTS_DIR` + `~/Documents` en otras plataformas).
fn documents_dirs(env: &EnvTable) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(explicit) = env_str(env, "STRATA_DOCUMENTS_DIR") {
        out.push(Path::new(explicit).to_path_buf());
    }
    if cfg!(windows) {
        let user = env_str(env, "USERPROFILE").map(Path::new);
        if let Some(user) = user {
            out.push(user.join("Documents"));
        }
        for key in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            if let Some(onedriver) = env_str(env, key) {
                out.push(Path::new(onedriver).join("Documents"));
            }
        }
    } else {
        if let Some(xdg) = env_str(env, "XDG_DOCUMENTS_DIR") {
            out.push(Path::new(xdg).to_path_buf());
        }
        if let Some(home) = env_str(env, "USERPROFILE").or_else(|| env_str(env, "HOME")) {
            out.push(Path::new(home).join("Documents"));
        }
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in out {
        if !found.contains(&dir) {
            found.push(dir);
        }
    }
    found
}

/// ¿La carpeta contiene modelos? (discovery.py `_holds_models`: algún
/// subdirectorio `Models`/`models`/`packs` no vacío).
fn holds_models(folder: &Path) -> bool {
    ["Models", "models", "packs"].iter().any(|sub| {
        let dir = folder.join(sub);
        dir.is_dir()
            && dir
                .read_dir()
                .is_ok_and(|mut entries| entries.next().is_some())
    })
}

/// Entrada de carpeta de datos de un archivo de ajustes (discovery.py
/// `_data_dir_entry`: la clave `data_dir` + su marca de tiempo `data_dir_at`,
/// o la marca del archivo mismo si no la tiene).
fn data_dir_entry(file: &Path) -> Option<(PathBuf, f64)> {
    let settings = read_settings_json(file)?;
    let folder = settings
        .get("data_dir")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())?;
    let at = settings
        .get("data_dir_at")
        .and_then(|v| v.as_f64())
        .filter(|at| *at > 0.0)
        .unwrap_or_else(|| {
            std::fs::metadata(file)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0)
        });
    Some((Path::new(folder).to_path_buf(), at))
}

/// Resuelve la carpeta de datos destino como la resuelve Strata
/// (discovery.py `data_dir` + `data_dir_choices`, SIN la sincronización que
/// ESCRIBE ajustes —el escaneo es de solo lectura—): el ajuste propio y el
/// de la app (el cambiado más reciente primero); el propio se adopta tal
/// cual, el de la app solo si existe; después un `Documents/Strata` que
/// contenga modelos; si no, el defecto junto a la instalación
/// (`<lugar principal>/../Strata-data`, el defecto en modo control de
/// `setup.py`: `home().parent / "Strata-data"`).
fn resolve_data_folder(env: &EnvTable, main_install: &Path) -> StrataDataFolderDto {
    let mut entries: Vec<(PathBuf, &'static str, f64)> = Vec::new();
    if let Some((path, at)) = data_dir_entry(&own_settings_file(env)) {
        entries.push((path, "settings", at));
    }
    if let Some(app_settings) = app_settings_file(env) {
        if let Some((path, at)) = data_dir_entry(&app_settings) {
            entries.push((path, "app", at));
        }
    }
    // El cambiado más reciente primero (estable: empates = orden de
    // inserción, propio antes que el de la app).
    entries.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    for (path, source, _) in &entries {
        match *source {
            "settings" => {
                return StrataDataFolderDto {
                    path: path.to_string_lossy().into_owned(),
                    source: "settings".to_string(),
                };
            }
            "app" => {
                if path.is_dir() {
                    return StrataDataFolderDto {
                        path: path.to_string_lossy().into_owned(),
                        source: "app".to_string(),
                    };
                }
            }
            _ => {}
        }
    }
    for documents in documents_dirs(env) {
        let candidate = documents.join("Strata");
        if holds_models(&candidate) {
            return StrataDataFolderDto {
                path: candidate.to_string_lossy().into_owned(),
                source: "documents".to_string(),
            };
        }
    }
    // Defecto junto a la instalación (modo control de setup.py).
    let default = main_install
        .parent()
        .map(|parent| parent.join("Strata-data"))
        .unwrap_or_else(|| PathBuf::from("Strata-data"));
    StrataDataFolderDto {
        path: default.to_string_lossy().into_owned(),
        source: "default".to_string(),
    }
}

/// Núcleo PURO del escaneo: recibe la tabla de entorno (producción: el
/// entorno real; pruebas: tabla ficticia sobre árboles temporales) y hace la
/// lectura de SOLO LECTURA de run configs y carpeta de datos. Nunca escribe
/// ni lanza procesos.
pub fn scan_with_env(env: &EnvTable) -> StrataModelsScanReportDto {
    let mut warnings: Vec<UiText> = Vec::new();
    let places = places_with_configs(env, &mut warnings);
    let mut run_configs: Vec<StrataRunConfigDto> = Vec::new();
    let mut listed_total = 0usize;
    for place in &places {
        let dir = Path::new(&place.path);
        let configs = config_files(dir);
        for path in configs.iter().take(MAX_CONFIGS_LISTED_PER_PLACE) {
            if listed_total >= MAX_CONFIGS_LISTED_TOTAL {
                warnings.push(UiText::new("strata.scan.truncated"));
                break;
            }
            listed_total += 1;
            let Some(tag) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| stem.strip_prefix("strata-"))
                .filter(|tag| !tag.is_empty())
                .map(str::to_string)
            else {
                continue;
            };
            let (model_name, arch, port, gpu) = match read_run_config(path) {
                Some(value) => (
                    value
                        .get("model_name")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                    value
                        .get("arch")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                    value
                        .get("port")
                        .and_then(|v| v.as_u64())
                        .and_then(|p| u16::try_from(p).ok())
                        .filter(|p| *p >= super::http::MIN_PORT),
                    parse_config_gpus(value.get("gpu")),
                ),
                None => {
                    // Ilegible: se DECLARA y NO se lista (nunca se afirma un
                    // dato que no se pudo leer).
                    warnings.push(
                        UiText::new("strata.scan.unreadable").text("path", path.to_string_lossy()),
                    );
                    continue;
                }
            };
            run_configs.push(StrataRunConfigDto {
                tag,
                path: path.to_string_lossy().into_owned(),
                place_source: place.source.clone(),
                model_name,
                arch,
                port,
                gpu,
            });
        }
    }
    // Lugar principal: el primero con run configs; si no hay ninguno, el
    // defecto (la app compartida: junto a la de componentes).
    let main_install = if let Some(first) = places.first() {
        first.clone()
    } else {
        let default =
            app_install_dir(env).unwrap_or_else(|| PathBuf::from("Strata-install-desconocida"));
        StrataConfigPlaceDto {
            path: default.to_string_lossy().into_owned(),
            source: "default".to_string(),
            config_count: 0,
        }
    };
    let data_folder = resolve_data_folder(env, Path::new(&main_install.path));
    StrataModelsScanReportDto {
        schema_version: SCAN_SCHEMA_VERSION,
        places,
        run_configs,
        main_install,
        data_folder,
        warnings,
        scanned_at_ms: now_ms(),
    }
}

/// Escaneo de solo lectura con el entorno REAL del proceso.
pub fn scan_models() -> StrataModelsScanReportDto {
    let env: EnvTable = std::env::vars().collect();
    scan_with_env(&env)
}

/// JSON limitado de UNA run config (tope [`MAX_CONFIG_BYTES`]; lo ilegible o
/// no-objeto se declara fuera y se omite de la lista).
pub(super) fn read_run_config(path: &Path) -> Option<serde_json::Value> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    (&mut file)
        .take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > MAX_CONFIG_BYTES {
        return None;
    }
    let text = std::str::from_utf8(&buf).ok()?;
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value.is_object().then_some(value)
}

/// Lo que un perfil necesita saber de una run config elegida a mano (T6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataConfigInfoDto {
    /// Selectores del catálogo documentado; si el modelo no está en él, los
    /// que declara el archivo (con los caracteres que admite un perfil).
    pub family: String,
    pub model: String,
    /// Nombre del catálogo (`None` = no está: ForJalAI no conoce sus
    /// requisitos).
    pub label: Option<String>,
    /// Contexto con el que arranca Strata: lo fija este archivo.
    pub context_tokens: u32,
    /// Puerto del archivo, si vale (solo una propuesta: manda el del perfil).
    pub port: Option<u16>,
}

/// Por qué un archivo no sirve como run config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrataConfigProblem {
    /// No se puede leer o no es un objeto JSON.
    Unreadable,
    /// No declara `--max-context`: no es una run config de `strata install`.
    NoContext,
}

/// Lee una run config sin ejecutar nada.
pub fn read_config_info(path: &Path) -> Result<StrataConfigInfoDto, StrataConfigProblem> {
    let value = read_run_config(path).ok_or(StrataConfigProblem::Unreadable)?;
    let text = |key: &str| {
        value
            .get(key)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let context_tokens = config_context(value.get("args")).ok_or(StrataConfigProblem::NoContext)?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let config = StrataRunConfigDto {
        tag: stem.strip_prefix("strata-").unwrap_or(stem).to_string(),
        path: path.to_string_lossy().into_owned(),
        place_source: String::new(),
        model_name: text("model_name"),
        arch: text("arch"),
        port: value
            .get("port")
            .and_then(|v| v.as_u64())
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port >= super::http::MIN_PORT),
        gpu: None,
    };
    let mut rows = CATALOG
        .iter()
        .filter(|row| find_run_config_for_row(std::slice::from_ref(&config), row).is_some());
    // Con dos filas posibles no se adivina: como si no estuviera.
    let row = rows.next().filter(|_| rows.next().is_none());
    let (family, model) = match row {
        Some(row) => (row.family.to_string(), row.model.to_string()),
        None => (
            as_selector(config.arch.as_deref().unwrap_or_default()),
            as_selector(config.model_name.as_deref().unwrap_or(&config.tag)),
        ),
    };
    Ok(StrataConfigInfoDto {
        family,
        model,
        label: row.map(|row| row.label.to_string()),
        context_tokens,
        port: config.port,
    })
}

/// Valor de `--max-context` en los argumentos de una run config.
fn config_context(args: Option<&serde_json::Value>) -> Option<u32> {
    let args = args?.as_array()?;
    let at = args
        .iter()
        .position(|arg| arg.as_str() == Some("--max-context"))?;
    args.get(at + 1)?.as_str()?.parse().ok()
}

/// Texto libre → selector admitido por un perfil
/// ([`super::strata_service::validate_profile`]).
fn as_selector(text: &str) -> String {
    let selector: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .take(super::strata_service::MAX_SELECTOR_LEN)
        .collect();
    if selector.is_empty() {
        "unknown".to_string()
    } else {
        selector
    }
}

/// Lee el campo `gpu` de una run config (CORRECCIÓN 2 T1.7B): la forma que
/// escribe el setup es una LISTA de números nvidia-smi (`"gpu": [0, 1]`);
/// también se acepta un número suelto. Cualquier otra forma (cadenas,
/// negativos, mezcla, ausente) → `None`: no legible, declarado, nunca se
/// adivina.
fn parse_config_gpus(value: Option<&serde_json::Value>) -> Option<Vec<u32>> {
    let value = value?;
    if let Some(number) = value.as_u64() {
        return u32::try_from(number).ok().map(|index| vec![index]);
    }
    let array = value.as_array()?;
    array
        .iter()
        .map(|item| item.as_u64().and_then(|number| u32::try_from(number).ok()))
        .collect()
}

/// Normalización determinista para comparar nombres de modelo (espejo EXACTO
/// de la del frontend `strataGuided.ts::normalizeModelName`: recorte,
/// minúsculas y plegado de secuencias de espacio/guión en un guión).
fn normalize_model_name(value: &str) -> String {
    let trimmed = value.trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut in_separator = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() || ch == '-' {
            if !in_separator {
                out.push('-');
            }
            in_separator = true;
            continue;
        }
        in_separator = false;
        out.extend(ch.to_lowercase());
    }
    out
}

/// Busca (PURO, coincidencia EXACTA determinista) la run config listada que
/// corresponde a una fila del catálogo documentado: el `model_name` o el
/// `<tag>` de la config se comparan TAL CUAL (normalización de
/// [`normalize_model_name`], espejo del frontend) con el selector y la
/// etiqueta de la fila. Coincidencia única → la config; cero coincidencias o
/// empate (varias filas/configs) → `None` (no se adivina; se DECLARA).
pub fn find_run_config_for_row<'a>(
    run_configs: &'a [StrataRunConfigDto],
    row: &StrataModelRow,
) -> Option<&'a StrataRunConfigDto> {
    let targets = [
        normalize_model_name(row.model),
        normalize_model_name(row.label),
    ];
    let matches: Vec<&StrataRunConfigDto> = run_configs
        .iter()
        .filter(|config| {
            let mut candidates: Vec<String> = Vec::new();
            if let Some(model_name) = config.model_name.as_deref() {
                candidates.push(normalize_model_name(model_name));
            }
            candidates.push(normalize_model_name(&config.tag));
            candidates
                .iter()
                .any(|candidate| targets.contains(candidate))
        })
        .collect();
    if matches.len() == 1 {
        Some(matches[0])
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// DTO público del catálogo + comandos IPC (solo lectura)
// ---------------------------------------------------------------------------

/// Fila del catálogo serializada (camelCase, contrato público).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataCatalogRowDto {
    pub family: String,
    pub model: String,
    pub label: String,
    pub provider: String,
    /// Descarga del archivo del modelo (GB decimales; `None` = sin cifra).
    pub download_gb: Option<f64>,
    /// Archivos adicionales documentados con el modelo (GB decimales).
    pub extra_download_gb: Option<f64>,
    /// Descarga TOTAL documentada (GB decimales; `None` = sin cifras).
    pub download_total_gb: Option<f64>,
    /// Criterio de encaje de memoria (nombre estable del criterio + cifras
    /// documentadas; la UI lo describe, nunca lo recalcula).
    pub memory_criterion: String,
    pub nvidia_only: bool,
    pub note: UiText,
    pub source: UiText,
    /// Encaje frente a los hechos del equipo (puro).
    pub fit: StrataModelFitDto,
    /// Plan de tarjetas para este modelo en este equipo (CORRECCIÓN 2
    /// T1.7B, puro): UNA tarjeta principal cuando el requisito documentado
    /// cabe en ella; varias, si no.
    pub card_plan: StrataCardPlanDto,
}

/// Describe el criterio de encaje de una fila como texto estable (nombre +
/// cifras documentadas). La UI lo muestra; NUNCA recalcula el encaje.
fn describe_criterion(criterion: &MemoryCriterion) -> String {
    match criterion {
        MemoryCriterion::RamPlusVram(gb) => format!("ram-plus-vram:{gb}"),
        MemoryCriterion::Ram(gb) => format!("ram:{gb}"),
        MemoryCriterion::RamExperts(gb) => format!("ram-experts:{gb}"),
        MemoryCriterion::RamGpu(ram, gpu) => format!("ram-gpu:{ram}+{gpu}"),
        MemoryCriterion::RamOrUnified(ram, unified) => format!("ram-or-unified:{ram}|{unified}"),
        MemoryCriterion::GpuOrUnified(gpu, unified) => format!(
            "gpu-or-unified:{gpu}|{}",
            unified.map_or("none".to_string(), |u| u.to_string())
        ),
    }
}

/// Versión de esquema del informe del catálogo.
pub const CATALOG_SCHEMA_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Plan de tarjetas (CORRECCIÓN 2 T1.7B): UNA tarjeta cuando el requisito
// documentado del modelo cabe en ella; varias, si no. PURO (cifra
// documentada + tarjetas detectadas): ninguna cifra se inventa.
// ---------------------------------------------------------------------------

/// Requisito de GPU DOCUMENTADO por fila (GB decimales); `None` = la fuente
/// no documenta una cifra de GPU por tarjeta (los criterios de RAM/RAM+VRAM
/// no la expresan: la app NO improvvisa cifras).
pub fn documented_gpu_requirement_gb(row: &StrataModelRow) -> Option<f64> {
    match row.memory {
        // «X GB de GPU o Y GB de memoria unificada» (inkling-2-mini).
        MemoryCriterion::GpuOrUnified(gpu, _) => Some(gpu),
        // «X GB de RAM + Y+ GB de GPU» (hy4-flash SQ-64).
        MemoryCriterion::RamGpu(_, gpu) => Some(gpu),
        _ => None,
    }
}

/// Una tarjeta detectada en este equipo para el plan (subconjunto de
/// [`super::system_facts::GpuFacts`] acotado a los hechos que el plan
/// consume: índice nvidia-smi, nombre comercial y VRAM total dedicada).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrataCardFact {
    /// Índice nvidia-smi (la numeración que usa `--gpu` del setup de Strata).
    pub index: u32,
    /// Nombre comercial (`None` = no legible en esta detección).
    pub name: Option<String>,
    /// VRAM total dedicada en bytes (`None` = no legible).
    pub vram_total_bytes: Option<u64>,
    /// ¿Se le puede decir a Strata por su número (`--gpu`)? El de una AMD lo
    /// pone su controlador y puede no ser el orden en que las ve ForJalAI: sin
    /// número, Strata usa la que tenga código para ella («Automatic card»,
    /// docs/AMD_HIP.md).
    pub selectable: bool,
}

/// Las tarjetas que usaría Strata, con VRAM dedicada legible y en orden de
/// índice (las que el plan puede razonar; las demás no se afirman): las NVIDIA
/// y, si no hay, las AMD (T11).
pub fn card_facts(facts: &super::system_facts::SystemFacts) -> Vec<StrataCardFact> {
    use super::system_facts::GpuVendor;
    let of = |vendor: GpuVendor| -> Vec<StrataCardFact> {
        facts
            .gpus
            .iter()
            .filter(|gpu| {
                gpu.vendor == vendor
                    && gpu.memory_kind == super::system_facts::GpuMemoryKind::Vram
                    && gpu.memory_total_bytes.is_some()
            })
            .map(|gpu| StrataCardFact {
                index: gpu.index,
                name: gpu.name.clone(),
                vram_total_bytes: gpu.memory_total_bytes,
                selectable: vendor == GpuVendor::Nvidia,
            })
            .collect()
    };
    let nvidia = of(GpuVendor::Nvidia);
    if nvidia.is_empty() {
        of(GpuVendor::Amd)
    } else {
        nvidia
    }
}

/// El modo de tarjetas que la app propone para un modelo (código cerrado).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StrataCardMode {
    /// UNA tarjeta: la principal que recomienda Strata.
    Single,
    /// Varias tarjetas: la política documentada de Strata (reparto entre
    /// tarjetas / roles recomendados).
    Multiple,
}

/// El plan de tarjetas para un modelo documentado en ESTE equipo (PURO:
/// requisito documentado + tarjetas detectadas — CORRECCIÓN 2 T1.7B—).
/// (NO deriva `Eq`: lleva cifras decimales —`f64`— que solo son `PartialEq`.)
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataCardPlanDto {
    /// Modo propuesto.
    pub mode: StrataCardMode,
    /// Tarjeta principal (índice nvidia-smi; `None` en modo Multiple, y con las
    /// AMD: la elige Strata).
    pub gpu_index: Option<u32>,
    /// Nombre comercial de la tarjeta principal (`None` = no legible).
    pub gpu_name: Option<String>,
    /// VRAM total de la tarjeta principal (GB decimales; `None` = no
    /// legible).
    pub gpu_vram_gb: Option<f64>,
    /// Requisito de GPU documentado del modelo (GB decimales; `None` = la
    /// fuente no lo documenta: la app no improvisa cifras).
    pub requirement_gb: Option<f64>,
    /// Explicación legible de la propuesta (frase llana; el modo avanzado la
    /// muestra junto a la certeza).
    pub reason: UiText,
    /// Certeza de la propuesta (código cerrado): `machineFact` (la cifra de
    /// VRAM y el índice son hechos del equipo) o `documented` (la política
    /// de elección es la documentada de Strata).
    pub certainty: super::guided::Certainty,
}

/// VRAM de una tarjeta en GiB REDONDEOS (la unidad con la que Strata ordena
/// la memoria en `gpu_roles.pick_main`: `round(_mem(c))` sobre GiB).
fn vram_gib_rounded(card: &StrataCardFact) -> i64 {
    let bytes = card.vram_total_bytes.unwrap_or(0) as f64;
    (bytes / 1_073_741_824.0).round() as i64
}

/// La tarjeta principal según la política DOCUMENTADA de Strata
/// (`strata_control/gpu_roles.py::pick_main`, verificado de solo lectura en
/// el Control instalado 0.1.78 el 2026-12-12), aplicada a los hechos que la
/// app SÍ tiene (índice, nombre, VRAM; la velocidad de cada tarjeta no se
/// sondea):
/// - tarjetas IDÉNTICAS (mismo nombre y misma VRAM): la de número MÁS ALTO
///   es Main («identical cards: the HIGHEST number is Main, so the engine
///   order stays [0, 1]»);
/// - resto: la de MÁS memoria (GiB redondeos), empate → número más bajo
///   (el orden de `pick_main`: `(-round(mem), index)`).
fn pick_primary_card<'a>(cards: &[&'a StrataCardFact]) -> &'a StrataCardFact {
    let identical = cards.windows(2).all(|pair| {
        pair[0].name == pair[1].name && pair[0].vram_total_bytes == pair[1].vram_total_bytes
    });
    if identical {
        cards
            .iter()
            .max_by_key(|card| card.index)
            .copied()
            .unwrap_or_else(|| cards[0])
    } else {
        cards
            .iter()
            .min_by_key(|card| (std::cmp::Reverse(vram_gib_rounded(card)), card.index))
            .copied()
            .unwrap_or_else(|| cards[0])
    }
}

/// Describe una tarjeta para las frases llanas («RTX 5060 Ti, tarjeta 1»:
/// el número que muestran las pantallas de Strata es el índice + 1).
fn describe_card(card: &StrataCardFact) -> UiText {
    match card
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(name) => UiText::new("strata.card.named").text("name", name),
        None => UiText::new("strata.card.unnamed"),
    }
    .int("number", card.index + 1)
}

/// VRAM de una tarjeta en GB decimales (la misma unidad que el catálogo).
fn card_gb(card: &StrataCardFact) -> f64 {
    card.vram_total_bytes.unwrap_or(0) as f64 / GB
}

/// El plan de tarjetas PURO (CORRECCIÓN 2 T1.7B):
/// - sin tarjetas con VRAM legible: Multiple (la app no puede razonar; se
///   DECLARA y queda para el instalador de Strata);
/// - UNA tarjeta: esa (no existe alternativa; «1 tarjeta → esa»);
/// - varias, sin requisito de GPU documentado: Multiple (la app no afirma
///   que una tarjeta baste sin cifra documentada: fail-closed);
/// - varias, requisito > VRAM de la mayor tarjeta: Multiple (no cabe en una);
/// - varias, requisito ≤ VRAM de la mayor tarjeta: Single con la tarjeta
///   principal que recomienda Strata ([`pick_primary_card`]).
///
/// La tarjeta principal (`gpu_index`/`gpu_name`/`gpu_vram_gb`) se expone
/// SIEMPRE que haya tarjetas legibles (también en modo Multiple): es «la
/// principal que recomienda Strata», el dato que la anulación «una tarjeta»
/// del modo avanzado consume; el `mode` es lo que la app RECOMIENDA.
pub fn plan_cards(requirement_gb: Option<f64>, cards: &[StrataCardFact]) -> StrataCardPlanDto {
    let readable: Vec<&StrataCardFact> = cards
        .iter()
        .filter(|card| card.vram_total_bytes.is_some())
        .collect();
    if readable.is_empty() {
        return StrataCardPlanDto {
            mode: StrataCardMode::Multiple,
            gpu_index: None,
            gpu_name: None,
            gpu_vram_gb: None,
            requirement_gb,
            reason: UiText::new("strata.cards.none"),
            certainty: super::guided::Certainty::Documented,
        };
    }
    let primary = pick_primary_card(&readable);
    let primary_fields = |card: &StrataCardFact| {
        (
            card.selectable.then_some(card.index),
            card.name.clone(),
            card.vram_total_bytes.map(|bytes| bytes as f64 / GB),
        )
    };
    if readable.len() == 1 {
        let card = readable[0];
        let (gpu_index, gpu_name, gpu_vram_gb) = primary_fields(card);
        return StrataCardPlanDto {
            mode: StrataCardMode::Single,
            gpu_index,
            gpu_name,
            gpu_vram_gb,
            requirement_gb,
            reason: match requirement_gb {
                Some(req) => UiText::new("strata.cards.onlyOne").num("requirementGb", req),
                None => UiText::new("strata.cards.onlyOneNoRequirement"),
            }
            .ui("card", describe_card(card))
            .num("vramGb", card_gb(card)),
            certainty: super::guided::Certainty::MachineFact,
        };
    }
    let max_vram_bytes = readable
        .iter()
        .filter_map(|card| card.vram_total_bytes)
        .max()
        .unwrap_or(0);
    let max_vram_gb = max_vram_bytes as f64 / GB;
    let (gpu_index, gpu_name, gpu_vram_gb) = primary_fields(primary);
    match requirement_gb {
        None => StrataCardPlanDto {
            mode: StrataCardMode::Multiple,
            gpu_index,
            gpu_name,
            gpu_vram_gb,
            requirement_gb: None,
            reason: UiText::new("strata.cards.noRequirement"),
            certainty: super::guided::Certainty::Documented,
        },
        Some(req) if req > max_vram_gb => StrataCardPlanDto {
            mode: StrataCardMode::Multiple,
            gpu_index,
            gpu_name,
            gpu_vram_gb,
            requirement_gb: Some(req),
            reason: UiText::new("strata.cards.tooBig")
                .num("requirementGb", req)
                .num("maxVramGb", max_vram_gb),
            certainty: super::guided::Certainty::MachineFact,
        },
        Some(req) => StrataCardPlanDto {
            mode: StrataCardMode::Single,
            gpu_index,
            gpu_name,
            gpu_vram_gb,
            requirement_gb: Some(req),
            reason: UiText::new("strata.cards.primary")
                .num("requirementGb", req)
                .ui("card", describe_card(primary))
                .num("vramGb", card_gb(primary)),
            certainty: super::guided::Certainty::MachineFact,
        },
    }
}

/// Informe de `strata_model_catalog` (DTO público).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataModelCatalogReportDto {
    pub schema_version: u32,
    pub rows: Vec<StrataCatalogRowDto>,
    /// Hechos del equipo usados para el encaje (para que la UI los muestre
    /// junto al veredicto: sin hechos, nunca se afirma encaje).
    pub facts: FitFacts,
    pub catalog_at_ms: u64,
}

/// Construye [`FitFacts`] desde los hechos del sistema ya sonreados
/// (`SystemFacts`): VRAM dedicada = suma de GPUs con memoria dedicada;
/// NVIDIA = GPUs NVIDIA verificadas; la detección concluyente se hereda.
pub fn fit_facts_from_system(facts: &super::system_facts::SystemFacts) -> FitFacts {
    let mut vram_total: Option<u64> = None;
    let mut nvidia = false;
    for gpu in &facts.gpus {
        if gpu.vendor == super::system_facts::GpuVendor::Nvidia {
            nvidia = true;
        }
        // Solo memoria DEDICADA cuenta como VRAM de tarjeta (la memoria
        // compartida del sistema no es VRAM dedicada).
        if gpu.memory_kind == super::system_facts::GpuMemoryKind::Vram {
            if let Some(bytes) = gpu.memory_total_bytes {
                vram_total = Some(vram_total.unwrap_or(0).saturating_add(bytes));
            }
        }
    }
    FitFacts {
        ram_total_bytes: facts.ram_total_bytes,
        system_ram_bytes: facts.system_ram_bytes,
        vram_total_bytes: vram_total,
        unified_total_bytes: None,
        unified_available: false, // Windows: no existe pool unificado dedicado.
        nvidia_gpus: nvidia,
        nvidia_detection_conclusive: facts.nvidia_detection_conclusive,
        disk_free_bytes: facts.disk_free_bytes,
    }
}

/// Comando IPC: catálogo documentado de modelos de Strata con encaje puro
/// frente a los hechos del equipo (T1.7B-1, solo lectura; sin red, sin
/// procesos). `refresh = false` conserva la caché de hechos del sistema.
#[tauri::command]
pub async fn strata_model_catalog(
    app: tauri::AppHandle,
    cache: State<'_, crate::system::cache::SystemFactsCache>,
    refresh: bool,
) -> Result<StrataModelCatalogReportDto, UiText> {
    let cached = crate::system::ipc::resolve_system_facts(&app, &cache, refresh).await?;
    let facts = fit_facts_from_system(&cached.facts);
    // CORRECCIÓN 2 T1.7B: tarjetas del equipo para el plan por fila (las
    // filas se calculan contra LOS MISMOS hechos del equipo que el encaje).
    let cards = card_facts(&cached.facts);
    let rows = CATALOG
        .iter()
        .map(|row| StrataCatalogRowDto {
            family: row.family.to_string(),
            model: row.model.to_string(),
            label: row.label.to_string(),
            provider: row.provider.to_string(),
            download_gb: row.download_gb,
            extra_download_gb: row.extra_download_gb,
            download_total_gb: row.download_total_gb(),
            memory_criterion: describe_criterion(&row.memory),
            nvidia_only: row.nvidia_only,
            note: UiText::new(row.note_code),
            source: row.source.text(),
            fit: evaluate_fit(row, &facts),
            card_plan: plan_cards(documented_gpu_requirement_gb(row), &cards),
        })
        .collect();
    Ok(StrataModelCatalogReportDto {
        schema_version: CATALOG_SCHEMA_VERSION,
        rows,
        facts,
        catalog_at_ms: now_ms(),
    })
}

/// Comando IPC: escaneo de SOLO LECTURA de modelos ya presentes de Strata
/// (T1.7B-1; nunca escribe, nunca lanza procesos, nunca toca la red).
#[tauri::command]
pub async fn strata_models_scan() -> Result<StrataModelsScanReportDto, UiText> {
    // El escaneo entero es lectura de disco bloqueante: fuera del hilo del
    // runtime de Tauri.
    tauri::async_runtime::spawn_blocking(|| Ok(scan_models()))
        .await
        .map_err(|error| {
            UiText::new("strataModels.error.scanFailed").text("error", error.to_string())
        })?
}

/// Registro de los textos del Asistente de Strata (T3b, 4b-2).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &{
    use ParamKind::{Int, Number, Text, UiText};
    [
        UiCode::new("strata.fit.nvidiaMissing", &[]),
        UiCode::new("strata.fit.nvidiaUnverified", &[]),
        UiCode::new("strata.fit.ramVramUnknown", &[("neededGb", Number)]),
        UiCode::new(
            "strata.fit.ramVramFits",
            &[
                ("neededGb", Number),
                ("reserve", UiText),
                ("totalGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.ramVramLacks",
            &[
                ("neededGb", Number),
                ("reserve", UiText),
                ("totalGb", Number),
            ],
        ),
        UiCode::new("strata.reserve.measured", &[("gb", Number)]),
        UiCode::new(
            "strata.reserve.least",
            &[("gb", Number), ("measuredGb", Number)],
        ),
        UiCode::new("strata.reserve.assumed", &[("gb", Number)]),
        UiCode::new("strata.fit.ramUnknown", &[("neededGb", Number)]),
        UiCode::new(
            "strata.fit.ramFits",
            &[("neededGb", Number), ("ramGb", Number)],
        ),
        UiCode::new(
            "strata.fit.ramLacks",
            &[("neededGb", Number), ("ramGb", Number)],
        ),
        UiCode::new(
            "strata.fit.expertsUnknown",
            &[("expertsGb", Number), ("headroomGb", Number)],
        ),
        UiCode::new(
            "strata.fit.expertsFits",
            &[
                ("expertsGb", Number),
                ("headroomGb", Number),
                ("neededGb", Number),
                ("ramGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.expertsLacks",
            &[
                ("expertsGb", Number),
                ("headroomGb", Number),
                ("neededGb", Number),
                ("ramGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.ramGpuUnknown",
            &[("ramNeededGb", Number), ("gpuNeededGb", Number)],
        ),
        UiCode::new(
            "strata.fit.ramGpuFits",
            &[
                ("ramNeededGb", Number),
                ("gpuNeededGb", Number),
                ("ramGb", Number),
                ("vramGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.ramGpuLacks",
            &[
                ("ramNeededGb", Number),
                ("gpuNeededGb", Number),
                ("ramGb", Number),
                ("vramGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.ramOrUnifiedRamFits",
            &[
                ("ramNeededGb", Number),
                ("unifiedNeededGb", Number),
                ("ramGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.ramOrUnifiedFits",
            &[
                ("ramNeededGb", Number),
                ("unifiedNeededGb", Number),
                ("unifiedGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.ramOrUnifiedLacks",
            &[
                ("ramNeededGb", Number),
                ("unifiedNeededGb", Number),
                ("ramGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.ramOrUnifiedLacksNoUnified",
            &[
                ("ramNeededGb", Number),
                ("unifiedNeededGb", Number),
                ("ramGb", Number),
            ],
        ),
        UiCode::new(
            "strata.fit.ramOrUnifiedUnknown",
            &[("ramNeededGb", Number), ("unifiedNeededGb", Number)],
        ),
        UiCode::new(
            "strata.fit.gpuFits",
            &[("requirement", UiText), ("vramGb", Number)],
        ),
        UiCode::new(
            "strata.fit.gpuUnifiedFits",
            &[("requirement", UiText), ("unifiedGb", Number)],
        ),
        UiCode::new(
            "strata.fit.gpuShared",
            &[("neededGb", Number), ("vramGb", Number), ("ramGb", Number)],
        ),
        UiCode::new(
            "strata.fit.gpuLacks",
            &[("requirement", UiText), ("vramGb", Number)],
        ),
        UiCode::new(
            "strata.fit.gpuLacksNoUnified",
            &[("requirement", UiText), ("vramGb", Number)],
        ),
        UiCode::new("strata.fit.gpuUnknown", &[("requirement", UiText)]),
        UiCode::new("strata.requirement.gpu", &[("gpuGb", Number)]),
        UiCode::new(
            "strata.requirement.gpuOrUnified",
            &[("gpuGb", Number), ("unifiedGb", Number)],
        ),
        UiCode::new("strata.space.undocumented", &[]),
        UiCode::new("strata.space.unknown", &[("totalGb", Number)]),
        UiCode::new(
            "strata.space.fits",
            &[("totalGb", Number), ("freeGb", Number)],
        ),
        UiCode::new(
            "strata.space.lacks",
            &[("totalGb", Number), ("freeGb", Number)],
        ),
        UiCode::new(
            "strata.space.fitsWithCopy",
            &[("totalGb", Number), ("copyGb", Number), ("freeGb", Number)],
        ),
        UiCode::new(
            "strata.space.lacksWithCopy",
            &[("totalGb", Number), ("copyGb", Number), ("freeGb", Number)],
        ),
        UiCode::new("strata.scan.noLocalAppData", &[]),
        UiCode::new("strata.scan.truncated", &[]),
        UiCode::new("strata.scan.unreadable", &[("path", Text)]),
        UiCode::new("strata.card.named", &[("name", Text), ("number", Int)]),
        UiCode::new("strata.card.unnamed", &[("number", Int)]),
        UiCode::new("strata.cards.none", &[]),
        UiCode::new(
            "strata.cards.onlyOne",
            &[
                ("card", UiText),
                ("vramGb", Number),
                ("requirementGb", Number),
            ],
        ),
        UiCode::new(
            "strata.cards.onlyOneNoRequirement",
            &[("card", UiText), ("vramGb", Number)],
        ),
        UiCode::new("strata.cards.noRequirement", &[]),
        UiCode::new(
            "strata.cards.tooBig",
            &[("requirementGb", Number), ("maxVramGb", Number)],
        ),
        UiCode::new(
            "strata.cards.primary",
            &[
                ("requirementGb", Number),
                ("card", UiText),
                ("vramGb", Number),
            ],
        ),
        UiCode::new("strata.note.qwenQ20", &[]),
        UiCode::new("strata.note.qwenIQ2XS", &[]),
        UiCode::new("strata.note.qwenIQ3XXS", &[]),
        UiCode::new("strata.note.qwenIQ3S", &[]),
        UiCode::new("strata.note.coderIQ1M", &[]),
        UiCode::new("strata.note.swiftIQ2XS", &[]),
        UiCode::new("strata.note.unslothUDIQ4XS", &[]),
        UiCode::new("strata.note.unslothUDQ4KXL", &[]),
        UiCode::new("strata.note.unslothUDQ5KXL", &[]),
        UiCode::new("strata.note.unslothUDQ6KXL", &[]),
        UiCode::new("strata.note.unslothQ80", &[]),
        UiCode::new("strata.note.gyroGyroS", &[]),
        UiCode::new("strata.note.gyroGyroM", &[]),
        UiCode::new("strata.note.nvfp4NVFP4", &[]),
        UiCode::new("strata.note.nvfp4NVFP4NVIDIA", &[]),
        UiCode::new("strata.note.nvfp4NVFP4QAD", &[]),
        UiCode::new("strata.note.qwen36UDQ4KXL", &[]),
        UiCode::new("strata.note.qwen36UDQ6KXL", &[]),
        UiCode::new("strata.note.qwen36Q80", &[]),
        UiCode::new("strata.note.ornithQ4KM", &[]),
        UiCode::new("strata.note.ornithQ5KM", &[]),
        UiCode::new("strata.note.ornithQ6K", &[]),
        UiCode::new("strata.note.ornithQ80", &[]),
        UiCode::new("strata.note.hy4FlashSQ64", &[]),
        UiCode::new("strata.note.hy4FlashSQ96", &[]),
        UiCode::new("strata.note.hy4FlashSQ128", &[]),
        UiCode::new("strata.note.inkling2MiniSQ20", &[]),
        UiCode::new("strata.note.inkling2MiniSQ15", &[]),
        UiCode::new("strata.note.inkling2MiniSQ10", &[]),
        UiCode::new("strata.note.inkling2MiniGSQRCOIQ3S", &[]),
        UiCode::new("strata.note.inkling2MiniUDQ4KXL", &[]),
        UiCode::new("cite.strataModel.qwenQ2", &[]),
        UiCode::new("cite.strataModel.qwenIq2", &[]),
        UiCode::new("cite.strataModel.qwenIq3Xxs", &[]),
        UiCode::new("cite.strataModel.qwenIq3S", &[]),
        UiCode::new("cite.strataModel.coder", &[]),
        UiCode::new("cite.strataModel.swift", &[]),
        UiCode::new("cite.strataModel.unslothIq4", &[]),
        UiCode::new("cite.strataModel.unslothQ4", &[]),
        UiCode::new("cite.strataModel.unslothQ5", &[]),
        UiCode::new("cite.strataModel.unslothQ6", &[]),
        UiCode::new("cite.strataModel.unslothQ8", &[]),
        UiCode::new("cite.strataModel.gyroS", &[]),
        UiCode::new("cite.strataModel.gyroM", &[]),
        UiCode::new("cite.strataModel.nvfp4", &[]),
        UiCode::new("cite.strataModel.nvfp4Nvidia", &[]),
        UiCode::new("cite.strataModel.nvfp4Qad", &[]),
        UiCode::new("cite.strataModel.qwen36Q4", &[]),
        UiCode::new("cite.strataModel.qwen36Q6", &[]),
        UiCode::new("cite.strataModel.qwen36Q8", &[]),
        UiCode::new("cite.strataModel.ornithQ4", &[]),
        UiCode::new("cite.strataModel.ornithQ5", &[]),
        UiCode::new("cite.strataModel.ornithQ6", &[]),
        UiCode::new("cite.strataModel.ornithQ8", &[]),
        UiCode::new("cite.strataModel.hy4Sq64", &[]),
        UiCode::new("cite.strataModel.hy4Sq96", &[]),
        UiCode::new("cite.strataModel.hy4Sq128", &[]),
        UiCode::new("cite.strataModel.inklingSq20", &[]),
        UiCode::new("cite.strataModel.inklingSq15", &[]),
        UiCode::new("cite.strataModel.inklingSq10", &[]),
        UiCode::new("cite.strataModel.inklingGsq", &[]),
        UiCode::new("cite.strataModel.inklingUnsloth", &[]),
        UiCode::new("strataModels.error.scanFailed", &[("error", Text)]),
    ]
};

#[cfg(test)]
mod tests {
    use super::*;
    // T3b 4b-2 (D6 A): las aserciones sobre frases pasan a su código y datos.
    use crate::ui_text::UiParam;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Directorio temporal aislado por prueba (mismo patrón que el resto de
    /// módulos): los escaneos de prueba NUNCA leen el equipo real.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "lawa-strata-models-{tag}-{:x}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        /// Tabla de entorno FICTICIA apuntando a subárboles del temporal:
        /// USERPROFILE/APPDATA/LOCALAPPDATA ficticios (el escaneo de prueba
        /// nunca toca el equipo real).
        fn env(&self) -> EnvTable {
            let home = self.path.join("home");
            let roaming = self.path.join("roaming");
            let local = self.path.join("local");
            std::fs::create_dir_all(&home).expect("crear home");
            std::fs::create_dir_all(&roaming).expect("crear roaming");
            std::fs::create_dir_all(&local).expect("crear local");
            let mut env: EnvTable = BTreeMap::new();
            env.insert("USERPROFILE".into(), home.to_string_lossy().into_owned());
            env.insert("APPDATA".into(), roaming.to_string_lossy().into_owned());
            env.insert("LOCALAPPDATA".into(), local.to_string_lossy().into_owned());
            env
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// Hechos ficticios: `ram_gb` de RAM + `vram_gb` de VRAM dedicada +
    /// NVIDIA verificada + disco libre.
    fn facts(ram_gb: f64, vram_gb: f64, disk_gb: Option<f64>) -> FitFacts {
        FitFacts {
            ram_total_bytes: Some((ram_gb * GB) as u64),
            system_ram_bytes: None,
            vram_total_bytes: Some((vram_gb * GB) as u64),
            unified_total_bytes: None,
            unified_available: false,
            nvidia_gpus: true,
            nvidia_detection_conclusive: true,
            disk_free_bytes: disk_gb.map(|g| (g * GB) as u64),
        }
    }

    fn row(family: &str, model: &str) -> &'static StrataModelRow {
        StrataModelRow::find(family, model).expect("fila del catálogo documentado")
    }

    // ── Plan de tarjetas (CORRECCIÓN 2 T1.7B): tabla de hechos FICTICIOS ──

    /// Hechos de tarjeta FICTICIOS: índice, nombre y VRAM dedicada.
    fn card(index: u32, name: &str, vram_gb: f64) -> StrataCardFact {
        StrataCardFact {
            index,
            name: Some(name.to_string()),
            vram_total_bytes: Some((vram_gb * GB) as u64),
            selectable: true,
        }
    }

    /// T11: sin NVIDIA cuentan las AMD, y a Strata no se le dice cuál por su
    /// número. La que va en el procesador no cuenta.
    #[test]
    fn el_plan_de_una_radeon_no_lleva_numero() {
        use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, current};
        let gpu = |index, vendor, memory_kind| GpuFacts {
            index,
            vendor,
            name: Some(format!("{vendor:?} {index}")),
            memory_kind,
            memory_total_bytes: Some((8.0 * GB) as u64),
            memory_free_bytes: None,
            compute_capability: None,
            architecture: None,
            driver_version: None,
            cuda_driver_api: None,
            pci_bus: None,
            unknown_reason: None,
        };
        let mut facts = super::super::system_facts::SystemFacts {
            gpus: vec![
                gpu(0, GpuVendor::Amd, GpuMemoryKind::Unified),
                gpu(1, GpuVendor::Amd, GpuMemoryKind::Vram),
            ],
            ..current()
        };
        let plan = plan_cards(Some(6.0), &card_facts(&facts));
        assert_eq!(plan.mode, StrataCardMode::Single);
        assert_eq!(plan.gpu_index, None);
        assert_eq!(plan.gpu_name.as_deref(), Some("Amd 1"));
        assert_eq!(plan.gpu_vram_gb, Some(8.0));
        // Con una NVIDIA al lado, manda ella y sí lleva número.
        facts
            .gpus
            .push(gpu(2, GpuVendor::Nvidia, GpuMemoryKind::Vram));
        let plan = plan_cards(Some(6.0), &card_facts(&facts));
        assert_eq!(plan.gpu_index, Some(2));
    }

    /// La tabla de hechos de la tarea (hechos FICTICIOS): 2×16 GB con un
    /// modelo de 11 GB → UNA (la principal que recomienda Strata: tarjetas
    /// idénticas → el número más alto); modelo de 30 GB → VARIAS (no cabe en
    /// una); 1 tarjeta → ESA.
    #[test]
    fn la_tabla_de_hechos_del_plan_de_tarjetas() {
        let two_16gb = [card(0, "RTX 5060 Ti", 16.0), card(1, "RTX 5060 Ti", 16.0)];
        // Modelo de 11 GB en 2×16 GB: cabe en una tarjeta → Single (tarjeta
        // 1: idénticas → el número más alto es Main).
        let plan = plan_cards(Some(11.0), &two_16gb);
        assert_eq!(plan.mode, StrataCardMode::Single);
        assert_eq!(plan.gpu_index, Some(1));
        assert_eq!(plan.gpu_name.as_deref(), Some("RTX 5060 Ti"));
        assert_eq!(plan.requirement_gb, Some(11.0));
        assert!(
            plan.reason
                == UiText::new("strata.cards.primary")
                    .num("requirementGb", 11.0)
                    .ui(
                        "card",
                        UiText::new("strata.card.named")
                            .text("name", "RTX 5060 Ti")
                            .int("number", 2)
                    )
                    .num("vramGb", 16.0),
            "{:?}",
            plan.reason
        );
        assert_eq!(plan.certainty, super::super::guided::Certainty::MachineFact);
        // Modelo de 30 GB: no cabe en una sola tarjeta → Multiple (la
        // política documentada de Strata reparte entre tarjetas). La tarjeta
        // principal SE EXPONE igualmente (la consume la anulación «una
        // tarjeta» del avanzado).
        let plan = plan_cards(Some(30.0), &two_16gb);
        assert_eq!(plan.mode, StrataCardMode::Multiple);
        assert_eq!(plan.gpu_index, Some(1));
        assert!(
            plan.reason.code == "strata.cards.tooBig",
            "{:?}",
            plan.reason
        );
        // 1 tarjeta → esa (no existe alternativa).
        let one = [card(0, "RTX 4060", 8.0)];
        let plan = plan_cards(Some(7.0), &one);
        assert_eq!(plan.mode, StrataCardMode::Single);
        assert_eq!(plan.gpu_index, Some(0));
        assert!(
            plan.reason.code == "strata.cards.onlyOne",
            "{:?}",
            plan.reason
        );
    }

    /// Tarjetas distintas: la principal es la de MÁS VRAM (el orden de
    /// `pick_main`: GiB redondeos; empate → número más bajo).
    #[test]
    fn la_principal_es_la_de_mas_vram_con_desempate_documentado() {
        // 8 GB primero, 16 GB después: principal = tarjeta 1 (16 GB).
        let mixed = [card(0, "RTX 4060", 8.0), card(1, "RTX 5060 Ti", 16.0)];
        let plan = plan_cards(Some(12.0), &mixed);
        assert_eq!(plan.mode, StrataCardMode::Single);
        assert_eq!(plan.gpu_index, Some(1));
        // Misma VRAM con nombres distintos: el orden de Strata es por
        // velocidad (hecho que la app NO sondea): empate → número más bajo.
        let equal = [card(0, "RTX 4060 Ti", 16.0), card(1, "RTX 4070", 16.0)];
        let plan = plan_cards(Some(12.0), &equal);
        assert_eq!(plan.mode, StrataCardMode::Single);
        assert_eq!(plan.gpu_index, Some(0));
    }

    /// Sin cifra documentada de GPU la app NO afirma que una tarjeta baste
    /// (fail-closed: la decisión queda para el instalador de Strata). Ídem
    /// sin tarjetas con VRAM legible.
    #[test]
    fn sin_cifra_documentada_o_sin_tarjetas_el_plan_no_afirma() {
        let two_16gb = [card(0, "RTX 5060 Ti", 16.0), card(1, "RTX 5060 Ti", 16.0)];
        let plan = plan_cards(None, &two_16gb);
        assert_eq!(plan.mode, StrataCardMode::Multiple);
        assert!(
            plan.reason.code == "strata.cards.noRequirement",
            "{:?}",
            plan.reason
        );
        assert_eq!(plan.certainty, super::super::guided::Certainty::Documented);
        // La tarjeta principal se expone igualmente (anulación avanzada).
        assert_eq!(plan.gpu_index, Some(1));
        // Sin tarjetas legibles: no hay principal que exponer.
        let plan = plan_cards(Some(11.0), &[]);
        assert_eq!(plan.mode, StrataCardMode::Multiple);
        assert_eq!(plan.gpu_index, None);
        assert!(plan.reason.code == "strata.cards.none", "{:?}", plan.reason);
    }

    /// Filas REALES del catálogo con las tarjetas de la máquina de
    /// referencia (2× 16 GB): Inkling SQ-10 (12 GB documentados) → Single;
    /// SQ-20 (24 GB) → Multiple; qwen Q2_0 (criterio de RAM: sin cifra de
    /// GPU documentada) → Multiple.
    #[test]
    fn el_catálogo_documentado_se_planifica_con_las_tarjetas_del_equipo() {
        let cards = [card(0, "RTX 5060 Ti", 16.0), card(1, "RTX 5060 Ti", 16.0)];
        let plan = plan_cards(
            documented_gpu_requirement_gb(row("inkling-2-mini", "SQ-10")),
            &cards,
        );
        assert_eq!(plan.mode, StrataCardMode::Single);
        assert_eq!(plan.gpu_index, Some(1));
        let plan = plan_cards(
            documented_gpu_requirement_gb(row("inkling-2-mini", "SQ-20")),
            &cards,
        );
        assert_eq!(plan.mode, StrataCardMode::Multiple);
        assert_eq!(documented_gpu_requirement_gb(row("qwen", "Q2_0")), None);
        let plan = plan_cards(documented_gpu_requirement_gb(row("qwen", "Q2_0")), &cards);
        assert_eq!(plan.mode, StrataCardMode::Multiple);
    }

    /// La normalización es el espejo EXACTO de la del frontend (recorte,
    /// minúsculas, plegado de espacio/guión) y el emparejamiento de run
    /// configs es determinista: coincidencia única → la config; cero o
    /// empate → ninguna (no se adivina).
    #[test]
    fn la_normalización_y_el_emparejamiento_de_run_config_son_deterministas() {
        assert_eq!(
            normalize_model_name(" Inkling-2-Mini  GSQ-RCO-IQ3_S "),
            "inkling-2-mini-gsq-rco-iq3_s"
        );
        let configs = vec![
            StrataRunConfigDto {
                tag: "inkling-2-mini-gsq-rco-iq3_s".to_string(),
                path: "C:\\ficticio\\strata-inkling-2-mini-gsq-rco-iq3_s.json".to_string(),
                place_source: "app".to_string(),
                model_name: Some("inkling-2-mini-gsq-rco-iq3_s".to_string()),
                arch: Some("inkling2_loop".to_string()),
                port: Some(8080),
                gpu: Some(vec![0, 1]),
            },
            StrataRunConfigDto {
                tag: "otro-modelo".to_string(),
                path: "C:\\ficticio\\strata-otro-modelo.json".to_string(),
                place_source: "app".to_string(),
                model_name: None,
                arch: None,
                port: None,
                gpu: None,
            },
        ];
        let found = find_run_config_for_row(&configs, row("inkling-2-mini", "GSQ-RCO-IQ3_S"));
        assert!(found.is_some());
        assert_eq!(found.unwrap().tag, "inkling-2-mini-gsq-rco-iq3_s");
        // Modelo sin config que lo correspondA: ninguna (no se adivina).
        assert!(find_run_config_for_row(&configs, row("inkling-2-mini", "SQ-20")).is_none());
    }

    /// El campo `gpu` de una run config: lista (la forma que escribe el
    /// setup) o número suelto; cualquier otra forma → ninguna (ilegible,
    /// declarado; nunca se adivina). El sitio real de llamada pasa el VALOR
    /// del campo (`value.get("gpu")`): la prueba reproduce esa llamada.
    #[test]
    fn el_campo_gpu_de_la_run_config_se_lee_sin_adivinar() {
        let field = |s: &str| -> Option<serde_json::Value> {
            serde_json::from_str::<serde_json::Value>(s)
                .ok()
                .and_then(|value| value.get("gpu").cloned())
        };
        assert_eq!(
            parse_config_gpus(field(r#"{"gpu":[0,1]}"#).as_ref()),
            Some(vec![0, 1])
        );
        assert_eq!(
            parse_config_gpus(field(r#"{"gpu":1}"#).as_ref()),
            Some(vec![1])
        );
        assert_eq!(parse_config_gpus(field(r#"{"gpu":"0,1"}"#).as_ref()), None);
        assert_eq!(parse_config_gpus(field(r#"{"gpu":[-1]}"#).as_ref()), None);
        assert_eq!(
            parse_config_gpus(field(r#"{"gpu":[0,"x"]}"#).as_ref()),
            None
        );
        assert_eq!(parse_config_gpus(field(r#"{"other":1}"#).as_ref()), None);
        assert_eq!(parse_config_gpus(None), None);
    }

    // ── Tabla de encaje (casos de la decisión 73) ────────────────────────

    /// 2×16 GB de VRAM + 64 GB de RAM: los tamaños documentados que caben
    /// caben; unsloth UD-IQ4_XS (72 GB de RAM) NO cabe.
    #[test]
    fn dos_16gb_vram_64gb_ram() {
        let f = facts(64.0, 32.0, None);
        // qwen: regla expertos + ~10 GB.
        assert_eq!(evaluate_memory(row("qwen", "Q2_0"), &f).0, FitVerdict::Fits);
        assert_eq!(
            evaluate_memory(row("qwen", "IQ2_XS"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("qwen", "IQ3_XXS"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("qwen", "IQ3_S"), &f).0,
            FitVerdict::Fits
        );
        // coder: 32 GB documentados.
        assert_eq!(
            evaluate_memory(row("coder", "IQ1_M"), &f).0,
            FitVerdict::Fits
        );
        // gyro: RAM+VRAM 27,6/35 GB.
        assert_eq!(
            evaluate_memory(row("gyro", "Gyro-S"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("gyro", "Gyro-M"), &f).0,
            FitVerdict::Fits
        );
        // unsloth UD-IQ4_XS: 72 GB > 64 GB.
        assert_eq!(
            evaluate_memory(row("unsloth", "UD-IQ4_XS"), &f).0,
            FitVerdict::DoesNotFit
        );
        // qwen36 / ornith / hy4 SQ-64 / inkling.
        assert_eq!(
            evaluate_memory(row("qwen36", "UD-Q6_K_XL"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("ornith", "Q8_0"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("hy4-flash", "SQ-64"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("inkling-2-mini", "SQ-20"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("inkling-2-mini", "SQ-10"), &f).0,
            FitVerdict::Fits
        );
        // nvfp4: 80 GB de RAM > 64 GB (con NVIDIA verificada).
        assert_eq!(
            evaluate_memory(row("nvfp4", "NVFP4"), &f).0,
            FitVerdict::DoesNotFit
        );
    }

    /// 1×12 GB de VRAM + 32 GB de RAM: qwen Q2_0 NO cabe (44 > 32); coder
    /// SÍ (32 documentados, «un PC de 32 GB con GPU de 12–16 GB»); Gyro-S sí
    /// (27,6 ≤ 44); inkling SQ-10 sí (12 ≥ 12); SQ-20 no (12 < 24); hy4
    /// SQ-64 no (32 < 64).
    #[test]
    fn una_12gb_vram_32gb_ram() {
        let f = facts(32.0, 12.0, None);
        assert_eq!(
            evaluate_memory(row("qwen", "Q2_0"), &f).0,
            FitVerdict::DoesNotFit
        );
        assert_eq!(
            evaluate_memory(row("coder", "IQ1_M"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("gyro", "Gyro-S"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("inkling-2-mini", "SQ-10"), &f).0,
            FitVerdict::Fits
        );
        assert_eq!(
            evaluate_memory(row("inkling-2-mini", "SQ-20"), &f).0,
            FitVerdict::DoesNotFit
        );
        assert_eq!(
            evaluate_memory(row("hy4-flash", "SQ-64"), &f).0,
            FitVerdict::DoesNotFit
        );
    }

    /// El caso real (2026-12-18): 15,8 GiB de RAM y una tarjeta de 12 GiB
    /// suman 29,8 GB y Gyro-S pide 27,6. Sumar toda la memoria del equipo lo
    /// daba por bueno; Windows también necesita la suya.
    #[test]
    fn un_modelo_que_solo_cabe_sin_dejar_sitio_a_windows_no_cabe() {
        let mut f = facts(0.0, 0.0, None);
        f.ram_total_bytes = Some(16_965_120_000);
        f.vram_total_bytes = Some(12_884_901_888);
        let (verdict, detail) = evaluate_memory(row("gyro", "Gyro-S"), &f);
        assert_eq!(verdict, FitVerdict::DoesNotFit);
        assert_eq!(detail.code, "strata.fit.ramVramLacks");
        // El límite exacto: los pesos más la reserva documentada.
        for (total, expected) in [
            (32.6, FitVerdict::Fits),
            (32.5, FitVerdict::DoesNotFit),
            (27.6, FitVerdict::DoesNotFit),
        ] {
            assert_eq!(
                evaluate_memory(row("gyro", "Gyro-S"), &facts(total - 12.0, 12.0, None)).0,
                expected,
                "{total}"
            );
        }
    }

    /// Con poca RAM el instalador escribe además una copia de los expertos:
    /// cuenta en el espacio, y solo entonces.
    #[test]
    fn el_espacio_cuenta_la_copia_para_equipos_con_poca_ram() {
        let gyro = row("gyro", "Gyro-S");
        let space = |ram, disk| evaluate_space(gyro, &facts(ram, 24.0, Some(disk)));
        // 58,5 + 1,2 = 59,7 GB de descarga; 25,8 GB más con 16 GB de RAM.
        let (verdict, detail) = space(16.0, 80.0);
        assert_eq!(verdict, FitVerdict::DoesNotFit);
        assert_eq!(detail.code, "strata.space.lacksWithCopy");
        assert_eq!(
            detail.params["copyGb"],
            crate::ui_text::UiParam::Number(25.8)
        );
        let (verdict, detail) = space(16.0, 86.0);
        assert_eq!(verdict, FitVerdict::Fits);
        assert_eq!(detail.code, "strata.space.fitsWithCopy");
        // Con 64 GB de RAM no hay copia.
        let (verdict, detail) = space(64.0, 80.0);
        assert_eq!(verdict, FitVerdict::Fits);
        assert_eq!(detail.code, "strata.space.fits");
        // El límite de setup es en GiB: 25,8 GB + 10 GiB = 36,54 GB.
        let copy = |ram_gb: f64| gyro.low_ram_copy_gb(Some((ram_gb * GB) as u64));
        assert_eq!(copy(36.5), Some(25.8));
        assert_eq!(copy(36.6), None);
        assert_eq!(gyro.low_ram_copy_gb(None), None);
        // Fila sin cifra de expertos: no se inventa.
        assert_eq!(
            row("qwen36", "Q8_0").low_ram_copy_gb(Some(8_000_000_000)),
            None
        );
    }

    /// Disco bajo: el veredicto de ESPACIO rechaza las descargas grandes con
    /// el espacio libre documentado; la política de memoria no se toca.
    #[test]
    fn disco_bajo_rechaza_descargas_grandes() {
        let f = facts(64.0, 32.0, Some(12.0));
        // inkling SQ-10: 10,5 + 1,19 = 11,69 GB ≤ 12 GB.
        assert_eq!(
            evaluate_space(row("inkling-2-mini", "SQ-10"), &f).0,
            FitVerdict::Fits
        );
        // qwen Q2_0: 66,4 + 5,2 = 71,6 GB > 12 GB.
        assert_eq!(
            evaluate_space(row("qwen", "Q2_0"), &f).0,
            FitVerdict::DoesNotFit
        );
        // unsloth Q8_0: 188 GB > 12 GB.
        assert_eq!(
            evaluate_space(row("unsloth", "Q8_0"), &f).0,
            FitVerdict::DoesNotFit
        );
        // hy4-flash SQ-64: 62,0 + 67,6 = 129,6 GB > 12 GB.
        assert_eq!(
            evaluate_space(row("hy4-flash", "SQ-64"), &f).0,
            FitVerdict::DoesNotFit
        );
        // El encaje de memoria sigue siendo el de 64 GB de RAM.
        assert_eq!(evaluate_memory(row("qwen", "Q2_0"), &f).0, FitVerdict::Fits);
    }

    /// T12: con lo que Windows usa de verdad en este equipo, y diciendo de dónde sale.
    #[test]
    fn la_reserva_de_windows_es_la_medida_con_un_minimo() {
        let with = |measured_gb: Option<f64>, total: f64| {
            let mut f = facts(total - 12.0, 12.0, None);
            f.system_ram_bytes = measured_gb.map(|gb| (gb * GB) as u64);
            let (verdict, detail) = evaluate_memory(row("gyro", "Gyro-S"), &f);
            let reserve = serde_json::to_value(&detail).unwrap()["params"]["reserve"].clone();
            (
                verdict,
                reserve["code"].as_str().unwrap().to_string(),
                reserve["params"]["gb"].as_f64().unwrap(),
            )
        };
        let of = |verdict, code: &str, gb| (verdict, format!("strata.reserve.{code}"), gb);
        // Un Windows ligero deja sitio a un modelo que con 5 GB fijos no cabía…
        assert_eq!(with(Some(4.5), 32.2), of(FitVerdict::Fits, "measured", 4.5));
        assert_eq!(with(None, 32.2), of(FitVerdict::DoesNotFit, "assumed", 5.0));
        // …y uno cargado, menos del que se suponía.
        assert_eq!(
            with(Some(6.0), 32.8),
            of(FitVerdict::DoesNotFit, "measured", 6.0)
        );
        // Aunque ahora use poco, se guarda el mínimo.
        assert_eq!(with(Some(2.5), 31.6), of(FitVerdict::Fits, "least", 4.0));
        assert_eq!(
            with(Some(2.5), 31.5),
            of(FitVerdict::DoesNotFit, "least", 4.0)
        );
    }

    /// Hechos desconocidos: NUNCA rechazo por ausencia («sin verificar»).
    #[test]
    fn hechos_desconocidos_sin_verificar() {
        let f = FitFacts {
            ram_total_bytes: None,
            system_ram_bytes: None,
            vram_total_bytes: None,
            unified_total_bytes: None,
            unified_available: false,
            nvidia_gpus: false,
            nvidia_detection_conclusive: false,
            disk_free_bytes: None,
        };
        for r in CATALOG {
            let dto = evaluate_fit(r, &f);
            assert_eq!(dto.fit, FitVerdict::Unverified, "fila {}", r.model);
            assert_eq!(dto.space, FitVerdict::Unverified, "fila {}", r.model);
        }
    }

    /// nvfp4 (solo NVIDIA): sin NVIDIA concluyente → sin verificar; sin
    /// NVIDIA concluyente ausente → rechazo documentado; con NVIDIA + RAM →
    /// encaje normal.
    #[test]
    fn nvfp4_solo_nvidia() {
        let mut sin_nvidia = facts(96.0, 24.0, None);
        sin_nvidia.nvidia_gpus = false;
        sin_nvidia.nvidia_detection_conclusive = true;
        assert_eq!(
            evaluate_memory(row("nvfp4", "NVFP4"), &sin_nvidia).0,
            FitVerdict::DoesNotFit
        );
        let mut inconcluso = facts(96.0, 24.0, None);
        inconcluso.nvidia_gpus = false;
        inconcluso.nvidia_detection_conclusive = false;
        assert_eq!(
            evaluate_memory(row("nvfp4", "NVFP4"), &inconcluso).0,
            FitVerdict::Unverified
        );
        let con_nvidia = facts(96.0, 24.0, None);
        assert_eq!(
            evaluate_memory(row("nvfp4", "NVFP4"), &con_nvidia).0,
            FitVerdict::Fits
        );
    }

    /// hy4-flash SQ-96/SQ-128: en Windows (sin memoria unificada) la
    /// alternativa «memoria unificada» NO aplica: veredicto definitivo con la
    /// RAM conocida; en un equipo con pool unificado que lo alcanza → fits.
    #[test]
    fn hy4_alternativa_unificada() {
        let windows = facts(96.0, 0.0, None); // unified_available = false.
        assert_eq!(
            evaluate_memory(row("hy4-flash", "SQ-96"), &windows).0,
            FitVerdict::Fits
        );
        let windows_corta = facts(64.0, 0.0, None);
        assert_eq!(
            evaluate_memory(row("hy4-flash", "SQ-128"), &windows_corta).0,
            FitVerdict::DoesNotFit
        );
        let mut mac = facts(0.0, 0.0, None);
        mac.unified_available = true;
        mac.unified_total_bytes = Some((128.0 * GB) as u64);
        mac.ram_total_bytes = Some((32.0 * GB) as u64);
        assert_eq!(
            evaluate_memory(row("hy4-flash", "SQ-128"), &mac).0,
            FitVerdict::Fits
        );
    }

    /// Invariantes del catálogo documentado: filas únicas, familias
    /// documentadas, fail-closed de las NO documentadas en MODELS.md.
    #[test]
    fn invariantes_del_catalogo() {
        assert_eq!(CATALOG.len(), 31, "31 filas documentadas en MODELS.md");
        let mut vistos: Vec<(&str, &str)> = Vec::new();
        let mut notas = std::collections::BTreeSet::new();
        for r in CATALOG {
            assert!(
                !vistos.contains(&(r.family, r.model)),
                "fila duplicada: {} {}",
                r.family,
                r.model
            );
            vistos.push((r.family, r.model));
            assert!(
                !r.source.is_blank(),
                "fila {} {} sin fuente",
                r.family,
                r.model
            );
            assert!(
                r.note_code.starts_with("strata.note."),
                "fila {} {} sin nota",
                r.family,
                r.model
            );
            assert!(notas.insert(r.note_code), "nota repetida: {}", r.note_code);
        }
        // Fail-closed: familias del setup NO documentadas en MODELS.md NO
        // entran al catálogo (no se improvisan cifras).
        assert!(StrataModelRow::find("ling-3.2-air", "IQ2_XS").is_none());
        assert!(StrataModelRow::find("qwen4-35b-a3b", "Q4_K_M").is_none());
        // Búsqueda exacta familia+modelo.
        assert!(StrataModelRow::find("qwen", "Q2_0").is_some());
        assert!(StrataModelRow::find("qwen", "SQ-20").is_none());
    }

    // ── Escaneo de solo lectura (árboles FICTICIOS) ──────────────────────

    /// Escribe una run config ficticia `strata-<tag>.json`.
    fn write_run_config(dir: &Path, tag: &str, model_name: &str) {
        std::fs::create_dir_all(dir).expect("crear directorio");
        std::fs::write(
            dir.join(format!("strata-{tag}.json")),
            format!("{{\"model_name\": \"{model_name}\", \"arch\": \"qwen35\", \"port\": 8090}}"),
        )
        .expect("escribir run config");
    }

    #[test]
    fn una_run_config_elegida_a_mano_da_modelo_contexto_y_puerto() {
        let tmp = TempDir::new("config-info");
        let write = |name: &str, body: &str| {
            let path = tmp.path().join(name);
            std::fs::create_dir_all(tmp.path()).expect("crear directorio");
            std::fs::write(&path, body).expect("escribir");
            path
        };
        // Del catálogo: sus selectores y su nombre.
        let known = write(
            "strata-inkling-2-mini-sq-10.json",
            r#"{"model_name":"inkling-2-mini-sq-10","arch":"inkling2_loop","port":8090,
                "args":["--native","C:\\m.strata","--max-context","65536"]}"#,
        );
        assert_eq!(
            read_config_info(&known),
            Ok(StrataConfigInfoDto {
                family: "inkling-2-mini".to_string(),
                model: "SQ-10".to_string(),
                label: Some("Inkling-2-Mini SQ-10".to_string()),
                context_tokens: 65_536,
                port: Some(8090),
            })
        );
        // Fuera del catálogo: lo que dice el archivo, y se declara.
        let unknown = write(
            "mi modelo.json",
            r#"{"arch":"raro/v2","args":["--max-context","8192"]}"#,
        );
        assert_eq!(
            read_config_info(&unknown),
            Ok(StrataConfigInfoDto {
                family: "raro-v2".to_string(),
                model: "mi-modelo".to_string(),
                label: None,
                context_tokens: 8_192,
                port: None,
            })
        );
        for (name, body, problem) in [
            ("a.json", "no es json", StrataConfigProblem::Unreadable),
            ("b.json", "[]", StrataConfigProblem::Unreadable),
            ("c.json", "{}", StrataConfigProblem::NoContext),
            (
                "d.json",
                r#"{"args":["--max-context"]}"#,
                StrataConfigProblem::NoContext,
            ),
        ] {
            assert_eq!(read_config_info(&write(name, body)), Err(problem), "{name}");
        }
        assert_eq!(
            read_config_info(&tmp.path().join("no-existe.json")),
            Err(StrataConfigProblem::Unreadable)
        );
    }

    /// Explícito manda y es el único lugar: `STRATA_INSTALL_DIR` fijado, el
    /// resto del entorno no se mira. Filtra `*.shared-settings.json` y el
    /// nombre vacío `strata-.json`.
    #[test]
    fn escaneo_explicit_manda_y_filtra() {
        let tmp = TempDir::new("explicit");
        let install = tmp.path().join("mi-install");
        write_run_config(
            &install,
            "qwen-3.8-flash-next-q2_0",
            "Qwen3.8-Flash-Next-Q2_0",
        );
        write_run_config(&install, "gyro-s", "Gyro-S");
        // Archivos que NO son run configs (discovery.py `_is_config`):
        std::fs::write(install.join("strata-x.shared-settings.json"), "{}").unwrap();
        std::fs::write(install.join("strata-.json"), "{}").unwrap();
        std::fs::write(install.join("settings.json"), "{}").unwrap();
        let mut env = tmp.env();
        env.insert(
            "STRATA_INSTALL_DIR".into(),
            install.to_string_lossy().into_owned(),
        );
        let report = scan_with_env(&env);
        assert_eq!(report.places.len(), 1);
        assert_eq!(report.places[0].source, "explicit");
        assert_eq!(report.places[0].config_count, 2);
        assert_eq!(report.run_configs.len(), 2);
        assert_eq!(report.main_install.source, "explicit");
        // La carpeta de datos: defecto junto a la instalación
        // (`<lugar principal>/../Strata-data`, modo control de setup.py).
        assert_eq!(report.data_folder.source, "default");
        let expected_default = install.parent().unwrap().join("Strata-data");
        assert_eq!(
            Path::new(&report.data_folder.path),
            expected_default,
            "defecto de la carpeta de datos"
        );
        assert!(report.warnings.is_empty(), "avisos: {:?}", report.warnings);
    }

    /// Lugares recordados (ajustes del usuario) y la app compartida, en el
    /// orden documentado de discovery.py; deduplicación por ruta.
    #[test]
    fn escaneo_lugares_recordados_y_app() {
        let tmp = TempDir::new("lugares");
        // Ajustes propios con dos instalaciones recordadas (la primera sin
        // run configs → NO se lista como lugar con configs).
        let roaming = tmp.path().join("roaming");
        let own_settings = roaming.join("Strata");
        std::fs::create_dir_all(&own_settings).unwrap();
        let sin_configs = tmp.path().join("recordada-sin-configs");
        std::fs::create_dir_all(&sin_configs).unwrap();
        let con_configs = tmp.path().join("recordada-con-configs");
        write_run_config(
            &con_configs,
            "qwen-3.8-flash-next-q2_0",
            "Qwen3.8-Flash-Next",
        );
        let app_install = tmp.path().join("local").join("Strata").join("install");
        write_run_config(&app_install, "inkling-2-mini-sq-10", "Inkling-2-Mini-SQ-10");
        // app-settings.json también recuerda una carpeta (fuente `app`).
        let app_settings = tmp
            .path()
            .join("local")
            .join("Strata")
            .join("app-settings.json");
        std::fs::create_dir_all(app_settings.parent().unwrap()).unwrap();
        std::fs::write(
            &app_settings,
            serde_json::json!({ "installs": [con_configs.to_string_lossy()] }).to_string(),
        )
        .unwrap();
        std::fs::write(
            &own_settings.join("settings.json"),
            serde_json::json!({
                "installs": [sin_configs.to_string_lossy(), con_configs.to_string_lossy()]
            })
            .to_string(),
        )
        .unwrap();
        let env = tmp.env();
        let report = scan_with_env(&env);
        // Orden: recordadas (propio) primero, luego la app; la carpeta
        // duplicada (recordada = app) se deduplica conservando el primer
        // lugar. La carpeta SIN configs no se lista.
        assert_eq!(report.places.len(), 2, "lugares: {:?}", report.places);
        assert_eq!(report.places[0].source, "remembered");
        assert_eq!(report.places[0].config_count, 1);
        assert_eq!(report.places[1].source, "app");
        assert_eq!(report.run_configs.len(), 2);
        assert_eq!(report.main_install.source, "remembered");
    }

    /// La carpeta de datos se resuelve como Strata la resuelve: el ajuste
    /// propio se adopta tal cual; el de la app solo si existe.
    #[test]
    fn escaneo_carpeta_datos_settings_y_app() {
        let tmp = TempDir::new("datos");
        let roaming = tmp.path().join("roaming");
        let own = roaming.join("Strata");
        std::fs::create_dir_all(&own).unwrap();
        // Ajuste propio: se adopta TAL CUAL (aunque la carpeta no exista).
        let propio = tmp.path().join("datos-propio");
        std::fs::write(
            &own.join("settings.json"),
            serde_json::json!({ "data_dir": propio.to_string_lossy() }).to_string(),
        )
        .unwrap();
        let env = tmp.env();
        let report = scan_with_env(&env);
        assert_eq!(report.data_folder.source, "settings");
        assert_eq!(Path::new(&report.data_folder.path), propio);

        // Sin ajuste propio: el de la app solo si la carpeta EXISTE.
        let tmp2 = TempDir::new("datos-app");
        let app_settings = tmp2
            .path()
            .join("local")
            .join("Strata")
            .join("app-settings.json");
        std::fs::create_dir_all(app_settings.parent().unwrap()).unwrap();
        let inexistente = tmp2.path().join("no-existe");
        std::fs::write(
            &app_settings,
            serde_json::json!({ "data_dir": inexistente.to_string_lossy() }).to_string(),
        )
        .unwrap();
        let report2 = scan_with_env(&tmp2.env());
        assert_ne!(
            report2.data_folder.source, "app",
            "carpeta inexistente no se adopta"
        );
        // Con la carpeta creada: se adopta.
        std::fs::create_dir_all(&inexistente).unwrap();
        let report3 = scan_with_env(&tmp2.env());
        assert_eq!(report3.data_folder.source, "app");
        assert_eq!(Path::new(&report3.data_folder.path), inexistente);
    }

    /// Un `Documents/Strata` que contiene modelos se adopta; si no, defecto.
    #[test]
    fn escaneo_carpeta_datos_documents() {
        let tmp = TempDir::new("documents");
        let documents = tmp.path().join("home").join("Documents");
        let strata = documents.join("Strata");
        // Sin subcarpeta de modelos: NO se adopta.
        std::fs::create_dir_all(&strata).unwrap();
        let report = scan_with_env(&tmp.env());
        assert_ne!(report.data_folder.source, "documents");
        // Con modelos dentro: se adopta.
        std::fs::create_dir_all(strata.join("Models")).unwrap();
        std::fs::write(strata.join("Models").join("peso.icbf"), b"x").unwrap();
        let report = scan_with_env(&tmp.env());
        assert_eq!(report.data_folder.source, "documents");
        assert_eq!(Path::new(&report.data_folder.path), strata);
    }

    /// Sin LOCALAPPDATA ni nada que determinar: aviso DECLARADO (nunca
    /// derrumba el informe).
    #[test]
    fn escaneo_sin_entorno_declara_aviso() {
        let tmp = TempDir::new("sin-entorno");
        let mut env: EnvTable = BTreeMap::new();
        env.insert(
            "USERPROFILE".into(),
            tmp.path().to_string_lossy().into_owned(),
        );
        let report = scan_with_env(&env);
        assert!(!report.warnings.is_empty(), "debe declarar el aviso");
        assert!(report.places.is_empty());
        assert!(report.run_configs.is_empty());
    }

    /// Run config ilegible: se declara en `warnings` y NO se lista.
    #[test]
    fn escaneo_config_ilegible_se_declara() {
        let tmp = TempDir::new("ilegible");
        let install = tmp.path().join("install");
        write_run_config(&install, "buena", "Buena");
        std::fs::write(install.join("strata-mala.json"), "{no-es-json").unwrap();
        let mut env = tmp.env();
        env.insert(
            "STRATA_INSTALL_DIR".into(),
            install.to_string_lossy().into_owned(),
        );
        let report = scan_with_env(&env);
        assert_eq!(report.run_configs.len(), 1);
        assert_eq!(report.run_configs[0].tag, "buena");
        assert_eq!(report.run_configs[0].model_name.as_deref(), Some("Buena"));
        assert_eq!(report.run_configs[0].port, Some(8090));
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.code == "strata.scan.unreadable"
 && matches!(&w.params["path"], UiParam::Text(path) if path.ends_with("strata-mala.json"))),
            "avisos: {:?}",
            report.warnings
        );
    }

    /// Regresión T3b (fallo de la app real con la 4b-3 a medias): el golden
    /// del escaneo era un informe escrito a mano y sin avisos, así que la
    /// guarda TS de los avisos con código nunca se había validado con salida
    /// real. Aquí el informe sale de `scan_with_env` sobre un árbol
    /// ficticio con run configs de los modelos de Inkling y Ornith y una
    /// config ilegible (aviso con su ruta). La raíz temporal se sustituye
    /// por `C:\ficticio` y la hora se fija: así el golden es determinista.
    #[test]
    fn el_escaneo_real_con_modelos_y_un_aviso_deja_un_golden() {
        let tmp = TempDir::new("golden-real");
        let install = tmp.path().join("install");
        let rows = [
            ("inkling-2-mini", "SQ-20"),
            ("inkling-2-mini", "SQ-15"),
            ("inkling-2-mini", "SQ-10"),
            ("inkling-2-mini", "GSQ-RCO-IQ3_S"),
            ("inkling-2-mini", "UD-Q4_K_XL"),
            ("ornith", "Q4_K_M"),
        ];
        for (family, model) in rows {
            let row = StrataModelRow::find(family, model).expect("fila documentada");
            let tag = format!("{family}-{}", model.to_lowercase());
            write_run_config(&install, &tag, row.label);
        }
        std::fs::write(install.join("strata-mala.json"), "{no-es-json").unwrap();
        let mut env = tmp.env();
        env.insert(
            "STRATA_INSTALL_DIR".into(),
            install.to_string_lossy().into_owned(),
        );
        let mut report = scan_with_env(&env);
        report.scanned_at_ms = 1_700_000_000_000;
        // Cada modelo descargado se identifica en el catálogo documentado.
        for (family, model) in rows {
            let row = StrataModelRow::find(family, model).expect("fila documentada");
            assert!(
                find_run_config_for_row(&report.run_configs, row).is_some(),
                "{family}/{model} sin run config identificable"
            );
        }
        assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
        assert_eq!(report.warnings[0].code, "strata.scan.unreadable");
        fn replace_root(value: &mut serde_json::Value, root: &str) {
            match value {
                serde_json::Value::String(text) => *text = text.replace(root, r"C:\ficticio"),
                serde_json::Value::Array(items) => {
                    items.iter_mut().for_each(|item| replace_root(item, root))
                }
                serde_json::Value::Object(map) => {
                    map.values_mut().for_each(|item| replace_root(item, root))
                }
                _ => {}
            }
        }
        let mut value = serde_json::to_value(&report).expect("serializable");
        replace_root(&mut value, &tmp.path().to_string_lossy());
        crate::engines::golden::assert_golden("strata_models_scan_real", &value);
    }

    // ── Goldens de los contratos nuevos (T1.7B-1) ────────────────────────

    /// Golden del INFORME DE ESCANEO (`strata_models_scan`): la FORMA del
    /// contrato (claves camelCase, tipos, fuentes estables) con valores
    /// FICTICIOS deterministas. La regresión TS valida la aceptación real.
    #[test]
    fn el_informe_de_escaneo_deja_un_golden() {
        let report = StrataModelsScanReportDto {
            schema_version: SCAN_SCHEMA_VERSION,
            places: vec![StrataConfigPlaceDto {
                path: r"C:\ficticio\Strata\install".to_string(),
                source: "app".to_string(),
                config_count: 1,
            }],
            run_configs: vec![StrataRunConfigDto {
                tag: "qwen-3.8-flash-next-q2_0".to_string(),
                path: r"C:\ficticio\Strata\install\strata-qwen-3.8-flash-next-q2_0.json"
                    .to_string(),
                place_source: "app".to_string(),
                model_name: Some("Qwen3.8-Flash-Next-Q2_0".to_string()),
                arch: Some("qwen35".to_string()),
                port: Some(8090),
                // CORRECCIÓN 2 T1.7B: las tarjetas que la run config usa
                // (numeración nvidia-smi; la forma que escribe el setup).
                gpu: Some(vec![0, 1]),
            }],
            main_install: StrataConfigPlaceDto {
                // El lugar principal es el primero CON run configs (fuente
                // «app»: la instalación compartida del escritorio de Strata);
                // el defecto («default») solo lleva 0 configs.
                path: r"C:\ficticio\Strata\install".to_string(),
                source: "app".to_string(),
                config_count: 1,
            },
            data_folder: StrataDataFolderDto {
                path: r"C:\ficticio\Strata-data".to_string(),
                source: "default".to_string(),
            },
            warnings: vec![],
            scanned_at_ms: 1_700_000_000_000,
        };
        crate::engines::golden::assert_golden("strata_models_scan", &report);
    }

    /// Todo el catálogo frente a una rejilla de equipos (con y sin cada hecho):
    /// cada texto está en el registro con sus mismos datos (T3b 4b-2).
    #[test]
    fn todo_texto_del_catalogo_esta_registrado() {
        let sizes = [None, Some(0.0), Some(16.0), Some(64.0), Some(512.0)];
        let bytes = |gb: Option<f64>| gb.map(|g| (g * GB) as u64);
        let mut fits = std::collections::BTreeSet::new();
        for r in CATALOG {
            for ram in sizes {
                for vram in sizes {
                    for (unified_available, unified) in [
                        (false, None),
                        (true, None),
                        (true, Some(8.0)),
                        (true, Some(256.0)),
                    ] {
                        for (nvidia, conclusive) in [(true, true), (false, true), (false, false)] {
                            let facts = FitFacts {
                                ram_total_bytes: bytes(ram),
                                system_ram_bytes: None,
                                vram_total_bytes: bytes(vram),
                                unified_total_bytes: bytes(unified),
                                unified_available,
                                nvidia_gpus: nvidia,
                                nvidia_detection_conclusive: conclusive,
                                disk_free_bytes: bytes(ram),
                            };
                            let fit = evaluate_fit(r, &facts);
                            fits.insert(fit.fit_detail.code);
                            fits.extend(shared_fit(r, &facts).map(|text| text.code));
                            let value = serde_json::to_value(&fit).unwrap();
                            let problems = crate::ui_text::unregistered(&value);
                            assert!(problems.is_empty(), "{problems:?}");
                        }
                    }
                }
            }
        }
        // La rejilla ejercita todos los porqués de encaje registrados.
        let registered = UI_CODES
            .iter()
            .filter(|c| c.code.starts_with("strata.fit."))
            .count();
        assert_eq!(fits.len(), registered, "{fits:?}");
        let two = [card(0, "RTX 5060 Ti", 16.0), card(1, "", 16.0)];
        for cards in [&two[..0], &two[..1], &two[1..], &two[..]] {
            for requirement in [None, Some(12.0), Some(30.0)] {
                let value = serde_json::to_value(plan_cards(requirement, cards)).unwrap();
                let problems = crate::ui_text::unregistered(&value);
                assert!(problems.is_empty(), "{problems:?}");
            }
        }
    }

    /// Una RX 6650 XT de 8 GB con 16 GB de RAM: Inkling pide 12 GB de tarjeta.
    #[test]
    fn un_modelo_que_no_cabe_entero_dice_si_va_repartido_con_la_ram() {
        let shared = |model: &str, ram_gb: f64, vram_gb: f64| {
            let fit = evaluate_fit(row("inkling-2-mini", model), &facts(ram_gb, vram_gb, None));
            (fit.fit, fit.shared.map(|text| text.code))
        };
        let split = Some("strata.fit.gpuShared");
        for model in ["SQ-10", "GSQ-RCO-IQ3_S"] {
            assert_eq!(shared(model, 17.1, 8.6), (FitVerdict::DoesNotFit, split));
            // Entero: no hace falta decir nada más.
            assert_eq!(shared(model, 17.1, 16.0), (FitVerdict::Fits, None));
            // Con una tarjeta menor de la mínima, o sin RAM para el resto, tampoco va.
            assert_eq!(shared(model, 64.0, 6.0), (FitVerdict::DoesNotFit, None));
            assert_eq!(shared(model, 4.0, 8.6), (FitVerdict::DoesNotFit, None));
        }
        // Los que Strata no documenta repartidos no lo dicen.
        let ornith = evaluate_fit(row("ornith", "Q8_0"), &facts(17.1, 8.6, None));
        assert_eq!((ornith.fit, ornith.shared), (FitVerdict::DoesNotFit, None));
    }

    /// Golden del CATÁLOGO (`strata_model_catalog`): la filas del catálogo
    /// REAL con hechos FICTICIOS de referencia (2×16 GB VRAM + 64 GB RAM),
    /// la misma máquina de referencia de la decisión 73. Fija la forma del
    /// contrato y los veredictos de la tabla de encaje. CORRECCIÓN 2
    /// T1.7B: cada fila lleva además su plan de tarjetas (las tarjetas de
    /// referencia son 2× 16 GB idénticas: la fila planifica contra ellas).
    #[test]
    fn el_catalogo_deja_un_golden() {
        let report = report_of(
            CATALOG.iter(),
            facts(64.0, 32.0, Some(500.0)),
            &[card(0, "RTX 5060 Ti", 16.0), card(1, "RTX 5060 Ti", 16.0)],
        );
        crate::engines::golden::assert_golden("strata_model_catalog", &report);
    }

    /// El mismo contrato con una tarjeta de 8 GB: los modelos que no caben
    /// enteros y van repartidos con la RAM (`shared`).
    #[test]
    fn el_catalogo_con_una_tarjeta_menor_deja_su_golden() {
        let report = report_of(
            CATALOG.iter().filter(|r| r.family == "inkling-2-mini"),
            facts(17.1, 8.6, Some(130.0)),
            &[card(0, "Radeon RX 6650 XT", 8.6)],
        );
        crate::engines::golden::assert_golden("strata_model_catalog_small_card", &report);
    }

    fn report_of<'a>(
        rows: impl Iterator<Item = &'a StrataModelRow>,
        facts: FitFacts,
        cards: &[StrataCardFact],
    ) -> StrataModelCatalogReportDto {
        let rows = rows
            .map(|r| StrataCatalogRowDto {
                family: r.family.to_string(),
                model: r.model.to_string(),
                label: r.label.to_string(),
                provider: r.provider.to_string(),
                download_gb: r.download_gb,
                extra_download_gb: r.extra_download_gb,
                download_total_gb: r.download_total_gb(),
                memory_criterion: describe_criterion(&r.memory),
                nvidia_only: r.nvidia_only,
                note: UiText::new(r.note_code),
                source: r.source.text(),
                fit: evaluate_fit(r, &facts),
                card_plan: plan_cards(documented_gpu_requirement_gb(r), cards),
            })
            .collect();
        StrataModelCatalogReportDto {
            schema_version: CATALOG_SCHEMA_VERSION,
            rows,
            facts,
            catalog_at_ms: 1_700_000_000_000,
        }
    }
}
