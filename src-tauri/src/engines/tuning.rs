//! Ajustes finos de un perfil: qué deja tocar cada motor y cómo llega al
//! arranque (decisión 107 de docs/ARCHITECTURE.md).
//!
//! # Qué es
//!
//! Una tabla por motor ([`Knob`]) es la única fuente de lo que se ofrece, de
//! sus límites y de su traducción a argumentos. La interfaz dibuja los
//! controles a partir de [`KnobDto`] y no sabe nada de flags. Un ajuste que
//! no está en el perfil es «automático»: no se emite nada y decide el motor.
//! La excepción son unos pocos de llama.cpp, donde ForJalAI elige lo que ha medido
//! ([`llama_args`] con un motor suyo, y lo que depende del equipo, en `llama.rs`).
//!
//! # Fuentes
//!
//! - Basalt: `docs/configuration/index.md` de la 0.7.2 (la versión probada).
//!   «Flash-Next only» es la arquitectura `qwen4exp`: en otra, el flag impide
//!   arrancar, y por eso no se ofrece.
//! - Strata: código y ayuda de la 0.2.34 instalada, y sus `docs/DETAILS.md`,
//!   `docs/INKLING_KV.md` y `docs/QWEN36.md`. Cada programa del motor admite
//!   flags distintos ([`StrataKind`]).
//! - llama.cpp: `tools/server/README.md` de la 1.2.0 (compilación b13368).
//!
//! # Cómo llegan a Strata
//!
//! Strata lee las opciones de la persona de la clave `user_args` de la run
//! config. ForJalAI no toca la que escribió Strata: escribe la suya, derivada,
//! en la carpeta del perfil ([`write_run_config`]) y arranca con ella. También
//! sin ajustes, si la de Strata deja la RAM sin usar ([`strain`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

use super::config::{KvCache, Severity, ValidationIssue};
use super::gguf::GgufInfo;
use super::model_families::{ModelFamily, family_by_id, recognize_pack};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

pub mod strain;

/// Ajustes de un perfil: identificador → valor elegido.
pub type Tuning = BTreeMap<String, Value>;

/// Ajuste que fija el contexto de un perfil de Strata.
pub const MAX_CONTEXT: &str = "maxContext";
/// Dónde viven los expertos.
pub const EXPERT_STORE: &str = "expertStore";
/// Expertos en RAM.
const EXPERT_RAM: &str = "expertRamGb";
/// Recordar los expertos más usados entre arranques.
const LEARN_EXPERTS: &str = "learnExperts";

/// Apartado del formulario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Context,
    Experts,
    Hardware,
    Speed,
    Service,
}

/// Control con el que se elige el valor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Control {
    Choice {
        options: &'static [&'static str],
    },
    Number {
        min: f64,
        max: f64,
        decimals: bool,
        /// Unidad que se enseña («GB», «MiB»…); vacía si no tiene.
        unit: &'static str,
    },
    Switch,
    /// Tarjetas, la principal primero.
    Cards {
        max: usize,
    },
}

/// A dónde va el valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum To {
    /// `--flag valor`.
    Flag(&'static str),
    /// Cada opción, sus argumentos.
    Args(&'static [(&'static str, &'static [&'static str])]),
    /// Clave de la run config de Strata.
    Key(&'static str),
    /// Tarjetas de Strata (clave `gpu` y las que dependen de ella).
    Cards,
    /// Archivo del mapa de expertos aprendido (lo pone quien arranca).
    Learned,
    /// Lo que se adelanta al escribir: dos ajustes de llama.cpp que van en la misma opción
    /// ([`llama_drafts`]).
    Drafts,
}

/// Un ajuste de un motor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knob {
    pub id: &'static str,
    group: Group,
    control: Control,
    to: To,
    /// Cambia las respuestas (precisión), no solo la velocidad o la memoria.
    changes_answers: bool,
    /// Solo vale con estas opciones de otro ajuste (`""` = sin elegir).
    only_with: Option<(&'static str, &'static [&'static str])>,
    /// Obligatorio cuando vale.
    required: bool,
    /// Flags incompatibles que se retiran de la configuración de partida.
    replaces: &'static [&'static str],
}

const fn knob(id: &'static str, group: Group, control: Control, to: To) -> Knob {
    Knob {
        id,
        group,
        control,
        to,
        changes_answers: false,
        only_with: None,
        required: false,
        replaces: &[],
    }
}

impl Knob {
    const fn changes_answers(mut self) -> Self {
        self.changes_answers = true;
        self
    }
    const fn only_with(mut self, id: &'static str, options: &'static [&'static str]) -> Self {
        self.only_with = Some((id, options));
        self
    }
    const fn required(mut self) -> Self {
        self.required = true;
        self
    }
    const fn replaces(mut self, flags: &'static [&'static str]) -> Self {
        self.replaces = flags;
        self
    }

    /// ¿Vale con el resto de lo elegido?
    fn applies(&self, tuning: &Tuning) -> bool {
        self.only_with.is_none_or(|(id, options)| {
            let chosen = tuning.get(id).and_then(Value::as_str).unwrap_or("");
            options.contains(&chosen)
        })
    }
}

const fn int(min: u32, max: u32, unit: &'static str) -> Control {
    Control::Number {
        min: min as f64,
        max: max as f64,
        decimals: false,
        unit,
    }
}

const fn decimal(min: u32, max: u32, unit: &'static str) -> Control {
    Control::Number {
        min: min as f64,
        max: max as f64,
        decimals: true,
        unit,
    }
}

const fn choice(options: &'static [&'static str]) -> Control {
    Control::Choice { options }
}

// ---------------------------------------------------------------------------
// Strata
// ---------------------------------------------------------------------------

/// Programa del motor que usa una run config: cada uno admite otros flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrataKind {
    /// `strata-inkling`.
    Inkling,
    /// `strata-hy4`.
    Hy4,
    /// `strata` con Qwen3.8 Flash-Next y sus variantes.
    FlashNext,
    /// `strata` con Qwen3.6 y Ornith (camino propio dentro del motor).
    Qwen36,
}

impl StrataKind {
    /// Por la arquitectura que declara la run config. `None` = una que esta
    /// tabla no conoce: no se ofrece ningún ajuste.
    pub fn of(config: &Value) -> Option<Self> {
        match config.get("arch")?.as_str()? {
            "inkling2_loop" => Some(Self::Inkling),
            "hy4flash" => Some(Self::Hy4),
            "qwen4exp" => Some(Self::FlashNext),
            "qwen35moe" => Some(Self::Qwen36),
            _ => None,
        }
    }

    fn knobs(self) -> &'static [Knob] {
        match self {
            Self::Inkling => STRATA_INKLING,
            Self::Hy4 => STRATA_HY4,
            Self::FlashNext => STRATA_FLASH_NEXT,
            Self::Qwen36 => STRATA_QWEN36,
        }
    }
}

const STRATA_CONTEXT: Knob = knob(
    MAX_CONTEXT,
    Group::Context,
    int(
        super::strata_service::CONTEXT_MIN_TOKENS,
        super::strata_service::CONTEXT_MAX_TOKENS,
        "tokens",
    ),
    To::Flag("--max-context"),
);
const STRATA_IDLE: Knob = knob(
    "idleUnloadS",
    Group::Service,
    int(0, 86_400, "s"),
    To::Key("idle_unload_s"),
);
const STRATA_VRAM_RESERVE: Knob = knob(
    "vramReserveMib",
    Group::Hardware,
    int(0, 65_536, "MiB"),
    To::Flag("--vram-reserve-mib"),
);
/// En los motores nativos Strata lo traduce a `--threads`.
const STRATA_THREADS: Knob = knob(
    "cpuThreads",
    Group::Hardware,
    int(1, 256, ""),
    To::Flag("--pool-workers"),
);
/// Inkling y Hy4: sin `--ssd-experts` los expertos van a la tarjeta y a la
/// RAM; con él, lo que no cabe se lee del disco al usarlo.
const STRATA_NATIVE_STORE: Knob = knob(
    EXPERT_STORE,
    Group::Experts,
    choice(&["ramSsd", "gpuSsd"]),
    To::Args(&[
        ("ramSsd", &["--ssd-experts"]),
        ("gpuSsd", &["--ssd-experts", "--ram-experts-gb", "0"]),
    ]),
)
.replaces(&["--ssd-experts"]);
const STRATA_NATIVE_VRAM: Knob = knob(
    "expertVramGb",
    Group::Experts,
    decimal(0, 512, "GB"),
    To::Flag("--vram-experts-gb"),
);
const STRATA_NATIVE_RAM: Knob = knob(
    EXPERT_RAM,
    Group::Experts,
    decimal(0, 2048, "GB"),
    To::Flag("--ram-experts-gb"),
)
.only_with(EXPERT_STORE, &["", "ramSsd"]);

const STRATA_INKLING: &[Knob] = &[
    STRATA_CONTEXT,
    knob(
        "kv",
        Group::Context,
        choice(&["fp16", "fp8", "k8v8", "k8v4"]),
        To::Flag("--kv"),
    )
    .changes_answers(),
    knob(
        "kvOffload",
        Group::Context,
        choice(&["on", "off"]),
        To::Flag("--kv-offload"),
    ),
    STRATA_NATIVE_STORE,
    STRATA_NATIVE_VRAM,
    STRATA_NATIVE_RAM,
    knob(
        "cards",
        Group::Hardware,
        Control::Cards { max: 4 },
        To::Cards,
    ),
    STRATA_VRAM_RESERVE,
    STRATA_THREADS,
    // «auto» no se ofrece: solo enciende el acelerador si antes lo midió el
    // lanzador propio de Strata (`inkling_probe`), y `serve` no lo mide.
    knob(
        "drafting",
        Group::Speed,
        choice(&["dflash2", "off"]),
        To::Key("drafting"),
    ),
    knob(
        "parallel",
        Group::Service,
        int(1, 64, ""),
        To::Key("parallel"),
    ),
    STRATA_IDLE,
];

const STRATA_HY4: &[Knob] = &[
    STRATA_CONTEXT,
    knob(
        "kv",
        Group::Context,
        choice(&["fp16", "int8"]),
        To::Flag("--kv"),
    )
    .changes_answers(),
    STRATA_NATIVE_STORE,
    STRATA_NATIVE_VRAM,
    STRATA_NATIVE_RAM,
    knob(
        "cards",
        Group::Hardware,
        Control::Cards { max: 4 },
        To::Cards,
    ),
    STRATA_THREADS,
    knob(
        "drafting",
        Group::Speed,
        // Encendido es lo normal en Hy4.
        choice(&["off"]),
        To::Key("drafting"),
    ),
    STRATA_IDLE,
];

const STRATA_FLASH_NEXT: &[Knob] = &[
    STRATA_CONTEXT,
    knob(
        "kv",
        Group::Context,
        choice(&["fp16", "int8", "k8v4", "q4_0"]),
        To::Flag("--kv"),
    )
    .changes_answers(),
    knob(
        "kvResident",
        Group::Context,
        int(20_480, 1_048_576, "tokens"),
        To::Flag("--kv-resident"),
    ),
    knob(
        EXPERT_STORE,
        Group::Experts,
        choice(&["resident", "ramSsd", "mapped"]),
        // Con «ramSsd» el argumento lo pone la cifra de `expertRamGb`.
        To::Args(&[
            ("resident", &["--resident-experts"]),
            ("ramSsd", &[]),
            ("mapped", &["--mmap-experts"]),
        ]),
    )
    .replaces(&[
        "--resident-experts",
        "--resident-budget-gib",
        "--mmap-experts",
        "--ssd-experts",
    ]),
    knob(
        EXPERT_RAM,
        Group::Experts,
        int(1, 2048, "GiB"),
        To::Flag("--resident-budget-gib"),
    )
    .only_with(EXPERT_STORE, &["ramSsd"])
    .required(),
    knob(
        "expertSlots",
        Group::Experts,
        int(1024, 1_048_576, ""),
        To::Flag("--expert-cache"),
    ),
    knob(LEARN_EXPERTS, Group::Experts, Control::Switch, To::Learned),
    knob(
        "pleIo",
        Group::Experts,
        choice(&["direct", "ram"]),
        To::Flag("--ple-io"),
    ),
    knob(
        "cards",
        Group::Hardware,
        Control::Cards { max: 8 },
        To::Cards,
    ),
    STRATA_VRAM_RESERVE,
    STRATA_THREADS,
    knob(
        "drafting",
        Group::Speed,
        choice(&["mtp", "dflash2", "off"]),
        To::Key("drafting"),
    ),
    knob(
        "prefill",
        Group::Speed,
        choice(&["auto:16384", "auto:32768", "4096", "2048"]),
        To::Flag("--prefill"),
    ),
    knob(
        "parallel",
        Group::Service,
        int(1, 8, ""),
        To::Key("parallel"),
    ),
    STRATA_IDLE,
];

const STRATA_QWEN36: &[Knob] = &[
    STRATA_CONTEXT,
    knob(
        "kv",
        Group::Context,
        choice(&["fp16", "fp8"]),
        To::Flag("--kv"),
    )
    .changes_answers(),
    // Con dos tarjetas usa otro reparto (`--peer-device`) que aquí no se
    // ofrece.
    knob(
        "cards",
        Group::Hardware,
        Control::Cards { max: 1 },
        To::Cards,
    ),
    knob(
        "parallel",
        Group::Service,
        int(1, 8, ""),
        To::Key("parallel"),
    ),
    STRATA_IDLE,
];

// ---------------------------------------------------------------------------
// Basalt
// ---------------------------------------------------------------------------

/// Los que admite cualquier modelo.
const BASALT_ALL: &[Knob] = &[
    knob(
        "spec",
        Group::Speed,
        int(0, 16, "tokens"),
        To::Flag("--spec"),
    ),
    knob(
        "conversationCacheMib",
        Group::Service,
        int(0, 1_048_576, "MiB"),
        To::Flag("--conversation-cache-mib"),
    ),
    knob(
        "conversationDiskMib",
        Group::Service,
        int(0, 16_777_216, "MiB"),
        To::Flag("--conversation-cache-disk-mib"),
    ),
    knob(
        "idleUnloadS",
        Group::Service,
        int(0, 86_400, "s"),
        To::Flag("--idle-unload"),
    ),
];

const BASALT_EXPERT_RAM: Knob = knob(
    EXPERT_RAM,
    Group::Experts,
    int(1, 2048, "GiB"),
    To::Flag("--resident-budget-gib"),
);

/// Solo la arquitectura `qwen4exp` (Flash-Next y Qwen4-35B-A3B).
const BASALT_QWEN4EXP: &[Knob] = &[
    knob(
        EXPERT_STORE,
        Group::Experts,
        choice(&["resident", "mapped"]),
        To::Args(&[
            ("resident", &["--resident-experts"]),
            ("mapped", &["--mmap-experts"]),
        ]),
    ),
    BASALT_EXPERT_RAM.only_with(EXPERT_STORE, &["", "resident"]),
    knob(LEARN_EXPERTS, Group::Experts, Control::Switch, To::Learned),
    knob(
        "adaptSwaps",
        Group::Experts,
        int(0, 4096, ""),
        To::Flag("--adapt-swaps"),
    ),
    knob(
        "prefill",
        Group::Speed,
        choice(&["auto:8192", "auto:16384", "auto:32768"]),
        To::Flag("--prefill"),
    ),
    knob(
        "prefillCpuShare",
        Group::Speed,
        decimal(0, 1, ""),
        To::Flag("--prefill-cpu-share"),
    ),
];

const BASALT_DRAFTER: Knob = knob(
    "drafter",
    Group::Speed,
    choice(&["dflash2", "mtp"]),
    To::Flag("--drafter"),
);

/// Ajustes de Basalt para una familia (`None` = modelo sin reconocer: solo
/// los que admite cualquiera).
pub fn basalt_knobs(family: Option<&ModelFamily>) -> Vec<Knob> {
    let mut knobs = Vec::new();
    if let Some(family) = family {
        if family.architecture == "qwen4exp" {
            knobs.extend_from_slice(BASALT_QWEN4EXP);
        } else if family.experts_in_ram {
            knobs.push(BASALT_EXPERT_RAM);
        }
        if family.id == "qwen4-35b-a3b" {
            knobs.push(BASALT_DRAFTER);
        }
    }
    knobs.extend_from_slice(BASALT_ALL);
    knobs
}

/// Formatos de `--kv` que admite cada familia (`docs/configuration/index.md`
/// §Context and KV cache, 0.7.2). Las que no están no los documentan.
const BASALT_KV: &[(&str, &[KvCache])] = {
    use KvCache::*;
    &[
        ("qwen38-flash-next", &[Fp16, Int8, Nvfp4, Q4_0, K8V4]),
        ("qwen4-35b-a3b", &[Fp16, Int8, Nvfp4, Q4_0, K8V4]),
        ("deepseek41", &[Fp8, Fp16]),
        ("qwen38-27b", &[Fp16, Int8, Nvfp4]),
        ("qwen36-35b-a3b", &[Fp16, Int8, Nvfp4]),
        ("hy4-flash", &[Fp16, Fp8]),
        ("inkling2", &[Fp16, Fp8, Int8, Nvfp4]),
        ("ernie55", &[Fp8, Fp16]),
    ]
};

/// Familia de un archivo `.basalt`, por su nombre documentado.
pub fn basalt_family(model_path: &Path) -> Option<&'static ModelFamily> {
    let stem = model_path.file_stem()?.to_str()?;
    family_by_id(recognize_pack(stem)?.family)
}

/// Lo que se puede ajustar en un modelo de Basalt.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasaltTuningDto {
    /// Nombre del modelo reconocido (`None` = no se reconoce el archivo).
    pub model: Option<&'static str>,
    pub knobs: Vec<KnobDto>,
    /// Formatos de `--kv` que admite (`None` = no se sabe: todos).
    pub kv: Option<&'static [KvCache]>,
    /// ¿Tiene tabla n-gram (`--ple-io`)?
    pub ple_io: bool,
    /// Contexto más largo que documenta el modelo.
    pub max_context: Option<u32>,
}

fn basalt_options(family: Option<&ModelFamily>) -> BasaltTuningDto {
    BasaltTuningDto {
        model: family.map(|family| family.model),
        knobs: basalt_knobs(family)
            .iter()
            .map(|knob| knob.dto(None))
            .collect(),
        kv: family.and_then(|family| {
            BASALT_KV
                .iter()
                .find(|(id, _)| *id == family.id)
                .map(|(_, formats)| *formats)
        }),
        ple_io: family.is_some_and(|family| family.ple_io),
        max_context: family.map(|family| family.max_context),
    }
}

/// Comando IPC de [`basalt_options`]: solo mira el nombre del archivo.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn basalt_tuning_options(model_path: String) -> BasaltTuningDto {
    basalt_options(basalt_family(Path::new(&model_path)))
}

// ---------------------------------------------------------------------------
// llama.cpp
// ---------------------------------------------------------------------------

/// Con qué opciones de «dónde viven los expertos» hay expertos en la RAM.
const LLAMA_EXPERTS_IN_RAM: &[&str] = &["allRam", "layersRam"];
const LLAMA_PARALLEL: &str = "parallel";
const LLAMA_IDLE: &str = "idleUnloadS";

const LLAMA_CONTEXT: Knob = knob(
    MAX_CONTEXT,
    Group::Context,
    int(LLAMA_CONTEXT_MIN, 1_048_576, "tokens"),
    To::Flag("--ctx-size"),
);
const LLAMA_CONTEXT_MIN: u32 = 1_024;

/// Solo los modelos con expertos.
const LLAMA_MOE: &[Knob] = &[
    knob(
        "moeStore",
        Group::Experts,
        choice(LLAMA_EXPERTS_IN_RAM),
        // Con «layersRam» el argumento lo pone la cifra de `moeLayers`.
        To::Args(&[("allRam", &["--cpu-moe"]), ("layersRam", &[])]),
    ),
    knob(
        "moeLayers",
        Group::Experts,
        int(1, 999, ""),
        To::Flag("--n-cpu-moe"),
    )
    .only_with("moeStore", &["layersRam"])
    .required(),
    knob(
        "moeCacheMib",
        Group::Experts,
        int(1, 1_048_576, "MiB"),
        To::Flag("--moe-cache-mib"),
    )
    .only_with("moeStore", LLAMA_EXPERTS_IN_RAM),
    knob(
        "moeCacheCpuShare",
        Group::Experts,
        decimal(0, 1, ""),
        To::Flag("--moe-cache-cpu-share"),
    )
    .only_with("moeStore", LLAMA_EXPERTS_IN_RAM),
];

pub(crate) const DRAFTING: &str = "drafting";
/// Adelantar palabras con una pieza hecha para ese modelo (MTP), que él mismo
/// comprueba. Unos la llevan dentro y otros en un archivo aparte (T12): solo se
/// ofrece si está.
const LLAMA_DRAFT: Knob = knob(DRAFTING, Group::Speed, choice(&["mtp", "off"]), To::Drafts);
/// Familias en las que se ha medido que compensa; en las demás hay que
/// encenderlo. Con llama.cpp b13368, en tokens por segundo:
///
/// - Qwen3.8 27B Q4_K_M entre una RTX 3060 de 12 GB y la RAM (2026-12-22): de 7,1 a
///   entre 9,2 y 12,2.
/// - Gemma 4 E4B Q4_0 en una RX 6650 XT de 8 GB (2026-12-26): de 63 a 96.
const LLAMA_DRAFT_MEASURED: &[&str] = &["qwen35", "gemma4"];

pub(crate) const REPEATS: &str = "repeats";
/// Adelantar los trozos que ya han salido en la conversación, que el modelo
/// comprueba (T12). No descarga nada y ocupa 16 MB. Sirve al reescribir un archivo
/// con pocos cambios; en texto normal no adelanta nada y va igual ([`REPEATS_AFTER`]).
const LLAMA_REPEATS: Knob = knob(REPEATS, Group::Speed, choice(&["on", "off"]), To::Drafts);

const LLAMA_LOAD: &str = "loadMode";
/// Cuántos tokens seguidos tienen que coincidir para adelantar los siguientes. El motor trae 24, y
/// con eso basta citar una frase de lo que se tiene delante para que crea que va a copiarlo todo:
/// escribiendo sobre un texto, gpt-oss perdía entre un 3 y un 13 %, y Ornith hasta un 11 %. Con 48
/// van igual que sin adelantar nada, y devolver un archivo sigue yendo entre 1,5 y 5 veces más
/// rápido (cinco archivos y seis modelos en una RX 6650 XT, b13368, 2026-12-26).
const REPEATS_AFTER: &str = "48";
pub(crate) const LLAMA_THREADS: &str = "cpuThreads";
/// Con cuántos hilos lee. Sin decirlo, con los mismos que escribe.
pub(crate) const LLAMA_READ_THREADS: &str = "readThreads";
/// Cuánto texto lee de una vez.
pub(crate) const READ_BLOCK: &str = "promptBatch";
/// Con qué precisión se guarda la conversación.
pub(crate) const KV: &str = "kv";

const LLAMA_ALL: &[Knob] = &[
    knob(
        KV,
        Group::Context,
        choice(&["q8_0", "q4_0"]),
        To::Args(&[
            (
                "q8_0",
                &["--cache-type-k", "q8_0", "--cache-type-v", "q8_0"],
            ),
            (
                "q4_0",
                &["--cache-type-k", "q4_0", "--cache-type-v", "q4_0"],
            ),
        ]),
    )
    .changes_answers(),
    knob(
        "kvOffload",
        Group::Context,
        choice(&["on", "off"]),
        To::Args(&[("on", &["--kv-offload"]), ("off", &["--no-kv-offload"])]),
    ),
    knob(
        LLAMA_CARD_LAYERS,
        Group::Hardware,
        int(0, 999, ""),
        To::Flag("--gpu-layers"),
    ),
    knob(
        LLAMA_RESERVE,
        Group::Hardware,
        int(0, 65_536, "MiB"),
        To::Flag("--fit-target"),
    ),
    knob(
        LLAMA_THREADS,
        Group::Hardware,
        int(1, 256, ""),
        To::Flag("--threads"),
    ),
    knob(
        LLAMA_READ_THREADS,
        Group::Hardware,
        int(1, 256, ""),
        To::Flag("--threads-batch"),
    ),
    knob(
        LLAMA_LOAD,
        Group::Hardware,
        choice(&["none", "mmap", "mlock", "dio"]),
        To::Flag("--load-mode"),
    ),
    knob(
        READ_BLOCK,
        Group::Speed,
        // No puede pasar del bloque lógico, que por defecto es 2048.
        int(32, 2_048, "tokens"),
        To::Flag("--ubatch-size"),
    ),
    knob(
        LLAMA_PARALLEL,
        Group::Service,
        int(1, 64, ""),
        To::Flag("--parallel"),
    ),
    knob(
        "conversationCacheMib",
        Group::Service,
        int(0, 1_048_576, "MiB"),
        To::Flag("--cache-ram"),
    ),
    knob(
        LLAMA_IDLE,
        Group::Service,
        int(0, 86_400, "s"),
        To::Flag("--sleep-idle-seconds"),
    ),
];

/// Ajustes de llama.cpp para un modelo.
fn llama_knobs(model: &GgufInfo) -> Vec<Knob> {
    let mut context = LLAMA_CONTEXT;
    if let Some(longest) = model.context_length.filter(|n| *n >= LLAMA_CONTEXT_MIN) {
        context.control = int(LLAMA_CONTEXT_MIN, longest, "tokens");
    }
    let mut knobs = vec![context];
    if model.expert_count.is_some() {
        knobs.extend_from_slice(LLAMA_MOE);
    }
    if has_draft(model) {
        knobs.push(LLAMA_DRAFT);
    }
    knobs.push(LLAMA_REPEATS);
    knobs.extend_from_slice(LLAMA_ALL);
    knobs
}

/// ¿Está la pieza que adelanta palabras, dentro del modelo o en su archivo?
fn has_draft(model: &GgufInfo) -> bool {
    model.own_draft || model.draft_file.is_some()
}

pub fn llama_options(model: &GgufInfo) -> Vec<KnobDto> {
    llama_knobs(model)
        .iter()
        .map(|knob| knob.dto(None))
        .collect()
}

pub fn validate_llama(model: &GgufInfo, tuning: &Tuning) -> Vec<ValidationIssue> {
    validate(&llama_knobs(model), tuning)
}

/// Como [`known_to_strata`], para llama.cpp.
pub fn known_to_llama(tuning: &Tuning) -> bool {
    tuning.len() <= MAX_ENTRIES
        && tuning.keys().all(|id| {
            id == MAX_CONTEXT
                || [LLAMA_MOE, LLAMA_ALL, &[LLAMA_DRAFT, LLAMA_REPEATS]]
                    .iter()
                    .any(|knobs| knobs.iter().any(|knob| knob.id == id))
        })
}

/// ¿Pide leer el modelo del disco, a propósito? Entonces no hace falta que
/// quepa en memoria.
pub fn llama_reads_from_disk(tuning: &Tuning) -> bool {
    tuning.get(LLAMA_LOAD).and_then(Value::as_str) == Some("mmap")
}

/// ¿Está en automático cómo se lee el modelo del disco?
pub fn llama_load_is_automatic(tuning: &Tuning) -> bool {
    !tuning.contains_key(LLAMA_LOAD)
}

/// ¿Puede elegir ForJalAI con cuántos hilos se lee? No, si se han elegido los de
/// escribir: quien deja unos pocos para el modelo quiere los demás para otra cosa.
pub fn llama_read_threads_are_automatic(tuning: &Tuning) -> bool {
    !tuning.contains_key(LLAMA_READ_THREADS) && !tuning.contains_key(LLAMA_THREADS)
}

/// Cuánto piensa Inkling 2 si no se le pide nada. Su plantilla dice que mucho (0,9
/// de 1) y Strata lo arranca en «poco»: igual aquí, para que el mismo modelo
/// conteste parecido con los dos motores (T11). «A fondo» se sigue pudiendo pedir.
const LLAMA_INKLING_ARGS: &[&str] = &["--reasoning-effort", "low"];

/// ¿Adelanta los trozos que se repiten? `own` = el motor lo instaló ForJalAI, que en automático
/// lo enciende.
pub(crate) fn llama_repeats(tuning: &Tuning, own: bool) -> bool {
    let chosen = tuning.get(REPEATS).and_then(Value::as_str);
    chosen.map_or(own, |it| it == "on")
}

/// ¿Adelanta palabras con la pieza del modelo? `None` = no la tiene.
pub(crate) fn llama_drafting(model: &GgufInfo, tuning: &Tuning, own: bool) -> Option<bool> {
    let measured = LLAMA_DRAFT_MEASURED.contains(&model.architecture.as_str());
    let chosen = tuning.get(DRAFTING).and_then(Value::as_str);
    has_draft(model).then(|| chosen.map_or(own && measured, |it| it == "mtp"))
}

/// Lo que adelanta el motor al escribir: lo elegido y, en lo que está en automático,
/// lo que ForJalAI enciende si el motor es suyo (`own`). Va todo en una sola opción.
fn llama_drafts(model: &GgufInfo, tuning: &Tuning, own: bool) -> Vec<String> {
    let own_piece = llama_drafting(model, tuning, own) == Some(true);
    let repeats = llama_repeats(tuning, own);
    let types: Vec<&str> = [(own_piece, "draft-mtp"), (repeats, "ngram-mod")]
        .into_iter()
        .filter_map(|(on, kind)| on.then_some(kind))
        .collect();
    if types.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["--spec-type".to_string(), types.join(",")];
    // Otro motor puede tener otro nombre para esta: ahí, lo que traiga.
    if repeats && own {
        args.extend(["--spec-ngram-mod-n-match", REPEATS_AFTER].map(str::to_string));
    }
    if let Some(file) = model.draft_file.as_ref().filter(|_| own_piece) {
        args.extend([
            "--spec-draft-model".to_string(),
            file.to_string_lossy().into_owned(),
        ]);
    }
    args
}

/// Reparto pedido a mano entre la tarjeta y la RAM. Lo que falta lo decide el
/// motor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LlamaSplit {
    /// Capas en la tarjeta (la salida cuenta como una más).
    pub card_layers: Option<u32>,
    /// De cuántas capas, desde la primera, se quedan los expertos en la RAM.
    pub ram_expert_layers: u32,
    /// Copia de los expertos más usados en la tarjeta.
    pub expert_cache_bytes: u64,
    /// ¿La conversación va con su capa a la tarjeta?
    pub conversation_on_card: bool,
    pub context_tokens: Option<u32>,
    /// Lo que ocupa la conversación respecto de 16 bits.
    pub conversation_scale: f64,
}

/// `None` = no se ha tocado el reparto: el motor lo ajusta a la memoria.
pub fn llama_split(tuning: &Tuning) -> Option<LlamaSplit> {
    let amount = |id: &str| tuning.get(id).and_then(Value::as_u64);
    let count = |id: &str| amount(id).and_then(|n| u32::try_from(n).ok());
    let choice = |id: &str| tuning.get(id).and_then(Value::as_str);
    let card_layers = count(LLAMA_CARD_LAYERS);
    let ram_expert_layers = match choice("moeStore") {
        Some("allRam") => u32::MAX,
        Some("layersRam") => count("moeLayers").unwrap_or(0),
        _ => 0,
    };
    if card_layers.is_none() && ram_expert_layers == 0 {
        return None;
    }
    Some(LlamaSplit {
        card_layers,
        ram_expert_layers,
        expert_cache_bytes: amount("moeCacheMib").unwrap_or(0).saturating_mul(1 << 20),
        conversation_on_card: choice("kvOffload") != Some("off"),
        context_tokens: count(MAX_CONTEXT),
        conversation_scale: match choice("kv") {
            Some("q8_0") => 0.5,
            Some("q4_0") => 0.25,
            _ => 1.0,
        },
    })
}

pub(crate) const LLAMA_RESERVE: &str = "vramReserveMib";
pub(crate) const LLAMA_CARD_LAYERS: &str = "gpuLayers";
/// Ajustes con los que se reparte a mano. Con cualquiera de ellos el motor ya
/// no ajusta el reparto a la memoria.
const LLAMA_MANUAL_SPLIT: &[&str] = &[
    LLAMA_CARD_LAYERS,
    "moeStore",
    "moeLayers",
    "moeCacheMib",
    "moeCacheCpuShare",
    "kvOffload",
];
/// Los demás que cambian cuánta memoria se usa.
const LLAMA_MEMORY: &[&str] = &[MAX_CONTEXT, KV, READ_BLOCK, LLAMA_RESERVE];

/// Los mismos ajustes con el reparto en automático y, si no se eligió otra
/// cosa, `reserve_mib` libres en la tarjeta.
pub fn llama_proposed(tuning: &Tuning, reserve_mib: u32) -> Tuning {
    let mut proposed = tuning.clone();
    proposed.retain(|id, _| !LLAMA_MANUAL_SPLIT.contains(&id.as_str()));
    proposed
        .entry(LLAMA_RESERVE.to_string())
        .or_insert_with(|| json!(reserve_mib));
    proposed
}

/// MiB que se dejan libres en la tarjeta. `None` = los que decida el motor.
pub fn llama_reserve(tuning: &Tuning) -> Option<u64> {
    tuning.get(LLAMA_RESERVE)?.as_u64()
}

/// Contexto elegido. `None` = lo decide el motor.
pub fn llama_context(tuning: &Tuning) -> Option<u32> {
    u32::try_from(tuning.get(MAX_CONTEXT)?.as_u64()?).ok()
}

/// Los mismos ajustes con otro contexto y, si se pide, con la conversación en 8
/// bits (T8, fase 2c).
pub(crate) fn llama_with_context(tuning: &Tuning, tokens: u32, eight_bits: bool) -> Tuning {
    let mut changed = tuning.clone();
    changed.insert(MAX_CONTEXT.to_string(), json!(tokens));
    if eight_bits {
        changed.insert(KV.to_string(), json!("q8_0"));
    }
    changed
}

/// ¿Se guarda la conversación con toda su precisión?
pub(crate) fn llama_full_precision(tuning: &Tuning) -> bool {
    !tuning.contains_key(KV)
}

/// Cuánto texto lee de una vez, si se ha elegido.
pub(crate) fn llama_read_block(tuning: &Tuning) -> Option<u64> {
    tuning.get(READ_BLOCK)?.as_u64()
}

/// Solo los argumentos que cambian cuánta memoria se usa: los del servicio no
/// los admiten las demás herramientas de llama.cpp.
pub fn llama_memory_args(model: &GgufInfo, tuning: &Tuning) -> Vec<String> {
    let mut chosen = tuning.clone();
    chosen.retain(|id, _| {
        [LLAMA_MANUAL_SPLIT, LLAMA_MEMORY]
            .iter()
            .any(|ids| ids.contains(&id.as_str()))
    });
    flag_args(&llama_knobs(model), &chosen)
}

/// Argumentos de llama-server de unos ajustes YA validados.
///
/// `own` = el motor lo instaló ForJalAI, que entonces enciende lo que ha medido en lo que
/// está en automático. Otro puede no conocer la opción, y no arrancaría.
pub fn llama_args(model: &GgufInfo, tuning: &Tuning, own: bool) -> Vec<String> {
    let mut chosen = tuning.clone();
    // «0 = nunca» es lo que hace el motor sin la opción; un 0 lo rechaza.
    if chosen.get(LLAMA_IDLE).and_then(Value::as_f64) == Some(0.0) {
        chosen.remove(LLAMA_IDLE);
    }
    let mut args = flag_args(&llama_knobs(model), &chosen);
    // Con un número fijo de conversaciones el motor reparte el contexto entre
    // ellas; así lo comparten, como en automático.
    if chosen.contains_key(LLAMA_PARALLEL) {
        args.push("--kv-unified".to_string());
    }
    args.extend(llama_drafts(model, tuning, own));
    if own && model.architecture.starts_with("inkling2") {
        args.extend(LLAMA_INKLING_ARGS.iter().map(|arg| arg.to_string()));
    }
    args
}

// ---------------------------------------------------------------------------
// Contrato con la interfaz
// ---------------------------------------------------------------------------

/// Un ajuste tal como lo dibuja la interfaz (los textos los pone ella, por
/// `id` y por opción).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnobDto {
    pub id: &'static str,
    pub group: Group,
    pub control: Control,
    pub changes_answers: bool,
    pub only_with: Option<OnlyWithDto>,
    pub required: bool,
    /// Lo que usa hoy la configuración de partida, si lo dice.
    pub current: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlyWithDto {
    pub id: &'static str,
    pub options: &'static [&'static str],
}

impl Knob {
    fn dto(&self, config: Option<&Value>) -> KnobDto {
        KnobDto {
            id: self.id,
            group: self.group,
            control: self.control,
            changes_answers: self.changes_answers,
            only_with: self
                .only_with
                .map(|(id, options)| OnlyWithDto { id, options }),
            required: self.required,
            current: config.and_then(|config| self.current(config)),
        }
    }

    /// Valor de la run config de partida (con lo que la persona haya puesto
    /// en su `user_args`).
    fn current(&self, config: &Value) -> Option<Value> {
        let args = effective_args(config);
        let group = |flag: &str| args.iter().find(|group| group[0] == flag);
        match self.to {
            To::Flag(flag) => {
                let text = group(flag)?.get(1)?;
                match self.control {
                    Control::Number { .. } => text.parse::<f64>().ok().map(number),
                    _ => Some(json!(text)),
                }
            }
            To::Args(options) => options
                .iter()
                .filter(|(_, wanted)| {
                    !wanted.is_empty()
                        && groups(wanted.iter().map(|arg| arg.to_string()))
                            .iter()
                            .all(|wanted| args.iter().any(|have| same_args(have, wanted)))
                })
                .max_by_key(|(_, wanted)| wanted.len())
                .map(|(id, _)| *id)
                .or_else(|| group("--resident-budget-gib").map(|_| "ramSsd"))
                .map(|id| json!(id)),
            To::Key(key) => config.get(key).filter(|value| !value.is_null()).cloned(),
            To::Cards => {
                let mut cards = match config.get("gpu")? {
                    Value::Array(cards) => cards.clone(),
                    one @ Value::Number(_) => vec![one.clone()],
                    _ => return None,
                };
                // Strata pone la principal al final.
                if cards.is_empty() {
                    return None;
                }
                cards.rotate_right(1);
                Some(Value::Array(cards))
            }
            To::Learned => config
                .get("expert_profile_save")
                .is_some()
                .then_some(json!(true)),
            // Solo de llama.cpp, que no tiene run config.
            To::Drafts => None,
        }
    }
}

/// ¿La misma opción con el mismo valor? («0.00» y «0» son lo mismo.)
fn same_args(have: &[String], wanted: &[String]) -> bool {
    have.len() == wanted.len()
        && have.iter().zip(wanted).all(|(a, b)| {
            a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(a), Ok(b)) if a == b)
        })
}

/// Ajustes de una run config de Strata.
pub fn strata_options(config: &Value) -> Vec<KnobDto> {
    StrataKind::of(config).map_or_else(Vec::new, |kind| {
        kind.knobs()
            .iter()
            .map(|knob| knob.dto(Some(config)))
            .collect()
    })
}

// ---------------------------------------------------------------------------
// Validación
// ---------------------------------------------------------------------------

/// Tope de ajustes de un perfil (un archivo manipulado no crece sin límite).
const MAX_ENTRIES: usize = 64;

/// Valida lo elegido contra los ajustes que admite el modelo. Cada hallazgo
/// señala su campo como `tuning.<id>`.
fn validate(knobs: &[Knob], tuning: &Tuning) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    let mut push = |id: &str, code: &str, message: UiText| {
        issues.push(ValidationIssue {
            field: format!("tuning.{id}"),
            code: code.to_string(),
            message,
            severity: Severity::Error,
        });
    };
    for (id, value) in tuning.iter().take(MAX_ENTRIES) {
        let Some(knob) = knobs
            .iter()
            .find(|knob| knob.id == id && knob.applies(tuning))
        else {
            push(
                id,
                "tuningNotOffered",
                UiText::new("tuning.issue.notOffered").text("id", id.clone()),
            );
            continue;
        };
        match check_value(&knob.control, value) {
            Ok(()) => {}
            Err(message) => push(id, "tuningInvalid", message),
        }
    }
    for knob in knobs {
        if knob.required && knob.applies(tuning) && !tuning.contains_key(knob.id) {
            push(
                knob.id,
                "tuningRequired",
                UiText::new("tuning.issue.required"),
            );
        }
    }
    issues
}

fn check_value(control: &Control, value: &Value) -> Result<(), UiText> {
    let wrong = || UiText::new("tuning.issue.wrongValue");
    match control {
        Control::Choice { options } => value
            .as_str()
            .filter(|chosen| options.contains(chosen))
            .map(|_| ())
            .ok_or_else(wrong),
        Control::Switch => value
            .as_bool()
            .filter(|on| *on)
            .map(|_| ())
            .ok_or_else(wrong),
        Control::Number {
            min, max, decimals, ..
        } => {
            let number = value.as_f64().ok_or_else(wrong)?;
            if !decimals && number.fract() != 0.0 {
                return Err(wrong());
            }
            if number < *min || number > *max {
                return Err(UiText::new("tuning.issue.outOfRange")
                    .num("minimum", *min)
                    .num("maximum", *max));
            }
            Ok(())
        }
        Control::Cards { max } => {
            let cards = cards_of(value).ok_or_else(wrong)?;
            let mut unique = cards.clone();
            unique.sort_unstable();
            unique.dedup();
            if cards.is_empty() || unique.len() != cards.len() {
                return Err(wrong());
            }
            if cards.len() > *max {
                return Err(UiText::new("tuning.issue.tooManyCards").int("maximum", *max as u32));
            }
            Ok(())
        }
    }
}

fn cards_of(value: &Value) -> Option<Vec<u32>> {
    value
        .as_array()?
        .iter()
        .map(|card| card.as_u64().and_then(|card| u32::try_from(card).ok()))
        .collect()
}

pub fn validate_basalt(model_path: &Path, tuning: &Tuning) -> Vec<ValidationIssue> {
    if tuning.is_empty() {
        return Vec::new();
    }
    validate(&basalt_knobs(basalt_family(model_path)), tuning)
}

pub fn validate_strata(config: &Value, tuning: &Tuning) -> Vec<ValidationIssue> {
    if tuning.is_empty() {
        return Vec::new();
    }
    validate(
        StrataKind::of(config).map_or(&[], StrataKind::knobs),
        tuning,
    )
}

/// Comprobación de un perfil guardado sin mirar su run config: identificadores
/// que existan en algún motor de Strata. Con el archivo a mano valida
/// [`validate_strata`].
pub fn known_to_strata(tuning: &Tuning) -> bool {
    tuning.len() <= MAX_ENTRIES
        && tuning.keys().all(|id| {
            [STRATA_INKLING, STRATA_HY4, STRATA_FLASH_NEXT, STRATA_QWEN36]
                .iter()
                .any(|knobs| knobs.iter().any(|knob| knob.id == id))
        })
}

// ---------------------------------------------------------------------------
// Traducción al arranque
// ---------------------------------------------------------------------------

/// Número JSON sin decimales sobrantes.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9e15 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn argument(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(n) => n
            .as_f64()
            .map_or_else(|| n.to_string(), |n| number(n).to_string()),
        other => other.to_string(),
    }
}

/// Argumentos de los ajustes que van como flags, en el orden de la tabla.
fn flag_args(knobs: &[Knob], tuning: &Tuning) -> Vec<String> {
    let mut args = Vec::new();
    for knob in knobs {
        let Some(value) = tuning.get(knob.id) else {
            continue;
        };
        match knob.to {
            To::Flag(flag) => args.extend([flag.to_string(), argument(value)]),
            To::Args(options) => {
                let chosen = value.as_str().unwrap_or_default();
                if let Some((_, extra)) = options.iter().find(|(id, _)| *id == chosen) {
                    args.extend(extra.iter().map(|arg| arg.to_string()));
                }
            }
            To::Key(_) | To::Cards | To::Learned | To::Drafts => {}
        }
    }
    args
}

/// Argumentos de Basalt de unos ajustes YA validados. El mapa aprendido lo
/// añade quien arranca, que sabe dónde se guarda ([`learned_map`]).
pub fn basalt_args(model_path: &Path, tuning: &Tuning) -> Vec<String> {
    flag_args(&basalt_knobs(basalt_family(model_path)), tuning)
}

/// Cada cuántos minutos, como mínimo, guarda el motor el mapa aprendido (entre
/// respuestas). Por defecto son 10 y al salir, pero ForJalAI para los motores a
/// la fuerza: el guardado de la salida no llega a ocurrir.
pub const LEARNED_MAP_EVERY_MIN: u32 = 1;

/// ¿Se recuerdan los expertos más usados?
pub fn learns_experts(tuning: &Tuning) -> bool {
    tuning.get(LEARN_EXPERTS) == Some(&json!(true))
}

/// Archivo del mapa aprendido: uno por modelo dentro de la carpeta del
/// perfil (el de un modelo no sirve para otro).
pub fn learned_map(profile_dir: &Path, model: &Path) -> PathBuf {
    let stem = model
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    profile_dir.join(format!("expertos-{stem}.bin"))
}

/// ¿Lee del disco, a propósito, los expertos que no caben? Entonces la regla
/// de «tiene que caber en memoria» no se aplica. `mapped` no cuenta: ahí la
/// memoria la gestiona Windows, y es lo que bloqueó un equipo real.
pub fn streams_from_disk(tuning: &Tuning) -> bool {
    matches!(
        tuning.get(EXPERT_STORE).and_then(Value::as_str),
        Some("ramSsd" | "gpuSsd")
    )
}

/// RAM pedida para expertos, en GB decimales (`None` = la decide el motor).
pub fn expert_ram_gb(kind: Option<StrataKind>, tuning: &Tuning) -> Option<f64> {
    let amount = tuning.get(EXPERT_RAM)?.as_f64()?;
    // Flash-Next la pide en GiB.
    Some(match kind {
        Some(StrataKind::FlashNext) => amount * 1.073_741_824,
        _ => amount,
    })
}

/// Separa una lista de argumentos en grupos: cada opción con sus valores.
fn groups(args: impl IntoIterator<Item = String>) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    for arg in args {
        match out.last_mut() {
            Some(group) if !arg.starts_with("--") => group.push(arg),
            _ => out.push(vec![arg]),
        }
    }
    out
}

fn arg_list(config: &Value, key: &str) -> Vec<Vec<String>> {
    groups(
        config
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(argument),
    )
}

/// `args` con `user_args` por encima, como los combina Strata.
fn effective_args(config: &Value) -> Vec<Vec<String>> {
    let user = arg_list(config, "user_args");
    let mut out = arg_list(config, "args");
    out.retain(|group| !user.iter().any(|mine| mine[0] == group[0]));
    out.extend(user);
    out
}

/// Claves de tarjetas que otra elección deja sin sentido (las mismas que
/// retira `strata launch` al elegir tarjetas).
const CARD_KEYS: &[&str] = &[
    "gpu_roles",
    "gpu_cards",
    "gpu_none",
    "gpu_order",
    "hip_ordinal",
    "layer_split",
];

/// ¿Hay que arrancar con una run config propia? Con ajustes, sí. Sin ellos, solo si la de Strata deja
/// la RAM sin usar (decisión 199).
pub fn needs_own_run_config(config: &Value, tuning: &Tuning) -> bool {
    !tuning.is_empty() || strain::leaves_ram_unused(config)
}

/// Run config derivada: la de Strata más los ajustes YA validados, y usando la RAM.
/// `learned` = archivo del mapa de expertos.
fn derive_run_config(config: &Value, tuning: &Tuning, learned: &Path) -> Value {
    let mut derived = combine(config, tuning, learned);
    strain::use_the_ram(&mut derived);
    derived
}

/// La de Strata con los ajustes por encima.
fn combine(config: &Value, tuning: &Tuning, learned: &Path) -> Value {
    let Some(kind) = StrataKind::of(config) else {
        return config.clone();
    };
    let mut derived = config.clone();
    let ours = groups(flag_args(kind.knobs(), tuning));
    let chosen = || {
        kind.knobs()
            .iter()
            .filter(|knob| tuning.contains_key(knob.id))
    };
    let replaced: Vec<&str> = chosen()
        .flat_map(|knob| knob.replaces.iter().copied())
        .collect();
    let flat = |groups: Vec<Vec<String>>| json!(groups.concat());

    // `args` conserva sus valores: si faltara en ella una opción que está en
    // `args_written`, Strata creería que la persona la quitó y descartaría la
    // de `user_args`. Solo salen las incompatibles, de las dos listas.
    let mut args = arg_list(config, "args");
    args.retain(|group| !replaced.contains(&group[0].as_str()));
    let mut user = arg_list(config, "user_args");
    user.retain(|group| {
        !replaced.contains(&group[0].as_str()) && !ours.iter().any(|mine| mine[0] == group[0])
    });
    user.extend(ours);
    derived["args"] = flat(args.clone());
    derived["args_written"] = flat(args);
    derived["user_args"] = flat(user);

    for knob in chosen() {
        let value = &tuning[knob.id];
        match knob.to {
            To::Key(key) => derived[key] = value.clone(),
            To::Cards => {
                let mut cards = cards_of(value).unwrap_or_default();
                if let Some(object) = derived.as_object_mut() {
                    for key in CARD_KEYS {
                        object.remove(*key);
                    }
                }
                if let [only] = cards[..] {
                    derived["gpu"] = json!(only);
                } else {
                    // La principal, la primera aquí, va la última en Strata.
                    cards.rotate_left(1);
                    derived["gpu"] = json!(cards);
                    if kind == StrataKind::FlashNext {
                        derived["layer_split"] = json!("auto");
                    }
                }
                derived["gpus_asked"] = json!(true);
            }
            To::Learned => {
                derived["expert_profile_save"] = json!(learned.to_string_lossy());
                derived["expert_profile_save_every"] = json!(LEARNED_MAP_EVERY_MIN);
            }
            To::Flag(_) | To::Args(_) | To::Drafts => {}
        }
    }
    derived
}

/// Escribe en `profile_dir` la run config derivada y devuelve su ruta.
///
/// Strata puede completar el archivo (por ejemplo, con lo que mide al
/// arrancar). Para no perderlo, solo se reescribe si cambia lo que ForJalAI
/// escribiría, que se guarda al lado.
pub fn write_run_config(
    profile_dir: &Path,
    source: &Path,
    config: &Value,
    tuning: &Tuning,
) -> std::io::Result<PathBuf> {
    let name = source
        .file_name()
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    // Mismo nombre: Strata saca de él el nombre corto del modelo.
    let target = profile_dir.join(name);
    let written = target.with_extension("forjal");
    let derived = derive_run_config(config, tuning, &learned_map(profile_dir, source));
    let text = serde_json::to_string_pretty(&derived)?;
    std::fs::create_dir_all(profile_dir)?;
    if target.is_file() && std::fs::read_to_string(&written).is_ok_and(|before| before == text) {
        return Ok(target);
    }
    let temp = target.with_extension("tmp");
    std::fs::write(&temp, &text)?;
    std::fs::rename(&temp, &target)?;
    std::fs::write(&written, &text)?;
    Ok(target)
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("tuning.issue.notOffered", &[("id", ParamKind::Text)]),
    UiCode::new("tuning.issue.wrongValue", &[]),
    UiCode::new(
        "tuning.issue.outOfRange",
        &[
            ("minimum", ParamKind::Number),
            ("maximum", ParamKind::Number),
        ],
    ),
    UiCode::new("tuning.issue.tooManyCards", &[("maximum", ParamKind::Int)]),
    UiCode::new("tuning.issue.required", &[]),
];

#[cfg(test)]
mod tests;
