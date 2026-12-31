//! Configuración guiada (T1.6): del motor instalado al chat, sin configurar
//! nada a mano.
//!
//! # Qué es
//!
//! Un asistente de 3 pasos (motor → modelo → revisar y arrancar) que PROPONE
//! una configuración de perfil según el hardware real del equipo y la
//! instalación/modelo elegidos, con una explicación y un nivel de certeza por
//! valor. Al confirmar, crea un perfil NUEVO mediante el store existente
//! (nunca sobrescribe ni modifica un perfil existente).
//!
//! # Regla de oro: solo opciones documentadas
//!
//! Todos los valores propuestos salen de la documentación EMPAQUETADA en la
//! instalación de Basalt 0.7.2 (leída de solo lectura: `README.md`,
//! `docs/configuration/index.md`, `docs/configuration/gpus.md`,
//! `docs/running.md`, `docs/models/index.md`, changelogs). Ninguna cifra de
//! arquitectura del modelo se inventa: lo que la documentación no permite
//! calcular (la caché KV por token) se declara y se usa el valor por defecto
//! prudente documentado. Ver la decisión 70 de `docs/ARCHITECTURE.md`.
//!
//! # Núcleo puro ([`propose`])
//!
//! [`propose`] recibe HECHOS (hechos del sistema T1.4B/C, requisitos del
//! acelerador del manifiesto, instalación y modelo elegidos, puerto libre ya
//! elegido) y devuelve valores del perfil + explicación + certeza de cada
//! uno. No toca el disco ni la red: así se prueba con hechos FICTICIOS en
//! tabla (ver las pruebas de este módulo).
//!
//! # Capa de E/S acotada
//!
//! - [`scan_models`]: descubrimiento de SOLO LECTURA de archivos `.basalt` en
//!   las rutas de modelo de los perfiles guardados, las carpetas elegidas con
//!   el diálogo seguro (validadas por Rust) y la carpeta de modelos de la app
//!   (`app_local_data_dir()/models`, que puede faltar). MISMO ámbito
//!   endurecido y mismos límites que T1.2; nunca se desciende por puntos de
//!   reanálisis y los enlaces omitidos se declaran.
//! - `guided_setup_suggest`: hechos reales + instalación + modelo → propuesta
//!   completa (incluida la comprobación de «Lista para usarse» reutilizando
//!   [`super::dependencies::check_batch`], el MISMO chequeo de T1.4C).
//! - `guided_setup_confirm`: crea el perfil NUEVO (nombre único garantizado)
//!   con [`super::ipc::create_profile`]; nunca sobrescribe.
//!
//! # Lo que este módulo NO hace
//!
//! - No descarga modelos (llegará más adelante; se declara en la interfaz).
//! - No ejecuta ningún programa (ni el motor, ni Python): todo es lectura de
//!   archivos, hechos del sistema, la tabla TCP del kernel y una lectura
//!   acotada de la cabecera del archivo del modelo.
//! - No adivina la familia del modelo: la reconoce SOLO por coincidencia
//!   EXACTA del nombre del archivo con un paquete documentado (tabla
//!   embebida en [`super::model_families`], versión Basalt 0.7.2). Sin
//!   coincidencia rige el comportamiento prudente de T1.6 (nunca por
//!   parecido; declarado en las decisiones 70 y 71).
//!
//! # T1.6B: familia reconocida y memoria en 3 niveles
//!
//! Con familia reconocida, [`propose`] usa los valores documentados de su
//! guía (KV recomendado, contexto por escalones redondos que caben, `ple-io`
//! si el disco lo exige) y calcula el reparto de memoria en 3 niveles
//! (VRAM / RAM / SSD) con veredicto de 4 niveles, ETIQUETADO como estimación
//! ([`GuidedMemoryPlan`]). El tipo del disco y su espacio los aporta el sondeo
//! de volúmenes ([`crate::system::real::probe_volume_at`], sysinfo ya
//! existente). Sin familia, la salida es IDÉNTICA a T1.6 (camino protegido).

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::config::{EngineProfile, ExpertCache, GpuMode, GpuSelection, KvCache, PleIo};
use super::manifest::{Accelerator, Arch, Os};
use super::model_families::{KvBytesUnit, ModelFamily, SectionTotals};
use super::system_facts::{ModelHeaderCheck, ModelHeaderEvidence, ModelSection, VolumeKind};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Núcleo puro: tipos de la propuesta
// ---------------------------------------------------------------------------

/// Nivel de certeza de un valor propuesto. Catálogo cerrado (lo consume la
/// interfaz para explicarlo sin jerga):
/// - `Documented`: el valor o su regla salen de la documentación del motor.
/// - `Estimated`: se deriva de hechos de ESTE equipo (estimación declarada).
/// - `PrudentDefault`: lo elige la app con criterio prudente cuando la
///   documentación no lo prescribe (nombre, puerto, estrategia de selección).
/// - `MachineFact` (CORRECCIÓN 2 de T1.6B): HECHO DEL EQUIPO medido o leído
///   de solo lectura de ESTA máquina (ejecutable, Python, modelo, tamaños de
///   sección, espacio libre del disco): no es «documentado por el motor» ni
///   una estimación; es lo que el equipo reporta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Certainty {
    Documented,
    Estimated,
    PrudentDefault,
    MachineFact,
}

/// Un valor propuesto con su explicación, su certeza y su evidencia
/// documental. `field` usa los nombres de campo del perfil (camelCase), para
/// que la interfaz lo asocie al control editable del modo avanzado. Etiqueta,
/// valor y explicación son textos con código (T3b 4b-2): los redacta el front
/// en el idioma de la interfaz; `evidence` es una cita y no se traduce.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedEntry {
    pub field: String,
    pub label: UiText,
    /// Valor propuesto en forma legible (la interfaz lo pinta junto a la
    /// explicación; el valor editable real viaja en `profile`).
    pub value: UiText,
    pub explanation: UiText,
    pub certainty: Certainty,
    /// Fuente de la decisión (documento empaquetado de Basalt 0.7.2, hecho
    /// del equipo o decisión de la app; nunca una cifra inventada).
    pub evidence: UiText,
}

/// GPU detectada tal como la aporta el sondeo de T1.4B (contrato reducido que
/// consume el núcleo puro).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuidedGpuInput {
    /// Índice nativo del sondeo (NVML). La documentación del motor numera las
    /// tarjetas «as `nvidia-smi` numbers them»; la equivalencia de orden con
    /// el índice NVML se DECLARA como supuesto (no verificable sin ejecutar).
    pub index: u32,
    pub name: Option<String>,
    pub vendor_nvidia: bool,
    /// VRAM dedicada total en bytes (solo memoria de tipo `Vram`; la unificada
    /// no es VRAM dedicada). `None` = no legible.
    pub vram_bytes: Option<u64>,
    /// Compute capability en forma «M.m» tal cual la reporta la fuente.
    pub compute_capability: Option<String>,
    /// Versión MAYOR de la API CUDA del driver (nunca número de driver).
    pub cuda_driver_api: Option<u32>,
}

/// GPU excluida de la selección, con el motivo técnico (avanzado) y el motivo
/// llano (sencillo).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedGpuExclusion {
    pub index: u32,
    pub name: Option<String>,
    pub reason: UiText,
    pub simple_reason: UiText,
}

/// Selección de GPUs resultante de la propuesta.
#[derive(Debug, Clone, PartialEq)]
pub struct GuidedGpuSelection {
    /// Índices elegidos (orden ascendente; el primero es la tarjeta principal
    /// según la documentación del motor). Vacío = `Auto` (el motor decide).
    pub selected: Vec<u32>,
    pub excluded: Vec<GuidedGpuExclusion>,
    /// Modo multi-GPU propuesto: `Some(Peer)` con 2+ tarjetas elegidas (la
    /// documentación lo recomienda para tarjetas iguales de 16 GB), `None`
    /// con 0-1 (el motor RECHAZA el modo con una sola tarjeta).
    pub mode: Option<GpuMode>,
    /// ¿La detección de GPUs NVIDIA concluyó? (si no, la ausencia de GPUs no
    /// prueba que no las haya).
    pub conclusive: bool,
}

/// Estimación de memoria (ETIQUETADA como estimación; ninguna cifra es una
/// medida). `kv_per_token_known`: en T1.6 era `false` (la documentación no da
/// una cifra de caché KV por token válida para TODOS los modelos); desde
/// T1.6B es `true` cuando la familia reconocida documenta una cifra de KV
/// convertible a POR POSICIÓN para el KV propuesto (por posición directa, o
/// por celda × capas de atención documentadas; corrección T1.6B: la unidad
/// importa —una cifra por celda NO es una posición—). Se alinea con el
/// veredicto del plan [`GuidedMemoryPlan`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedFit {
    /// ¿El modelo cabe CLARAMENTE? (pesos ≈ tamaño del archivo ≤ memoria
    /// utilizable estimada). `true` también cuando no se pudo estimar (nunca
    /// se afirma «no cabe» sin evidencia), pero entonces [`Self::estimate`]
    /// lo declara.
    pub fits: bool,
    pub weights_bytes: Option<u64>,
    /// VRAM total de las tarjetas elegidas (solo si TODAS la reportan).
    pub vram_total_bytes: Option<u64>,
    pub ram_available_bytes: Option<u64>,
    /// Memoria utilizable estimada: VRAM + RAM disponibles − margen de
    /// reservas propuestas.
    pub usable_bytes: Option<u64>,
    pub kv_per_token_known: bool,
    /// Frase llana del veredicto (la muestra el modo sencillo).
    pub summary: UiText,
    /// Declaración de la fórmula y de lo que no se pudo calcular.
    pub estimate: UiText,
}

/// Nivel del reparto de memoria (VRAM / RAM / SSD). ETIQUETADO: las cifras
/// son estimaciones declaradas (T1.6B).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanLevel {
    /// Tarjetas gráficas (pesos/expertos, KV residente y reservas).
    Vram,
    /// Memoria del equipo (expertos que no caben en tarjetas, KV que se
    /// desborda, checkpoint-pool y ram-reserve).
    Ram,
    /// Disco donde vive el modelo (tabla n-gram leída con `ple-io direct`).
    Ssd,
}

/// Un nivel del reparto de memoria, con su cifra estimada, su evidencia y su
/// certeza (T1.6B).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedPlanLevel {
    pub level: PlanLevel,
    /// Qué vive en este nivel (frase legible, sin jerga en el modo sencillo).
    pub description: UiText,
    /// Bytes estimados asignados a este nivel; `None` = no estimable (se
    /// declara, nunca se rellena con suposiciones).
    pub bytes: Option<u64>,
    /// Evidencia documental del reparto (documento empaquetado de Basalt
    /// 0.7.2 o hecho del equipo; nunca una cifra inventada).
    pub evidence: UiText,
    pub certainty: Certainty,
}

/// Veredicto del encaje en 4 niveles (T1.6B), ETIQUETADO como estimación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FitVerdict {
    /// Cabe entero en las tarjetas elegidas.
    Cards,
    /// Necesita tarjetas + RAM (diseño documentado).
    CardsRam,
    /// Necesita tarjetas + RAM + lectura desde SSD (solo si la familia
    /// documenta la lectura desde disco).
    CardsRamDisk,
    /// Claramente no cabe (más grande que la memoria libre del equipo).
    DoesNotFit,
    /// No se pudo estimar: no se afirma que quepa ni que no quepa.
    Unknown,
}

/// Reparto de memoria en 3 niveles (VRAM / RAM / SSD) con veredicto (T1.6B).
/// Solo existe para familias RECONOCIDAS: sin coincidencia exacta de nombre,
/// rige el comportamiento prudente de T1.6 (sin plan de niveles).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedMemoryPlan {
    /// Los tres niveles (VRAM, RAM, SSD), cada uno con su cifra estimada.
    pub levels: Vec<GuidedPlanLevel>,
    pub verdict: FitVerdict,
    /// Frase llana del veredicto (el modo sencillo la muestra).
    pub verdict_simple: UiText,
    /// Declaración de la fórmula y de lo que NO se pudo calcular (certeza
    /// «estimado»: ninguna cifra es una medida).
    pub estimate: UiText,
    /// T2 — Bytes de expertos + caché de conversación que la colocación por
    /// secciones deja en la memoria del equipo (sin reservas, sin
    /// checkpoint-pool y sin la tabla n-gram). `None` = sin colocación por
    /// secciones o sin cifra. No viaja por IPC: lo usa el recomendador para
    /// la rapidez relativa (la tabla n-gram leída del disco es el modo normal
    /// documentado, no un desbordamiento).
    #[serde(skip)]
    pub model_in_ram_bytes: Option<u64>,
}

/// Propuesta completa: perfil + entradas explicadas + veredicto de memoria +
/// selección de GPUs + resumen llano + avisos.
#[derive(Debug, Clone, PartialEq)]
pub struct GuidedProposal {
    /// Valores del perfil propuesto (el `id` lo asigna el store al crear; el
    /// `name` es legible y la confirmación lo hace único).
    pub profile: EngineProfile,
    pub entries: Vec<GuidedEntry>,
    pub fit: GuidedFit,
    /// Familia RECONOCIDA por coincidencia exacta del nombre del archivo con
    /// un paquete documentado (T1.6B); `None` = sin coincidencia (comportamiento
    /// prudente de T1.6, nunca se adivina una familia).
    pub family: Option<&'static ModelFamily>,
    /// Reparto de memoria en 3 niveles (T1.6B); solo para familias reconocidas
    /// (`None` = comportamiento prudente de T1.6). ETIQUETADO como estimación.
    pub memory_plan: Option<GuidedMemoryPlan>,
    pub gpu: GuidedGpuSelection,
    /// Frases llanas para el modo sencillo (sin jerga: nada de «KV»,
    /// «compute capability», «puerto» ni «venv»).
    pub simple_summary: Vec<UiText>,
    pub warnings: Vec<UiText>,
}

/// Hechos de entrada del núcleo puro (todo opcional es «desconocido
/// declarado»: nunca se rellena con suposiciones).
#[derive(Debug, Clone)]
pub struct GuidedProposalInput<'a> {
    /// Nombre visible del motor (lo aporta el registro de T1.1).
    pub engine_display_name: &'a str,
    pub exe_path: &'a Path,
    pub model_path: &'a Path,
    /// Nombre del archivo del modelo sin extensión. Sirve para el nombre
    /// legible Y para reconocer la familia por coincidencia EXACTA con un
    /// paquete documentado (T1.6B); sin coincidencia, modo prudente.
    pub model_name: &'a str,
    /// Tamaño del archivo del modelo en bytes; `None` = no legible. Los
    /// pesos se estiman como ese tamaño (ETIQUETADO como estimación).
    pub model_size_bytes: Option<u64>,
    /// Resultado de leer la cabecera del archivo `.basalt` (T1.6B y su
    /// CORRECCIÓN 2): evidencia adicional de paquete Basalt v2 + tamaños por
    /// sección de la tabla documentada (la capa de E/S la lee acotada a 64 KiB;
    /// el núcleo puro solo la consume). `sections` ausente = sin tamaños
    /// (declarado en `sections_note`).
    pub model_header: ModelHeaderEvidence,
    /// Tipo del volumen donde vive el archivo del modelo (T1.6B): `None` =
    /// desconocido (declarado, nunca se fuerza un tipo). Lo aporta el sondeo
    /// de discos (sysinfo, ya existente).
    pub model_disk_kind: Option<VolumeKind>,
    /// Espacio libre del volumen donde vive el modelo en bytes (T1.6B);
    /// `None` = no determinable (declarado).
    pub model_disk_free_bytes: Option<u64>,
    /// Versión CANDIDATA inferida de la instalación (nunca prueba definitiva).
    pub engine_version: Option<&'a str>,
    /// Intérprete Python derivado de la instalación (la `.venv` que dejó la
    /// preparación de T1.5B); `None` = no derivable.
    pub python_path: Option<&'a Path>,
    /// ¿Ese intérprete existe en disco?
    pub python_exists: bool,
    pub gpus: &'a [GuidedGpuInput],
    pub nvidia_conclusive: bool,
    pub ram_available_bytes: Option<u64>,
    /// Requisitos del acelerador del paquete del manifiesto para esta
    /// plataforma; `None` = manifiesto no disponible (se declara y no se
    /// filtra por acelerador).
    pub accelerator: Option<&'a Accelerator>,
    /// Puerto libre elegido por la app (la capa de E/S lo comprueba contra la
    /// tabla TCP del sistema reutilizando la misma comprobación del preflight).
    pub port: u16,
}

// ---------------------------------------------------------------------------
// Núcleo puro: constantes propuestas (todas con fuente documental)
// ---------------------------------------------------------------------------

/// Contexto por defecto documentado del motor para TODOS los modelos
/// (`docs/configuration/index.md` §Context and KV cache: «8,192 context»;
/// `docs/models/index.md`: «default 8,192» por modelo).
const DEFAULT_CONTEXT_TOKENS: u32 = 8192;
/// Reserva de VRAM propuesta: la reserva por modelo que la documentación da a
/// la familia Flash-Next (`docs/configuration/index.md` §Expert cache and
/// memory: «700 on Flash-Next»); el perfil necesita un valor explícito, así
/// que se propone ese valor prudente (ajustable en avanzado).
const VRAM_RESERVE_PROPOSED_MIB: u32 = 700;
/// Reserva de RAM propuesta: valor por defecto documentado
/// (`docs/configuration/index.md` y `docs/running.md` §Memory floors:
/// «default 2048»).
pub(crate) const RAM_RESERVE_PROPOSED_MIB: u32 = 2048;
/// Reserva peer propuesta: valor por defecto documentado
/// (`docs/configuration/gpus.md` §Two 16 GB cards: «default 600 MiB»).
const PEER_RESERVE_PROPOSED_MIB: u32 = 600;
/// Tokens por «página» para la frase llana del modo sencillo. Es una
/// aproximación DECLARADA de legibilidad (la tarea la da como referencia:
/// «32.000 tokens (unas 50 páginas)» ≈ 640 tokens/página), no una cifra del
/// motor.
const TOKENS_PER_PAGE: u32 = 640;
/// Reserva de RAM del checkpoint-pool propuesta: valor por defecto
/// documentado (`docs/configuration/index.md` §Conversation cache:
/// `checkpoint-pool-mib` «4096», RAM page-locked que los checkpoints de todos
/// los slots comparten, retenida desde el inicio). Es un coste de RAM REAL del
/// plan de 3 niveles (T1.6B), no una cifra inventada.
pub(crate) const CHECKPOINT_POOL_MIB: u32 = 4096;
/// Escalones redondos de contexto para la propuesta (T1.6B): el MAYOR
/// escalón ≤ máximo de la familia cuyo KV cabe en el plan. La tarea los da
/// como referencia («32K, 64K, 128K, 256K…»): potencias de 2 a partir de
/// 32 Ki. No son cifras del motor (el motor admite cualquier valor hasta el
/// máximo de la familia); son escalones legibles para la propuesta.
const CONTEXT_LADDER: &[u32] = &[32_768, 65_536, 131_072, 262_144, 524_288, 1_048_576];

// ---------------------------------------------------------------------------
// Núcleo puro: la propuesta
// ---------------------------------------------------------------------------

/// Propone la configuración a partir de HECHOS (no toca el disco ni la red).
/// Cada valor lleva su explicación, su certeza y su evidencia; lo que la
/// documentación no permite calcular se declara (nunca se inventa).
pub fn propose(input: &GuidedProposalInput<'_>) -> GuidedProposal {
    let mut warnings: Vec<UiText> = Vec::new();

    // ── Selección de GPUs ──────────────────────────────────────────────
    let gpu = select_gpus(input, &mut warnings);

    // ── Valores propuestos (todos con fuente documental) ───────────────
    let selected_cards = match gpu.selected.len() {
        0 => GpuSelection::Auto,
        1 => GpuSelection::Cards {
            cards: vec![gpu.selected[0]],
        },
        _ => GpuSelection::Cards {
            cards: gpu.selected.clone(),
        },
    };

    let name = proposed_name(input);
    let python_path = input.python_path.map(Path::to_path_buf);
    if input.python_path.is_none() {
        warnings.push(UiText::new("guided.warning.pythonNotDerived"));
    } else if !input.python_exists {
        warnings.push(
            UiText::new("guided.warning.pythonMissing").text(
                "path",
                input
                    .python_path
                    .expect("alguno derivado")
                    .display()
                    .to_string(),
            ),
        );
    }

    // ── Familia del modelo (T1.6B): coincidencia EXACTA del nombre del
    // archivo con un paquete documentado. Sin coincidencia: modo prudente
    // (T1.6), nunca se adivina una familia por parecido.
    let family = super::model_families::recognize_pack(input.model_name)
        .and_then(|pack| super::model_families::family_by_id(pack.family));
    declare_model_header(&input.model_header, family.is_some(), &mut warnings);
    declare_model_disk(input, &mut warnings);

    // ── Valores documentados de la familia (T1.6B) ─────────────────────
    // Sin familia: los valores prudentes de T1.6 (idénticos byte a byte).
    let (kv, ple_io) = match family {
        Some(family) => family_profile_values(input, family, &mut warnings),
        None => (KvCache::Fp16, None),
    };

    // ── Hechos del plan de memoria (T1.6B): habitaciones por nivel ─────
    let math = plan_math(input, &gpu, family);

    // ── Colocación (CORRECCIÓN 2 de T1.6B): tamaños de sección REALES
    // (hechos del equipo, leídos de la cabecera documentada) clasificados
    // por los roles documentados de la familia → política de VELOCIDAD del
    // modo sencillo. Sin roles documentados o sin tamaños legibles: camino
    // prudente de estimación por tamaño de archivo (declarado).
    let ngram_in_ram = ple_io == Some(PleIo::Ram);
    let sectioned_totals: Option<SectionTotals> =
        match (family, input.model_header.sections.as_deref()) {
            (Some(family), Some(sections)) if !family.section_roles.is_empty() => {
                Some(family.section_totals(sections))
            }
            _ => None,
        };
    let placement: Option<Placement> = match (&sectioned_totals, family) {
        (Some(totals), Some(family)) => Some(propose_placement_sectioned(
            &math,
            family,
            kv,
            totals,
            ngram_in_ram,
            &mut warnings,
        )),
        _ => None,
    };

    // ── Contexto y kv-resident: la colocación por secciones ya los elige
    // (política de velocidad); sin ella, el camino prudente de T1.6B (el MAYOR
    // escalón redondo ≤ máximo de la familia cuyo KV POR POSICIÓN cabe en la
    // habitación; kv-resident con mínimo documentado si el contexto no cabe en
    // tarjetas). Sin familia: el defecto documentado (modo prudente de T1.6).
    let (max_context, kv_resident) = match (&placement, family) {
        (Some(placement), _) => (placement.max_context, placement.kv_resident),
        (None, Some(family)) => propose_context_and_resident(&math, family, kv, &mut warnings),
        (None, None) => (DEFAULT_CONTEXT_TOKENS, 0),
    };

    let profile = EngineProfile {
        id: String::new(),
        name: name.clone(),
        exe_path: input.exe_path.to_path_buf(),
        python_path: python_path.clone(),
        model_path: input.model_path.to_path_buf(),
        port: input.port,
        max_context,
        gpu: selected_cards,
        gpu_mode: gpu.mode,
        gpu_share: Vec::new(),
        peer_reserve_mib: PEER_RESERVE_PROPOSED_MIB,
        kv,
        kv_resident,
        expert_cache: ExpertCache::Auto,
        vram_reserve_mib: VRAM_RESERVE_PROPOSED_MIB,
        ram_reserve_mib: RAM_RESERVE_PROPOSED_MIB,
        resident_experts: false,
        parallel: 1,
        slot_full_context: false,
        ple_io,
        tuning: Default::default(),
    };

    // ── Estimación de memoria (ETIQUETADA como estimación) ─────────────
    let mut fit = estimate_memory(input, &gpu, &mut warnings);

    // ── Reparto de memoria en 3 niveles (T1.6B): solo familias reconocidas ──
    let memory_plan = family.map(|family| {
        build_memory_plan(
            input,
            family,
            &math,
            max_context,
            kv_resident,
            kv,
            placement.as_ref(),
            sectioned_totals.as_ref(),
            ngram_in_ram,
        )
    });

    // Con familia reconocida, el veredicto del plan es la autoridad única del
    // encaje (el `fit` de T1.6 se alinea con él; sin familia, `fit` queda
    // exactamente como en T1.6).
    if let Some(plan) = &memory_plan {
        fit.fits = plan.verdict != FitVerdict::DoesNotFit;
        fit.summary = plan.verdict_simple.clone();
        fit.estimate = plan.estimate.clone();
        if let Some(family) = family {
            fit.kv_per_token_known = family.kv_bytes_per_token(kv).is_some();
        }
    }

    // ── Entradas explicadas (una por valor propuesto) ──────────────────
    let entries = build_entries(&gpu, &profile, &fit, family);

    // ── Resumen llano (modo sencillo, sin jerga) ───────────────────────
    let simple_summary = build_simple_summary(input, &gpu, &fit, memory_plan.as_ref(), max_context);

    GuidedProposal {
        profile,
        entries,
        fit,
        family,
        memory_plan,
        gpu,
        simple_summary,
        warnings,
    }
}

/// Nombre legible propuesto: «Motor versión · nombre-del-modelo» (la versión
/// es la CANDIDATA inferida de la instalación; si no hay, se omite).
fn proposed_name(input: &GuidedProposalInput<'_>) -> String {
    let mut name = String::from(input.engine_display_name);
    if let Some(version) = input.engine_version {
        name.push(' ');
        name.push_str(version);
    }
    if !input.model_name.trim().is_empty() {
        name.push_str(" · ");
        name.push_str(input.model_name.trim());
    }
    name
}

// ---------------------------------------------------------------------------
// Núcleo puro: familia reconocida, plan de memoria en 3 niveles (T1.6B)
// ---------------------------------------------------------------------------

/// Declara (como aviso) el resultado de la cabecera del archivo del modelo
/// (T1.6B y CORRECCIÓN 2). La cabecera es EVIDENCIA ADICIONAL acotada (magia
/// `BASALTMF` + versión 2 y tabla de secciones, documentada en
/// `docs/model-file.md`); el reconocimiento de la familia es por el NOMBRE
/// (coincidencia exacta). Si la cabecera no verifica, se declara (el archivo
/// puede estar corrupto o renombrado; el motor lo verificará al arrancar) pero
/// la familia reconocida por nombre se conserva. Si la tabla de secciones no
/// pudo leerse o validar, se declara y el plan NO afirma tamaños por sección.
fn declare_model_header(
    header: &ModelHeaderEvidence,
    family_recognized: bool,
    warnings: &mut Vec<UiText>,
) {
    if !family_recognized {
        // Sin familia reconocida la cabecera no aporta evidencia de modelo:
        // solo se declara si no se pudo comprobar (honestidad).
        return;
    }
    match header.check {
        ModelHeaderCheck::Verified => {}
        ModelHeaderCheck::Truncated => {
            warnings.push(UiText::new("guided.warning.headerTruncated"));
        }
        ModelHeaderCheck::Unrecognized => {
            warnings.push(UiText::new("guided.warning.headerUnrecognized"));
        }
        ModelHeaderCheck::NotChecked => {
            warnings.push(UiText::new("guided.warning.headerNotChecked"));
        }
    }
    // CORRECCIÓN 2: tamaños por sección ausentes → declarado (el plan usará
    // la estimación por tamaño de archivo, nunca tamaños que no pudo leer).
    if let Some(note) = &header.sections_note {
        warnings.push(UiText::new("guided.warning.sectionSizes").ui("note", note.clone()));
    }
}

/// Declara (como aviso) el tipo y el espacio del disco donde vive el modelo
/// (T1.6B). Lo que no se pueda determinar se declara (desconocido, nunca se
/// fuerza un tipo). El uso del dato (ple-io) vive en [`family_profile_values`].
fn declare_model_disk(input: &GuidedProposalInput<'_>, warnings: &mut Vec<UiText>) {
    if input.model_disk_kind.is_none() {
        warnings.push(UiText::new("guided.warning.diskKind"));
    }
    if input.model_disk_free_bytes.is_none() {
        warnings.push(UiText::new("guided.warning.diskFree"));
    }
}

/// Valores de perfil documentados de una familia reconocida (T1.6B): el KV
/// propuesto (recomendado por la guía si lo hay; si no, el defecto
/// documentado) y el `ple-io` que el disco exige. Devuelve `(kv, ple_io)`.
///
/// `ple-io` solo se fija cuando la documentación lo exige o la familia lo
/// documenta Y el disco lo requiere:
/// - disco mecánico (HDD) → `ram` (la documentación lo exige: «A rotational
///   disk needs ram») + aviso;
/// - disco SSD o tipo desconocido → `None` (el motor usa su defecto
///   documentado `direct`; el plan lo declara).
fn family_profile_values(
    input: &GuidedProposalInput<'_>,
    family: &ModelFamily,
    warnings: &mut Vec<UiText>,
) -> (KvCache, Option<PleIo>) {
    let kv = family.proposed_kv();
    let ple_io = if family.ple_io {
        match input.model_disk_kind {
            Some(VolumeKind::Hdd) => {
                warnings.push(UiText::new("guided.warning.hddNeedsRam"));
                Some(PleIo::Ram)
            }
            Some(VolumeKind::Ssd) => None,
            None => None,
        }
    } else {
        None
    };
    (kv, ple_io)
}

/// Habitación de memoria por nivel del plan (T1.6B). Cada campo `Option` es
/// «no determinable» (declarado, nunca se rellena con suposiciones). Las
/// cifras son ESTIMACIONES: pesos ≈ tamaño del archivo, reservas documentadas.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PlanMath {
    /// VRAM total de las tarjetas elegidas (solo si TODAS la reportan).
    vram_total: Option<u64>,
    /// Reserva de VRAM total propuesta (principal + peer por tarjeta extra).
    vram_reserve_total: u64,
    /// Habitación de VRAM utilizable (VRAM total − reservas). `None` si la
    /// VRAM total no es determinable o la selección es Auto.
    vram_room: Option<u64>,
    /// Pesos estimados (≈ tamaño del archivo del modelo).
    weights: Option<u64>,
    /// Pesos que caben en las tarjetas (≈ min(pesos, habitación VRAM)).
    weights_on_cards: Option<u64>,
    /// Expertos que se quedan en RAM (pesos − habitación VRAM) si la familia
    /// documenta nivel de expertos en RAM; 0 si caben todos; `None` si no es
    /// determinable.
    experts_in_ram: Option<u64>,
    /// Habitación de VRAM para el KV tras los pesos.
    kv_room_vram: Option<u64>,
    /// RAM disponible del equipo.
    ram_available: Option<u64>,
    /// Reserva de RAM total propuesta (ram-reserve + checkpoint-pool).
    ram_reserve_total: u64,
    /// Habitación de RAM utilizable (RAM disponible − reservas). `None` si la
    /// RAM disponible no es determinable.
    ram_room: Option<u64>,
    /// Habitación de RAM para el KV tras los expertos residentes.
    kv_room_ram: Option<u64>,
    /// Tarjetas elegidas en la selección (para la frase llana del reparto).
    selected_count: usize,
    /// ¿Los hechos bastan para un veredicto de encaje? (pesos + VRAM + RAM).
    conclusive: bool,
}

/// Calcula la habitación de memoria por nivel a partir de los hechos (T1.6B).
/// Núcleo PURO: no toca disco ni red. Las reservas propuestas son las
/// documentadas (VRAM 700 MiB por tarjeta principal, peer 600 MiB por tarjeta
/// extra, RAM 2048 MiB + checkpoint-pool 4096 MiB).
fn plan_math(
    input: &GuidedProposalInput<'_>,
    gpu: &GuidedGpuSelection,
    family: Option<&ModelFamily>,
) -> PlanMath {
    let weights = input.model_size_bytes;

    // VRAM total: solo si TODAS las tarjetas elegidas la reportan (misma
    // política que T1.6). Con selección Auto (0 elegidas) no hay VRAM
    // atribuible a la selección.
    let vram_total = if gpu.selected.is_empty() {
        None
    } else {
        let known = input
            .gpus
            .iter()
            .filter(|g| gpu.selected.contains(&g.index));
        let all_known = known.clone().all(|g| g.vram_bytes.is_some());
        if all_known {
            known.filter_map(|g| g.vram_bytes).reduce(|a, b| a + b)
        } else {
            None
        }
    };

    // Reserva de VRAM total: principal (700) + peer (600) por cada tarjeta
    // elegida más allá de la principal.
    let extra_cards = gpu.selected.len().saturating_sub(1) as u64;
    let vram_reserve_total = (VRAM_RESERVE_PROPOSED_MIB as u64) * 1024 * 1024
        + extra_cards * (PEER_RESERVE_PROPOSED_MIB as u64) * 1024 * 1024;

    let vram_room = vram_total.map(|total| total.saturating_sub(vram_reserve_total));

    let weights_on_cards = match (weights, vram_room) {
        (Some(w), Some(room)) => Some(w.min(room)),
        _ => None,
    };

    // Expertos en RAM: solo si la familia documenta nivel de expertos en RAM.
    let experts_in_ram = match (weights, vram_room, family) {
        (Some(w), Some(room), Some(family)) if family.experts_in_ram => {
            Some(w.saturating_sub(room))
        }
        (Some(_), Some(_), _) => Some(0), // caben todos (o familia sin nivel RAM)
        _ => None,
    };

    let kv_room_vram = match (vram_room, weights_on_cards) {
        (Some(room), Some(on_cards)) => Some(room.saturating_sub(on_cards)),
        _ => None,
    };

    let ram_available = input.ram_available_bytes;
    let ram_reserve_total = (RAM_RESERVE_PROPOSED_MIB as u64) * 1024 * 1024
        + (CHECKPOINT_POOL_MIB as u64) * 1024 * 1024;
    let ram_room = ram_available.map(|avail| avail.saturating_sub(ram_reserve_total));
    let kv_room_ram = match (ram_room, experts_in_ram) {
        (Some(room), Some(experts)) => Some(room.saturating_sub(experts)),
        _ => None,
    };

    let conclusive = weights.is_some() && vram_room.is_some() && ram_room.is_some();

    PlanMath {
        vram_total,
        vram_reserve_total,
        vram_room,
        weights,
        weights_on_cards,
        experts_in_ram,
        kv_room_vram,
        ram_available,
        ram_reserve_total,
        ram_room,
        kv_room_ram,
        selected_count: gpu.selected.len(),
        conclusive,
    }
}

/// Habitación de KV del plan para el cálculo de encaje (CORRECCIÓN T1.6B):
///
/// - Con `kv-resident` 0 TODO el KV vive en las tarjetas: la habitación es la
///   VRAM libre tras los pesos y las reservas — NO VRAM+RAM.
/// - SOLO las familias que documentan `kv-resident` CON mínimo
///   (Qwen4-35B-A3B y Flash-Next: «min 20,480») pueden repartir el KV entre
///   tarjetas y RAM fijada, y solo si la VRAM libre alcanza para el mínimo
///   documentado de celdas. Qwen3.8-27B documenta kv-resident pero SIN mínimo
///   (y su kv-resident rechaza el modo `peer` que la selección propone con 2+
///   tarjetas): no se le propone reparto (declarado en la decisión 71).
///
/// `None` = la habitación no es determinable (hechos incompletos).
fn kv_capacity(math: &PlanMath, family: &ModelFamily, kv_per_token: f64) -> Option<u64> {
    let vram = math.kv_room_vram?;
    match family.kv_resident_min {
        Some(min) if vram as f64 >= (f64::from(min)) * kv_per_token => {
            let ram = math.kv_room_ram?;
            Some(vram.saturating_add(ram))
        }
        _ => Some(vram),
    }
}

/// Propone el contexto Y el `kv-resident` (CORRECCIÓN T1.6B). Devuelve
/// `(max_context, kv_resident)`.
///
/// El contexto es el MAYOR escalón redondo de [`CONTEXT_LADDER`] ≤ máximo de
/// la familia cuyo KV por posición (cifra documentada CONVERTIDA: celda ×
/// capas de atención + borrador documentado) cabe en la habitación del plan
/// ([`kv_capacity`]; max-running 1, reservas restadas). Con `kv-resident` 0
/// TODO el KV vive en las tarjetas: para las familias sin reparto documentado
/// la habitación es solo la VRAM libre.
///
/// Si el KV del contexto elegido NO cabe en las tarjetas y la familia
/// documenta kv-resident con mínimo, se proponen las celdas (posiciones) que
/// caben en VRAM (≥ mínimo documentado) y el resto va a RAM fijada (lo cuenta
/// el nivel RAM del plan, respetando ram-reserve).
///
/// Sin cifra por posición documentada para el KV propuesto, o sin hechos
/// determinables: el defecto documentado (8192) + aviso (modo prudente).
fn propose_context_and_resident(
    math: &PlanMath,
    family: &ModelFamily,
    kv: KvCache,
    warnings: &mut Vec<UiText>,
) -> (u32, u32) {
    let Some(bytes_per_token) = family.kv_total_bytes_per_token(kv) else {
        warnings.push(
            UiText::new("guided.warning.kvUnknownRaise")
                .text("kv", kv_literal(kv))
                .text("model", family.model)
                .int("context", DEFAULT_CONTEXT_TOKENS),
        );
        return (DEFAULT_CONTEXT_TOKENS, 0);
    };
    let Some(capacity) = kv_capacity(math, family, bytes_per_token) else {
        warnings.push(
            UiText::new("guided.warning.kvRoomUnknown").int("context", DEFAULT_CONTEXT_TOKENS),
        );
        return (DEFAULT_CONTEXT_TOKENS, 0);
    };
    // El MAYOR escalón ≤ máximo de la familia que cabe (los escalones crecen:
    // el primero que NO cabe corta el recorrido).
    let mut chosen = None;
    for &step in CONTEXT_LADDER {
        if step > family.max_context {
            continue;
        }
        let kv_bytes = bytes_per_token * f64::from(step);
        if kv_bytes <= capacity as f64 {
            chosen = Some(step);
        } else {
            break;
        }
    }
    let max_context = match chosen {
        Some(step) => step,
        None => {
            warnings.push(
                UiText::new("guided.warning.noContextStep")
                    .text("model", family.model)
                    .int("context", DEFAULT_CONTEXT_TOKENS),
            );
            DEFAULT_CONTEXT_TOKENS
        }
    };
    // kv-resident: si el KV del contexto elegido no cabe entero en las
    // tarjetas y la familia documenta kv-resident CON mínimo que la VRAM
    // libre alcanza, se proponen las celdas (posiciones) que caben en VRAM
    // (≥ mínimo documentado); el resto va a RAM fijada (nivel RAM del plan).
    // Incompatibilidades respetadas (declaración 71): k8v4/q4_0 no son
    // compatibles con kv-resident (el KV propuesto es fp16/int8); con
    // kv-resident > 0 el KV elástico y vram-elastic NO aplican (la guía de
    // Flash-Next lo documenta: «not with --kv-resident or --vram-elastic»).
    let kv_total = bytes_per_token * f64::from(max_context);
    let kv_resident = match (family.kv_resident_min, math.kv_room_vram) {
        (Some(min), Some(vram))
            if kv_total > vram as f64 && vram as f64 >= (f64::from(min)) * bytes_per_token =>
        {
            let cells = (vram as f64 / bytes_per_token).floor();
            // floor ≥ mínimo por la guarda; el contexto acota por encima.
            (cells as u32).min(max_context).max(min)
        }
        _ => 0,
    };
    (max_context, kv_resident)
}

/// Literal de un tipo de KV (para textos): espejo de `KvCache::flag_value`.
fn kv_literal(kv: KvCache) -> &'static str {
    match kv {
        KvCache::Fp16 => "fp16",
        KvCache::Int8 => "int8",
        KvCache::Q4_0 => "q4_0",
        KvCache::K8V4 => "k8v4",
        KvCache::Fp8 => "fp8",
        KvCache::Nvfp4 => "nvfp4",
    }
}

// ---------------------------------------------------------------------------
// CORRECCIÓN 2 de T1.6B: colocación por tamaños de sección REALES
// ---------------------------------------------------------------------------

/// Umbral de contexto de la política de VELOCIDAD del modo sencillo: si la
/// configuración más rápida no alcanza al menos este contexto, se desborda
/// primero la caché a RAM fijada (kv-resident) y solo si aun así no se
/// alcanza, los expertos a RAM. Es la referencia que da la tarea («al menos
/// 32K»), NO una cifra del motor; declarada.
const MIN_SPEED_CONTEXT_TOKENS: u32 = 32_768;

/// Política de colocación aplicada (CORRECCIÓN 2 de T1.6B), para explicarla
/// en el modo avanzado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlacementPolicy {
    /// VELOCIDAD primero: todo el núcleo y todos los expertos en tarjetas,
    /// `kv-resident` 0 (la caché vive entera en las tarjetas).
    AllOnCards,
    /// Caché desbordada a RAM fijada (`kv-resident` > 0); expertos en tarjetas.
    KvSpilled,
    /// Expertos desbordados a RAM (último recurso: la velocidad primero no
    /// alcanzaba al menos 32K de contexto).
    ExpertsSpilled,
    /// Ninguna combinación alcanza al menos 32K: la mejor disponible,
    /// declarada (contexto por defecto documentado).
    BestEffort,
}

/// Alternativa «más contexto a cambio de velocidad» (CORRECCIÓN 2 de T1.6B):
/// se EXPLICA en el modo avanzado con su cifra y NUNCA se aplica en la
/// propuesta (la política del modo sencillo prioriza la velocidad).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Alternative {
    /// Contexto que alcanzaría la alternativa (tokens).
    context: u32,
    /// Expertos que irían a RAM en la alternativa (bytes).
    experts_in_ram: u64,
}

/// Decisión final de colocación (CORRECCIÓN 2 de T1.6B): qué vive en cada
/// nivel + contexto + `kv-resident`, con la política de VELOCIDAD del modo
/// sencillo y la alternativa explicada (nunca aplicada) para el avanzado.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Placement {
    /// Pesos que viven en tarjetas (núcleo + borrador + sin clasificar +
    /// expertos que caben).
    weights_on_cards: u64,
    /// Expertos que no caben en tarjetas y van a RAM (0 = todos en tarjetas;
    /// solo familias que documentan el nivel de expertos en RAM).
    experts_in_ram: u64,
    max_context: u32,
    kv_resident: u32,
    policy: PlacementPolicy,
    /// Alternativa «más contexto a cambio de velocidad» (avanzado).
    alternative: Option<Alternative>,
}

/// Colocación de PESOS sola (sin caché): todo en tarjetas si caben; si no,
/// los expertos que caben y el resto a RAM (solo familias que documentan el
/// nivel de expertos en RAM; NUNCA más que la RAM disponible menos reserva).
/// La usa el modo prudente sin cifra de KV.
fn weights_only_placement(
    vram_room: u64,
    ram_room: u64,
    totals: &SectionTotals,
    family: &ModelFamily,
) -> (u64, u64) {
    let base = totals.core + totals.drafter + totals.unclassified;
    if base + totals.experts <= vram_room {
        return (base + totals.experts, 0);
    }
    if family.experts_in_ram {
        let on_cards = vram_room.saturating_sub(base).min(totals.experts);
        let experts_ram = (totals.experts - on_cards).min(ram_room);
        return (base + on_cards, experts_ram);
    }
    (vram_room.min(base + totals.experts), 0)
}

/// El MAYOR escalón de [`CONTEXT_LADDER`] ≤ máximo de la familia cuyo KV
/// (bytes por posición × escalón) cabe en la habitación dada.
fn largest_step_fitting(per_token: f64, kv_room: u64, family_max_context: u32) -> Option<u32> {
    let mut chosen = None;
    for &step in CONTEXT_LADDER {
        if step > family_max_context {
            continue;
        }
        if per_token * f64::from(step) <= kv_room as f64 {
            chosen = Some(step);
        } else {
            break;
        }
    }
    chosen
}

/// Colocación con tamaños de sección REALES (CORRECCIÓN 2 de T1.6B). Núcleo
/// PURO: aplica la política de VELOCIDAD del modo sencillo a los tamaños
/// leídos de la cabecera (hechos del equipo) clasificados por los roles
/// documentados de la familia:
///
/// 1. VELOCIDAD: todo el núcleo y todos los expertos en tarjetas, con el
///    MAYOR escalón de contexto cuyo KV quepa a su lado (`kv-resident` 0).
/// 2. Solo si eso no deja al menos 32K: desbordar la caché a RAM fijada
///    (`kv-resident` ≥ mínimo documentado, el resto en RAM respetando la
///    reserva).
/// 3. Solo si aun así no cabe: expertos a RAM (lo JUSTO que libera de VRAM
///    para el mayor escalón alcanzable).
///
/// La torre de visión NO se coloca (apagada por defecto: solo se carga con
/// `--vision dynamic`); la tabla n-gram se lee del SSD (`ple-io direct`) o va
/// a RAM (`ple-io ram`, disco mecánico); las secciones sin papel documentado
/// se cuentan prudentemente en tarjetas y se DECLARAN. La alternativa «más
/// contexto a cambio de velocidad» se calcula y se explica (avanzado) pero
/// NUNCA se aplica.
fn propose_placement_sectioned(
    math: &PlanMath,
    family: &ModelFamily,
    kv: KvCache,
    totals: &SectionTotals,
    ngram_in_ram: bool,
    warnings: &mut Vec<UiText>,
) -> Placement {
    let base = totals.core + totals.drafter + totals.unclassified;
    // Habitación de RAM para la caché desbordada (y la tabla n-gram si vive
    // en RAM por disco mecánico): NUNCA más que la disponible menos reserva.
    let ram_kv_room = math
        .ram_room
        .map(|room| room.saturating_sub(if ngram_in_ram { totals.ngram_table } else { 0 }));
    let Some(vram_room) = math.vram_room else {
        // Hechos incompletos: no se afirma colocación (el veredicto será
        // desconocido, declarado).
        return Placement {
            weights_on_cards: base + totals.experts,
            experts_in_ram: 0,
            max_context: DEFAULT_CONTEXT_TOKENS,
            kv_resident: 0,
            policy: PlacementPolicy::BestEffort,
            alternative: None,
        };
    };
    let Some(per_token) = family.kv_total_bytes_per_token(kv) else {
        // Sin cifra por posición documentada: modo prudente (contexto por
        // defecto) con la colocación de pesos por velocidad.
        warnings.push(
            UiText::new("guided.warning.kvUnknown")
                .text("kv", kv_literal(kv))
                .text("model", family.model)
                .int("context", DEFAULT_CONTEXT_TOKENS),
        );
        let (weights_on_cards, experts_in_ram) =
            weights_only_placement(vram_room, math.ram_room.unwrap_or(0), totals, family);
        return Placement {
            weights_on_cards,
            experts_in_ram,
            max_context: DEFAULT_CONTEXT_TOKENS,
            kv_resident: 0,
            policy: PlacementPolicy::BestEffort,
            alternative: None,
        };
    };
    // ¿Ni el núcleo cabe en tarjetas? No hay colocación válida: el veredicto
    // lo cubre («claramente no cabe» por núcleo); la colocación es la mejor
    // disponible y se declara.
    if base > vram_room {
        let (weights_on_cards, experts_in_ram) =
            weights_only_placement(vram_room, math.ram_room.unwrap_or(0), totals, family);
        return Placement {
            weights_on_cards,
            experts_in_ram,
            max_context: DEFAULT_CONTEXT_TOKENS,
            kv_resident: 0,
            policy: PlacementPolicy::BestEffort,
            alternative: None,
        };
    }

    // ── Intento 1 (VELOCIDAD): todo el núcleo y todos los expertos en
    // tarjetas, con el MAYOR escalón cuyo KV quepa a su lado (kv-resident 0).
    if base + totals.experts <= vram_room {
        let kv_room = vram_room - base - totals.experts;
        if let Some(step) = largest_step_fitting(per_token, kv_room, family.max_context) {
            if step >= MIN_SPEED_CONTEXT_TOKENS {
                let placement = Placement {
                    weights_on_cards: base + totals.experts,
                    experts_in_ram: 0,
                    max_context: step,
                    kv_resident: 0,
                    policy: PlacementPolicy::AllOnCards,
                    alternative: None,
                };
                return with_alternative(placement, family, totals, per_token, vram_room, step);
            }
        }
        // ── Intento 2: desbordar la caché a RAM fijada (kv-resident); los
        // expertos siguen en tarjetas. Solo si el intento 1 no deja ≥ 32K.
        if let (Some(min), Some(ram_kv_room)) = (family.kv_resident_min, ram_kv_room) {
            let cells = (kv_room as f64 / per_token).floor() as u64;
            if cells >= u64::from(min) {
                // El MAYOR escalón ≥ 32K cuyo desborde quepa: celdas
                // residentes en VRAM (≥ mínimo) + resto fijado en RAM.
                let mut chosen = None;
                for &step in CONTEXT_LADDER.iter().rev() {
                    if step > family.max_context {
                        continue;
                    }
                    let resident = cells.min(u64::from(step));
                    if resident < u64::from(min) {
                        continue;
                    }
                    let rest = u64::from(step) - resident;
                    if per_token * (rest as f64) <= ram_kv_room as f64 {
                        chosen = Some((step, resident));
                        break;
                    }
                }
                if let Some((step, resident)) =
                    chosen.filter(|(step, _)| *step >= MIN_SPEED_CONTEXT_TOKENS)
                {
                    let placement = Placement {
                        weights_on_cards: base + totals.experts,
                        experts_in_ram: 0,
                        max_context: step,
                        kv_resident: resident as u32,
                        policy: PlacementPolicy::KvSpilled,
                        alternative: None,
                    };
                    return with_alternative(placement, family, totals, per_token, vram_room, step);
                }
            }
        }
    }

    // ── Intento 3 (último recurso): expertos a RAM. Lo JUSTO que libera de
    // VRAM para el mayor escalón alcanzable (kv-resident 0: la caché entera
    // en tarjetas). Solo familias que documentan el nivel de expertos en RAM.
    // DECLARADO: el plan no combina expertos a RAM con caché desbordada (el
    // motor puede hacerlo al arrancar; la propuesta es una estimación
    // estática).
    let mut best: Option<(
        u32,
        u64, /*expertos en tarjetas*/
        u64, /*expertos en RAM*/
    )> = None;
    if family.experts_in_ram {
        let experts_on_cards_max = vram_room - base;
        // Habitación de RAM para los expertos desbordados: NUNCA más que la
        // disponible menos la reserva (regla de T1.6B).
        let ram_for_experts = math.ram_room.unwrap_or(0);
        for &step in CONTEXT_LADDER.iter().rev() {
            if step > family.max_context {
                continue;
            }
            let kv = per_token * f64::from(step);
            if base as f64 + kv > vram_room as f64 {
                continue;
            }
            let on_cards = experts_on_cards_max
                .saturating_sub(kv as u64)
                .min(totals.experts);
            let experts_ram = totals.experts - on_cards;
            // Los expertos desbordados deben caber en la RAM disponible.
            if experts_ram > ram_for_experts {
                continue;
            }
            best = Some((step, on_cards, experts_ram));
            break;
        }
    }
    if let Some((step, on_cards, experts_ram)) =
        best.filter(|(step, _, _)| *step >= MIN_SPEED_CONTEXT_TOKENS)
    {
        let placement = Placement {
            weights_on_cards: base + on_cards,
            experts_in_ram: experts_ram,
            max_context: step,
            kv_resident: 0,
            policy: PlacementPolicy::ExpertsSpilled,
            alternative: None,
        };
        return placement;
    }

    // ── Mejor esfuerzo: ninguna combinación alcanza ≥ 32K. Contexto por
    // defecto documentado; se coloca lo que cabe y el veredicto es honesto
    // sobre la PROPUESTA FINAL (nunca se dice «no cabe» de más).
    let kv_default = (per_token * f64::from(DEFAULT_CONTEXT_TOKENS)) as u64;
    let experts_on_cards_max = vram_room - base;
    let on_cards = if family.experts_in_ram {
        experts_on_cards_max
            .saturating_sub(kv_default)
            .min(totals.experts)
    } else {
        experts_on_cards_max.min(totals.experts)
    };
    let experts_ram = if family.experts_in_ram {
        (totals.experts - on_cards).min(math.ram_room.unwrap_or(0))
    } else {
        0
    };
    let placement = Placement {
        weights_on_cards: base + on_cards,
        experts_in_ram: experts_ram,
        max_context: DEFAULT_CONTEXT_TOKENS,
        kv_resident: 0,
        policy: PlacementPolicy::BestEffort,
        alternative: None,
    };
    placement
}

/// Calcula la alternativa «más contexto a cambio de velocidad» (CORRECCIÓN 2
/// de T1.6B) para una colocación ya aplicada: mover expertos a RAM libera
/// VRAM para la caché. Si la alternativa no alcanza MÁS contexto que la
/// aplicada, no hay alternativa que explicar. NUNCA se aplica en la
/// propuesta: solo se explica en el modo avanzado con su cifra.
fn with_alternative(
    placement: Placement,
    family: &ModelFamily,
    totals: &SectionTotals,
    per_token: f64,
    vram_room: u64,
    applied_context: u32,
) -> Placement {
    let base = totals.core + totals.drafter + totals.unclassified;
    // El mayor escalón alcanzable dejando los expertos JUSTOS en tarjetas
    // (kv-resident 0): expertos a RAM = lo que no cabe junto al KV.
    let mut alt: Option<(u32, u64)> = None;
    for &step in CONTEXT_LADDER.iter().rev() {
        if step > family.max_context || step <= applied_context {
            continue;
        }
        let kv = per_token * f64::from(step);
        if base as f64 + kv > vram_room as f64 {
            continue;
        }
        let on_cards = (vram_room - base)
            .saturating_sub(kv as u64)
            .min(totals.experts);
        alt = Some((step, totals.experts - on_cards));
        break;
    }
    let Some((context, experts_ram)) = alt.filter(|_| family.experts_in_ram) else {
        return placement;
    };
    Placement {
        alternative: Some(Alternative {
            context,
            experts_in_ram: experts_ram,
        }),
        ..placement
    }
}

/// Construye el reparto de memoria en 3 niveles (VRAM / RAM / SSD) con su
/// veredicto de 4 niveles (T1.6B, CORREGIDO). Núcleo PURO: solo hechos +
/// tabla documental. ETIQUETADO como estimación: ninguna cifra es una medida
/// y la declaración de la fórmula viaja en [`GuidedMemoryPlan::estimate`].
///
/// Reparto (documentado):
/// - **VRAM**: pesos/expertos en tarjetas (`expert-cache auto`) + KV que cabe
///   tras los pesos y las reservas documentadas. CORRECCIÓN T1.6B: con
///   `kv-resident` 0 TODO el KV vive en las tarjetas; si se propone
///   kv-resident > 0, las celdas residentes viven aquí.
/// - **RAM**: expertos que no caben en tarjetas (si la familia documenta
///   nivel de expertos en RAM) + la parte de la caché de conversación FIJADA
///   EN RAM (kv-resident) + checkpoint-pool + ram-reserve. NUNCA se propone
///   usar más del disponible menos la reserva.
/// - **SSD**: lo que la documentación dice que se lee del disco (tabla n-gram
///   con `ple-io direct`); el tipo de disco y su espacio son hechos.
fn build_memory_plan(
    input: &GuidedProposalInput<'_>,
    family: &ModelFamily,
    math: &PlanMath,
    max_context: u32,
    kv_resident: u32,
    kv: KvCache,
    // Colocación por tamaños de sección (CORRECCIÓN 2 de T1.6B); `None` =
    // estimación por tamaño de archivo (camino prudente declarado).
    placement: Option<&Placement>,
    // Totales de secciones por papel documentado (CORRECCIÓN 2); `None` en
    // el camino prudente.
    totals: Option<&SectionTotals>,
    // ¿La tabla n-gram vive en RAM (`ple-io ram`, disco mecánico)?
    ngram_in_ram: bool,
) -> GuidedMemoryPlan {
    let mib = 1024u64 * 1024;
    // KV total del contexto propuesto (max-running 1): bytes POR POSICIÓN
    // documentados (CONVERTIDOS: celda × capas de atención + borrador
    // documentado) × contexto. `None` si la familia no da cifra por posición.
    let kv_per_token = family.kv_total_bytes_per_token(kv);
    let kv_total = kv_per_token.map(|bytes| (bytes * f64::from(max_context)) as u64);

    // Colocación de pesos (CORRECCIÓN 2): la decisión por tamaños de sección
    // (política de velocidad) o, si no, la estimación por tamaño de archivo
    // del camino prudente.
    let weights_on_cards = placement
        .map(|p| p.weights_on_cards)
        .or(math.weights_on_cards);
    let experts_in_ram = placement.map(|p| p.experts_in_ram).or(math.experts_in_ram);

    // Habitación de KV en VRAM tras los pesos de la colocación elegida.
    let kv_room_vram = match placement {
        Some(p) => math
            .vram_room
            .map(|room| room.saturating_sub(p.weights_on_cards)),
        None => math.kv_room_vram,
    };
    // Reparto del KV por nivel (T1.6B): con kv-resident 0 TODO el KV vive en
    // las tarjetas (lo que cabe tras pesos y reservas). Si se propone
    // kv-resident > 0, las celdas residentes (kv_resident × bytes por posición)
    // viven en VRAM y el resto en RAM fijada (nivel RAM, respetando
    // ram-reserve). La parte fijada en RAM solo se cuenta en el nivel RAM
    // cuando kv-resident > 0 es el mecanismo documentado que la sostiene.
    let kv_on_cards = match (kv_total, kv_room_vram, kv_per_token) {
        (Some(_), Some(_), Some(per_token)) if kv_resident > 0 => {
            Some((per_token * f64::from(kv_resident)) as u64)
        }
        (Some(kv), Some(room), _) => Some(kv.min(room)),
        _ => None,
    };
    let kv_in_ram = if kv_resident > 0 {
        match (kv_total, kv_on_cards) {
            (Some(kv), Some(on_cards)) => Some(kv.saturating_sub(on_cards)),
            _ => None,
        }
    } else {
        Some(0)
    };

    // Nivel VRAM: pesos en tarjetas + KV en tarjetas.
    let vram_bytes = match (weights_on_cards, kv_on_cards) {
        (Some(weights), kv) => Some(weights + kv.unwrap_or(0)),
        _ => None,
    };
    // Nivel RAM: expertos en RAM + KV fijado en RAM + tabla n-gram en RAM si
    // el disco lo exige (`ple-io ram`) + checkpoint-pool + reserva.
    let ngram_ram_bytes = if ngram_in_ram {
        totals.map(|t| t.ngram_table)
    } else {
        Some(0)
    };
    let ram_bytes = match (experts_in_ram, kv_in_ram, ngram_ram_bytes) {
        (Some(experts), kv, ngram) => Some(
            experts
                + kv.unwrap_or(0)
                + ngram.unwrap_or(0)
                + (CHECKPOINT_POOL_MIB as u64) * mib
                + (RAM_RESERVE_PROPOSED_MIB as u64) * mib,
        ),
        _ => None,
    };
    // Nivel SSD: el espacio libre del volumen del modelo (HECHO del equipo);
    // la tabla n-gram leída del disco se describe con su tamaño REAL leído de
    // la cabecera (hecho del equipo; su cifra NO se infiere).
    let ssd_bytes = input.model_disk_free_bytes;

    let levels = vec![
        GuidedPlanLevel {
            level: PlanLevel::Vram,
            description: match math.vram_total {
                Some(total) => {
                    let cache = if kv_resident > 0 {
                        UiText::new("guided.level.cacheSplit")
                            .int("cells", kv_resident)
                            .int("bytes", kv_on_cards.unwrap_or(0))
                    } else {
                        UiText::new("guided.level.cacheFits")
                    };
                    // CORRECCIÓN 2: con tamaños de sección leídos, el nivel
                    // VRAM describe QUÉ vive en tarjetas por papel documentado.
                    let weights = match (placement, totals) {
                        (Some(p), Some(t)) => {
                            let experts_on_cards = p
                                .weights_on_cards
                                .saturating_sub(t.core + t.drafter + t.unclassified);
                            UiText::new("guided.level.weightsBySection")
                                .int("coreBytes", t.core)
                                .int("drafterBytes", t.drafter)
                                .int("unclassifiedBytes", t.unclassified)
                                .int("expertsOnCardsBytes", experts_on_cards)
                                .int("expertsBytes", t.experts)
                        }
                        _ => UiText::new("guided.level.weights"),
                    };
                    UiText::new("guided.level.vram")
                        .ui("weights", weights)
                        .int("vramBytes", total)
                        .ui("cache", cache)
                        .int("vramReserveMib", VRAM_RESERVE_PROPOSED_MIB)
                        .int("peerReserveMib", PEER_RESERVE_PROPOSED_MIB)
                }
                None => UiText::new("guided.level.vramUnknown"),
            },
            bytes: vram_bytes,
            evidence: match totals {
                Some(_) => {
                    UiText::new("guided.evidence.vramSections").ui("source", family.source.text())
                }
                None => UiText::new("guided.evidence.vramByFile"),
            },
            certainty: Certainty::Estimated,
        },
        GuidedPlanLevel {
            level: PlanLevel::Ram,
            description: match math.ram_available {
                Some(_) => {
                    let mut parts: Vec<UiText> = Vec::new();
                    match (placement, totals) {
                        (Some(p), Some(t)) if p.experts_in_ram > 0 && family.experts_in_ram => {
                            parts.push(
                                UiText::new("guided.level.ramExpertsSized")
                                    .int("ramBytes", p.experts_in_ram)
                                    .int("expertsBytes", t.experts),
                            );
                        }
                        (None, _) if family.experts_in_ram => {
                            parts.push(UiText::new("guided.level.ramExperts"));
                        }
                        _ => {}
                    }
                    if let Some(kv) = kv_in_ram.filter(|kv| *kv > 0) {
                        parts.push(UiText::new("guided.level.ramCache").int("bytes", kv));
                    }
                    if let (true, Some(t)) = (ngram_in_ram, totals) {
                        parts
                            .push(UiText::new("guided.level.ramNgram").int("bytes", t.ngram_table));
                    }
                    if parts.is_empty() {
                        parts.push(UiText::new("guided.level.ramOnlyReserves"));
                    }
                    UiText::new("guided.level.ram")
                        .list("parts", parts)
                        .int("poolMib", CHECKPOINT_POOL_MIB)
                        .int("ramReserveMib", RAM_RESERVE_PROPOSED_MIB)
                }
                None => UiText::new("guided.level.ramUnknown"),
            },
            bytes: ram_bytes,
            evidence: {
                let mut notes = vec![if family.experts_in_ram {
                    UiText::new("guided.evidence.ramExperts")
                        .text("model", family.model)
                        .ui("source", family.source.text())
                } else {
                    UiText::new("guided.evidence.ramNoExperts")
                }];
                if kv_resident > 0 {
                    notes.push(match family.kv_resident_min {
                        Some(cells) => {
                            UiText::new("guided.evidence.ramResident").int("cells", cells)
                        }
                        None => UiText::new("guided.evidence.ramResidentNoMinimum"),
                    });
                }
                if ngram_in_ram {
                    notes.push(UiText::new("guided.evidence.ramNgram"));
                }
                UiText::new("guided.evidence.ram").list("notes", notes)
            },
            certainty: Certainty::Estimated,
        },
        GuidedPlanLevel {
            level: PlanLevel::Ssd,
            description: match input.model_disk_kind {
                Some(VolumeKind::Hdd) if family.ple_io => UiText::new("guided.level.hddNeedsRam"),
                Some(VolumeKind::Hdd) => UiText::new("guided.level.hdd"),
                Some(VolumeKind::Ssd) if family.reads_from_disk => match totals {
                    // CORRECCIÓN 2: el tamaño de la tabla leído de la
                    // cabecera es un HECHO del equipo (no se infiere).
                    Some(t) => {
                        UiText::new("guided.level.ssdNgramSized").int("bytes", t.ngram_table)
                    }
                    None => UiText::new("guided.level.ssdNgram"),
                },
                Some(VolumeKind::Ssd) => UiText::new("guided.level.ssd"),
                None => UiText::new("guided.level.diskUnknown"),
            },
            bytes: ssd_bytes,
            evidence: match family.reads_from_disk {
                true => {
                    let source = family.disk_read_source.text();
                    match totals {
                        Some(t) => UiText::new("guided.evidence.diskNgram")
                            .ui("source", source)
                            .int("bytes", t.ngram_table),
                        None => UiText::new("guided.evidence.disk").ui("source", source),
                    }
                }
                false => UiText::new("guided.evidence.diskNotRead"),
            },
            // CORRECCIÓN 2: la cifra del nivel SSD es el espacio libre del
            // volumen —HECHO del equipo (sysinfo), no una estimación.
            certainty: Certainty::MachineFact,
        },
    ];

    // Veredicto (CORRECCIÓN 2 de T1.6B): se calcula SOBRE LA PROPUESTA FINAL
    // (colocación + contexto + kv-resident elegidos). «Claramente no cabe»
    // SOLO si ni el núcleo cabe en tarjetas o la suma residente supera
    // VRAM+RAM (+SSD para la tabla n-gram leída del disco). Sin colocación
    // por secciones (camino prudente declarado: sin roles documentados o
    // tamaños no legibles) NO se afirma encaje ni desencaje: el veredicto es
    // desconocido y se declara (nunca un «no cabe» falso).
    let (verdict, weights_ok) = match (placement, totals) {
        (Some(p), Some(t)) => verdict_sectioned(
            math,
            family,
            p,
            t,
            ngram_in_ram,
            kv_total,
            kv_on_cards.unwrap_or(0),
            kv_in_ram.unwrap_or(0),
        ),
        // Estructuralmente inalcanzable: colocación y totales viajan en par.
        (Some(_), None) => (FitVerdict::Unknown, true),
        // Camino prudente (estimación por tamaño de archivo). Cuando la
        // familia SÍ tiene roles documentados pero los tamaños no se pudieron
        // leer (CORRECCIÓN 2: cabecera truncada, tabla inválida…), la
        // estimación por tamaño de archivo es sabidamente no sonora (cuenta
        // la tabla n-gram leída del disco como si viviera en VRAM): NO se
        // afirma veredicto de encaje (declarado; nunca un «no cabe» falso).
        (None, _) if !family.section_roles.is_empty() => (FitVerdict::Unknown, true),
        (None, _) => {
            let capacity = kv_per_token.and_then(|per_token| kv_capacity(math, family, per_token));
            plan_fits(math, family, kv_total, capacity, kv_in_ram.unwrap_or(0))
        }
    };
    let ram_model_bytes =
        experts_in_ram.unwrap_or(0) + kv_in_ram.unwrap_or(0) + ngram_ram_bytes.unwrap_or(0);
    let card_count = math.selected_count;
    let verdict_simple = match verdict {
        FitVerdict::Unknown => UiText::new("guided.verdict.unknown"),
        FitVerdict::DoesNotFit if !weights_ok => {
            if placement.is_some() {
                UiText::new("guided.verdict.coreTooBig")
            } else {
                UiText::new("guided.verdict.tooBig").int("bytes", math.weights.unwrap_or(0))
            }
        }
        FitVerdict::DoesNotFit => UiText::new("guided.verdict.noRoomForCache"),
        FitVerdict::Cards => UiText::new("guided.verdict.cards")
            .int("cards", card_count)
            .int(
                "bytes",
                placement
                    .map(|p| p.weights_on_cards)
                    .or(math.weights)
                    .unwrap_or(0),
            ),
        FitVerdict::CardsRam => UiText::new(if ngram_in_ram {
            "guided.verdict.cardsRamNgram"
        } else {
            "guided.verdict.cardsRam"
        })
        .int("cards", card_count)
        .int("ramBytes", ram_model_bytes),
        FitVerdict::CardsRamDisk => {
            let disk = UiText::new(match input.model_disk_kind {
                Some(VolumeKind::Hdd) => "guided.verdict.diskHdd",
                Some(VolumeKind::Ssd) => "guided.verdict.diskSsd",
                None => "guided.verdict.diskUnknown",
            });
            let text = if ram_model_bytes > 0 {
                UiText::new("guided.verdict.cardsRamDisk").int("ramBytes", ram_model_bytes)
            } else {
                UiText::new("guided.verdict.cardsDisk")
            };
            text.int("cards", card_count).ui("disk", disk)
        }
    };

    // Declaración de la fórmula y de lo que NO se pudo calcular (certeza
    // «estimado»: ninguna cifra es una medida). CORRECCIÓN T1.6B: la cifra
    // del KV se explica CON SU UNIDAD (la conversión celda × capas de
    // atención + borrador documentado) y cuántos GB de conversación van a
    // tarjetas y cuántos a RAM fijada.
    let estimate = match (
        math.weights,
        math.vram_room,
        math.ram_room,
        kv_total,
        kv_per_token,
        family.kv_cell_entry(kv),
    ) {
        (
            Some(weights),
            Some(vram_room),
            Some(ram_room),
            Some(kv_total),
            Some(per_token),
            Some(entry),
        ) => {
            // La cifra documentada se cita con su unidad TRADUCIDA y la
            // conversión a posición explicada (celda × capas de atención
            // documentadas; borrador documentado si lo hay).
            let target = per_token - family.draft_bytes_per_token(kv).unwrap_or(0.0);
            let mut cache = vec![match entry.unit {
                KvBytesUnit::PerCell => UiText::new("guided.estimate.perCell")
                    .num("cellBytes", entry.bytes)
                    .int("layers", family.attention_layers.unwrap_or(0))
                    .num("positionBytes", target),
                KvBytesUnit::PerPosition => {
                    UiText::new("guided.estimate.perPosition").num("bytes", entry.bytes)
                }
            }];
            if let Some(draft) = family.draft_bytes_per_token(kv) {
                cache.push(UiText::new("guided.estimate.draft").num("bytes", draft));
            }
            // Frases que siguen a la fórmula, en orden. Primero, cuántos GB de
            // conversación van a tarjetas y cuántos a RAM (cifras EXACTAS en
            // bytes + aproximación legible: las dos partes suman el total sin
            // redondeos que no cuadren).
            let mut notes = vec![if kv_resident > 0 {
                UiText::new("guided.estimate.cacheSplit")
                    .int("minCells", family.kv_resident_min.unwrap_or(0))
                    .int("cells", kv_resident)
                    .int("cardBytes", kv_on_cards.unwrap_or(0))
                    .int("ramBytes", kv_in_ram.unwrap_or(0))
            } else {
                UiText::new("guided.estimate.cacheOnCards").int("bytes", kv_on_cards.unwrap_or(0))
            }];
            // CORRECCIÓN 2 de T1.6B: declaración de la colocación por
            // tamaños de sección REALES (hechos del equipo) + política de
            // velocidad aplicada + alternativa explicada (nunca aplicada).
            match (placement, totals) {
                (Some(p), Some(t)) => {
                    notes.push(
                        UiText::new("guided.estimate.sections")
                            .int("coreBytes", t.core)
                            .int("drafterBytes", t.drafter)
                            .int("unclassifiedBytes", t.unclassified)
                            .int("expertsBytes", t.experts)
                            .int("ngramBytes", t.ngram_table)
                            .int("visionBytes", t.vision),
                    );
                    notes.push(match p.policy {
                        PlacementPolicy::AllOnCards => {
                            UiText::new("guided.estimate.policyAllOnCards")
                        }
                        PlacementPolicy::KvSpilled => {
                            UiText::new("guided.estimate.policyCacheSpilled")
                                .int("minContext", MIN_SPEED_CONTEXT_TOKENS)
                                .int("cells", p.kv_resident)
                        }
                        PlacementPolicy::ExpertsSpilled => {
                            UiText::new("guided.estimate.policyExpertsSpilled")
                                .int("minContext", MIN_SPEED_CONTEXT_TOKENS)
                                .int("bytes", p.experts_in_ram)
                        }
                        PlacementPolicy::BestEffort => {
                            UiText::new("guided.estimate.policyBestEffort")
                                .int("minContext", MIN_SPEED_CONTEXT_TOKENS)
                                .int("context", DEFAULT_CONTEXT_TOKENS)
                        }
                    });
                    if ngram_in_ram {
                        notes.push(
                            UiText::new("guided.estimate.ngramInRam").int("bytes", t.ngram_table),
                        );
                    } else if family.reads_from_disk {
                        notes.push(
                            UiText::new("guided.estimate.ngramOnDisk").int("bytes", t.ngram_table),
                        );
                    }
                    if let Some(a) = p.alternative.as_ref() {
                        notes.push(
                            UiText::new("guided.estimate.alternative")
                                .int("expertsBytes", a.experts_in_ram)
                                .int("context", a.context),
                        );
                    }
                }
                (None, _) => notes.push(UiText::new("guided.estimate.noSections")),
                // Estructuralmente inalcanzable de otro modo: colocación y
                // totales viajan en par (los cubre el primer brazo).
                (Some(_), None) => {}
            }
            UiText::new("guided.estimate.plan")
                .int("weightsBytes", weights)
                .int("vramBytes", vram_room + math.vram_reserve_total)
                .int("vramReserveMib", VRAM_RESERVE_PROPOSED_MIB)
                .int("peerReserveMib", PEER_RESERVE_PROPOSED_MIB)
                .int("ramBytes", ram_room + math.ram_reserve_total)
                .int("ramReserveMib", RAM_RESERVE_PROPOSED_MIB)
                .int("poolMib", CHECKPOINT_POOL_MIB)
                .list("cache", cache)
                .num("positionBytes", per_token)
                .int("context", max_context)
                .int("cacheBytes", kv_total)
                .list("notes", notes)
        }
        _ => UiText::new("guided.estimate.incomplete"),
    };

    GuidedMemoryPlan {
        levels,
        verdict,
        verdict_simple,
        estimate,
        model_in_ram_bytes: placement
            .and_then(|p| kv_in_ram.map(|kv| p.experts_in_ram.saturating_add(kv))),
    }
}

/// Veredicto de encaje por tamaños de sección (CORRECCIÓN 2 de T1.6B): se
/// calcula SOBRE LA PROPUESTA FINAL (colocación + contexto + kv-resident).
/// Devuelve `(veredicto, pesos_ok)`.
///
/// «Claramente no cabe» SOLO si:
/// - (a) ni el núcleo (núcleo + borrador + sin clasificar, lo que SIEMPRE
///   vive en tarjetas) cabe en las tarjetas; o
/// - (b) la suma residente supera VRAM+RAM (la tabla n-gram leída del disco
///   NO cuenta —vive en el SSD—; fijada en RAM por disco mecánico, sí).
///
/// Además, la caché de la propuesta final debe tener sitio documentado
/// (tarjetas o RAM fijada vía kv-resident); sin él, «la caché no encuentra
/// sitio» (no es un problema de tamaños: `pesos_ok` queda `true`). Nunca se
/// afirma «no cabe» sin hechos determinables (`math.conclusive`), y si la
/// propuesta cae al modo prudente y ÉSTA cabe, el veredicto no es
/// `DoesNotFit`.
fn verdict_sectioned(
    math: &PlanMath,
    family: &ModelFamily,
    placement: &Placement,
    totals: &SectionTotals,
    ngram_in_ram: bool,
    kv_total: Option<u64>,
    kv_on_cards: u64,
    kv_in_ram: u64,
) -> (FitVerdict, bool) {
    if !math.conclusive {
        return (FitVerdict::Unknown, true);
    }
    let vram_room = math.vram_room.unwrap();
    let ram_room = math.ram_room.unwrap();
    let base = totals.core + totals.drafter + totals.unclassified;

    // (a) Ni el núcleo cabe en tarjetas.
    if base > vram_room {
        return (FitVerdict::DoesNotFit, false);
    }
    // (b) La suma residente supera VRAM+RAM (+SSD para la tabla n-gram leída
    // del disco: NO se cuenta; fijada en RAM por disco mecánico: sí).
    let resident_total = placement.weights_on_cards
        + placement.experts_in_ram
        + kv_on_cards
        + kv_in_ram
        + if ngram_in_ram { totals.ngram_table } else { 0 };
    if resident_total > vram_room.saturating_add(ram_room) {
        return (FitVerdict::DoesNotFit, false);
    }
    // La caché de la PROPUESTA FINAL debe tener sitio documentado (si no hay
    // cifra por posición, no se afirma: se evalúan solo los tamaños).
    if let Some(kv) = kv_total {
        if kv_on_cards.saturating_add(kv_in_ram) < kv {
            return (FitVerdict::DoesNotFit, true);
        }
    }
    // Nivel del veredicto (la tabla n-gram leída del disco es nivel SSD).
    if family.reads_from_disk && !ngram_in_ram {
        (FitVerdict::CardsRamDisk, true)
    } else if placement.experts_in_ram > 0 || kv_in_ram > 0 || ngram_in_ram {
        (FitVerdict::CardsRam, true)
    } else {
        (FitVerdict::Cards, true)
    }
}

/// Veredicto de encaje en 4 niveles (T1.6B, CORREGIDO), ETIQUETADO como
/// estimación. Devuelve `(veredicto, pesos_ok)`.
///
/// El «cabe» del KV se calcula contra `capacity` (la de [`kv_capacity`]): con
/// kv-resident 0 TODO el KV vive en las tarjetas (VRAM libre tras pesos y
/// reservas — NO VRAM+RAM); el reparto entre tarjetas y RAM fijada solo vale
/// para familias con kv-resident documentado CON mínimo. `kv_total` es `None`
/// cuando la familia no da cifra por posición (el KV no se afirma: se evalúan
/// solo los pesos). `kv_in_ram` es la parte del KV fijada en RAM que ya calculó
/// el plan (solo con kv-resident > 0). Nunca se afirma «no cabe» sin hechos
/// determinables (`math.conclusive`).
fn plan_fits(
    math: &PlanMath,
    family: &ModelFamily,
    kv_total: Option<u64>,
    capacity: Option<u64>,
    kv_in_ram: u64,
) -> (FitVerdict, bool) {
    if !math.conclusive {
        return (FitVerdict::Unknown, true);
    }
    let weights = math.weights.unwrap();
    let vram_room = math.vram_room.unwrap();
    let ram_room = math.ram_room.unwrap();

    // ¿Caben los pesos? En tarjetas; y si la familia documenta nivel de
    // expertos en RAM, lo que sobre en tarjetas+RAM (nunca más del disponible
    // menos la reserva: `ram_room` ya resta las reservas).
    let weights_ok = if family.experts_in_ram {
        weights <= vram_room.saturating_add(ram_room)
    } else {
        weights <= vram_room
    };

    // ¿Cabe el KV? (solo si hay cifra por posición documentada y capacidad
    // determinable).
    let kv_ok = match (kv_total, capacity) {
        (Some(kv), Some(cap)) => kv <= cap,
        _ => true,
    };

    if !weights_ok || !kv_ok {
        return (FitVerdict::DoesNotFit, weights_ok);
    }

    // ¿Hace falta RAM? (expertos que no caben en tarjetas, o la parte del KV
    // fijada en RAM vía kv-resident —el único mecanismo documentado para que
    // KV viva en RAM; con kv-resident 0 el KV vive en tarjetas).
    let experts_in_ram = math.experts_in_ram.unwrap_or(0);
    let needs_ram = experts_in_ram > 0 || kv_in_ram > 0;

    if family.reads_from_disk {
        (FitVerdict::CardsRamDisk, weights_ok)
    } else if needs_ram {
        (FitVerdict::CardsRam, weights_ok)
    } else {
        (FitVerdict::Cards, weights_ok)
    }
}

/// Selecciona las GPUs compatibles con el acelerador del manifiesto. Reglas
/// (tarea T1.6): con 2+ compatibles se usan TODAS con el modo que la
/// documentación recomienda para ese caso (peer, para tarjetas iguales de
/// 16 GB); con 1, esa; las que no cumplen el acelerador se excluyen y se
/// explican. Sin manifiesto no se puede filtrar: se declara y se incluyen
/// todas las NVIDIA.
fn select_gpus(input: &GuidedProposalInput<'_>, warnings: &mut Vec<UiText>) -> GuidedGpuSelection {
    let accelerator = input.accelerator;
    if accelerator.is_none() {
        warnings.push(UiText::new("guided.warning.noManifest"));
    }
    if !input.nvidia_conclusive && input.gpus.is_empty() {
        warnings.push(UiText::new("guided.warning.cardsNotProbed"));
    }

    let mut selected: Vec<u32> = Vec::new();
    let mut excluded: Vec<GuidedGpuExclusion> = Vec::new();

    for gpu in input.gpus {
        let name = gpu.name.clone();

        // Vendor: el paquete verificado del manifiesto exige NVIDIA.
        let vendor_ok = match accelerator {
            Some(acc) => gpu.vendor_nvidia && acc.vendor == super::manifest::Vendor::Nvidia,
            None => gpu.vendor_nvidia,
        };
        if !vendor_ok {
            excluded.push(GuidedGpuExclusion {
                index: gpu.index,
                name,
                reason: UiText::new("guided.excluded.vendor"),
                simple_reason: UiText::new("guided.excludedPlain.vendor"),
            });
            continue;
        }

        // Compute capability dentro del intervalo documentado [min, max].
        if let Some(acc) = accelerator {
            if let Some(minimum) = &acc.min_compute_capability {
                match &gpu.compute_capability {
                    None => {
                        excluded.push(GuidedGpuExclusion {
                            index: gpu.index,
                            name,
                            reason: UiText::new("guided.excluded.capabilityUnknown")
                                .text("minimum", minimum.as_str()),
                            simple_reason: UiText::new("guided.excludedPlain.capabilityUnknown"),
                        });
                        continue;
                    }
                    Some(capability) => {
                        use std::cmp::Ordering;
                        match super::manifest::compare_dotted_decimal(capability, minimum) {
                            Some(Ordering::Less) => {
                                excluded.push(GuidedGpuExclusion {
                                    index: gpu.index,
                                    name,
                                    reason: UiText::new("guided.excluded.capabilityLow")
                                        .text("capability", capability.as_str())
                                        .text("minimum", minimum.as_str()),
                                    simple_reason: UiText::new(
                                        "guided.excludedPlain.capabilityLow",
                                    ),
                                });
                                continue;
                            }
                            Some(Ordering::Greater)
                                if acc.max_compute_capability.as_deref().is_some_and(
                                    |maximum| {
                                        super::manifest::compare_dotted_decimal(capability, maximum)
                                            == Some(Ordering::Greater)
                                    },
                                ) =>
                            {
                                // Por encima del máximo documentado: arquitectura
                                // más nueva que la documentada → no se afirma
                                // compatibilidad (misma semántica que T1.4B).
                                excluded.push(GuidedGpuExclusion {
                                    index: gpu.index,
                                    name,
                                    reason: UiText::new("guided.excluded.capabilityHigh")
                                        .text("capability", capability.as_str())
                                        .text(
                                            "maximum",
                                            acc.max_compute_capability.as_deref().unwrap_or("?"),
                                        ),
                                    simple_reason: UiText::new(
                                        "guided.excludedPlain.capabilityHigh",
                                    ),
                                });
                                continue;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        // API CUDA del driver (versión mayor; nunca número de driver).
        if let Some(acc) = accelerator {
            if let Some(minimum_api) = acc.min_cuda_driver_api {
                match gpu.cuda_driver_api {
                    None => {
                        excluded.push(GuidedGpuExclusion {
                            index: gpu.index,
                            name,
                            reason: UiText::new("guided.excluded.driverUnknown")
                                .int("minimum", minimum_api),
                            simple_reason: UiText::new("guided.excludedPlain.driverUnknown"),
                        });
                        continue;
                    }
                    Some(api) if api < minimum_api => {
                        excluded.push(GuidedGpuExclusion {
                            index: gpu.index,
                            name,
                            reason: UiText::new("guided.excluded.driverLow")
                                .int("api", api)
                                .int("minimum", minimum_api),
                            simple_reason: UiText::new("guided.excludedPlain.driverLow"),
                        });
                        continue;
                    }
                    _ => {}
                }
            }
        }

        selected.push(gpu.index);
    }

    selected.sort_unstable();
    selected.dedup();

    // Modo multi-GPU: la documentación exige modo con 2+ tarjetas y RECHAZA
    // el modo con una sola (`docs/configuration/gpus.md` §Modes). Para
    // tarjetas iguales de 16 GB documenta peer (§Two 16 GB cards).
    let mode = match selected.len() {
        0 => None,
        1 => None,
        _ => Some(GpuMode::Peer),
    };

    GuidedGpuSelection {
        selected,
        excluded,
        mode,
        conclusive: input.nvidia_conclusive,
    }
}

/// Estimación de memoria: pesos ≈ tamaño del archivo del modelo + margen de
/// reservas propuestas, contra VRAM total de las tarjetas elegidas + RAM
/// disponible. ETIQUETADA como estimación: ninguna cifra es una medida y la
/// caché KV por token NO se calcula (la documentación no da una cifra válida
/// para todos los modelos: varía por familia; se declara y se propone el
/// contexto por defecto documentado).
fn estimate_memory(
    input: &GuidedProposalInput<'_>,
    gpu: &GuidedGpuSelection,
    warnings: &mut Vec<UiText>,
) -> GuidedFit {
    let weights = input.model_size_bytes;
    if weights.is_none() {
        warnings.push(UiText::new("guided.warning.modelSize"));
    }

    // VRAM total de las tarjetas elegidas: solo si TODAS la reportan (mezclar
    // conocidas y desconocidas fingiría una precisión que no existe). Con
    // selección Auto (0 elegidas) no hay VRAM atribuible a la selección.
    let vram_total = if gpu.selected.is_empty() {
        None
    } else {
        let known = input
            .gpus
            .iter()
            .filter(|g| gpu.selected.contains(&g.index));
        let all_known = known.clone().all(|g| g.vram_bytes.is_some());
        if all_known {
            known.filter_map(|g| g.vram_bytes).reduce(|a, b| a + b)
        } else {
            warnings.push(UiText::new("guided.warning.cardMemory"));
            None
        }
    };

    let ram = input.ram_available_bytes;
    if ram.is_none() {
        warnings.push(UiText::new("guided.warning.ram"));
    }

    // Margen: las reservas propuestas (VRAM + RAM). La caché KV crece con el
    // contexto y su tamaño por token no está documentado para todos los
    // modelos, así que NO se suma una cifra (declarado en `estimate`).
    let margin_bytes = (VRAM_RESERVE_PROPOSED_MIB as u64) * 1024 * 1024
        + (RAM_RESERVE_PROPOSED_MIB as u64) * 1024 * 1024;

    let usable = match (vram_total, ram) {
        (Some(vram), Some(ram)) => Some(vram.saturating_add(ram).saturating_sub(margin_bytes)),
        _ => None,
    };

    let (fits, summary) = match (weights, usable) {
        (Some(weights), Some(usable)) => {
            if weights <= usable {
                // Tres veredictos llanos según dónde quepa:
                // - cabe entero en las tarjetas elegidas;
                // - no cabe entero en las tarjetas pero sí en tarjetas+RAM
                //   (el motor mantiene en RAM lo que no cabe: diseño
                //   documentado, «with what does not fit in VRAM (the experts
                //   of a mixture-of-experts model) in system RAM», README
                //   0.7.2);
                // - no se knows la VRAM de las tarjetas: sólo se afirma el
                //   total tarjetas+RAM.
                let code = match vram_total {
                    Some(vram) if weights > vram => "guided.fit.cardsRam",
                    Some(_) => "guided.fit.cards",
                    None => "guided.fit.ram",
                };
                (true, UiText::new(code).int("bytes", weights))
            } else {
                (
                    false,
                    UiText::new("guided.fit.tooBig")
                        .int("bytes", weights)
                        .int("freeBytes", usable),
                )
            }
        }
        _ => (true, UiText::new("guided.fit.unknown")),
    };

    let estimate = match weights {
        Some(weights) => UiText::new("guided.estimate.byFile").int("weightsBytes", weights),
        None => UiText::new("guided.estimate.byFileUnknown"),
    }
    .int("vramReserveMib", VRAM_RESERVE_PROPOSED_MIB)
    .int("ramReserveMib", RAM_RESERVE_PROPOSED_MIB);

    GuidedFit {
        fits,
        weights_bytes: weights,
        vram_total_bytes: vram_total,
        ram_available_bytes: ram,
        usable_bytes: usable,
        kv_per_token_known: false,
        summary,
        estimate,
    }
}

/// Entradas explicadas: una por valor propuesto, con certeza y evidencia.
/// Los textos citan la documentación empaquetada de Basalt 0.7.2 (solo
/// lectura); ninguna cifra se inventa.
///
/// T1.6B: con familia RECONOCIDA se añaden entradas específicas (familia y
/// `ple-io`) y el contexto/KV/kv-resident se explican con la guía de la
/// familia. SIN familia (nombre no documentado) las entradas son EXACTAMENTE
/// las de T1.6 (mismo orden, mismos textos): ese camino queda protegido.
fn build_entries(
    gpu: &GuidedGpuSelection,
    profile: &EngineProfile,
    fit: &GuidedFit,
    family: Option<&ModelFamily>,
) -> Vec<GuidedEntry> {
    // Dato tal cual (nombres, rutas, números sin unidad): no se traduce.
    let data = |text: String| UiText::new("guided.value.text").text("text", text);
    let gpu_value = match gpu.selected.len() {
        0 => UiText::new("guided.value.gpuAuto"),
        _ => data(
            gpu.selected
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        ),
    };
    let gpu_choice = match gpu.selected.len() {
        0 => UiText::new("guided.explain.gpuAuto"),
        1 => UiText::new("guided.explain.gpuOne"),
        n => UiText::new("guided.explain.gpuSeveral").int("count", n),
    };
    let gpu_explanation = if gpu.excluded.is_empty() {
        gpu_choice
    } else {
        UiText::new("guided.explain.gpuExcluded")
            .ui("choice", gpu_choice)
            .list(
                "cards",
                gpu.excluded
                    .iter()
                    .map(|e| match e.name.as_deref() {
                        Some(name) => UiText::new("guided.card.named").text("name", name),
                        None => UiText::new("guided.card.index").int("index", e.index),
                    })
                    .collect(),
            )
            .list(
                "reasons",
                gpu.excluded.iter().map(|e| e.reason.clone()).collect(),
            )
    };

    let gpu_mode_value = match gpu.mode {
        Some(GpuMode::Peer) => data("peer".to_string()),
        Some(GpuMode::Split) => data("split".to_string()),
        None => UiText::new("guided.value.noMode"),
    };
    let gpu_mode_explanation = UiText::new(match gpu.mode {
        Some(GpuMode::Peer) => "guided.explain.modePeer",
        Some(GpuMode::Split) => "guided.explain.modeSplit",
        None => "guided.explain.modeNone",
    });

    let mut entries: Vec<GuidedEntry> = vec![
        GuidedEntry {
            field: "name".to_string(),
            label: UiText::new("guided.label.name"),
            value: data(profile.name.clone()),
            explanation: UiText::new("guided.explain.name"),
            certainty: Certainty::PrudentDefault,
            evidence: UiText::new("guided.evidence.name"),
        },
        GuidedEntry {
            field: "exePath".to_string(),
            label: UiText::new("guided.label.exePath"),
            value: data(profile.exe_path.display().to_string()),
            explanation: UiText::new("guided.explain.exePath"),
            // CORRECCIÓN 2 de T1.6B: que el ejecutable exista en ESTA máquina
            // es un HECHO DEL EQUIPO, no «documentado por el motor».
            certainty: Certainty::MachineFact,
            evidence: UiText::new("guided.evidence.exePath"),
        },
        GuidedEntry {
            field: "pythonPath".to_string(),
            label: UiText::new("guided.label.pythonPath"),
            value: profile
                .python_path
                .as_ref()
                .map(|p| data(p.display().to_string()))
                .unwrap_or_else(|| UiText::new("guided.value.notDerivable")),
            explanation: UiText::new("guided.explain.pythonPath"),
            // CORRECCIÓN 2 de T1.6B: que el intérprete exista en ESTA máquina
            // es un HECHO DEL EQUIPO.
            certainty: Certainty::MachineFact,
            evidence: UiText::new("guided.evidence.pythonPath"),
        },
        GuidedEntry {
            field: "modelPath".to_string(),
            label: UiText::new("guided.label.modelPath"),
            value: data(profile.model_path.display().to_string()),
            explanation: UiText::new("guided.explain.modelPath"),
            // CORRECCIÓN 2 de T1.6B: el archivo del modelo y sus tamaños son
            // HECHOS DEL EQUIPO.
            certainty: Certainty::MachineFact,
            evidence: UiText::new("guided.evidence.modelPath"),
        },
        GuidedEntry {
            field: "gpu".to_string(),
            label: UiText::new("guided.label.gpu"),
            value: gpu_value,
            explanation: gpu_explanation,
            certainty: Certainty::Documented,
            evidence: UiText::new("guided.evidence.gpu"),
        },
        GuidedEntry {
            field: "gpuMode".to_string(),
            label: UiText::new("guided.label.gpuMode"),
            value: gpu_mode_value,
            explanation: gpu_mode_explanation,
            certainty: Certainty::Documented,
            evidence: UiText::new("guided.evidence.gpuMode"),
        },
        GuidedEntry {
            field: "port".to_string(),
            label: UiText::new("guided.label.port"),
            value: data(profile.port.to_string()),
            explanation: UiText::new("guided.explain.port"),
            certainty: Certainty::PrudentDefault,
            evidence: UiText::new("guided.evidence.port"),
        },
        GuidedEntry {
            field: "maxContext".to_string(),
            label: UiText::new("guided.label.maxContext"),
            value: UiText::new("guided.value.tokens").int("tokens", profile.max_context),
            explanation: match family {
                Some(f) if profile.max_context > DEFAULT_CONTEXT_TOKENS => {
                    let text = if profile.kv_resident > 0 {
                        UiText::new("guided.explain.contextLargestSplit")
                            .int("cells", profile.kv_resident)
                    } else {
                        UiText::new("guided.explain.contextLargest")
                    };
                    text.text("model", f.model)
                        .text("kv", kv_literal(profile.kv))
                        .int("maxContext", f.max_context)
                }
                Some(f) => UiText::new(if f.kv_total_bytes_per_token(profile.kv).is_none() {
                    "guided.explain.contextKvUnknown"
                } else {
                    "guided.explain.contextNoStep"
                })
                .text("model", f.model)
                .int("context", DEFAULT_CONTEXT_TOKENS)
                .text("kv", kv_literal(profile.kv)),
                None => UiText::new("guided.explain.contextDefault"),
            },
            certainty: match family {
                Some(_) if profile.max_context > DEFAULT_CONTEXT_TOKENS => Certainty::Estimated,
                _ => Certainty::Documented,
            },
            evidence: match family {
                Some(f) => UiText::new("guided.evidence.contextFamily")
                    .ui("source", f.source.text())
                    .ui("contextSource", f.context_source.text())
                    .text("version", super::model_families::TABLE_VERSION.to_string()),
                None => UiText::new("guided.evidence.contextDefault"),
            },
        },
        GuidedEntry {
            field: "kv".to_string(),
            label: UiText::new("guided.label.kv"),
            value: data(kv_literal(profile.kv).to_string()),
            explanation: match family {
                Some(f) => UiText::new(if f.recommended_kv == Some(profile.kv) {
                    "guided.explain.kvRecommended"
                } else {
                    "guided.explain.kvDefault"
                })
                .text("model", f.model)
                .text("kv", kv_literal(profile.kv)),
                None => UiText::new("guided.explain.kvAllModels"),
            },
            certainty: Certainty::Documented,
            evidence: match family {
                Some(f) => UiText::new("guided.evidence.kvFamily").ui("source", f.source.text()),
                None => UiText::new("guided.evidence.kvDefault"),
            },
        },
        GuidedEntry {
            field: "kvResident".to_string(),
            label: UiText::new("guided.label.kvResident"),
            value: UiText::new("guided.value.count").int("count", profile.kv_resident),
            explanation: match (family, profile.kv_resident) {
                (None, _) => UiText::new("guided.explain.residentDefault"),
                (Some(_), n) if n > 0 => {
                    UiText::new("guided.explain.residentSplit").int("cells", n)
                }
                (Some(f), _) => match f.kv_resident_min {
                    Some(min) => UiText::new("guided.explain.residentZeroMin").int("minCells", min),
                    None if f.kv_resident_applies => {
                        UiText::new("guided.explain.residentZeroNoMin")
                    }
                    None => UiText::new("guided.explain.residentUndocumented"),
                },
            },
            certainty: if profile.kv_resident > 0 {
                Certainty::Estimated
            } else {
                Certainty::Documented
            },
            evidence: match family {
                Some(_) => UiText::new("guided.evidence.kvResidentFamily"),
                None => UiText::new("guided.evidence.kvResident"),
            },
        },
        GuidedEntry {
            field: "expertCache".to_string(),
            label: UiText::new("guided.label.expertCache"),
            value: UiText::new("guided.value.expertsAuto"),
            explanation: UiText::new("guided.explain.expertCache"),
            certainty: Certainty::Documented,
            evidence: UiText::new("guided.evidence.expertCache"),
        },
        GuidedEntry {
            field: "vramReserveMib".to_string(),
            label: UiText::new("guided.label.vramReserveMib"),
            value: UiText::new("guided.value.mib").int("mib", profile.vram_reserve_mib),
            explanation: UiText::new("guided.explain.vramReserve"),
            certainty: Certainty::PrudentDefault,
            evidence: UiText::new("guided.evidence.vramReserve"),
        },
        GuidedEntry {
            field: "ramReserveMib".to_string(),
            label: UiText::new("guided.label.ramReserveMib"),
            value: UiText::new("guided.value.mib").int("mib", profile.ram_reserve_mib),
            explanation: UiText::new("guided.explain.ramReserve"),
            certainty: Certainty::Documented,
            evidence: UiText::new("guided.evidence.ramReserve"),
        },
        GuidedEntry {
            field: "peerReserveMib".to_string(),
            label: UiText::new("guided.label.peerReserveMib"),
            value: UiText::new("guided.value.mib").int("mib", profile.peer_reserve_mib),
            explanation: UiText::new("guided.explain.peerReserve"),
            certainty: Certainty::Documented,
            evidence: UiText::new("guided.evidence.peerReserve"),
        },
        GuidedEntry {
            field: "residentExperts".to_string(),
            label: UiText::new("guided.label.residentExperts"),
            value: UiText::new("guided.value.noFlag"),
            explanation: UiText::new("guided.explain.residentExperts"),
            certainty: Certainty::Documented,
            evidence: UiText::new("guided.evidence.residentExperts"),
        },
        GuidedEntry {
            field: "parallel".to_string(),
            label: UiText::new("guided.label.parallel"),
            value: data("1".to_string()),
            explanation: UiText::new("guided.explain.parallel"),
            certainty: Certainty::Documented,
            evidence: UiText::new("guided.evidence.parallel"),
        },
        GuidedEntry {
            field: "slotFullContext".to_string(),
            label: UiText::new("guided.label.slotFullContext"),
            value: UiText::new("guided.value.retired"),
            explanation: UiText::new("guided.explain.slotFullContext"),
            certainty: Certainty::Documented,
            evidence: UiText::new("guided.evidence.slotFullContext"),
        },
        GuidedEntry {
            field: "fit".to_string(),
            label: UiText::new("guided.label.fit"),
            value: UiText::new(if fit.fits {
                "guided.value.fits"
            } else {
                "guided.value.doesNotFit"
            }),
            explanation: fit.estimate.clone(),
            certainty: Certainty::Estimated,
            evidence: UiText::new("guided.evidence.fit"),
        },
    ];

    // T1.6B: entradas adicionales SOLO para familia reconocida. Sin familia
    // (nombre no documentado) `entries` queda EXACTAMENTE como el vec de T1.6
    // (mismo orden y mismos textos): ese camino queda protegido.
    if let Some(family) = family {
        // Entrada de familia, delante de todo.
        entries.insert(
            0,
            GuidedEntry {
                field: "family".to_string(),
                label: UiText::new("guided.label.family"),
                value: UiText::new("guided.value.family")
                    .text("model", family.model)
                    .text("architecture", family.architecture),
                explanation: UiText::new("guided.explain.family").text("model", family.model),
                certainty: Certainty::Documented,
                evidence: UiText::new("guided.evidence.familyTable")
                    .ui("source", family.source.text())
                    .text("version", super::model_families::TABLE_VERSION.to_string()),
            },
        );
        // Entrada ple-io, tras «kv», solo si la familia lo documenta.
        if family.ple_io {
            let ple_entry = GuidedEntry {
                field: "pleIo".to_string(),
                label: UiText::new("guided.label.pleIo"),
                value: UiText::new(match profile.ple_io {
                    Some(PleIo::Ram) => "guided.value.pleIoRam",
                    Some(PleIo::Direct) => "guided.value.pleIoDirect",
                    None => "guided.value.pleIoDefault",
                }),
                explanation: UiText::new("guided.explain.pleIo"),
                certainty: Certainty::Documented,
                evidence: UiText::new("guided.evidence.pleIo"),
            };
            let pos = entries
                .iter()
                .position(|e| e.field == "kv")
                .map(|i| i + 1)
                .unwrap_or(entries.len());
            entries.insert(pos, ple_entry);
        }
    }

    entries
}

/// Frase llana de una tarjeta que no se usa, con su nombre si es legible.
fn excluded_sentence(exclusion: &GuidedGpuExclusion) -> UiText {
    match exclusion.name.as_deref() {
        Some(name) => UiText::new("guided.summary.excludedNamed").text("name", name),
        None => UiText::new("guided.summary.excluded"),
    }
    .ui("reason", exclusion.simple_reason.clone())
}

/// Frase llana del contexto, en tokens y en páginas aproximadas.
fn context_sentence(tokens: u32) -> UiText {
    UiText::new("guided.summary.context")
        .int("tokens", tokens)
        .int("pages", tokens / TOKENS_PER_PAGE)
}

/// Resumen llano del modo sencillo: frases sin jerga (nada de «KV»,
/// «compute capability», «puerto» ni «venv»). Las cifras son estimaciones y
/// se dice.
///
/// T1.6B: con familia reconocida (`memory_plan` presente) el resumen es UNA
/// frase llana del reparto (tarjetas + RAM + disco) + la frase de contexto +
/// la caveat de estimación. SIN familia, el resumen es EXACTAMENTE el de T1.6
/// (frases de tarjetas, exclusiones, `fit.summary`, contexto por defecto,
/// caveat): ese camino queda protegido.
fn build_simple_summary(
    input: &GuidedProposalInput<'_>,
    gpu: &GuidedGpuSelection,
    fit: &GuidedFit,
    memory_plan: Option<&GuidedMemoryPlan>,
    max_context: u32,
) -> Vec<UiText> {
    let mut summary: Vec<UiText> = Vec::new();

    // Familia reconocida: una frase llana del reparto + contexto + caveat.
    if let Some(plan) = memory_plan {
        summary.push(plan.verdict_simple.clone());
        summary.extend(gpu.excluded.iter().map(excluded_sentence));
        summary.push(context_sentence(max_context));
        summary.push(UiText::new("guided.summary.estimates"));
        return summary;
    }

    // Sin familia: comportamiento T1.6 idéntico (byte a byte).
    let names = |indices: &[u32]| -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        for index in indices {
            let gpu = input.gpus.iter().find(|g| g.index == *index)?;
            parts.push(gpu.name.clone()?);
        }
        Some(parts.join(", "))
    };
    let cards = gpu.selected.len();
    summary.push(match (cards, names(&gpu.selected)) {
        (0, _) => UiText::new("guided.summary.cardsUnknown"),
        (_, Some(names)) => UiText::new("guided.summary.cardsNamed")
            .int("cards", cards)
            .text("names", names),
        (_, None) => UiText::new("guided.summary.cards").int("cards", cards),
    });
    summary.extend(gpu.excluded.iter().map(excluded_sentence));

    // Memoria del modelo.
    summary.push(fit.summary.clone());

    // Contexto (cifra llana + estimación declarada).
    summary.push(context_sentence(DEFAULT_CONTEXT_TOKENS));
    summary.push(UiText::new("guided.summary.estimates"));

    summary
}

// ---------------------------------------------------------------------------
// Capa de E/S: descubrimiento de modelos (solo lectura)
// ---------------------------------------------------------------------------

/// Profundidad máxima de recorrido por raíz (mismo espíritu que T1.2).
const MAX_MODEL_SCAN_DEPTH: usize = 3;
/// Directorios visitados máximo por raíz.
const MAX_MODEL_SCAN_DIRS: usize = 256;
/// Entradas leídas máximo por raíz.
const MAX_MODEL_SCAN_ENTRIES: usize = 1024;
/// Carpetas de usuario máximo por invocación (misma cota que T1.2).
const MAX_MODEL_SCAN_USER_FOLDERS: usize = 16;
/// Modelos totales máximo por informe (acotamiento global).
const MAX_MODELS_FOUND: usize = 128;
/// Tiempo máximo por raíz (T5, D8): al cumplirse se para esa raíz, se
/// declara dónde y se conserva lo encontrado.
pub const MAX_MODEL_SCAN_MILLIS_PER_ROOT: u64 = 5_000;
/// Tiempo máximo de toda la búsqueda (T5, D8): las raíces que no llegan a
/// empezar se declaran.
pub const MAX_MODEL_SCAN_MILLIS_TOTAL: u64 = 15_000;

/// Límites de la búsqueda, tal como se declaran a la interfaz (T5).
pub const MODEL_SCAN_LIMITS: ModelScanLimits = ModelScanLimits {
    max_depth: MAX_MODEL_SCAN_DEPTH,
    max_dirs_per_root: MAX_MODEL_SCAN_DIRS,
    max_entries_per_root: MAX_MODEL_SCAN_ENTRIES,
    max_user_folders: MAX_MODEL_SCAN_USER_FOLDERS,
    max_models: MAX_MODELS_FOUND,
    max_millis_per_root: MAX_MODEL_SCAN_MILLIS_PER_ROOT,
    max_millis_total: MAX_MODEL_SCAN_MILLIS_TOTAL,
};

/// Límites declarados de la búsqueda de modelos (DTO público, T5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelScanLimits {
    pub max_depth: usize,
    pub max_dirs_per_root: usize,
    pub max_entries_per_root: usize,
    pub max_user_folders: usize,
    pub max_models: usize,
    pub max_millis_per_root: u64,
    pub max_millis_total: u64,
}

/// Reloj de la búsqueda en milisegundos desde un origen cualquiera (T5).
/// Inyectable para que las pruebas del límite de tiempo sean deterministas;
/// por defecto, el reloj monotónico real desde que se crea.
#[derive(Clone)]
pub struct ScanClock(std::sync::Arc<dyn Fn() -> u64 + Send + Sync>);

impl ScanClock {
    /// Reloj monotónico real.
    pub fn real() -> Self {
        let origin = std::time::Instant::now();
        Self(std::sync::Arc::new(move || {
            u64::try_from(origin.elapsed().as_millis()).unwrap_or(u64::MAX)
        }))
    }

    /// Reloj a medida (pruebas).
    #[cfg(test)]
    pub fn from_fn(now: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(now))
    }

    fn now(&self) -> u64 {
        (self.0)()
    }
}

impl Default for ScanClock {
    fn default() -> Self {
        Self::real()
    }
}

impl std::fmt::Debug for ScanClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScanClock")
    }
}

/// Plazo de una raíz: el suyo propio o el total, el que llegue antes.
#[derive(Debug, Clone, Copy)]
struct ScanDeadline {
    at_ms: u64,
    /// `true` si manda el plazo total (no el de la raíz).
    total: bool,
}

/// Un modelo `.basalt` encontrado por el descubrimiento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedModel {
    pub name: String,
    pub path: PathBuf,
    pub folder: PathBuf,
    /// Tamaño en bytes leído de los metadatos; `None` = no legible en este
    /// momento (se declara, nunca se estima).
    pub size_bytes: Option<u64>,
}

/// Aviso parcial del descubrimiento de modelos (no descarta resultados).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelScanWarning {
    /// Código estable: `scopeBlocked`, `folderUnreadable`, `scanLimitReached`,
    /// `tooManyFolders`, `profilesUnreadable`, `profileModelMissing`,
    /// `reparsePointSkipped`, `modelLimitReached`.
    pub code: String,
    pub message: UiText,
    pub path: Option<String>,
}

/// Informe completo del descubrimiento de modelos (núcleo puro, testeable).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelScanReport {
    pub models: Vec<ScannedModel>,
    pub warnings: Vec<ModelScanWarning>,
    /// `true` si algún límite (por raíz o global) cortó el recorrido.
    pub truncated: bool,
}

/// Entradas del descubrimiento de modelos (todas ya resueltas por el
/// llamador: rutas de perfiles, carpetas de usuario y carpeta de la app).
/// POSEE las rutas (`PathBuf`) para poder moverse al hilo bloqueante del
/// runtime de Tauri.
#[derive(Debug, Clone, Default)]
pub struct ModelScanRequest {
    pub profile_model_paths: Vec<PathBuf>,
    pub user_folders: Vec<PathBuf>,
    pub app_models_dir: Option<PathBuf>,
    /// Reloj del límite de tiempo (T5): el real por defecto.
    pub clock: ScanClock,
}

/// Descubre archivos `.basalt` de SOLO LECTURA en las fuentes pedidas.
/// Mismo ámbito endurecido y mismos límites que T1.2: rutas fuera del ámbito
/// se declaran y no se consultan; nunca se desciende por puntos de
/// reanálisis y los que se omiten se declaran; los problemas parciales son
/// avisos y nunca descartan lo encontrado. Deduplica por ruta (minúsculas,
/// Windows no distingue casing) conservando la primera aparición (orden:
/// perfiles → carpetas de usuario → carpeta de la app).
pub fn scan_models(request: &ModelScanRequest) -> ModelScanReport {
    scan_models_with(request, "basalt")
}

/// La misma búsqueda para otra extensión (T7: los `.gguf` de llama.cpp).
pub(crate) fn scan_models_with(request: &ModelScanRequest, extension: &str) -> ModelScanReport {
    let mut models: Vec<ScannedModel> = Vec::new();
    let mut warnings: Vec<ModelScanWarning> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut truncated = false;
    let clock = &request.clock;
    let total_deadline = clock.now().saturating_add(MAX_MODEL_SCAN_MILLIS_TOTAL);
    // Plazo de la raíz que empieza ahora; `None` = ya no queda tiempo total
    // (se declara la raíz que no se examinó y se sigue sin tocarla).
    let root_deadline = |root: &Path,
                         warnings: &mut Vec<ModelScanWarning>,
                         truncated: &mut bool|
     -> Option<ScanDeadline> {
        let now = clock.now();
        if now >= total_deadline {
            *truncated = true;
            warnings.push(ModelScanWarning {
                code: "totalTimeLimitReached".to_string(),
                message: UiText::new("guided.scan.totalTimeLimit")
                    .text("path", root.to_string_lossy())
                    .int("seconds", MAX_MODEL_SCAN_MILLIS_TOTAL / 1000),
                path: Some(root.to_string_lossy().into_owned()),
            });
            return None;
        }
        let own = now.saturating_add(MAX_MODEL_SCAN_MILLIS_PER_ROOT);
        Some(if own <= total_deadline {
            ScanDeadline {
                at_ms: own,
                total: false,
            }
        } else {
            ScanDeadline {
                at_ms: total_deadline,
                total: true,
            }
        })
    };

    // 1. Rutas de modelo de los perfiles guardados (tal cual; se declara si
    //    ya no existen o quedan fuera del ámbito).
    for path in &request.profile_model_paths {
        if let Some(block) = super::scope::scope_block(path, false) {
            warnings.push(ModelScanWarning {
                code: "scopeBlocked".to_string(),
                message: UiText::new("guided.scan.profileOutOfScope")
                    .text("path", path.to_string_lossy())
                    .ui("reason", block.ui_reason()),
                path: Some(path.to_string_lossy().into_owned()),
            });
            continue;
        }
        match std::fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => {
                push_model(&mut models, &mut seen, path, &mut warnings, &mut truncated);
            }
            _ => warnings.push(ModelScanWarning {
                code: "profileModelMissing".to_string(),
                message: UiText::new("guided.scan.profileModelMissing")
                    .text("path", path.to_string_lossy()),
                path: Some(path.to_string_lossy().into_owned()),
            }),
        }
    }

    // 2. Carpetas elegidas con el diálogo seguro (validadas por Rust antes
    //    de llegar aquí: absolutas, no de red, acotadas).
    if request.user_folders.len() > MAX_MODEL_SCAN_USER_FOLDERS {
        warnings.push(ModelScanWarning {
            code: "tooManyFolders".to_string(),
            message: UiText::new("guided.scan.tooManyFolders")
                .int("max", MAX_MODEL_SCAN_USER_FOLDERS),
            path: None,
        });
    }
    for folder in request
        .user_folders
        .iter()
        .take(MAX_MODEL_SCAN_USER_FOLDERS)
    {
        let Some(deadline) = root_deadline(folder, &mut warnings, &mut truncated) else {
            continue;
        };
        scan_folder(
            folder,
            extension,
            ScanBudget { clock, deadline },
            &mut models,
            &mut seen,
            &mut warnings,
            &mut truncated,
        );
    }

    // 3. Carpeta de modelos de la app (`app_local_data_dir()/models`): puede
    //    faltar (no es un error: se omite en silencio, declarado en la
    //    decisión de arquitectura).
    if let Some(dir) = request.app_models_dir.as_deref() {
        if dir.is_dir() {
            if let Some(deadline) = root_deadline(dir, &mut warnings, &mut truncated) {
                scan_folder(
                    dir,
                    extension,
                    ScanBudget { clock, deadline },
                    &mut models,
                    &mut seen,
                    &mut warnings,
                    &mut truncated,
                );
            }
        }
    }

    ModelScanReport {
        models,
        warnings,
        truncated,
    }
}

/// Añade un modelo encontrado respetando la deduplicación y el tope global.
fn push_model(
    models: &mut Vec<ScannedModel>,
    seen: &mut std::collections::HashSet<String>,
    path: &Path,
    warnings: &mut Vec<ModelScanWarning>,
    truncated: &mut bool,
) {
    let key = path.to_string_lossy().to_lowercase();
    if !seen.insert(key) {
        return;
    }
    if models.len() >= MAX_MODELS_FOUND {
        *truncated = true;
        warnings.push(ModelScanWarning {
            code: "modelLimitReached".to_string(),
            message: UiText::new("guided.scan.modelLimit").int("max", MAX_MODELS_FOUND),
            path: None,
        });
        return;
    }
    let size = std::fs::metadata(path).ok().map(|m| m.len());
    models.push(ScannedModel {
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: path.to_path_buf(),
        folder: path.parent().map(|p| p.to_path_buf()).unwrap_or_default(),
        size_bytes: size,
    });
}

/// Reloj y plazo de una raíz (T5).
#[derive(Clone, Copy)]
struct ScanBudget<'a> {
    clock: &'a ScanClock,
    deadline: ScanDeadline,
}

/// Recorre UNA carpeta con los límites de T1.2: profundidad ≤3, ≤256
/// directorios y ≤1024 entradas por raíz; nunca desciende por puntos de
/// reanálisis (los omite y los declara). T5: además, se para al cumplirse
/// su plazo (el de la raíz o el total) y lo declara.
fn scan_folder(
    root: &Path,
    extension: &str,
    budget: ScanBudget<'_>,
    models: &mut Vec<ScannedModel>,
    seen: &mut std::collections::HashSet<String>,
    warnings: &mut Vec<ModelScanWarning>,
    truncated: &mut bool,
) {
    if let Some(block) = super::scope::scope_block(root, true) {
        warnings.push(ModelScanWarning {
            code: "scopeBlocked".to_string(),
            message: UiText::new("guided.scan.folderOutOfScope")
                .text("path", root.to_string_lossy())
                .ui("reason", block.ui_reason()),
            path: Some(root.to_string_lossy().into_owned()),
        });
        return;
    }
    if !root.is_dir() {
        warnings.push(ModelScanWarning {
            code: "folderUnreadable".to_string(),
            message: UiText::new("guided.scan.folderUnreadable")
                .text("path", root.to_string_lossy()),
            path: Some(root.to_string_lossy().into_owned()),
        });
        return;
    }

    let mut limit_hit = false;
    let mut time_hit = false;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut dirs_visited = 0usize;
    let mut entries_read = 0usize;

    while let Some((dir, depth)) = stack.pop() {
        if budget.clock.now() >= budget.deadline.at_ms {
            time_hit = true;
            break;
        }
        if dirs_visited >= MAX_MODEL_SCAN_DIRS {
            limit_hit = true;
            break;
        }
        dirs_visited += 1;
        let read_dir = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => {
                warnings.push(ModelScanWarning {
                    code: "folderUnreadable".to_string(),
                    message: UiText::new("guided.scan.subfolderUnreadable")
                        .text("path", dir.to_string_lossy()),
                    path: Some(dir.to_string_lossy().into_owned()),
                });
                continue;
            }
        };
        let mut entries: Vec<std::fs::DirEntry> = Vec::new();
        for entry in read_dir {
            if entries_read >= MAX_MODEL_SCAN_ENTRIES {
                limit_hit = true;
                break;
            }
            entries_read += 1;
            if let Ok(entry) = entry {
                entries.push(entry);
            }
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            // Puntos de reanálisis (enlaces, junctions): nunca se desciende ni
            // se listan como modelo; se omiten y se declaran.
            if let Ok(metadata) = std::fs::symlink_metadata(&path) {
                if super::scope::is_reparse_point(&metadata) {
                    warnings.push(ModelScanWarning {
                        code: "reparsePointSkipped".to_string(),
                        message: UiText::new("guided.scan.linkSkipped")
                            .text("path", path.to_string_lossy()),
                        path: Some(path.to_string_lossy().into_owned()),
                    });
                    continue;
                }
            }
            // Archivo de modelo (extensión sin distinción de mayúsculas).
            let is_model = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension));
            if is_model {
                push_model(models, seen, &path, warnings, truncated);
                continue;
            }
            // Descender en subdirectorios mientras haya profundidad.
            if depth < MAX_MODEL_SCAN_DEPTH {
                if let Ok(metadata) = std::fs::symlink_metadata(&path) {
                    if metadata.is_dir() {
                        stack.push((path, depth + 1));
                    }
                }
            }
        }
        if limit_hit {
            break;
        }
    }
    if limit_hit {
        *truncated = true;
        warnings.push(ModelScanWarning {
            code: "scanLimitReached".to_string(),
            message: UiText::new("guided.scan.limitReached").text("path", root.to_string_lossy()),
            path: Some(root.to_string_lossy().into_owned()),
        });
    }
    if time_hit {
        *truncated = true;
        let (code, text, millis) = if budget.deadline.total {
            (
                "totalTimeLimitReached",
                "guided.scan.totalTimeLimit",
                MAX_MODEL_SCAN_MILLIS_TOTAL,
            )
        } else {
            (
                "timeLimitReached",
                "guided.scan.timeLimit",
                MAX_MODEL_SCAN_MILLIS_PER_ROOT,
            )
        };
        warnings.push(ModelScanWarning {
            code: code.to_string(),
            message: UiText::new(text)
                .text("path", root.to_string_lossy())
                .int("seconds", millis / 1000),
            path: Some(root.to_string_lossy().into_owned()),
        });
    }
}

// ---------------------------------------------------------------------------
// DTOs del contrato IPC (camelCase espejo para la interfaz)
// ---------------------------------------------------------------------------

/// Modelo `.basalt` descubierto (DTO público).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedModelDto {
    pub name: String,
    pub path: String,
    pub folder: String,
    /// Tamaño en bytes; `null` = no legible (declarado, nunca estimado).
    pub size_bytes: Option<u64>,
}

/// Aviso parcial del descubrimiento de modelos (DTO público).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedModelWarningDto {
    pub code: String,
    pub message: UiText,
    pub path: Option<String>,
}

/// Informe de `guided_models_scan` (DTO público).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedModelsReportDto {
    pub models: Vec<GuidedModelDto>,
    pub warnings: Vec<GuidedModelWarningDto>,
    pub scanned_at_ms: u64,
    pub truncated: bool,
}

/// Estado de la instalación elegida en la sugerencia (DTO público).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedInstallationDto {
    pub exe_path: String,
    /// Versión CANDIDATA inferida del directorio (nunca prueba definitiva).
    pub version: Option<String>,
    /// ¿Instalación hecha por la app (recibo presente)?
    pub app_managed: bool,
    /// ¿Lista para usarse? (Misma comprobación T1.4C que ve la interfaz).
    pub ready: bool,
    /// Componentes que no están `satisfied` (lo que «falta» anuncia el modo
    /// sencillo con sus etiquetas sin jerga).
    pub pending: Vec<GuidedPendingComponentDto>,
}

/// Componente pendiente de una instalación (DTO público).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedPendingComponentDto {
    pub simple_label: UiText,
    pub detail: UiText,
    pub guidance: Option<UiText>,
}

/// GPU excluida (DTO público; `reason` técnico y `simple_reason` llano).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedGpuExclusionDto {
    pub index: u32,
    pub name: Option<String>,
    pub reason: UiText,
    pub simple_reason: UiText,
}

/// Sugerencia completa de `guided_setup_suggest` (DTO público).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedSuggestionDto {
    pub engine_id: String,
    pub engine_name: String,
    pub installation: GuidedInstallationDto,
    pub model: GuidedModelDto,
    /// Valores del perfil propuesto (el `id` lo asigna el store al confirmar).
    pub profile: EngineProfile,
    /// Una entrada explicada por valor propuesto (modo avanzado).
    pub entries: Vec<GuidedEntry>,
    pub fit: GuidedFit,
    /// Reparto de memoria en 3 niveles (VRAM/RAM/SSD) con veredicto (T1.6B).
    /// `None` = familia no reconocida (comportamiento T1.6: la clave NO se
    /// serializa, así que la salida es idéntica a T1.6). ETIQUETADO como
    /// estimación.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_plan: Option<GuidedMemoryPlan>,
    pub excluded_gpus: Vec<GuidedGpuExclusionDto>,
    /// Frases llanas del modo sencillo (sin jerga).
    pub simple_summary: Vec<UiText>,
    pub warnings: Vec<UiText>,
    pub suggested_at_ms: u64,
}

/// Error de la sugerencia guiada con código estable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidedSetupError {
    /// Códigos: `factsUnavailable`, `exeMissing`, `exeNotFile`,
    /// `exeNotRecognized`, `modelMissing`, `modelNotFile`, `noFreePort`,
    /// `internalError`.
    pub code: String,
    pub message: UiText,
}

impl GuidedSetupError {
    fn new(code: &str, message: UiText) -> Self {
        Self {
            code: code.to_string(),
            message,
        }
    }
}

impl std::fmt::Display for GuidedSetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.message.fmt(f)
    }
}

impl std::error::Error for GuidedSetupError {}

// ---------------------------------------------------------------------------
// Capa de E/S: puerto libre y nombre único
// ---------------------------------------------------------------------------

/// Elige un puerto libre escrutando hacia arriba desde el valor por defecto
/// documentado del motor (8080, `docs/configuration/index.md` §Server): si
/// está ocupado (p. ej. por el entorno de desarrollo), se usa el siguiente
/// libre. Reutiliza la MISMA comprobación del preflight de conflictos
/// (`tcp_listen_pids`, tabla TCP del kernel, solo lectura). Acotado: 101
/// candidatos; `None` = ninguno libre (la interfaz lo declara).
fn find_free_port() -> Option<u16> {
    for port in 8080..=8180u16 {
        if let Ok(pids) = crate::processes::tcp_listen_pids(port) {
            if pids.is_empty() {
                return Some(port);
            }
        }
    }
    None
}

/// Nombre único para el perfil nuevo: si ya existe uno con el mismo nombre,
/// se numera («nombre (2)», «nombre (3)»…). Acotado a 100 intentos; agotados,
/// el epoch en ms garantiza unicidad práctica (colisión imposible en la
/// práctica; declarado). NUNCA modifica un perfil existente.
fn unique_name(name: &str, existing: &[String]) -> String {
    let base = name.trim();
    if !existing.iter().any(|n| n == base) {
        return base.to_string();
    }
    for attempt in 2..=100u32 {
        let candidate = format!("{base} ({attempt})");
        if !existing.iter().any(|n| n == &candidate) {
            return candidate;
        }
    }
    format!(
        "{base} ({})",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default()
    )
}

// ---------------------------------------------------------------------------
// Capa de E/S: construcción de la sugerencia
// ---------------------------------------------------------------------------

/// Paquete del manifiesto para la plataforma ACTUAL (la app solo se ejecuta
/// en plataformas del producto).
pub(crate) fn platform_package(
    manifest: &super::manifest::EngineManifest,
) -> Option<&super::manifest::ManifestPackage> {
    let os = if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "linux") {
        Os::Linux
    } else {
        return None;
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => Arch::X64,
        "aarch64" => Arch::Arm64,
        _ => return None,
    };
    manifest
        .packages
        .iter()
        .find(|package| package.os == os && package.arch == arch)
}

/// Los requisitos del acelerador de ese paquete, para filtrar las GPUs detectadas.
pub(crate) fn platform_accelerator(
    manifest: &super::manifest::EngineManifest,
) -> Option<&Accelerator> {
    platform_package(manifest)?.accelerator.as_ref()
}

/// ¿Todos los paquetes del manifiesto para la plataforma ACTUAL piden una
/// tarjeta? Los de Basalt y Strata, sí; llama.cpp tiene además uno para Vulkan y
/// otro para el procesador.
pub(crate) fn platform_needs_card(manifest: &super::manifest::EngineManifest) -> bool {
    let os = if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => Arch::Arm64,
        _ => Arch::X64,
    };
    manifest
        .packages
        .iter()
        .filter(|package| package.os == os && package.arch == arch)
        .all(|package| package.accelerator.is_some())
}

/// Hechos de GPU del sondeo T1.4B en el contrato reducido del núcleo puro.
/// Compartido por la propuesta guiada y el recomendador de T2 (la MISMA
/// conversión: solo la VRAM dedicada cuenta; la unificada no es VRAM
/// dedicada y el motor la trata distinto).
pub(crate) fn gpu_inputs_from_facts(
    facts: &super::system_facts::SystemFacts,
) -> Vec<GuidedGpuInput> {
    facts
        .gpus
        .iter()
        .map(|gpu| GuidedGpuInput {
            index: gpu.index,
            name: gpu.name.clone(),
            vendor_nvidia: gpu.vendor == super::system_facts::GpuVendor::Nvidia,
            vram_bytes: match gpu.memory_kind {
                super::system_facts::GpuMemoryKind::Vram => gpu.memory_total_bytes,
                super::system_facts::GpuMemoryKind::Unified => None,
            },
            compute_capability: gpu.compute_capability.clone(),
            cuda_driver_api: gpu.cuda_driver_api,
        })
        .collect()
}

/// Lee la cabecera de un archivo `.basalt` con LÍMITE ACOTADO (T1.6B y su
/// CORRECCIÓN 2): a lo más los 64 KiB de cabecera documentada —`docs/
/// model-file.md` («a 64 KiB header (magic `BASALTMF`, version 2, up to 511
/// named sections with offset, size and SHA-256), then sections aligned to
/// 2 MiB»)—. NUNCA se ejecuta nada, NUNCA se calcula el SHA-256 de ninguna
/// sección y NUNCA se lee más allá de la cabecera.
///
/// Formato en bytes de la tabla (documentado): `docs/model-file.md` delega el
/// detalle en `model_format.hpp` (fuente autoritativa, NO empaquetada) y el
/// paquete lo implementa en su propio lector de solo lectura
/// `tools/model_file.py` («the layout in include/basalt/core/model_format.hpp»):
/// cabecera `<8sIIQ40s` (64 B: magia 8, versión `u32` LE, nº de secciones
/// `u32` LE, tamaño del archivo `u64` LE, reserved 40) + entradas de 128 B
/// `<64sQQ32s16s` (nombre de 64 B NUL-relleno, offset `u64` LE, tamaño `u64`
/// LE, SHA-256 de 32, reserved 16), con `(65536 − 64) / 128 = 511` secciones
/// como máximo (coincide con el «up to 511» de la documentación).
///
/// Comprobación de magia + versión (la de siempre): `Verified` (magia +
/// versión 2), `Truncated` (menos de 12 bytes), `Unrecognized` (magia o
/// versión distintas), `NotChecked` (no se pudo abrir). TAMAÑOS DE SECCIÓN
/// (novedad de la CORRECCIÓN 2): si la tabla no se puede leer o valida
/// (más de 511 secciones, nombre UTF-8 no acotado, offset/tamaño fuera del
/// archivo, duplicados o archivo más pequeño que lo que la cabecera declara),
/// NO se devuelven tamaños y el motivo se DECLARA en `sections_note` (cualquier
/// fallo → sin tamaños, declarado; nunca se adivina).
pub(crate) fn read_model_header(model_path: &Path) -> ModelHeaderEvidence {
    use std::io::Read;
    const MAGIC: &[u8; 8] = b"BASALTMF";
    const VERSION: u32 = 2;
    /// Cabecera documentada: 64 KiB (`docs/model-file.md`).
    const HEADER_BYTES: usize = 64 * 1024;
    /// Cabecera `<8sIIQ40s` (`tools/model_file.py`).
    const HEADER_SIZE: usize = 64;
    /// Entrada `<64sQQ32s16s` (`tools/model_file.py`).
    const ENTRY_SIZE: usize = 128;
    /// Nombre de sección: 64 B (el escritor del paquete rechaza nombres de
    /// 64 bytes o más; el límite documentado es «named sections»).
    const NAME_BYTES: usize = 64;
    /// `(HEADER_BYTES − HEADER_SIZE) / ENTRY_SIZE = 511` («up to 511
    /// named sections», `docs/model-file.md`).
    const MAX_SECTIONS: u64 = 511;

    let evidence = |check: ModelHeaderCheck,
                    sections: Option<Vec<ModelSection>>,
                    note: Option<UiText>| ModelHeaderEvidence {
        check,
        sections,
        sections_note: note,
    };
    let mut file = match std::fs::File::open(model_path) {
        Ok(f) => f,
        Err(_) => return evidence(ModelHeaderCheck::NotChecked, None, None),
    };
    // LECTURA ACOTADA: a lo más 64 KiB (la cabecera documentada); nunca más.
    let mut buf: Vec<u8> = Vec::with_capacity(HEADER_BYTES);
    if file
        .by_ref()
        .take(HEADER_BYTES as u64)
        .read_to_end(&mut buf)
        .is_err()
    {
        return evidence(ModelHeaderCheck::NotChecked, None, None);
    }
    if buf.len() < 12 {
        return evidence(ModelHeaderCheck::Truncated, None, None);
    }
    if &buf[0..8] != MAGIC {
        return evidence(ModelHeaderCheck::Unrecognized, None, None);
    }
    let version = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
    if version != VERSION {
        return evidence(ModelHeaderCheck::Unrecognized, None, None);
    }
    // Magia + versión 2 verificadas. A partir de aquí la cabecera es la
    // documentada; cualquier fallo de la tabla de secciones deja el tamaño
    // fuera y se declara (los tamaños NO se afirman sin evidencia).
    let note = |text: UiText| evidence(ModelHeaderCheck::Verified, None, Some(text));
    let n_sections = u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]) as u64;
    let file_bytes = u64::from_le_bytes(buf[16..24].try_into().expect("8 bytes"));
    if n_sections > MAX_SECTIONS {
        return note(
            UiText::new("guided.header.tooManySections")
                .int("sections", n_sections)
                .int("max", MAX_SECTIONS),
        );
    }
    if buf.len() < HEADER_BYTES {
        return note(UiText::new("guided.header.incomplete").int("headerBytes", HEADER_BYTES));
    }
    // Tamaño real del archivo (solo lectura de metadatos): la cabecera no
    // puede declarar más bytes de los que el archivo tiene.
    let real_size = std::fs::metadata(model_path).map(|m| m.len()).ok();
    if let Some(real) = real_size {
        if real < file_bytes {
            return note(
                UiText::new("guided.header.truncated")
                    .int("realBytes", real)
                    .int("declaredBytes", file_bytes),
            );
        }
    }
    let mut sections: Vec<ModelSection> = Vec::with_capacity(n_sections as usize);
    for i in 0..n_sections {
        let start = HEADER_SIZE + i as usize * ENTRY_SIZE;
        let entry = &buf[start..start + ENTRY_SIZE];
        // Nombre: 64 B NUL-relleno, UTF-8 acotado (el escritor del paquete
        // rechaza nombres de ≥64 bytes y los duplicados).
        let name_field = &entry[0..NAME_BYTES];
        let name_end = name_field
            .iter()
            .position(|b| *b == 0)
            .unwrap_or(NAME_BYTES);
        if name_field[name_end..].iter().any(|b| *b != 0) {
            return note(UiText::new("guided.header.namePadding").int("entry", i));
        }
        let name = match std::str::from_utf8(&name_field[..name_end]) {
            Ok(name) if !name.is_empty() => name.to_string(),
            _ => {
                return note(UiText::new("guided.header.nameUnreadable").int("entry", i));
            }
        };
        if sections.iter().any(|s| s.name == name) {
            return note(UiText::new("guided.header.nameRepeated").text("name", name));
        }
        let offset = u64::from_le_bytes(entry[64..72].try_into().expect("8 bytes"));
        let size = u64::from_le_bytes(entry[72..80].try_into().expect("8 bytes"));
        // Límites: la sección entera dentro del archivo declarado (las
        // secciones viven tras la cabecera documentada) y sin desbordar.
        match offset.checked_add(size) {
            Some(end) if offset >= HEADER_BYTES as u64 && end <= file_bytes => {}
            _ => {
                return note(
                    UiText::new("guided.header.outOfFile")
                        .text("name", name)
                        .int("offset", offset)
                        .int("sizeBytes", size)
                        .int("fileBytes", file_bytes),
                );
            }
        }
        sections.push(ModelSection {
            name,
            size_bytes: size,
        });
    }
    evidence(ModelHeaderCheck::Verified, Some(sections), None)
}

/// Construye la sugerencia completa a partir de los hechos YA sonreados.
/// Síncrono (corre en el bloqueador de tareas): lecturas de metadatos, el
/// chequeo de dependencias T1.4C reutilizado y la tabla TCP del kernel.
fn build_suggestion(
    facts: &super::system_facts::SystemFacts,
    exe_path: &Path,
    model_path: &Path,
    suggested_at_ms: u64,
) -> Result<GuidedSuggestionDto, GuidedSetupError> {
    // 1. Ejecutable: existe y es archivo.
    match std::fs::metadata(exe_path) {
        Err(_) => {
            return Err(GuidedSetupError::new(
                "exeMissing",
                UiText::new("guided.error.exeMissing").text("path", exe_path.display().to_string()),
            ));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(GuidedSetupError::new(
                "exeNotFile",
                UiText::new("guided.error.notFile").text("path", exe_path.display().to_string()),
            ));
        }
        Ok(_) => {}
    }

    // 2. Modelo: existe, es archivo y su tamaño se lee (para la estimación).
    let model_size = match std::fs::metadata(model_path) {
        Err(_) => {
            return Err(GuidedSetupError::new(
                "modelMissing",
                UiText::new("guided.error.modelMissing")
                    .text("path", model_path.display().to_string()),
            ));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(GuidedSetupError::new(
                "modelNotFile",
                UiText::new("guided.error.notFile").text("path", model_path.display().to_string()),
            ));
        }
        Ok(metadata) => Some(metadata.len()),
    };

    // 3. Estado de la instalación: el MISMO chequeo T1.4C que ve la interfaz
    //    (`check_batch`), reutilizado sin duplicar lógica.
    let exe_text = exe_path.to_string_lossy().into_owned();
    let check = super::dependencies::check_batch(facts, vec![exe_text.clone()]);
    let report = check.reports.into_iter().next().ok_or_else(|| {
        GuidedSetupError::new("internalError", UiText::new("guided.error.noReport"))
    })?;
    if report.engine_id.is_none() {
        return Err(GuidedSetupError::new(
            "exeNotRecognized",
            UiText::new("guided.error.exeNotRecognized").text("path", exe_text.to_string()),
        ));
    }
    let pending = report
        .checks
        .iter()
        .filter(|check| check.status != super::dependencies::DependencyStatus::Satisfied)
        .map(|check| GuidedPendingComponentDto {
            simple_label: check.simple_label.clone(),
            detail: check.detail.clone(),
            guidance: check.guidance.clone(),
        })
        .collect();

    // 4. Manifiesto: requisitos del acelerador del paquete de esta plataforma.
    let mut warnings: Vec<UiText> = Vec::new();
    let manifest = match super::manifest::load_builtin("basalt") {
        Ok(manifest) => manifest,
        Err(error) => {
            warnings.push(
                UiText::new("guided.warning.manifestInvalid").text("error", error.to_string()),
            );
            None
        }
    };
    let accelerator = match &manifest {
        Some(manifest) => platform_accelerator(manifest),
        None => {
            warnings.push(UiText::new("guided.warning.manifestMissing"));
            None
        }
    };

    // 5. Python: autodetección junto a la instalación (la `.venv` de la
    //    preparación T1.5B).
    let python = super::config::detect_python(exe_path);
    let python_exists = python
        .as_ref()
        .is_some_and(|path| std::fs::metadata(path).is_ok_and(|m| m.is_file()));

    // 6. Puerto libre (misma comprobación que el preflight).
    let port = find_free_port().ok_or_else(|| {
        GuidedSetupError::new("noFreePort", UiText::new("guided.error.noFreePort"))
    })?;

    // 7. Hechos de GPU del sondeo T1.4B (contrato reducido del núcleo).
    let gpus = gpu_inputs_from_facts(facts);

    // 8. Nombre visible del motor (lo aporta el registro de T1.1).
    let registry = super::registry::EngineRegistry::builtin();
    let engine_display_name = registry
        .get(&super::registry::basalt_id())
        .map(|definition| definition.display_name.clone())
        .unwrap_or_else(|| "basalt".to_string());

    // 9. Núcleo puro: la propuesta.
    let model_name = model_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    // T1.6B: cabecera leída con límite acotado (evidencia adicional de paquete
    // Basalt v2) y tipo/espacio del volumen donde vive el modelo (sysinfo,
    // dependencia ya existente). Ambas son de solo lectura; nunca se ejecuta
    // nada.
    let model_header = read_model_header(model_path);
    let model_disk = crate::system::real::probe_volume_at(model_path);
    let proposal = propose(&GuidedProposalInput {
        engine_display_name: &engine_display_name,
        exe_path,
        model_path,
        model_name: &model_name,
        model_size_bytes: model_size,
        model_header,
        model_disk_kind: model_disk.kind,
        model_disk_free_bytes: model_disk.free_bytes,
        engine_version: report.version.as_deref(),
        python_path: python.as_deref(),
        python_exists,
        gpus: &gpus,
        nvidia_conclusive: facts.nvidia_detection_conclusive,
        ram_available_bytes: facts.ram_available_bytes,
        accelerator,
        port,
    });
    warnings.extend(proposal.warnings.iter().cloned());

    // 10. Ensamblado del DTO (función PURO compartida con las pruebas
    //     golden: el golden prueba el MAPEO REAL, no una copia).
    Ok(assemble_suggestion(
        engine_display_name,
        GuidedInstallationDto {
            exe_path: exe_text,
            version: report.version,
            app_managed: report.app_managed,
            ready: report.ready,
            pending,
        },
        GuidedModelDto {
            name: model_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: model_path.to_string_lossy().into_owned(),
            folder: model_path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size_bytes: model_size,
        },
        &proposal,
        warnings,
        suggested_at_ms,
    ))
}

/// Núcleo PURO del ensamblado del DTO de sugerencia: traduce la propuesta
/// (`GuidedProposal`, del núcleo puro) y las piezas ya resueltas por la capa
/// de E/S al contrato público `GuidedSuggestionDto`. Lo usan el comando
/// `guided_setup_suggest` y las pruebas golden: así el golden compara la
/// serialización del MAPEO REAL (si el mapeo cambia, la prueba golden lo
/// detecta).
fn assemble_suggestion(
    engine_name: String,
    installation: GuidedInstallationDto,
    model: GuidedModelDto,
    proposal: &GuidedProposal,
    warnings: Vec<UiText>,
    suggested_at_ms: u64,
) -> GuidedSuggestionDto {
    GuidedSuggestionDto {
        engine_id: "basalt".to_string(),
        engine_name,
        installation,
        model,
        profile: proposal.profile.clone(),
        entries: proposal.entries.clone(),
        fit: proposal.fit.clone(),
        memory_plan: proposal.memory_plan.clone(),
        excluded_gpus: proposal
            .gpu
            .excluded
            .iter()
            .map(|exclusion| GuidedGpuExclusionDto {
                index: exclusion.index,
                name: exclusion.name.clone(),
                reason: exclusion.reason.clone(),
                simple_reason: exclusion.simple_reason.clone(),
            })
            .collect(),
        simple_summary: proposal.simple_summary.clone(),
        warnings,
        suggested_at_ms,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

/// Carpetas donde buscar: las recién elegidas primero (si se llega al tope no
/// se pierden) y detrás las recordadas que se pueden usar hoy, sin repetir.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
fn with_remembered(
    mut folders: Vec<PathBuf>,
    remembered: &super::model_folders::ModelFoldersFile,
) -> Vec<PathBuf> {
    for folder in super::model_inventory::folders_dto(remembered).folders {
        let path = PathBuf::from(&folder.path);
        if folder.status == super::model_inventory::FolderStatus::Ok && !folders.contains(&path) {
            folders.push(path);
        }
    }
    folders
}

/// Comando IPC: descubre archivos `.basalt` de SOLO LECTURA en las rutas de
/// modelo de los perfiles guardados, las carpetas elegidas con el diálogo
/// seguro (validadas por Rust: absolutas, no de red, ≤16) y la carpeta de
/// modelos de la app (`app_local_data_dir()/models`, que puede faltar).
/// T6: también mira siempre las carpetas recordadas de «Mis modelos».
/// Mismo ámbito endurecido y límites que T1.2; los problemas parciales son
/// avisos y nunca descartan lo encontrado. No descarga modelos.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` declara la exclusión deliberada.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn guided_models_scan(
    app: tauri::AppHandle,
    store: tauri::State<'_, super::store::ProfileStore>,
    folders_store: tauri::State<'_, super::model_folders::ModelFoldersStore>,
    folders: Option<Vec<String>>,
) -> Result<GuidedModelsReportDto, UiText> {
    // Rutas de modelo de los perfiles guardados: mejor esfuerzo (un fallo se
    // declara y continúa), igual que el descubrimiento de T1.2.
    let mut profile_model_paths: Vec<PathBuf> = Vec::new();
    let mut warnings: Vec<ModelScanWarning> = Vec::new();
    match store.scan() {
        Ok(scan) => {
            for record in scan.profiles {
                profile_model_paths.push(record.profile.model_path);
            }
        }
        Err(error) => warnings.push(ModelScanWarning {
            code: "profilesUnreadable".to_string(),
            message: UiText::new("guided.scan.profilesUnreadable").text("error", error.to_string()),
            path: None,
        }),
    }

    // Carpetas del diálogo seguro: validación aquí (absoluta, no de red,
    // acotada) antes de escanearlas.
    let requested = folders.unwrap_or_default();
    if requested.len() > MAX_MODEL_SCAN_USER_FOLDERS {
        warnings.push(ModelScanWarning {
            code: "tooManyFolders".to_string(),
            message: UiText::new("guided.scan.tooManyFolders")
                .int("max", MAX_MODEL_SCAN_USER_FOLDERS),
            path: None,
        });
    }
    let mut user_folders: Vec<PathBuf> = Vec::new();
    for folder in requested.iter().take(MAX_MODEL_SCAN_USER_FOLDERS) {
        let path = PathBuf::from(folder);
        if let Some(block) = super::scope::scope_block(&path, true) {
            warnings.push(ModelScanWarning {
                code: "scopeBlocked".to_string(),
                message: UiText::new("guided.scan.folderOutOfScope")
                    .text("path", folder.as_str())
                    .ui("reason", block.ui_reason()),
                path: Some(folder.clone()),
            });
            continue;
        }
        user_folders.push(path);
    }
    let user_folders = match folders_store.load() {
        Ok(file) => with_remembered(user_folders, &file),
        Err(error) => {
            warnings.push(ModelScanWarning {
                code: "foldersUnreadable".to_string(),
                message: error.message,
                path: None,
            });
            user_folders
        }
    };

    // Carpeta de modelos de la app: puede faltar (no es un error).
    use tauri::Manager;
    let app_models_dir = app
        .path()
        .app_local_data_dir()
        .ok()
        .map(|base| base.join("models"));

    let request = ModelScanRequest {
        profile_model_paths,
        user_folders,
        app_models_dir,
        clock: ScanClock::default(),
    };
    let report = tauri::async_runtime::spawn_blocking(move || {
        let mut report = scan_models(&request);
        // Los avisos de ensamblaje (perfiles, carpetas) preceden a los del
        // recorrido.
        let mut all = warnings;
        all.append(&mut report.warnings);
        report.warnings = all;
        report
    })
    .await
    .map_err(|error| {
        UiText::new("guided.error.modelsScanFailed").text("error", error.to_string())
    })?;

    Ok(GuidedModelsReportDto {
        models: report
            .models
            .iter()
            .map(|model| GuidedModelDto {
                name: model.name.clone(),
                path: model.path.to_string_lossy().into_owned(),
                folder: model.folder.to_string_lossy().into_owned(),
                size_bytes: model.size_bytes,
            })
            .collect(),
        warnings: report
            .warnings
            .iter()
            .map(|warning| GuidedModelWarningDto {
                code: warning.code.clone(),
                message: warning.message.clone(),
                path: warning.path.clone(),
            })
            .collect(),
        scanned_at_ms: now_ms(),
        truncated: report.truncated,
    })
}

/// Comando IPC: propone una configuración guiada a partir de la instalación
/// y el modelo elegidos. Solo lectura: hechos del sistema (caché T1.4B),
/// chequeo de dependencias T1.4C reutilizado, tabla TCP del kernel para el
/// puerto y metadatos de los archivos. NO ejecuta ningún programa ni
/// descarga nada.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn guided_setup_suggest(
    app: tauri::AppHandle,
    facts_cache: tauri::State<'_, crate::system::cache::SystemFactsCache>,
    exe_path: String,
    model_path: String,
) -> Result<GuidedSuggestionDto, GuidedSetupError> {
    // Hechos del equipo con la misma política de bajo demanda que
    // `engine_compatibility` (vale lo leído hace un momento).
    let cached = crate::system::ipc::resolve_system_facts(&app, &facts_cache, false)
        .await
        .map_err(|error| GuidedSetupError::new("factsUnavailable", error))?;
    let facts = cached.facts;
    let suggested_at_ms = now_ms();
    // Las lecturas de disco y la tabla TCP corren fuera del hilo del runtime.
    tauri::async_runtime::spawn_blocking(move || {
        build_suggestion(
            &facts,
            std::path::Path::new(&exe_path),
            std::path::Path::new(&model_path),
            suggested_at_ms,
        )
    })
    .await
    .map_err(|error| {
        GuidedSetupError::new(
            "internalError",
            UiText::new("guided.error.suggestFailed").text("error", error.to_string()),
        )
    })?
}

/// Núcleo de la confirmación (puro respecto a Tauri, testeable): nombre
/// único + creación con la MISMA política de identificadores que
/// [`super::ipc::create_profile`]. NUNCA sobrescribe ni modifica un perfil
/// existente.
fn confirm_create(
    store: &super::store::ProfileStore,
    draft: &EngineProfile,
) -> Result<super::store::StoredProfile, super::ipc::ProfileCommandError> {
    let mut updated = draft.clone();
    if !updated.id.trim().is_empty() {
        // La interfaz no envía identificadores; si llegan, se respetan y
        // los valida la política del store (mismo criterio que
        // `profiles_create`).
        return super::ipc::create_profile(store, &updated).map_err(Into::into);
    }
    // Nombre único: si ya existe uno igual, se numera. Los perfiles
    // existentes NO se modifican.
    let existing: Vec<String> = store
        .scan()
        .map_err(super::ipc::ProfileCommandError::from)?
        .profiles
        .into_iter()
        .map(|record| record.profile.name)
        .collect();
    updated.name = unique_name(&updated.name, &existing);
    super::ipc::create_profile(store, &updated).map_err(Into::into)
}

/// Comando IPC: confirma la configuración guiada creando un perfil NUEVO.
/// Nunca sobrescribe ni modifica un perfil existente: el nombre se hace único
/// (numerado si ya existe) y el identificador lo asigna el store con la misma
/// política de [`super::ipc::create_profile`]. Síncrono (lecturas/escrituras
/// pequeñas del almacén, mismo criterio que `profiles_create`).
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn guided_setup_confirm(
    store: tauri::State<'_, super::store::ProfileStore>,
    profile: EngineProfile,
) -> Result<super::store::StoredProfile, super::ipc::ProfileCommandError> {
    confirm_create(&store, &profile)
}

/// Registro de los textos del Asistente de Basalt (T3b, 4b-2).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &{
    use ParamKind::{Int, Number, Text, UiText, UiTextList};
    [
        UiCode::new("guided.label.name", &[]),
        UiCode::new("guided.label.exePath", &[]),
        UiCode::new("guided.label.pythonPath", &[]),
        UiCode::new("guided.label.modelPath", &[]),
        UiCode::new("guided.label.gpu", &[]),
        UiCode::new("guided.label.gpuMode", &[]),
        UiCode::new("guided.label.port", &[]),
        UiCode::new("guided.label.maxContext", &[]),
        UiCode::new("guided.label.kv", &[]),
        UiCode::new("guided.label.kvResident", &[]),
        UiCode::new("guided.label.expertCache", &[]),
        UiCode::new("guided.label.vramReserveMib", &[]),
        UiCode::new("guided.label.ramReserveMib", &[]),
        UiCode::new("guided.label.peerReserveMib", &[]),
        UiCode::new("guided.label.residentExperts", &[]),
        UiCode::new("guided.label.parallel", &[]),
        UiCode::new("guided.label.slotFullContext", &[]),
        UiCode::new("guided.label.fit", &[]),
        UiCode::new("guided.label.family", &[]),
        UiCode::new("guided.label.pleIo", &[]),
        UiCode::new("guided.value.text", &[("text", Text)]),
        UiCode::new("guided.value.tokens", &[("tokens", Int)]),
        UiCode::new("guided.value.count", &[("count", Int)]),
        UiCode::new("guided.value.mib", &[("mib", Int)]),
        UiCode::new(
            "guided.value.family",
            &[("model", Text), ("architecture", Text)],
        ),
        UiCode::new("guided.value.gpuAuto", &[]),
        UiCode::new("guided.value.noMode", &[]),
        UiCode::new("guided.value.notDerivable", &[]),
        UiCode::new("guided.value.expertsAuto", &[]),
        UiCode::new("guided.value.noFlag", &[]),
        UiCode::new("guided.value.retired", &[]),
        UiCode::new("guided.value.fits", &[]),
        UiCode::new("guided.value.doesNotFit", &[]),
        UiCode::new("guided.value.pleIoRam", &[]),
        UiCode::new("guided.value.pleIoDirect", &[]),
        UiCode::new("guided.value.pleIoDefault", &[]),
        UiCode::new("guided.card.named", &[("name", Text)]),
        UiCode::new("guided.card.index", &[("index", Int)]),
        UiCode::new("guided.explain.name", &[]),
        UiCode::new("guided.explain.exePath", &[]),
        UiCode::new("guided.explain.pythonPath", &[]),
        UiCode::new("guided.explain.modelPath", &[]),
        UiCode::new("guided.explain.gpuAuto", &[]),
        UiCode::new("guided.explain.gpuOne", &[]),
        UiCode::new("guided.explain.gpuSeveral", &[("count", Int)]),
        UiCode::new(
            "guided.explain.gpuExcluded",
            &[
                ("choice", UiText),
                ("cards", UiTextList),
                ("reasons", UiTextList),
            ],
        ),
        UiCode::new("guided.explain.modePeer", &[]),
        UiCode::new("guided.explain.modeSplit", &[]),
        UiCode::new("guided.explain.modeNone", &[]),
        UiCode::new("guided.explain.port", &[]),
        UiCode::new(
            "guided.explain.contextLargest",
            &[("model", Text), ("kv", Text), ("maxContext", Int)],
        ),
        UiCode::new(
            "guided.explain.contextLargestSplit",
            &[
                ("model", Text),
                ("kv", Text),
                ("maxContext", Int),
                ("cells", Int),
            ],
        ),
        UiCode::new(
            "guided.explain.contextKvUnknown",
            &[("model", Text), ("context", Int), ("kv", Text)],
        ),
        UiCode::new(
            "guided.explain.contextNoStep",
            &[("model", Text), ("context", Int), ("kv", Text)],
        ),
        UiCode::new("guided.explain.contextDefault", &[]),
        UiCode::new(
            "guided.explain.kvRecommended",
            &[("model", Text), ("kv", Text)],
        ),
        UiCode::new("guided.explain.kvDefault", &[("model", Text), ("kv", Text)]),
        UiCode::new("guided.explain.kvAllModels", &[]),
        UiCode::new("guided.explain.residentDefault", &[]),
        UiCode::new("guided.explain.residentSplit", &[("cells", Int)]),
        UiCode::new("guided.explain.residentZeroMin", &[("minCells", Int)]),
        UiCode::new("guided.explain.residentZeroNoMin", &[]),
        UiCode::new("guided.explain.residentUndocumented", &[]),
        UiCode::new("guided.explain.expertCache", &[]),
        UiCode::new("guided.explain.vramReserve", &[]),
        UiCode::new("guided.explain.ramReserve", &[]),
        UiCode::new("guided.explain.peerReserve", &[]),
        UiCode::new("guided.explain.residentExperts", &[]),
        UiCode::new("guided.explain.parallel", &[]),
        UiCode::new("guided.explain.slotFullContext", &[]),
        UiCode::new("guided.explain.pleIo", &[]),
        UiCode::new("guided.explain.family", &[("model", Text)]),
        UiCode::new("guided.excluded.vendor", &[]),
        UiCode::new("guided.excluded.capabilityUnknown", &[("minimum", Text)]),
        UiCode::new(
            "guided.excluded.capabilityLow",
            &[("capability", Text), ("minimum", Text)],
        ),
        UiCode::new(
            "guided.excluded.capabilityHigh",
            &[("capability", Text), ("maximum", Text)],
        ),
        UiCode::new("guided.excluded.driverUnknown", &[("minimum", Int)]),
        UiCode::new(
            "guided.excluded.driverLow",
            &[("api", Int), ("minimum", Int)],
        ),
        UiCode::new("guided.excludedPlain.vendor", &[]),
        UiCode::new("guided.excludedPlain.capabilityUnknown", &[]),
        UiCode::new("guided.excludedPlain.capabilityLow", &[]),
        UiCode::new("guided.excludedPlain.capabilityHigh", &[]),
        UiCode::new("guided.excludedPlain.driverUnknown", &[]),
        UiCode::new("guided.excludedPlain.driverLow", &[]),
        UiCode::new("guided.fit.cardsRam", &[("bytes", Int)]),
        UiCode::new("guided.fit.cards", &[("bytes", Int)]),
        UiCode::new("guided.fit.ram", &[("bytes", Int)]),
        UiCode::new("guided.fit.tooBig", &[("bytes", Int), ("freeBytes", Int)]),
        UiCode::new("guided.fit.unknown", &[]),
        UiCode::new("guided.verdict.unknown", &[]),
        UiCode::new("guided.verdict.coreTooBig", &[]),
        UiCode::new("guided.verdict.tooBig", &[("bytes", Int)]),
        UiCode::new("guided.verdict.noRoomForCache", &[]),
        UiCode::new("guided.verdict.cards", &[("cards", Int), ("bytes", Int)]),
        UiCode::new(
            "guided.verdict.cardsRam",
            &[("cards", Int), ("ramBytes", Int)],
        ),
        UiCode::new(
            "guided.verdict.cardsRamNgram",
            &[("cards", Int), ("ramBytes", Int)],
        ),
        UiCode::new(
            "guided.verdict.cardsRamDisk",
            &[("cards", Int), ("ramBytes", Int), ("disk", UiText)],
        ),
        UiCode::new(
            "guided.verdict.cardsDisk",
            &[("cards", Int), ("disk", UiText)],
        ),
        UiCode::new("guided.verdict.diskHdd", &[]),
        UiCode::new("guided.verdict.diskSsd", &[]),
        UiCode::new("guided.verdict.diskUnknown", &[]),
        UiCode::new(
            "guided.level.vram",
            &[
                ("weights", UiText),
                ("vramBytes", Int),
                ("cache", UiText),
                ("vramReserveMib", Int),
                ("peerReserveMib", Int),
            ],
        ),
        UiCode::new("guided.level.weights", &[]),
        UiCode::new(
            "guided.level.weightsBySection",
            &[
                ("coreBytes", Int),
                ("drafterBytes", Int),
                ("unclassifiedBytes", Int),
                ("expertsOnCardsBytes", Int),
                ("expertsBytes", Int),
            ],
        ),
        UiCode::new("guided.level.cacheFits", &[]),
        UiCode::new("guided.level.cacheSplit", &[("cells", Int), ("bytes", Int)]),
        UiCode::new("guided.level.vramUnknown", &[]),
        UiCode::new(
            "guided.level.ram",
            &[
                ("parts", UiTextList),
                ("poolMib", Int),
                ("ramReserveMib", Int),
            ],
        ),
        UiCode::new(
            "guided.level.ramExpertsSized",
            &[("ramBytes", Int), ("expertsBytes", Int)],
        ),
        UiCode::new("guided.level.ramExperts", &[]),
        UiCode::new("guided.level.ramCache", &[("bytes", Int)]),
        UiCode::new("guided.level.ramNgram", &[("bytes", Int)]),
        UiCode::new("guided.level.ramOnlyReserves", &[]),
        UiCode::new("guided.level.ramUnknown", &[]),
        UiCode::new("guided.level.hddNeedsRam", &[]),
        UiCode::new("guided.level.hdd", &[]),
        UiCode::new("guided.level.ssdNgramSized", &[("bytes", Int)]),
        UiCode::new("guided.level.ssdNgram", &[]),
        UiCode::new("guided.level.ssd", &[]),
        UiCode::new("guided.level.diskUnknown", &[]),
        UiCode::new(
            "guided.estimate.byFile",
            &[
                ("weightsBytes", Int),
                ("vramReserveMib", Int),
                ("ramReserveMib", Int),
            ],
        ),
        UiCode::new(
            "guided.estimate.byFileUnknown",
            &[("vramReserveMib", Int), ("ramReserveMib", Int)],
        ),
        UiCode::new(
            "guided.estimate.plan",
            &[
                ("weightsBytes", Int),
                ("vramBytes", Int),
                ("vramReserveMib", Int),
                ("peerReserveMib", Int),
                ("ramBytes", Int),
                ("ramReserveMib", Int),
                ("poolMib", Int),
                ("cache", UiTextList),
                ("positionBytes", Number),
                ("context", Int),
                ("cacheBytes", Int),
                ("notes", UiTextList),
            ],
        ),
        UiCode::new(
            "guided.estimate.perCell",
            &[
                ("cellBytes", Number),
                ("layers", Int),
                ("positionBytes", Number),
            ],
        ),
        UiCode::new("guided.estimate.perPosition", &[("bytes", Number)]),
        UiCode::new("guided.estimate.draft", &[("bytes", Number)]),
        UiCode::new(
            "guided.estimate.cacheSplit",
            &[
                ("minCells", Int),
                ("cells", Int),
                ("cardBytes", Int),
                ("ramBytes", Int),
            ],
        ),
        UiCode::new("guided.estimate.cacheOnCards", &[("bytes", Int)]),
        UiCode::new(
            "guided.estimate.sections",
            &[
                ("coreBytes", Int),
                ("drafterBytes", Int),
                ("unclassifiedBytes", Int),
                ("expertsBytes", Int),
                ("ngramBytes", Int),
                ("visionBytes", Int),
            ],
        ),
        UiCode::new("guided.estimate.policyAllOnCards", &[]),
        UiCode::new(
            "guided.estimate.policyCacheSpilled",
            &[("minContext", Int), ("cells", Int)],
        ),
        UiCode::new(
            "guided.estimate.policyExpertsSpilled",
            &[("minContext", Int), ("bytes", Int)],
        ),
        UiCode::new(
            "guided.estimate.policyBestEffort",
            &[("minContext", Int), ("context", Int)],
        ),
        UiCode::new("guided.estimate.ngramInRam", &[("bytes", Int)]),
        UiCode::new("guided.estimate.ngramOnDisk", &[("bytes", Int)]),
        UiCode::new(
            "guided.estimate.alternative",
            &[("expertsBytes", Int), ("context", Int)],
        ),
        UiCode::new("guided.estimate.noSections", &[]),
        UiCode::new("guided.estimate.incomplete", &[]),
        UiCode::new("guided.summary.cardsUnknown", &[]),
        UiCode::new("guided.summary.cards", &[("cards", Int)]),
        UiCode::new(
            "guided.summary.cardsNamed",
            &[("cards", Int), ("names", Text)],
        ),
        UiCode::new("guided.summary.excluded", &[("reason", UiText)]),
        UiCode::new(
            "guided.summary.excludedNamed",
            &[("name", Text), ("reason", UiText)],
        ),
        UiCode::new("guided.summary.context", &[("tokens", Int), ("pages", Int)]),
        UiCode::new("guided.summary.estimates", &[]),
        UiCode::new("guided.warning.pythonNotDerived", &[]),
        UiCode::new("guided.warning.pythonMissing", &[("path", Text)]),
        UiCode::new("guided.warning.headerTruncated", &[]),
        UiCode::new("guided.warning.headerUnrecognized", &[]),
        UiCode::new("guided.warning.headerNotChecked", &[]),
        UiCode::new("guided.warning.sectionSizes", &[("note", UiText)]),
        UiCode::new("guided.warning.diskKind", &[]),
        UiCode::new("guided.warning.diskFree", &[]),
        UiCode::new("guided.warning.hddNeedsRam", &[]),
        UiCode::new(
            "guided.warning.kvUnknown",
            &[("kv", Text), ("model", Text), ("context", Int)],
        ),
        UiCode::new(
            "guided.warning.kvUnknownRaise",
            &[("kv", Text), ("model", Text), ("context", Int)],
        ),
        UiCode::new("guided.warning.kvRoomUnknown", &[("context", Int)]),
        UiCode::new(
            "guided.warning.noContextStep",
            &[("model", Text), ("context", Int)],
        ),
        UiCode::new("guided.warning.noManifest", &[]),
        UiCode::new("guided.warning.cardsNotProbed", &[]),
        UiCode::new("guided.warning.modelSize", &[]),
        UiCode::new("guided.warning.cardMemory", &[]),
        UiCode::new("guided.warning.ram", &[]),
        UiCode::new("guided.warning.manifestInvalid", &[("error", Text)]),
        UiCode::new("guided.warning.manifestMissing", &[]),
        UiCode::new(
            "guided.header.tooManySections",
            &[("sections", Int), ("max", Int)],
        ),
        UiCode::new("guided.header.incomplete", &[("headerBytes", Int)]),
        UiCode::new(
            "guided.header.truncated",
            &[("realBytes", Int), ("declaredBytes", Int)],
        ),
        UiCode::new("guided.header.namePadding", &[("entry", Int)]),
        UiCode::new("guided.header.nameUnreadable", &[("entry", Int)]),
        UiCode::new("guided.header.nameRepeated", &[("name", Text)]),
        UiCode::new(
            "guided.header.outOfFile",
            &[
                ("name", Text),
                ("offset", Int),
                ("sizeBytes", Int),
                ("fileBytes", Int),
            ],
        ),
        UiCode::new("guided.header.notPublished", &[]),
        UiCode::new(
            "guided.scan.profileOutOfScope",
            &[("path", Text), ("reason", UiText)],
        ),
        UiCode::new("guided.scan.profileModelMissing", &[("path", Text)]),
        UiCode::new("guided.scan.tooManyFolders", &[("max", Int)]),
        UiCode::new("guided.scan.modelLimit", &[("max", Int)]),
        UiCode::new(
            "guided.scan.folderOutOfScope",
            &[("path", Text), ("reason", UiText)],
        ),
        UiCode::new("guided.scan.folderUnreadable", &[("path", Text)]),
        UiCode::new("guided.scan.subfolderUnreadable", &[("path", Text)]),
        UiCode::new("guided.scan.linkSkipped", &[("path", Text)]),
        UiCode::new("guided.scan.limitReached", &[("path", Text)]),
        UiCode::new("guided.scan.timeLimit", &[("path", Text), ("seconds", Int)]),
        UiCode::new(
            "guided.scan.totalTimeLimit",
            &[("path", Text), ("seconds", Int)],
        ),
        UiCode::new("guided.scan.profilesUnreadable", &[("error", Text)]),
        UiCode::new(
            "guided.evidence.ramExperts",
            &[("model", Text), ("source", UiText)],
        ),
        UiCode::new("guided.evidence.ramNoExperts", &[]),
        UiCode::new("guided.evidence.ramResident", &[("cells", Int)]),
        UiCode::new("guided.evidence.ramResidentNoMinimum", &[]),
        UiCode::new("guided.evidence.ramNgram", &[]),
        UiCode::new("guided.evidence.ram", &[("notes", UiTextList)]),
        UiCode::new("guided.evidence.disk", &[("source", UiText)]),
        UiCode::new(
            "guided.evidence.diskNgram",
            &[("source", UiText), ("bytes", Int)],
        ),
        UiCode::new("guided.evidence.vramSections", &[("source", UiText)]),
        UiCode::new("guided.evidence.vramByFile", &[]),
        UiCode::new("guided.evidence.diskNotRead", &[]),
        UiCode::new("guided.evidence.name", &[]),
        UiCode::new("guided.evidence.exePath", &[]),
        UiCode::new("guided.evidence.pythonPath", &[]),
        UiCode::new("guided.evidence.modelPath", &[]),
        UiCode::new("guided.evidence.gpu", &[]),
        UiCode::new("guided.evidence.gpuMode", &[]),
        UiCode::new("guided.evidence.port", &[]),
        UiCode::new(
            "guided.evidence.contextFamily",
            &[
                ("source", UiText),
                ("contextSource", UiText),
                ("version", Text),
            ],
        ),
        UiCode::new("guided.evidence.contextDefault", &[]),
        UiCode::new("guided.evidence.kvFamily", &[("source", UiText)]),
        UiCode::new("guided.evidence.kvDefault", &[]),
        UiCode::new("guided.evidence.kvResidentFamily", &[]),
        UiCode::new("guided.evidence.kvResident", &[]),
        UiCode::new("guided.evidence.expertCache", &[]),
        UiCode::new("guided.evidence.vramReserve", &[]),
        UiCode::new("guided.evidence.ramReserve", &[]),
        UiCode::new("guided.evidence.peerReserve", &[]),
        UiCode::new("guided.evidence.residentExperts", &[]),
        UiCode::new("guided.evidence.parallel", &[]),
        UiCode::new("guided.evidence.slotFullContext", &[]),
        UiCode::new("guided.evidence.fit", &[]),
        UiCode::new(
            "guided.evidence.familyTable",
            &[("source", UiText), ("version", Text)],
        ),
        UiCode::new("guided.evidence.pleIo", &[]),
        UiCode::new("guided.error.exeMissing", &[("path", Text)]),
        UiCode::new("guided.error.notFile", &[("path", Text)]),
        UiCode::new("guided.error.modelMissing", &[("path", Text)]),
        UiCode::new("guided.error.noReport", &[]),
        UiCode::new("guided.error.exeNotRecognized", &[("path", Text)]),
        UiCode::new("guided.error.noFreePort", &[]),
        UiCode::new("guided.error.modelsScanFailed", &[("error", Text)]),
        UiCode::new("guided.error.suggestFailed", &[("error", Text)]),
    ]
};

// ---------------------------------------------------------------------------
// Pruebas
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::super::config::{GpuMode, GpuSelection, KvCache};
    use super::super::manifest::{Accelerator, Vendor};
    use super::*;
    use std::fs;
    // T3b 4b-2 (D6 A): las aserciones sobre frases pasan a su código y sus
    // datos; la redacción en cada idioma la comprueba el front.
    use crate::ui_text::UiParam;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const GIB: u64 = 1024 * 1024 * 1024;

    /// Directorio temporal aislado por prueba (mismo patrón que discovery).
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-guided-{tag}-{:x}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    /// Acelerador del paquete windows-x64 de Basalt (manifiesto T1.4A:
    /// NVIDIA, compute capability 12.0, API CUDA del driver ≥ 13).
    fn accelerator_basalt() -> Accelerator {
        Accelerator {
            vendor: Vendor::Nvidia,
            min_compute_capability: Some("12.0".to_string()),
            max_compute_capability: Some("12.0".to_string()),
            min_cuda_driver_api: Some(13),
            architectures: Vec::new(),
            evidence: None,
        }
    }

    /// GPU compatible ficticia (RTX 5060 Ti 16 GB, sm_120, CUDA 13).
    fn gpu_compatible(index: u32, name: &str, vram_gib: u64) -> GuidedGpuInput {
        GuidedGpuInput {
            index,
            name: Some(name.to_string()),
            vendor_nvidia: true,
            vram_bytes: Some(vram_gib * GIB),
            compute_capability: Some("12.0".to_string()),
            cuda_driver_api: Some(13),
        }
    }

    // ── Pack FICTICIO tipo Qwen4 (CORRECCIÓN 2 de T1.6B) ────────────────
    // Tamaños de sección REDONDOS y FICTICIOS (ninguna cifra de una máquina
    // real; el motor nunca se lanza). La tabla n-gram (`gguf`) es la MAYOR
    // parte del archivo y se lee del disco (documentado); el resto sigue los
    // roles documentados de la familia (docs/model-file/qwen4-35b-a3b.md
    // §Sections). `experts_gib` es configurable para forzar los desbordes.
    const MIB: u64 = 1024 * 1024;

    fn qwen4_fictional_sections(experts_gib: u64) -> Vec<(&'static str, u64)> {
        vec![
            // Tabla n-gram: la mayor parte del archivo (SSD, ple-io direct).
            ("gguf", 16 * GIB),
            // Expertos enrutados (+ su disposición).
            ("experts", experts_gib * GIB),
            ("experts.layout", 2 * MIB),
            // Núcleo (las rutas de prompt/decode lo leen).
            ("dense_i8", 3 * GIB),
            ("hc_fp8", 512 * MIB),
            ("head_i8", 512 * MIB),
            ("dense", 128 * MIB),
            ("dense.index", 8 * MIB),
            ("meta", 1 * MIB),
            ("tokenizer/merges.txt", 4 * MIB),
            // Borradores (MTP + DFlash 2).
            ("mtp/dense", 256 * MIB),
            ("mtp/experts", 256 * MIB),
            ("mtp/draft_vocab", 64 * MIB),
            ("dflash2", 768 * MIB),
            // Visión (apagada por defecto: el plan no la coloca).
            ("vision/mmproj", 256 * MIB),
            ("vision/text_vocab", 64 * MIB),
        ]
    }

    /// Totales por papel del pack ficticio (cifras calculadas a mano):
    /// núcleo 4.442.816.512 + borrador 1.409.286.144 = base 5.852.102.656;
    /// expertos = experts_gib×GIB + 2 MiB; tabla n-gram = 20 GiB.
    fn qwen4_fictional_base() -> u64 {
        3 * GIB + 512 * MIB + 512 * MIB + 128 * MIB + 8 * MIB + 1 * MIB + 4 * MIB // núcleo
            + 256 * MIB + 256 * MIB + 64 * MIB + 768 * MIB // borrador
    }

    /// Entrada mínima de `propose` para un caso de prueba.
    struct CaseBuilder {
        gpus: Vec<GuidedGpuInput>,
        ram_available: Option<u64>,
        model_size: Option<u64>,
        model_name: &'static str,
        nvidia_conclusive: bool,
        accelerator: Option<Accelerator>,
        port: u16,
        model_header: ModelHeaderEvidence,
        model_disk_kind: Option<VolumeKind>,
        model_disk_free_bytes: Option<u64>,
    }

    impl CaseBuilder {
        fn new() -> Self {
            Self {
                gpus: Vec::new(),
                ram_available: Some(64 * GIB),
                model_size: Some(20 * GIB),
                model_name: "Qwen4-35B-A3B-NVFP4",
                nvidia_conclusive: true,
                accelerator: Some(accelerator_basalt()),
                port: 8080,
                // Máquina de referencia: cabecera Basalt v2 verificada SIN
                // tamaños por sección legibles (la estimación por tamaño de
                // archivo rige; los casos con tabla ficticia la aportan).
                model_header: ModelHeaderEvidence {
                    check: ModelHeaderCheck::Verified,
                    sections: None,
                    sections_note: None,
                },
                model_disk_kind: Some(VolumeKind::Ssd),
                model_disk_free_bytes: Some(500 * GIB),
            }
        }

        /// Aporta tamaños de secciones ficticios (cabecera verificada con
        /// tabla válida): las pruebas de la CORRECCIÓN 2 los usan.
        fn with_sections(mut self, sections: Vec<(&str, u64)>) -> Self {
            self.model_header.sections = Some(
                sections
                    .into_iter()
                    .map(|(name, size_bytes)| ModelSection {
                        name: name.to_string(),
                        size_bytes,
                    })
                    .collect(),
            );
            self
        }

        /// Aporta una cabecera VERIFICADA con tabla de secciones INVÁLIDA y
        /// su motivo declarado (las pruebas de fallo de la CORRECCIÓN 2).
        fn with_bad_sections(mut self, note: UiText) -> Self {
            self.model_header.sections = None;
            self.model_header.sections_note = Some(note);
            self
        }

        fn propose(self) -> GuidedProposal {
            let exe = Path::new("C:\\IA-Local\\Engines\\basalt\\0.7.2\\bin\\basalt.exe");
            let model =
                Path::new("C:\\IA-Local\\Models").join(format!("{}.basalt", self.model_name));
            let python =
                Path::new("C:\\IA-Local\\Engines\\basalt\\0.7.2\\.venv\\Scripts\\python.exe");
            let proposal = propose(&GuidedProposalInput {
                engine_display_name: "Basalt",
                exe_path: exe,
                model_path: &model,
                model_name: self.model_name,
                model_size_bytes: self.model_size,
                model_header: self.model_header,
                model_disk_kind: self.model_disk_kind,
                model_disk_free_bytes: self.model_disk_free_bytes,
                engine_version: Some("0.7.2"),
                python_path: Some(python),
                python_exists: true,
                gpus: &self.gpus,
                nvidia_conclusive: self.nvidia_conclusive,
                ram_available_bytes: self.ram_available,
                accelerator: self.accelerator.as_ref(),
                port: self.port,
            });
            assert_registered(&proposal);
            proposal
        }
    }

    /// Todo texto de cualquier propuesta de estas pruebas está en el registro
    /// con sus mismos datos (T3b 4b-2): un código sin texto no llega al front.
    fn assert_registered(proposal: &GuidedProposal) {
        let suggestion = assemble_suggestion(
            "Basalt".to_string(),
            GuidedInstallationDto {
                exe_path: String::new(),
                version: None,
                app_managed: true,
                ready: true,
                pending: Vec::new(),
            },
            GuidedModelDto {
                name: String::new(),
                path: String::new(),
                folder: String::new(),
                size_bytes: None,
            },
            proposal,
            Vec::new(),
            0,
        );
        let value = serde_json::to_value(&suggestion).expect("serializable");
        let problems = crate::ui_text::unregistered(&value);
        assert!(problems.is_empty(), "{problems:?}");
    }

    fn entry<'a>(proposal: &'a GuidedProposal, field: &str) -> &'a GuidedEntry {
        proposal
            .entries
            .iter()
            .find(|entry| entry.field == field)
            .unwrap_or_else(|| panic!("falta la entrada «{field}»"))
    }

    // ── Tabla de hechos FICTICIOS: la propuesta y sus certezas ──────────

    /// Caso de referencia (CORRECCIÓN 2 de T1.6B): 2× RTX 5060 Ti 16 GB +
    /// 64 GB de RAM con un pack FICTICIO tipo Qwen4 (tabla n-gram `gguf` =
    /// 16 GiB, la mayor sección del archivo —la guía de la familia la
    /// describes como la mayor parte—, leída del disco; expertos = 10 GiB;
    /// núcleo + borrador = base 5.45 GiB; archivo declarado de 32 GiB). KV
    /// int8 recomendado: 11.760 B por posición. Política de VELOCIDAD: todo
    /// el núcleo y todos los expertos en tarjetas, con el mayor escalón cuyo
    /// KV quepa a su lado (kv-resident 0).
    ///
    /// Cifras calculadas a mano (reservas documentadas: VRAM 700+600 MiB,
    /// RAM 2048+4096 MiB):
    /// - Habitación VRAM = 32 GiB − 1300 MiB = 32.996.577.280 B.
    /// - Base (núcleo 4.442.816.512 + borrador 1.409.286.144) = 5.852.102.656;
    ///   expertos = 10.739.515.392; base + expertos = 16.591.618.048 ≤
    ///   habitación.
    /// - Habitación KV = 16.404.959.232 B; KV(1.048.576) = 12.331.253.760 B
    ///   cabe → contexto 1.048.576, kv-resident 0 (velocidad).
    /// - Veredicto: tarjetas + RAM (solo reservas) + disco (tabla n-gram) →
    ///   CardsRamDisk. CABE (nunca un «no cabe» falso).
    #[test]
    fn dos_tarjetas_16gb_mas_64gb_de_ram_con_secciones_cabe_todo_en_tarjetas() {
        let mut b = CaseBuilder::new().with_sections(qwen4_fictional_sections(10));
        b.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_size = Some(32 * GIB);
        let proposal = b.propose();

        // Las dos tarjetas se usan, en modo peer.
        assert_eq!(
            proposal.gpu.selected,
            vec![0, 1],
            "deben usarse las dos tarjetas"
        );
        assert_eq!(proposal.gpu.mode, Some(GpuMode::Peer));
        assert_eq!(
            proposal.profile.gpu,
            GpuSelection::Cards { cards: vec![0, 1] }
        );
        assert_eq!(proposal.profile.gpu_mode, Some(GpuMode::Peer));
        assert!(proposal.gpu.excluded.is_empty());

        assert!(proposal.fit.usable_bytes.is_some());
        assert_eq!(
            proposal.fit.weights_bytes,
            Some(32 * GIB),
            "el tamaño del archivo se conserva como hecho del equipo"
        );

        // Familia RECONOCIDA por coincidencia EXACTA del nombre (T1.6B):
        // los valores documentados de su guía se proponen.
        let family = proposal
            .family
            .expect("Qwen4-35B-A3B-NVFP4 debe reconocerse por nombre exacto");
        assert_eq!(family.model, "Qwen4-35B-A3B");
        assert_eq!(
            proposal.profile.kv,
            KvCache::Int8,
            "KV recomendado por la guía de la familia"
        );
        // Política de VELOCIDAD (CORRECCIÓN 2): contexto > 8192 con todo el
        // núcleo y todos los expertos en tarjetas (kv-resident 0).
        assert!(proposal.fit.fits, "el pack ficticio debe caber");
        assert_eq!(
            proposal.profile.max_context, 1_048_576,
            "el mayor escalón cuyo KV quepa junto a núcleo + expertos"
        );
        assert_eq!(proposal.profile.kv_resident, 0);
        assert_eq!(
            proposal.profile.ple_io, None,
            "el modelo vive en SSD: se usa el defecto documentado (direct)"
        );
        assert_eq!(proposal.profile.parallel, 1);
        assert!(!proposal.profile.resident_experts);
        assert!(!proposal.profile.slot_full_context);
        assert_eq!(proposal.profile.vram_reserve_mib, VRAM_RESERVE_PROPOSED_MIB);
        assert_eq!(proposal.profile.ram_reserve_mib, RAM_RESERVE_PROPOSED_MIB);
        assert_eq!(proposal.profile.peer_reserve_mib, PEER_RESERVE_PROPOSED_MIB);

        // El plan de memoria en 3 niveles existe y su veredicto alinea el
        // encaje (autoridad única con familia reconocida).
        let plan = proposal
            .memory_plan
            .as_ref()
            .expect("familia reconocida: plan de memoria presente");
        // Veredicto sobre la PROPUESTA FINAL: cabe (tarjetas + disco para la
        // tabla n-gram); NUNCA «no cabe» con una propuesta que cabe.
        assert_eq!(plan.verdict, FitVerdict::CardsRamDisk);
        assert_eq!(proposal.fit.summary, plan.verdict_simple);
        assert_eq!(proposal.fit.estimate, plan.estimate);
        assert_eq!(plan.levels.len(), 3);
        assert_eq!(plan.levels[0].level, PlanLevel::Vram);
        assert_eq!(plan.levels[1].level, PlanLevel::Ram);
        assert_eq!(plan.levels[2].level, PlanLevel::Ssd);
        assert!(
            proposal.fit.kv_per_token_known,
            "cifra por posición documentada (celda × capas + borrador)"
        );
        // Cifras exactas del reparto (calculadas a mano, estimación declarada):
        // VRAM = 16.591.618.048 (pesos en tarjetas) + 12.331.253.760 (KV a
        // 1M) = 28.922.871.808; RAM = solo reservas (6.144 MiB — todo el
        // núcleo y todos los expertos en tarjetas); SSD = espacio libre.
        assert_eq!(plan.levels[0].bytes, Some(28_922_871_808));
        assert_eq!(plan.levels[1].bytes, Some(6_442_450_944));
        assert_eq!(plan.levels[2].bytes, Some(500 * GIB));
        // La descripción del nivel VRAM cita los tamaños de sección REALES
        // (hechos del equipo) clasificados por papel documentado.
        assert!(
            plan.levels[0]
                .description
                .has("guided.level.weightsBySection"),
            "descripción: {:?}",
            plan.levels[0].description
        );
        // La declaración de la fórmula explica la política de VELOCIDAD y la
        // tabla n-gram leída del disco.
        assert!(
            plan.estimate.has("guided.estimate.policyAllOnCards")
                && plan.estimate.has("guided.estimate.ngramOnDisk"),
            "estimate: {:?}",
            plan.estimate
        );
        assert!(
            plan.levels[2].description.has("guided.level.ssdNgramSized"),
            "descripción SSD: {:?}",
            plan.levels[2].description
        );
        // El nivel SSD es un HECHO del equipo (espacio libre del volumen).
        assert_eq!(plan.levels[2].certainty, Certainty::MachineFact);

        // El borrador propuesto pasa la validación existente salvo el
        // identificador: lo deja vacío a propósito porque lo asigna el
        // store al confirmar (`create_profile` lo deriva del nombre).
        // Único problema esperado: `idEmpty`.
        let report = super::super::config::validate(&proposal.profile);
        assert!(
            report.issues.iter().all(|issue| issue.code == "idEmpty"),
            "problemas de validación inesperados: {:?}",
            report.issues
        );

        // Cada valor propuesto lleva explicación, certeza y evidencia.
        for field in [
            "family",
            "name",
            "exePath",
            "pythonPath",
            "modelPath",
            "gpu",
            "gpuMode",
            "port",
            "maxContext",
            "kv",
            "pleIo",
            "kvResident",
            "expertCache",
            "vramReserveMib",
            "ramReserveMib",
            "peerReserveMib",
            "residentExperts",
            "parallel",
            "slotFullContext",
            "fit",
        ] {
            let e = entry(&proposal, field);
            assert!(
                e.label.code.starts_with("guided.label."),
                "{field}: {:?}",
                e.label
            );
            // La del encaje es la estimación; las demás, su explicación.
            assert!(
                e.explanation.code.starts_with("guided.explain.")
                    || e.explanation.code.starts_with("guided.estimate."),
                "{field}: {:?}",
                e.explanation
            );
            assert!(!e.evidence.code.is_empty(), "{field}: evidencia vacía");
        }
        // El modo multi-GPU es documentado (peer para 2×16 GB); el encaje
        // y el contexto propuesto por escalones son estimaciones
        // declaradas; la familia es evidencia documentada.
        assert_eq!(entry(&proposal, "gpuMode").certainty, Certainty::Documented);
        assert_eq!(entry(&proposal, "fit").certainty, Certainty::Estimated);
        if proposal.profile.max_context > DEFAULT_CONTEXT_TOKENS {
            assert_eq!(
                entry(&proposal, "maxContext").certainty,
                Certainty::Estimated
            );
        }
        // kv-resident propuesto > 0: certeza ESTIMADA (cifra derivada de
        // los hechos de la máquina); 0: defecto documentado.
        assert_eq!(
            entry(&proposal, "kvResident").certainty,
            if proposal.profile.kv_resident > 0 {
                Certainty::Estimated
            } else {
                Certainty::Documented
            }
        );
        assert_eq!(entry(&proposal, "family").certainty, Certainty::Documented);
        // La entrada de familia va DELANTE de todo y la de ple-io tras
        // «kv» (orden fijado por el golden).
        assert_eq!(proposal.entries[0].field, "family");
        let kv_pos = proposal
            .entries
            .iter()
            .position(|e| e.field == "kv")
            .expect("entrada kv");
        let ple_pos = proposal
            .entries
            .iter()
            .position(|e| e.field == "pleIo")
            .expect("entrada pleIo");
        assert_eq!(ple_pos, kv_pos + 1, "ple-io va tras «kv»");
        // El nombre es legible (motor · versión · modelo).
        assert_eq!(proposal.profile.name, "Basalt 0.7.2 · Qwen4-35B-A3B-NVFP4");
    }

    /// Una sola GPU de 8 GB: se usa esa, sin modo multi-GPU (el motor lo
    /// rechaza con una tarjeta). CORRECCIÓN 2 de T1.6B: con el pack ficticio,
    /// los expertos NO caben en la tarjeta (base + expertos 15.45 GiB >
    /// habitación 7.32 GiB) → intento 3 (expertos a RAM, documentado): el
    /// mayor escalón con base + KV ≤ habitación es 131.072 (KV 1.44 GiB);
    /// expertos en tarjetas = 441 MiB, el resto a RAM. Veredicto tarjetas +
    /// RAM + disco (la tabla n-gram se lee del disco, documentado).
    #[test]
    fn una_gpu_de_8gb_se_usa_sola_sin_modo_multi_gpu() {
        let mut b = CaseBuilder::new().with_sections(qwen4_fictional_sections(10));
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 4060", 8)];
        b.model_size = Some(32 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.gpu.selected, vec![0]);
        assert_eq!(proposal.gpu.mode, None, "con 1 tarjeta no hay modo");
        assert_eq!(proposal.profile.gpu_mode, None);
        assert_eq!(proposal.profile.gpu, GpuSelection::Cards { cards: vec![0] });
        assert!(proposal.fit.fits);
        assert_eq!(proposal.fit.vram_total_bytes, Some(8 * GIB));
        // Cifras calculadas a mano: habitación VRAM = 8 GiB − 700 MiB =
        // 7.855.931.392; base = 5.852.102.656; KV(131.072) = 1.541.406.720;
        // expertos en tarjetas = 2.003.828.736 − 1.541.406.720 = 462.422.016.
        assert_eq!(proposal.profile.max_context, 131_072);
        assert_eq!(proposal.profile.kv_resident, 0);
        let plan = proposal
            .memory_plan
            .as_ref()
            .expect("familia reconocida: plan presente");
        assert_eq!(plan.verdict, FitVerdict::CardsRamDisk);
        assert_eq!(proposal.fit.summary, plan.verdict_simple);
        assert!(
            proposal.fit.summary.code == "guided.verdict.cardsRamDisk"
                && proposal.fit.summary.params["cards"] == UiParam::Int(1),
            "resumen: {:?}",
            proposal.fit.summary
        );
        assert!(
            proposal.fit.summary.has("guided.verdict.diskSsd"),
            "resumen: {:?}",
            proposal.fit.summary
        );
        // VRAM = base + expertos en tarjetas (6.314.524.672) + KV (1.541.406.720)
        // = 7.855.931.392; RAM = expertos desbordados (10.277.093.376) +
        // reservas (6.442.450.944) = 16.719.544.320.
        assert_eq!(plan.levels[0].bytes, Some(7_855_931_392));
        assert_eq!(plan.levels[1].bytes, Some(16_719_544_320));
        // Único problema esperado en el borrador: el identificador vacío
        // (lo asigna el store al confirmar).
        let report = super::super::config::validate(&proposal.profile);
        assert!(
            report.issues.iter().all(|issue| issue.code == "idEmpty"),
            "problemas de validación inesperados: {:?}",
            report.issues
        );
    }

    // ── T1.6B: familia reconocida, disco, cabecera y plan de memoria ────

    /// Nombre NO documentado: el comportamiento es EXACTAMENTE el de T1.6
    /// (valores prudentes, mismas entradas en el mismo orden, mismo resumen
    /// llano). La identidad del contrato también la fija el golden
    /// `guided_setup_suggest_unrecognized`.
    #[test]
    fn nombre_no_documentado_mantiene_el_comportamiento_t16() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_name = "modelo-inventado";
        let proposal = b.propose();

        // Sin familia: ni valores de familia ni plan de memoria.
        assert!(proposal.family.is_none());
        assert!(proposal.memory_plan.is_none());
        assert_eq!(proposal.profile.max_context, DEFAULT_CONTEXT_TOKENS);
        assert_eq!(proposal.profile.kv, KvCache::Fp16);
        assert_eq!(proposal.profile.ple_io, None);
        assert!(!proposal.fit.kv_per_token_known);

        // Las entradas son EXACTAMENTE las de T1.6 (mismo orden, sin
        // «family» ni «pleIo»).
        let fields: Vec<&str> = proposal
            .entries
            .iter()
            .map(|entry| entry.field.as_str())
            .collect();
        assert_eq!(
            fields,
            vec![
                "name",
                "exePath",
                "pythonPath",
                "modelPath",
                "gpu",
                "gpuMode",
                "port",
                "maxContext",
                "kv",
                "kvResident",
                "expertCache",
                "vramReserveMib",
                "ramReserveMib",
                "peerReserveMib",
                "residentExperts",
                "parallel",
                "slotFullContext",
                "fit",
            ]
        );

        // El resumen llano es la secuencia T1.6 exacta (máquina de referencia).
        assert_eq!(
            proposal.simple_summary,
            vec![
                UiText::new("guided.summary.cardsNamed")
                    .int("cards", 2)
                    .text(
                        "names",
                        "NVIDIA GeForce RTX 5060 Ti, NVIDIA GeForce RTX 5060 Ti"
                    ),
                UiText::new("guided.fit.cards").int("bytes", 20 * GIB),
                UiText::new("guided.summary.context")
                    .int("tokens", 8192)
                    .int("pages", 12),
                UiText::new("guided.summary.estimates"),
            ]
        );

        // Sin cabecera/disco declarados de más: los avisos son solo los de
        // siempre (aquí ninguno propio de T1.6B).
        assert!(
            !proposal.warnings.iter().any(|w| {
                [
                    "guided.warning.headerTruncated",
                    "guided.warning.headerUnrecognized",
                    "guided.warning.headerNotChecked",
                    "guided.warning.sectionSizes",
                    "guided.warning.diskKind",
                    "guided.warning.diskFree",
                    "guided.warning.hddNeedsRam",
                ]
                .contains(&w.code)
            }),
            "avisos inesperados de T1.6B: {:?}",
            proposal.warnings
        );
    }

    /// Disco mecánico (HDD): la documentación exige `--ple-io ram` para las
    /// familias que documentan ple-io (Qwen4-35B-A3B): se propone ese valor,
    /// se declara el aviso y el resumen llano lo dice.
    #[test]
    fn disco_mecanico_fija_la_tabla_ngram_en_ram() {
        let mut b = CaseBuilder::new().with_sections(qwen4_fictional_sections(10));
        b.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_disk_kind = Some(VolumeKind::Hdd);
        let proposal = b.propose();

        assert_eq!(
            proposal.profile.ple_io,
            Some(PleIo::Ram),
            "la documentación exige ram en discos mecánicos"
        );
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.hddNeedsRam"),
            "avisos: {:?}",
            proposal.warnings
        );
        // La entrada ple-io lo explica y el resumen llano lo dice sin jerga.
        let ple_entry = entry(&proposal, "pleIo");
        assert!(
            ple_entry.value.code == "guided.value.pleIoRam",
            "valor: {:?}",
            ple_entry.value
        );
        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        assert!(
            plan.verdict_simple.code == "guided.verdict.cardsRamNgram",
            "resumen: {:?}",
            plan.verdict_simple
        );
        // La tabla n-gram (16 GiB leídos de la cabecera) cuenta en el nivel
        // RAM: 17.179.869.184 + reservas (6.442.450.944) = 23.622.320.128.
        assert_eq!(plan.levels[1].bytes, Some(23_622_320_128));
        // El nivel SSD describe el disco mecánico.
        let ssd = &plan.levels[2];
        assert!(
            ssd.description.code == "guided.level.hddNeedsRam",
            "descripción: {:?}",
            ssd.description
        );
    }

    /// Tipo de disco desconocido: se declara (nunca se fuerza un tipo), se
    /// usa el valor por defecto documentado y el espacio libre ilegible se
    /// declara también.
    #[test]
    fn tipo_de_disco_desconocido_se_declara_y_usa_el_defecto() {
        let mut b = CaseBuilder::new().with_sections(qwen4_fictional_sections(10));
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.model_size = Some(32 * GIB);
        b.model_disk_kind = None;
        b.model_disk_free_bytes = None;
        let proposal = b.propose();

        assert_eq!(
            proposal.profile.ple_io, None,
            "defecto documentado (direct)"
        );
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.diskKind"),
            "avisos: {:?}",
            proposal.warnings
        );
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.diskFree"),
            "avisos: {:?}",
            proposal.warnings
        );
        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        assert!(
            plan.verdict_simple.has("guided.verdict.diskUnknown"),
            "resumen: {:?}",
            plan.verdict_simple
        );
        // Sin espacio libre legible, el nivel SSD queda sin cifra (declarado).
        assert_eq!(plan.levels[2].bytes, None);
    }

    /// Una sola tarjeta de 16 GB (sin modo multi-GPU): CORRECCIÓN 2 de
    /// T1.6B — con el pack ficticio, base + expertos (15.45 GiB) NO caben en
    /// la habitación (15.31 GiB) → intento 3 (expertos a RAM, documentado):
    /// el mayor escalón con base + KV ≤ habitación es 524.288 (KV 5.74 GiB);
    /// expertos en tarjetas = 4.13 GiB, 5.88 GiB a RAM. La tabla n-gram se
    /// lee del disco (veredicto tarjetas + RAM + disco).
    ///
    /// Cifras calculadas a mano: habitación VRAM = 16 GiB − 700 MiB =
    /// 16.445.865.984; base = 5.852.102.656; KV(524.288) = 6.165.626.880.
    #[test]
    fn una_gpu_de_16gb_con_qwen4_expertos_a_ram_y_tabla_en_disco() {
        let mut b = CaseBuilder::new().with_sections(qwen4_fictional_sections(10));
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.model_size = Some(32 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.gpu.mode, None);
        assert_eq!(proposal.profile.max_context, 524_288);
        assert_eq!(proposal.profile.kv_resident, 0);
        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        assert_eq!(plan.verdict, FitVerdict::CardsRamDisk);
        // VRAM = base + expertos en tarjetas (10.280.239.104) + KV
        // (6.165.626.880) = 16.445.865.984 (la habitación, llena).
        assert_eq!(plan.levels[0].bytes, Some(16_445_865_984));
        // RAM = expertos desbordados (6.311.378.944) + reservas
        // (6.442.450.944) = 12.753.829.888.
        assert_eq!(plan.levels[1].bytes, Some(12_753_829_888));
        assert!(
            plan.levels[1]
                .description
                .has("guided.level.ramExpertsSized"),
            "descripción: {:?}",
            plan.levels[1].description
        );
    }

    /// Caso de la tarea (CORRECCIÓN 2 de T1.6B): 1 GPU de 16 GB + 32 GB de
    /// RAM con el pack ficticio tipo Qwen4. Los expertos NO caben en la
    /// tarjeta junto a la base → se desbordan a RAM (documentado: «the
    /// experts that do not fit stay in RAM»), con contexto coherente
    /// (524.288 ≥ 32K) y sin usar nunca más RAM que la disponible menos la
    /// reserva. Veredicto coherente con la propuesta final.
    #[test]
    fn caso_16gb_mas_32gb_de_ram_expertos_a_ram_coherente() {
        let mut b = CaseBuilder::new().with_sections(qwen4_fictional_sections(10));
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.ram_available = Some(32 * GIB);
        b.model_size = Some(32 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.profile.max_context, 524_288);
        assert!(proposal.fit.fits, "la propuesta debe ser coherente");
        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        assert_eq!(plan.verdict, FitVerdict::CardsRamDisk);
        // Nivel RAM = expertos desbordados (6.311.378.944) + reservas
        // (6.442.450.944): NUNCA más del disponible menos la reserva
        // (32 GiB).
        assert_eq!(plan.levels[1].bytes, Some(12_753_829_888));
        assert!(plan.levels[1].bytes.unwrap() < 32 * GIB);
        assert!(
            plan.levels[1]
                .description
                .has("guided.level.ramExpertsSized"),
            "descripción: {:?}",
            plan.levels[1].description
        );
        // La política aplicada se explica en la declaración de la fórmula.
        assert!(
            plan.estimate.has("guided.estimate.policyExpertsSpilled"),
            "estimate: {:?}",
            plan.estimate
        );
    }

    /// Poca RAM (16 GB): CORRECCIÓN 2 de T1.6B — pack ficticio con expertos
    /// de 26 GiB en 2×16 GB: base + expertos (31.45 GiB) NO caben en la
    /// habitación (30.73 GiB) → intento 3 (expertos a RAM, documentado). El
    /// escalón 1.048.576 exigiría 12.21 GiB de expertos en RAM (> habitación
    /// RAM 10 GiB) → se baja al escalón 524.288 con 6.46 GiB de expertos en
    /// RAM, respetando NUNCA la RAM disponible menos la reserva.
    ///
    /// Cifras calculadas a mano: habitación VRAM = 32 GiB − 1300 MiB =
    /// 32.996.589.568; habitación RAM = 16 GiB − 6144 MiB = 10.737.418.240;
    /// base = 5.852.102.656; expertos = 26 GiB + 2 MiB de disposición =
    /// 27.919.384.576; KV @ 524.288 = 6.165.626.880.
    #[test]
    fn poca_ram_el_plan_usa_solo_lo_disponible() {
        let mut b = CaseBuilder::new().with_sections(qwen4_fictional_sections(26));
        b.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.ram_available = Some(16 * GIB);
        b.model_size = Some(48 * GIB);
        let proposal = b.propose();

        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        // Expertos en tarjetas = 20.978.860.032; desbordados = 6.940.524.544
        // ≤ habitación RAM (10.737.418.240). Nivel RAM = desbordados +
        // reservas (6.442.450.944) = 13.382.975.488 < 16 GiB.
        assert_eq!(proposal.profile.max_context, 524_288);
        assert_eq!(plan.levels[1].bytes, Some(13_382_975_488));
        assert!(plan.levels[1].bytes.unwrap() < 16 * GIB);
        // Nivel VRAM = pesos en tarjetas (26.830.962.688) + KV (6.165.626.880)
        // = la habitación llena (32.996.589.568).
        assert_eq!(plan.levels[0].bytes, Some(32_996_589_568));
        // Veredicto coherente con la propuesta final (cabe: tarjetas + RAM +
        // disco); la caché vive entera en tarjetas (kv-resident 0).
        assert_eq!(plan.verdict, FitVerdict::CardsRamDisk);
        assert_eq!(proposal.profile.kv_resident, 0);
        assert!(
            plan.levels[1]
                .description
                .has("guided.level.ramExpertsSized"),
            "descripción: {:?}",
            plan.levels[1].description
        );
    }

    /// CORRECCIÓN 2 de T1.6B — KV DESBORDADO a RAM fijada: 1×16 GB + 64 GB
    /// con pack ficticio de expertos 10.300.000.000 B: base + expertos caben
    /// en la habitación pero NO queda sitio para el escalón 32K con
    /// kv-resident 0 → intento 2: se desborda la caché a RAM fijada con
    /// kv-resident = celdas que caben en VRAM (24.801 ≥ mínimo documentado
    /// 20.480) y el resto a RAM fijada, alcanzando el contexto 1.048.576.
    ///
    /// Cifras calculadas a mano: habitación VRAM = 16.445.865.984; base +
    /// expertos = 16.154.199.808; KV room = 291.666.176 → 24.801 celdas.
    #[test]
    fn la_caché_se_desborda_a_ram_fijada_con_kv_resident() {
        let mut sections = qwen4_fictional_sections(0);
        sections
            .iter_mut()
            .find(|(n, _)| *n == "experts")
            .unwrap()
            .1 = 10_300_000_000;
        let mut b = CaseBuilder::new().with_sections(sections);
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.model_size = Some(32 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.profile.max_context, 1_048_576);
        // ≥ mínimo documentado (20.480) y ≤ celdas que caben en VRAM.
        assert!(proposal.profile.kv_resident >= 20_480);
        assert_eq!(proposal.profile.kv_resident, 24_801);
        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        assert_eq!(plan.verdict, FitVerdict::CardsRamDisk);
        // VRAM = base + expertos (16.154.199.808) + celdas residentes
        // (24.801 × 11.760 = 291.659.760) = 16.445.859.568.
        assert_eq!(plan.levels[0].bytes, Some(16_445_859_568));
        // RAM = KV fijado (12.331.253.760 − 291.659.760 = 12.039.594.000) +
        // reservas (6.442.450.944) = 18.482.044.944 < 64 GiB.
        assert_eq!(plan.levels[1].bytes, Some(18_482_044_944));
        assert!(plan.levels[1].bytes.unwrap() < 64 * GIB);
        assert!(
            plan.levels[1].description.has("guided.level.ramCache"),
            "descripción: {:?}",
            plan.levels[1].description
        );
    }

    /// Modelo grande en una sola tarjeta (Inkling 2 Mini: documenta expertos
    /// en RAM pero NO lectura desde disco ni kv-resident). CORRECCIÓN T1.6B:
    /// la cifra por posición documentada (fp16: 32 KiB + 4 KiB del drafter =
    /// 36.864 B) limita el contexto a lo que cabe en la VRAM libre tras los
    /// pesos —TODO el KV vive en tarjetas (no hay mecanismo documentado para
    /// fijarlo en RAM)—. El veredicto es «cabe entero en tarjetas» (la familia
    /// no documenta lectura desde disco: no se afirma nivel disco).
    #[test]
    fn modelo_grande_en_una_tarjeta_con_cifra_por_posicion_reduce_el_contexto() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.model_name = "Inkling-2-Mini-NVFP4-MX8";
        b.model_size = Some(14 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.profile.kv, KvCache::Fp16, "defecto documentado");
        // VRAM libre tras los pesos = 16 GiB − 700 MiB − 14 GiB =
        // 1.413.480.448 B; 36.864 B por posición → el mayor escalón que cabe
        // es 32.768 (65.536 no cabe).
        assert_eq!(proposal.profile.max_context, 32_768);
        // Sin kv-resident documentado: TODO el KV vive en tarjetas.
        assert_eq!(proposal.profile.kv_resident, 0);
        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        assert_eq!(plan.verdict, FitVerdict::Cards);
        // VRAM = 14 GiB de pesos + KV (32.768 × 36.864 = 1.207.959.552 B).
        assert_eq!(plan.levels[0].bytes, Some(16_240_345_088));
        // RAM = solo reservas (6.144 MiB): el KV NO se cuenta en RAM (no hay
        // mecanismo documentado que lo sostenga).
        assert_eq!(plan.levels[1].bytes, Some(6_442_450_944));
        assert!(
            plan.verdict_simple.code == "guided.verdict.cards",
            "resumen: {:?}",
            plan.verdict_simple
        );
        // Sin lectura desde disco documentada: no se afirma nivel disco.
        assert!(!plan.verdict_simple.params.contains_key("disk"));
    }

    /// Un modelo cuyo NÚCLEO no cabe en tarjetas (CORRECCIÓN 2 de T1.6B):
    /// pack ficticio con `dense_i8` = 40 GiB (base > habitación VRAM 30.73
    /// GiB): «claramente no cabe» POR NÚCLEO, aunque el SSD tenga espacio de
    /// sobra. El veredicto se calcula sobre la propuesta final; en el modo
    /// sencillo NO se ofrece «Crear y arrancar» (lo gobierna la UI).
    #[test]
    fn modelo_demasiado_grande_no_cabe_aunque_haya_ssd() {
        let mut sections = qwen4_fictional_sections(10);
        sections
            .iter_mut()
            .find(|(n, _)| *n == "dense_i8")
            .unwrap()
            .1 = 40 * GIB;
        let mut b = CaseBuilder::new().with_sections(sections);
        b.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_size = Some(60 * GIB);
        b.model_disk_kind = Some(VolumeKind::Ssd);
        b.model_disk_free_bytes = Some(2 * 1024 * GIB);
        let proposal = b.propose();

        assert!(!proposal.fit.fits);
        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        assert_eq!(plan.verdict, FitVerdict::DoesNotFit);
        assert!(
            plan.verdict_simple.code == "guided.verdict.coreTooBig",
            "resumen: {:?}",
            plan.verdict_simple
        );
        // El contexto se queda en el defecto documentado y se declara.
        assert_eq!(proposal.profile.max_context, DEFAULT_CONTEXT_TOKENS);
        assert_eq!(proposal.profile.kv_resident, 0);
    }

    /// Los valores de OTRA familia no se emiten: el paquete de Flash-Next se
    /// reconoce como SU familia (no Qwen4): su defecto documentado es fp16
    /// (la guía documenta int8 pero NO lo recomienda), su contexto máximo es
    /// 262.144 y NO documenta ple-io (aunque el disco sea mecánico). La cifra
    /// k8v5 (928, etiquetada «Flash-Next») tampoco se propone nunca.
    #[test]
    fn los_valores_de_otra_familia_no_se_emiten() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_name = "Qwen3.8-FN-NVFP4-DQ6_K";
        b.model_disk_kind = Some(VolumeKind::Hdd);
        let proposal = b.propose();

        let family = proposal.family.expect("Flash-Next debe reconocerse");
        assert_eq!(family.id, "qwen38-flash-next");
        // Defecto documentado (la recomendación int8 es de OTRA guía).
        assert_eq!(proposal.profile.kv, KvCache::Fp16);
        // Flash-Next no documenta ple-io: ni con HDD se fija.
        assert_eq!(proposal.profile.ple_io, None);
        assert!(proposal.entries.iter().all(|e| e.field != "pleIo"));
        // fp16 no tiene cifra por posición documentada → modo prudente de
        // contexto (defecto 8192 + aviso), nunca se deriva de porcentajes.
        assert_eq!(proposal.profile.max_context, DEFAULT_CONTEXT_TOKENS);
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.kvUnknownRaise"),
            "avisos: {:?}",
            proposal.warnings
        );
        // Y el máximo de ESTA familia (262.144) no es el de Qwen4 (1M).
        assert_eq!(family.max_context, 262_144);
    }

    /// La cabecera se lee con LÍMITE ACOTADO (12 bytes documentados: magia
    /// `BASALTMF` + versión u32 LE): verificada, truncada, basura, versión
    /// incorrecta, archivo inexistente y archivo grande (solo se leen los
    /// primeros 12 bytes; nunca se ejecuta nada).
    #[test]
    fn la_cabecera_se_lee_acotada_y_se_declara() {
        let dir = TempDir::new("cabecera");
        let path = dir.path().join("modelo.basalt");

        // Cabecera válida (magia + versión 2 little-endian) + basura detrás:
        // solo se leen 12 bytes y se verifica.
        let mut valido = Vec::new();
        valido.extend_from_slice(b"BASALTMF");
        valido.extend_from_slice(&2u32.to_le_bytes());
        valido.extend(std::iter::repeat(0xAB).take(1024 * 1024));
        fs::write(&path, &valido).expect("escribir el archivo de prueba");
        assert_eq!(read_model_header(&path).check, ModelHeaderCheck::Verified);

        // Truncado: menos de 12 bytes.
        fs::write(&path, b"BASALTMF\x02\x00").expect("escribir el archivo de prueba");
        assert_eq!(read_model_header(&path).check, ModelHeaderCheck::Truncated);

        // Basura: la magia no es la documentada.
        fs::write(&path, vec![0u8; 12]).expect("escribir el archivo de prueba");
        assert_eq!(
            read_model_header(&path).check,
            ModelHeaderCheck::Unrecognized
        );

        // Versión incorrecta (la documentación fija la 2).
        let mut version_err = Vec::new();
        version_err.extend_from_slice(b"BASALTMF");
        version_err.extend_from_slice(&3u32.to_le_bytes());
        fs::write(&path, &version_err).expect("escribir el archivo de prueba");
        assert_eq!(
            read_model_header(&path).check,
            ModelHeaderCheck::Unrecognized
        );

        // Archivo inexistente: no se comprueba (declarado, nunca se afirma).
        assert_eq!(
            read_model_header(&dir.path().join("no-existe.basalt")).check,
            ModelHeaderCheck::NotChecked
        );
    }

    /// La cabecera NO verifica es evidencia declarada, pero la familia
    /// reconocida por nombre se conserva (el nombre es la evidencia
    /// primaria); el archivo puede estar corrupto o renombrado.
    #[test]
    fn cabecera_no_verificada_no_rechaza_la_familia_reconocida() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.model_header = ModelHeaderEvidence {
            check: ModelHeaderCheck::Unrecognized,
            sections: None,
            sections_note: None,
        };
        let proposal = b.propose();

        assert!(
            proposal.family.is_some(),
            "la familia se reconoce por nombre"
        );
        assert!(proposal.memory_plan.is_some());
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.headerUnrecognized"),
            "avisos: {:?}",
            proposal.warnings
        );
    }

    /// CORRECCIÓN 2 de T1.6B — tamaños de sección NO legibles con familia
    /// reconocida CON roles documentados: se DECLARA (aviso con el motivo) y
    /// el veredicto NO afirma encaje ni desencaje (nunca un «no cabe» falso):
    /// la máquina de referencia con el pack ficticio de 32 GB cabría con
    /// tamaños, pero sin ellos no se puede afirmar.
    #[test]
    fn tamaños_no_legibles_se_declara_sin_decir_no_cabe() {
        let mut b = CaseBuilder::new()
            .with_sections(qwen4_fictional_sections(10))
            .with_bad_sections(UiText::new("guided.header.nameRepeated").text("name", "ficticio"));
        b.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_size = Some(32 * GIB);
        let proposal = b.propose();

        // Se declara el motivo de la ausencia de tamaños.
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.sectionSizes"
                    && w.has("guided.header.nameRepeated")),
            "avisos: {:?}",
            proposal.warnings
        );
        // Veredicto prudente: no se afirma que quepa NI que no quepa.
        let plan = proposal.memory_plan.as_ref().expect("plan presente");
        assert_eq!(plan.verdict, FitVerdict::Unknown);
        assert!(
            plan.verdict_simple.code == "guided.verdict.unknown",
            "resumen: {:?}",
            plan.verdict_simple
        );
        // NUNCA «no cabe» falso: el encaje no se niega.
        assert!(proposal.fit.fits);
        // La estimación por tamaño de archivo rige (declarada) y el contexto
        // se queda en el defecto documentado.
        assert_eq!(proposal.profile.max_context, DEFAULT_CONTEXT_TOKENS);
        assert!(
            plan.estimate.has("guided.estimate.noSections"),
            "estimate: {:?}",
            plan.estimate
        );
    }

    /// CORRECCIÓN 2 de T1.6B — el lector de la cabecera valida la tabla de
    /// secciones con límites (formato documentado: `tools/model_file.py` del
    /// paquete, `<8sIIQ40s>` + entradas `<64sQQ32s16s>`, ≤511 secciones):
    /// tabla válida → tamaños; más de 511 secciones, offset fuera del
    /// archivo, nombre UTF-8 ilegible, duplicados, archivo truncado respecto
    /// a la cabecera o cabecera incompleta → SIN tamaños, con motivo
    /// declarado. NUNCA se calcula el SHA ni se lee más allá de 64 KiB.
    #[test]
    fn la_tabla_de_secciones_se_valida_con_límites() {
        let dir = TempDir::new("secciones");
        let path = dir.path().join("modelo.basalt");

        // Escribe un archivo `.basalt` ficticio con cabecera documentada.
        let write_file = |path: &Path,
                          n: u32,
                          file_bytes: u64,
                          entries: &[(&str, u64, u64)],
                          complete_header: bool| {
            let mut buf: Vec<u8> = Vec::new();
            buf.extend_from_slice(b"BASALTMF");
            buf.extend_from_slice(&2u32.to_le_bytes());
            buf.extend_from_slice(&n.to_le_bytes());
            buf.extend_from_slice(&file_bytes.to_le_bytes());
            buf.extend_from_slice(&[0u8; 40]);
            for (name, off, size) in entries {
                let mut name_field = [0u8; 64];
                name_field[..name.len()].copy_from_slice(name.as_bytes());
                buf.extend_from_slice(&name_field);
                buf.extend_from_slice(&off.to_le_bytes());
                buf.extend_from_slice(&size.to_le_bytes());
                buf.extend_from_slice(&[0u8; 32]); // SHA: nunca se calcula.
                buf.extend_from_slice(&[0u8; 16]);
            }
            if complete_header {
                buf.resize(64 * 1024, 0);
            }
            // El archivo real debe contener los bytes que la cabecera declara.
            let real = std::cmp::max(file_bytes as usize, buf.len());
            buf.resize(real, 0);
            fs::write(path, &buf).expect("escribir el archivo de prueba");
        };

        // (a) Tabla válida: tamaños leídos (solo nombre y tamaño).
        write_file(
            &path,
            2,
            1024 * 1024,
            &[("experts", 131_072, 1000), ("gguf", 262_144, 2000)],
            true,
        );
        let evidence = read_model_header(&path);
        assert_eq!(evidence.check, ModelHeaderCheck::Verified);
        assert_eq!(evidence.sections_note, None);
        let sections = evidence.sections.expect("tamaños leídos");
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].name, "experts");
        assert_eq!(sections[0].size_bytes, 1000);
        assert_eq!(sections[1].name, "gguf");
        assert_eq!(sections[1].size_bytes, 2000);

        // (b) Más de 511 secciones (límite documentado): sin tamaños.
        write_file(&path, 512, 1024 * 1024, &[], true);
        let evidence = read_model_header(&path);
        assert_eq!(evidence.check, ModelHeaderCheck::Verified);
        assert_eq!(evidence.sections, None);
        assert_eq!(
            evidence.sections_note.unwrap(),
            UiText::new("guided.header.tooManySections")
                .int("sections", 512)
                .int("max", 511)
        );

        // (c) Offset fuera del archivo: sin tamaños, declarado.
        write_file(
            &path,
            1,
            1024 * 1024,
            &[("experts", 2 * 1024 * 1024, 100)],
            true,
        );
        let evidence = read_model_header(&path);
        assert_eq!(evidence.sections, None);
        assert!(evidence.sections_note.unwrap().code == "guided.header.outOfFile");

        // (d) Tamaño que desborda el archivo: sin tamaños, declarado.
        write_file(
            &path,
            1,
            1024 * 1024,
            &[("experts", 131_072, 2 * 1024 * 1024)],
            true,
        );
        let evidence = read_model_header(&path);
        assert_eq!(evidence.sections, None);
        assert!(evidence.sections_note.unwrap().code == "guided.header.outOfFile");

        // (e) Nombre UTF-8 ilegible: sin tamaños, declarado.
        write_file(&path, 1, 1024 * 1024, &[("experts", 131_072, 100)], true);
        {
            // Corrompe el nombre de la primera entrada (byte no UTF-8).
            let mut buf = fs::read(&path).expect("leer");
            buf[64] = 0xFF;
            fs::write(&path, &buf).expect("reescribir");
        }
        let evidence = read_model_header(&path);
        assert_eq!(evidence.sections, None);
        assert_eq!(
            evidence.sections_note.unwrap().code,
            "guided.header.nameUnreadable"
        );

        // (f) Nombres duplicados: sin tamaños, declarado.
        write_file(
            &path,
            2,
            1024 * 1024,
            &[("experts", 131_072, 100), ("experts", 262_144, 200)],
            true,
        );
        let evidence = read_model_header(&path);
        assert_eq!(evidence.sections, None);
        assert_eq!(
            evidence.sections_note.unwrap().code,
            "guided.header.nameRepeated"
        );

        // (g) Archivo más pequeño que lo que la cabecera declara: truncado
        // respecto a la cabecera, sin tamaños.
        {
            let mut buf = Vec::new();
            buf.extend_from_slice(b"BASALTMF");
            buf.extend_from_slice(&2u32.to_le_bytes());
            buf.extend_from_slice(&1u32.to_le_bytes());
            buf.extend_from_slice(&(4 * 1024 * 1024u64).to_le_bytes());
            buf.resize(64 * 1024, 0);
            fs::write(&path, &buf).expect("escribir");
        }
        let evidence = read_model_header(&path);
        assert_eq!(evidence.check, ModelHeaderCheck::Verified);
        assert_eq!(evidence.sections, None);
        assert_eq!(
            evidence.sections_note.unwrap().code,
            "guided.header.truncated"
        );

        // (h) Cabecera incompleta (archivo menor que 64 KiB): sin tamaños.
        {
            let mut buf = Vec::new();
            buf.extend_from_slice(b"BASALTMF");
            buf.extend_from_slice(&2u32.to_le_bytes());
            buf.extend_from_slice(&1u32.to_le_bytes());
            buf.extend_from_slice(&1024u64.to_le_bytes());
            buf.resize(1024, 0);
            fs::write(&path, &buf).expect("escribir");
        }
        let evidence = read_model_header(&path);
        assert_eq!(evidence.check, ModelHeaderCheck::Verified);
        assert_eq!(evidence.sections, None);
        assert_eq!(
            evidence.sections_note.unwrap().code,
            "guided.header.incomplete"
        );
    }

    /// Una GPU no cumple el acelerador del manifiesto (compute capability
    /// 8.9, por debajo del mínimo 12.0): se excluye y se explica. La
    /// compatible sí se usa.
    #[test]
    fn gpu_que_no_cumple_el_manifesto_se_excluye_y_se_explica() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![
            GuidedGpuInput {
                index: 0,
                name: Some("NVIDIA GeForce RTX 4090".to_string()),
                vendor_nvidia: true,
                vram_bytes: Some(24 * GIB),
                compute_capability: Some("8.9".to_string()),
                cuda_driver_api: Some(13),
            },
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_size = Some(6 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.gpu.selected, vec![1]);
        assert_eq!(proposal.gpu.excluded.len(), 1);
        let exclusion = &proposal.gpu.excluded[0];
        assert_eq!(exclusion.index, 0);
        assert_eq!(exclusion.name.as_deref(), Some("NVIDIA GeForce RTX 4090"));
        assert!(
            exclusion.reason
                == UiText::new("guided.excluded.capabilityLow")
                    .text("capability", "8.9")
                    .text("minimum", "12.0"),
            "motivo técnico: {:?}",
            exclusion.reason
        );
        assert_eq!(
            exclusion.simple_reason.code,
            "guided.excludedPlain.capabilityLow"
        );
        assert_eq!(proposal.gpu.mode, None);
    }

    /// Una GPU de otro vendor (no NVIDIA) se excluye y se explica.
    #[test]
    fn gpu_no_nvidia_se_excluye() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![
            GuidedGpuInput {
                index: 0,
                name: Some("AMD Radeon RX 7900".to_string()),
                vendor_nvidia: false,
                vram_bytes: Some(24 * GIB),
                compute_capability: None,
                cuda_driver_api: None,
            },
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_size = Some(6 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.gpu.selected, vec![1]);
        assert_eq!(proposal.gpu.excluded.len(), 1);
        assert_eq!(proposal.gpu.excluded[0].index, 0);
        assert_eq!(
            proposal.gpu.excluded[0].reason.code,
            "guided.excluded.vendor"
        );
    }

    /// Modelo que claramente NO cabe por el camino de tamaño de archivo:
    /// 120 GiB en la máquina de referencia (2×16 + 64 → VRAM+RAM ≈ 88.7
    /// GiB). Se avisa con frase llana. CORRECCIÓN 2: este camino sólo
    /// concluye «no cabe» SIN tamaños de sección en familias SIN roles
    /// documentados (DeepSeek); con roles documentados y tamaños no
    /// legibles el veredicto es `Unknown` (prueba
    /// `tamaños_no_legibles_se_declara_sin_decir_no_cabe`).
    #[test]
    fn modelo_que_no_cabe_se_avisa_con_frase_llana() {
        let mut b = CaseBuilder::new();
        b.model_name = "DeepSeek-V4.1-Flash-1017-UD-IQ1_M";
        b.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        b.model_size = Some(120 * GIB);
        let proposal = b.propose();

        assert!(!proposal.fit.fits, "120 GiB no cabe en ≈88.7 GiB usables");
        assert!(
            proposal.fit.summary.code == "guided.verdict.tooBig",
            "resumen: {:?}",
            proposal.fit.summary
        );
        assert!(
            proposal
                .simple_summary
                .iter()
                .any(|s| s.code == "guided.verdict.tooBig"),
            "summary sencillo: {:?}",
            proposal.simple_summary
        );
    }

    /// Sin GPUs detectables y con detección no concluyente: selección Auto y
    /// aviso declarado (no se afirma que no haya GPUs). Con familia
    /// reconocida, el resumen llano pasa a ser el del plan (veredicto
    /// «desconocido»: sin VRAM atribuible no se afirma el encaje).
    #[test]
    fn sin_gpus_detectables_se_usa_auto_con_aviso() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![];
        b.nvidia_conclusive = false;
        b.model_size = Some(20 * GIB);
        let proposal = b.propose();

        assert!(proposal.gpu.selected.is_empty());
        assert_eq!(proposal.gpu.mode, None);
        assert_eq!(proposal.profile.gpu, GpuSelection::Auto);
        assert!(proposal.profile.gpu_mode.is_none());
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.cardsNotProbed"),
            "avisos: {:?}",
            proposal.warnings
        );
        // El plan existe (familia reconocida) pero no es concluyente: sin
        // VRAM atribuible no se afirma que quepa ni que no quepa.
        let plan = proposal
            .memory_plan
            .as_ref()
            .expect("familia reconocida: plan presente");
        assert_eq!(plan.verdict, FitVerdict::Unknown);
        assert_eq!(proposal.simple_summary[0], plan.verdict_simple);
        assert!(
            proposal.simple_summary[0].code == "guided.verdict.unknown",
            "summary: {:?}",
            proposal.simple_summary
        );
        // Sin VRAM atribuible la habitación de KV no es determinable: el
        // contexto se queda en el defecto documentado y se declara.
        assert_eq!(proposal.profile.max_context, DEFAULT_CONTEXT_TOKENS);
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.kvRoomUnknown"),
            "avisos: {:?}",
            proposal.warnings
        );
    }

    /// Sin manifiesto: no se filtra por acelerador y se declara que la
    /// compatibilidad no se comprueba.
    #[test]
    fn sin_manifesto_no_se_filtra_por_acelerador_y_se_declara() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.accelerator = None;
        b.model_size = Some(6 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.gpu.selected, vec![0]);
        assert!(proposal.gpu.excluded.is_empty());
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.noManifest"),
            "avisos: {:?}",
            proposal.warnings
        );
    }

    /// El tamaño del modelo no es legible: no se afirma que quepa ni que no
    /// quepa (se declara).
    #[test]
    fn tamano_de_modelo_no_legible_no_se_afirma_encaje() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.model_size = None;
        let proposal = b.propose();

        assert_eq!(proposal.fit.weights_bytes, None);
        assert_eq!(proposal.fit.summary.code, "guided.verdict.unknown");
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.modelSize"),
            "avisos: {:?}",
            proposal.warnings
        );
    }

    /// La RAM disponible no es legible: la estimación es incompleta y se
    /// declara (sin usable).
    #[test]
    fn ram_no_legible_se_declara_estimacion_incompleta() {
        let mut b = CaseBuilder::new();
        b.gpus = vec![gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16)];
        b.ram_available = None;
        b.model_size = Some(6 * GIB);
        let proposal = b.propose();

        assert_eq!(proposal.fit.ram_available_bytes, None);
        assert_eq!(proposal.fit.usable_bytes, None, "sin RAM no hay usable");
        assert!(
            proposal
                .warnings
                .iter()
                .any(|w| w.code == "guided.warning.ram"),
            "avisos: {:?}",
            proposal.warnings
        );
    }

    /// El nombre propuesto sin versión inferida omite la versión (no la
    /// inventa).
    #[test]
    fn nombre_sin_version_inferida_omite_la_version() {
        let exe = Path::new("C:\\x\\bin\\basalt.exe");
        let model = Path::new("C:\\m\\modelo.basalt");
        let proposal = propose(&GuidedProposalInput {
            engine_display_name: "Basalt",
            exe_path: exe,
            model_path: model,
            model_name: "modelo",
            model_size_bytes: Some(6 * GIB),
            model_header: ModelHeaderEvidence {
                check: ModelHeaderCheck::Verified,
                sections: None,
                sections_note: None,
            },
            model_disk_kind: Some(VolumeKind::Ssd),
            model_disk_free_bytes: Some(500 * GIB),
            engine_version: None,
            python_path: None,
            python_exists: false,
            gpus: &[],
            nvidia_conclusive: false,
            ram_available_bytes: Some(64 * GIB),
            accelerator: None,
            port: 8080,
        });
        assert_eq!(proposal.profile.name, "Basalt · modelo");
    }

    // ── Nombre único: numerado, nunca sobrescribe ──────────────────────

    #[test]
    fn nombre_unico_numerado_sin_sobrescribir() {
        // Sin existentes: el nombre tal cual (recortado).
        assert_eq!(unique_name("Chat", &[]), "Chat");
        assert_eq!(unique_name("  Chat  ", &[]), "Chat");
        // Existe el mismo nombre: se numera a partir de (2).
        let existing = vec!["Chat".to_string()];
        assert_eq!(unique_name("Chat", &existing), "Chat (2)");
        // Cadena de colisiones: sigue numerando.
        let existing2 = vec!["Chat".to_string(), "Chat (2)".to_string()];
        assert_eq!(unique_name("Chat", &existing2), "Chat (3)");
        // Nombres ajenos no interfieren.
        assert_eq!(unique_name("Chat", &["Otro".to_string()]), "Chat");
        // La lista de existentes NO se modifica.
        let existing3 = vec!["Chat".to_string()];
        let _ = unique_name("Chat", &existing3);
        assert_eq!(existing3, vec!["Chat".to_string()]);
    }

    // ── Descubrimiento de modelos (árboles ficticios, solo lectura) ────

    /// Crea una junction de Windows (`mklink /J`) sin privilegios de
    /// administrador (mismo patrón que discovery.rs; las pruebas de este
    /// módulo son de Windows por construcción).
    fn create_junction(link: &Path, target: &Path) {
        let output = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("mklink /J debe poder ejecutarse en Windows");
        assert!(
            output.status.success(),
            "crear la junction falló: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn descubre_modelos_basalt_respetando_profundidad_y_extension() {
        let tmp = TempDir::new("scan-modelos");
        let root = tmp.path().join("modelos");
        fs::create_dir_all(&root).expect("crear raíz");

        // Modelos a distintos niveles: raíz (0), d1 (1), d2 (2), d3 (3).
        fs::write(root.join("raiz.basalt"), b"x").expect("escribir");
        let d1 = root.join("d1");
        fs::create_dir_all(&d1).expect("crear d1");
        fs::write(d1.join("nivel1.basalt"), b"x").expect("escribir");
        let d2 = d1.join("d2");
        fs::create_dir_all(&d2).expect("crear d2");
        fs::write(d2.join("nivel2.basalt"), b"x").expect("escribir");
        let d3 = d2.join("d3");
        fs::create_dir_all(&d3).expect("crear d3");
        fs::write(d3.join("nivel3.basalt"), b"x").expect("escribir");
        // Un nivel más allá del límite de profundidad: NO se descubre.
        let d4 = d3.join("d4");
        fs::create_dir_all(&d4).expect("crear d4");
        fs::write(d4.join("fuera.basalt"), b"x").expect("escribir");

        // Archivos que no son .basalt: se ignoran.
        fs::write(root.join("notas.txt"), b"x").expect("escribir");
        fs::write(root.join("modelo.basalt.bak"), b"x").expect("escribir");
        // Extensión en mayúsculas: cuenta (sin distinción de mayúsculas).
        fs::write(root.join("MAYUS.BASALT"), b"x").expect("escribir");

        let report = scan_models(&ModelScanRequest {
            user_folders: vec![root.clone()],
            ..ModelScanRequest::default()
        });

        let names: Vec<&str> = report.models.iter().map(|m| m.name.as_str()).collect();
        assert!(names.contains(&"raiz.basalt"), "{names:?}");
        assert!(names.contains(&"nivel1.basalt"), "{names:?}");
        assert!(names.contains(&"nivel2.basalt"), "{names:?}");
        assert!(names.contains(&"nivel3.basalt"), "{names:?}");
        assert!(names.contains(&"MAYUS.BASALT"), "{names:?}");
        assert!(
            !names.contains(&"fuera.basalt"),
            "más allá de la profundidad no se desciende: {names:?}"
        );
        assert!(!names.contains(&"notas.txt"), "{names:?}");
        assert!(!names.contains(&"modelo.basalt.bak"), "{names:?}");
        assert_eq!(report.models.len(), 5, "{names:?}");
        assert!(!report.truncated);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);

        // El tamaño se lee de los metadatos (ficticios: 1 byte) y la carpeta
        // se conserva.
        let raiz = report
            .models
            .iter()
            .find(|m| m.name == "raiz.basalt")
            .expect("raiz");
        assert_eq!(raiz.size_bytes, Some(1));
        assert_eq!(raiz.folder, root);
        assert_eq!(
            raiz.path,
            root.join("raiz.basalt"),
            "la ruta es la real, no una reconstruida"
        );
    }

    /// T6: el paso del modelo ve las carpetas de «Mis modelos» sin volver a
    /// elegirlas.
    #[test]
    fn las_carpetas_recordadas_se_buscan_detras_de_las_elegidas_ahora() {
        let tmp = TempDir::new("scan-remembered");
        let dir = |name: &str| {
            let path = tmp.path().join(name);
            fs::create_dir_all(&path).expect("crear");
            path
        };
        let (chosen, both, remembered) = (dir("elegida"), dir("ambas"), dir("recordada"));
        let gone = tmp.path().join("ya-no-existe");
        let text = |path: &PathBuf| path.to_string_lossy().into_owned();
        let file = crate::engines::model_folders::ModelFoldersFile {
            folders: vec![text(&gone), text(&both), text(&remembered)],
            ..Default::default()
        };
        assert_eq!(
            with_remembered(vec![chosen.clone(), both.clone()], &file),
            vec![chosen, both.clone(), remembered.clone()]
        );
        assert_eq!(with_remembered(Vec::new(), &file), vec![both, remembered]);
    }

    #[test]
    fn deduplica_por_ruta_conservando_el_orden_de_fuentes() {
        let tmp = TempDir::new("scan-dedup");
        // Modelo de perfil: la fuente «perfil» gana el primer puesto.
        let profile_model = tmp.path().join("perfil.basalt");
        fs::write(&profile_model, b"x").expect("escribir");
        // La MISMA ruta referida además como carpeta de usuario: no se
        // duplica (deduplicación por ruta, minúsculas).
        let user_root = tmp.path().join("usuario");
        fs::create_dir_all(&user_root).expect("crear");
        let user_model = user_root.join("usuario.basalt");
        fs::write(&user_model, b"x").expect("escribir");
        // Carpeta de la app (puede faltar): aquí existe con otro modelo.
        let app_dir = tmp.path().join("app-models");
        fs::create_dir_all(&app_dir).expect("crear");
        let app_model = app_dir.join("app.basalt");
        fs::write(&app_model, b"x").expect("escribir");

        let report = scan_models(&ModelScanRequest {
            profile_model_paths: vec![
                profile_model.clone(),
                // La misma ruta (forma distinta pero idéntica): duplicado.
                profile_model.clone(),
            ],
            user_folders: vec![user_root.clone(), user_root.clone()],
            app_models_dir: Some(app_dir.clone()),
            ..ModelScanRequest::default()
        });

        let names: Vec<&str> = report.models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, vec!["perfil.basalt", "usuario.basalt", "app.basalt"]);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert!(!report.truncated);
    }

    #[test]
    fn rutas_fuera_de_ambito_se_declaran_sin_consultar() {
        // Ruta de perfil relativa: fuera de ámbito, aviso declarado.
        let report = scan_models(&ModelScanRequest {
            profile_model_paths: vec![PathBuf::from("relative/model.basalt")],
            ..ModelScanRequest::default()
        });
        assert!(report.models.is_empty());
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(report.warnings[0].code, "scopeBlocked");

        // Ruta UNC (red): fuera de ámbito sin tocar el disco.
        let report = scan_models(&ModelScanRequest {
            profile_model_paths: vec![PathBuf::from("\\\\servidor\\recurso\\m.basalt")],
            ..ModelScanRequest::default()
        });
        assert!(report.models.is_empty());
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(report.warnings[0].code, "scopeBlocked");

        // Carpeta de usuario relativa: aviso y no se consulta.
        let report = scan_models(&ModelScanRequest {
            user_folders: vec![PathBuf::from("carpeta")],
            ..ModelScanRequest::default()
        });
        assert!(report.models.is_empty());
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(report.warnings[0].code, "scopeBlocked");
    }

    #[test]
    fn ruta_de_perfil_inexistente_se_declara_y_continua() {
        let tmp = TempDir::new("scan-perfil-missing");
        let missing = tmp.path().join("no-existe").join("m.basalt");
        // Un modelo encontrado en la carpeta de usuario NO se descarta por el
        // fallo parcial de la ruta de perfil.
        let user_root = tmp.path().join("usuario");
        fs::create_dir_all(&user_root).expect("crear");
        fs::write(user_root.join("ok.basalt"), b"x").expect("escribir");

        let report = scan_models(&ModelScanRequest {
            profile_model_paths: vec![missing],
            user_folders: vec![user_root],
            ..ModelScanRequest::default()
        });
        let names: Vec<&str> = report.models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, vec!["ok.basalt"]);
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(report.warnings[0].code, "profileModelMissing");
    }

    #[test]
    fn carpeta_de_app_ausente_se_omite_en_silencio() {
        let tmp = TempDir::new("scan-app-ausente");
        let absent = tmp.path().join("models-ausente");
        let report = scan_models(&ModelScanRequest {
            app_models_dir: Some(absent),
            ..ModelScanRequest::default()
        });
        assert!(report.models.is_empty());
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    }

    #[test]
    fn mas_de_16_carpetas_se_acota_y_se_declara() {
        let tmp = TempDir::new("scan-demasiadas");
        let folders: Vec<PathBuf> = (0..17)
            .map(|i| {
                let dir = tmp.path().join(format!("carpeta-{i:02}"));
                fs::create_dir_all(&dir).expect("crear");
                dir
            })
            .collect();
        // Un modelo en cada carpeta: solo las 16 primeras se procesan.
        for dir in &folders {
            fs::write(dir.join("m.basalt"), b"x").expect("escribir");
        }
        let report = scan_models(&ModelScanRequest {
            user_folders: folders,
            ..ModelScanRequest::default()
        });
        assert_eq!(report.models.len(), 16, "solo las 16 primeras carpetas");
        assert!(
            report.warnings.iter().any(|w| w.code == "tooManyFolders"),
            "se declara: {:?}",
            report.warnings
        );
    }

    #[test]
    fn las_junctions_no_se_recorren_y_se_declaran() {
        let tmp = TempDir::new("scan-junction");
        let root = tmp.path().join("modelos");
        let outside = tmp.path().join("fuera");
        fs::create_dir_all(&root).expect("crear raíz");
        fs::create_dir_all(&outside).expect("crear fuera");
        fs::write(outside.join("oculto.basalt"), b"x").expect("escribir");
        // Junction dentro de la raíz que apunta fuera: NO se desciende y se
        // declara.
        create_junction(&root.join("alias"), &outside);

        let report = scan_models(&ModelScanRequest {
            user_folders: vec![root.clone()],
            ..ModelScanRequest::default()
        });
        assert!(
            report.models.is_empty(),
            "no se desciende por la junction: {:?}",
            report.models
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.code == "reparsePointSkipped"),
            "la junction se declara: {:?}",
            report.warnings
        );
    }

    /// Reloj de prueba: cada consulta avanza `step_ms` (determinista).
    fn stepping_clock(step_ms: u64) -> ScanClock {
        let ticks = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        ScanClock::from_fn(move || {
            ticks.fetch_add(1, std::sync::atomic::Ordering::SeqCst) * step_ms
        })
    }

    /// Raíz con `n` subcarpetas, cada una con un modelo.
    fn root_with_subfolders(tmp: &TempDir, name: &str, n: usize) -> PathBuf {
        let root = tmp.path().join(name);
        for i in 0..n {
            let dir = root.join(format!("sub-{i:02}"));
            fs::create_dir_all(&dir).expect("crear");
            fs::write(dir.join(format!("m{i:02}.basalt")), b"x").expect("escribir");
        }
        root
    }

    #[test]
    fn el_plazo_de_una_raiz_corta_su_busqueda_conserva_lo_encontrado_y_lo_declara() {
        let tmp = TempDir::new("scan-plazo-raiz");
        let root = root_with_subfolders(&tmp, "lenta", 8);
        // Cada consulta del reloj avanza 1 s: con 5 s por raíz no da tiempo
        // a recorrer las 9 carpetas (raíz + 8).
        let report = scan_models(&ModelScanRequest {
            user_folders: vec![root.clone()],
            clock: stepping_clock(1_000),
            ..ModelScanRequest::default()
        });
        assert!(report.truncated);
        assert!(
            !report.models.is_empty() && report.models.len() < 8,
            "se conserva lo encontrado antes del plazo: {:?}",
            report.models
        );
        let warning = report
            .warnings
            .iter()
            .find(|w| w.code == "timeLimitReached")
            .expect("el plazo se declara");
        assert_eq!(
            warning.path.as_deref(),
            Some(root.to_string_lossy().as_ref())
        );
        assert!(warning.message.has("guided.scan.timeLimit"));
        assert_eq!(warning.message.param("seconds"), "5");
    }

    #[test]
    fn sin_plazo_cumplido_no_se_declara_nada() {
        let tmp = TempDir::new("scan-plazo-holgado");
        let root = root_with_subfolders(&tmp, "rapida", 8);
        // Reloj parado: nunca se cumple el plazo.
        let report = scan_models(&ModelScanRequest {
            user_folders: vec![root],
            clock: stepping_clock(0),
            ..ModelScanRequest::default()
        });
        assert_eq!(report.models.len(), 8);
        assert!(!report.truncated);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    }

    #[test]
    fn agotado_el_plazo_total_las_raices_siguientes_se_declaran_sin_examinarse() {
        let tmp = TempDir::new("scan-plazo-total");
        let roots: Vec<PathBuf> = (0..4)
            .map(|i| root_with_subfolders(&tmp, &format!("raiz-{i}"), 6))
            .collect();
        // 1 s por consulta: cada raíz consume su plazo de 5 s; el total de
        // 15 s se agota antes de la cuarta.
        let report = scan_models(&ModelScanRequest {
            user_folders: roots.clone(),
            clock: stepping_clock(1_000),
            ..ModelScanRequest::default()
        });
        assert!(report.truncated);
        let last = roots[3].to_string_lossy().into_owned();
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.code == "totalTimeLimitReached" && w.path.as_deref() == Some(&last)),
            "la última raíz se declara: {:?}",
            report.warnings
        );
        assert!(
            report.models.iter().all(|m| !m.path.starts_with(&roots[3])),
            "la raíz sin tiempo no se examina: {:?}",
            report.models
        );
        let total = report
            .warnings
            .iter()
            .find(|w| w.code == "totalTimeLimitReached")
            .expect("plazo total");
        assert_eq!(total.message.param("seconds"), "15");
    }

    // ── Confirmación: perfil NUEVO, nunca sobrescribe ──────────────────

    /// Borrador válido (mismos valores que las pruebas de `ipc`): pasa la
    /// validación de perfiles sin errores.
    fn draft(name: &str) -> EngineProfile {
        EngineProfile {
            id: String::new(),
            name: name.into(),
            exe_path: "C:\\Basalt\\bin\\basalt.exe".into(),
            python_path: Some("C:\\Basalt\\.venv\\Scripts\\python.exe".into()),
            model_path: "D:\\modelos\\qwen.basalt".into(),
            port: 8123,
            max_context: 131_072,
            gpu: GpuSelection::Cards { cards: vec![0, 1] },
            gpu_mode: Some(GpuMode::Split),
            gpu_share: vec![],
            peer_reserve_mib: 600,
            kv: KvCache::Int8,
            kv_resident: 32_768,
            expert_cache: ExpertCache::Auto,
            vram_reserve_mib: 700,
            ram_reserve_mib: 8192,
            resident_experts: true,
            parallel: 1,
            slot_full_context: false,
            ple_io: None,
            tuning: Default::default(),
        }
    }

    #[test]
    fn la_confirmacion_no_sobrescribe_un_perfil_con_mismo_nombre() {
        let tmp = TempDir::new("confirm-nombre");
        let store = crate::engines::store::ProfileStore::new(tmp.path().join("perfiles"));

        // Primer «Chat»: se crea tal cual (el store asigna el identificador).
        let first = confirm_create(&store, &draft("Chat")).expect("crear");
        assert_eq!(first.profile.name, "Chat");
        assert_eq!(first.profile.id, "chat");

        // Segundo «Chat»: nombre único numerado; el primero NO se toca.
        let second = confirm_create(&store, &draft("Chat")).expect("crear otro");
        assert_eq!(second.profile.name, "Chat (2)");
        assert_eq!(second.profile.id, "chat-2");
        let original = store.get("chat").expect("original");
        assert_eq!(original.profile.name, "Chat");

        // Tercero: sigue numerando, sin tocar los anteriores.
        let third = confirm_create(&store, &draft("Chat")).expect("crear tercero");
        assert_eq!(third.profile.name, "Chat (3)");
        assert_eq!(store.list().expect("listar").len(), 3);
    }

    /// Un perfil dañado no impide guardar otro, ni se pisa.
    #[test]
    fn la_confirmacion_no_se_para_por_un_perfil_danado() {
        let tmp = TempDir::new("confirm-danado");
        let folder = tmp.path().join("perfiles");
        let store = crate::engines::store::ProfileStore::new(folder.clone());
        std::fs::create_dir_all(&folder).expect("crear");
        std::fs::write(folder.join("chat.json"), b"{ a medias").expect("escribir");

        let created = confirm_create(&store, &draft("Chat")).expect("crear");
        assert_eq!(created.profile.id, "chat-2");
        assert_eq!(
            std::fs::read(folder.join("chat.json")).expect("sigue ahí"),
            b"{ a medias"
        );
    }

    #[test]
    fn la_confirmacion_respeta_identificadores_y_rechaza_colisiones() {
        let tmp = TempDir::new("confirm-id");
        let store = crate::engines::store::ProfileStore::new(tmp.path().join("perfiles"));

        // Identificador explícito: se respeta (misma política que
        // `profiles_create`).
        let mut explicit = draft("Explícito");
        explicit.id = "mi-perfil".into();
        let created = confirm_create(&store, &explicit).expect("crear con id");
        assert_eq!(created.profile.id, "mi-perfil");

        // Colisión de id explícito: se rechaza y el original NO se toca.
        let mut same = draft("Otro");
        same.id = "mi-perfil".into();
        let err = confirm_create(&store, &same).expect_err("debe rechazar");
        assert_eq!(err.code, "idAlreadyExists");
        assert_eq!(
            store.get("mi-perfil").expect("original").profile.name,
            "Explícito"
        );
    }

    #[test]
    fn la_confirmacion_rechaza_un_perfil_invalido_sin_escribir() {
        let tmp = TempDir::new("confirm-invalido");
        let store = crate::engines::store::ProfileStore::new(tmp.path().join("perfiles"));

        let mut broken = draft("Puerto inválido");
        broken.port = 80;
        let err = confirm_create(&store, &broken).expect_err("debe rechazar");
        assert_eq!(err.code, "invalidProfile");
        assert!(
            err.issues.iter().any(|i| i.code == "portTooLow"),
            "hallazgos: {:?}",
            err.issues
        );
        assert!(store.list().expect("listado").is_empty());
    }

    // ── Golden files de los contratos de configuración guiada (T1.6) ────

    /// Regresión T3b (fallo de la app real con la 4b-3 a medias): ningún
    /// golden traía TARJETAS EXCLUIDAS, así que la guarda TS de cada
    /// exclusión (`isGuidedGpuExclusion`, con sus dos textos con código)
    /// nunca se había validado con salida real de Rust. Sugerencia REAL del
    /// núcleo con una tarjeta válida y tres excluidas, una por motivo
    /// (fabricante, compute capability y API CUDA del driver).
    #[test]
    fn la_sugerencia_con_tarjetas_excluidas_deja_un_golden() {
        let mut builder = CaseBuilder::new().with_sections(qwen4_fictional_sections(10));
        let mut other_vendor = gpu_compatible(1, "Tarjeta ficticia de otro fabricante", 16);
        other_vendor.vendor_nvidia = false;
        let mut old_card = gpu_compatible(2, "NVIDIA GeForce RTX 3060", 12);
        old_card.compute_capability = Some("8.6".to_string());
        let mut no_api = gpu_compatible(3, "NVIDIA GeForce RTX 5060 Ti", 16);
        no_api.cuda_driver_api = None;
        builder.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            other_vendor,
            old_card,
            no_api,
        ];
        builder.model_size = Some(32 * GIB);
        let proposal = builder.propose();
        let reasons: Vec<&str> = proposal
            .gpu
            .excluded
            .iter()
            .map(|gpu| gpu.reason.code)
            .collect();
        assert_eq!(
            reasons,
            vec![
                "guided.excluded.vendor",
                "guided.excluded.capabilityLow",
                "guided.excluded.driverUnknown"
            ]
        );
        let suggestion = assemble_suggestion(
            "Basalt".to_string(),
            GuidedInstallationDto {
                exe_path: r"C:\ficticio\instalaciones\engines\basalt\0.7.2\bin\basalt.exe"
                    .to_string(),
                version: Some("0.7.2".to_string()),
                app_managed: true,
                ready: true,
                pending: Vec::new(),
            },
            GuidedModelDto {
                name: "Qwen4-35B-A3B-NVFP4.basalt".to_string(),
                path: r"C:\ficticio\modelos\Qwen4-35B-A3B-NVFP4\Qwen4-35B-A3B-NVFP4.basalt"
                    .to_string(),
                folder: r"C:\ficticio\modelos\Qwen4-35B-A3B-NVFP4".to_string(),
                size_bytes: Some(32 * GIB),
            },
            &proposal,
            Vec::new(),
            1_700_000_000_000,
        );
        crate::engines::golden::assert_golden("guided_setup_suggest_excluded_gpus", &suggestion);
    }

    #[test]
    fn los_contratos_de_configuración_guiada_dejan_goldens_para_la_interfaz() {
        // Los contratos que consume la interfaz —INFORME de descubrimiento de
        // modelos (`guided_models_scan`), SUGERENCIA completa
        // (`guided_setup_suggest`) y ERRORES con código estable— se
        // serializan con la SERIALIZACIÓN REAL (la misma que produce el IPC)
        // y se comparan contra sus golden files. La regresión TS
        // `src/lib/__tests__/guidedSetup.golden.test.ts` los valida con las
        // guardas TS. Valores deterministas (ficticios): el golden fija la
        // FORMA del contrato (claves camelCase, tipos, códigos estables), no
        // valores de una máquina real.

        // 1. INFORME DE DESCUBRIMIENTO (`guided_models_scan`).
        let models_report = GuidedModelsReportDto {
            models: vec![
                GuidedModelDto {
                    name: "Qwen4-35B-A3B-NVFP4.basalt".to_string(),
                    path: r"C:\ficticio\modelos\Qwen4-35B-A3B-NVFP4\Qwen4-35B-A3B-NVFP4.basalt"
                        .to_string(),
                    folder: r"C:\ficticio\modelos\Qwen4-35B-A3B-NVFP4".to_string(),
                    size_bytes: Some(21_474_836_480),
                },
                GuidedModelDto {
                    // Tamaño no legible: viaja `null` (declarado, nunca estimado).
                    name: "pequeño.basalt".to_string(),
                    path: r"C:\ficticio\modelos\pequeño.basalt".to_string(),
                    folder: r"C:\ficticio\modelos".to_string(),
                    size_bytes: None,
                },
            ],
            warnings: vec![GuidedModelWarningDto {
                code: "scopeBlocked".to_string(),
                message: UiText::new("guided.scan.profileOutOfScope")
                    .text("path", "antiguo")
                    .ui("reason", UiText::new("scope.reason.relative")),
                path: Some("relativo/modelo.basalt".to_string()),
            }],
            scanned_at_ms: 1_700_000_000_000,
            truncated: false,
        };
        crate::engines::golden::assert_golden("guided_models_scan", &models_report);

        // 2. SUGERENCIA (`guided_setup_suggest`): propuesta REAL del núcleo
        //    puro (hechos ficticios de referencia: 2× RTX 5060 Ti 16 GB +
        //    64 GB de RAM, pack FICTICIO tipo Qwen4 con tamaños de sección
        //    leídos —CORRECCIÓN 2—) ensamblada con el MAPEO REAL del comando
        //    (`assemble_suggestion`).
        let installation = GuidedInstallationDto {
            exe_path: r"C:\ficticio\instalaciones\engines\basalt\0.7.2\bin\basalt.exe".to_string(),
            version: Some("0.7.2".to_string()),
            app_managed: true,
            ready: true,
            pending: vec![GuidedPendingComponentDto {
                simple_label: "Bibliotecas del entorno".into(),
                detail: "Faltan 2 bibliotecas fijadas en el entorno del motor.".into(),
                guidance: Some("Ejecuta la preparación desde «Instalaciones locales».".into()),
            }],
        };
        let mut builder = CaseBuilder::new().with_sections(qwen4_fictional_sections(10));
        builder.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        builder.model_size = Some(32 * GIB);
        let proposal = builder.propose();
        let suggestion = assemble_suggestion(
            "Basalt".to_string(),
            installation.clone(),
            GuidedModelDto {
                name: "Qwen4-35B-A3B-NVFP4.basalt".to_string(),
                path: r"C:\ficticio\modelos\Qwen4-35B-A3B-NVFP4\Qwen4-35B-A3B-NVFP4.basalt"
                    .to_string(),
                folder: r"C:\ficticio\modelos\Qwen4-35B-A3B-NVFP4".to_string(),
                size_bytes: Some(32 * GIB),
            },
            &proposal,
            // Aviso previo de ejemplo (un texto con código; antes, una frase).
            vec![UiText::new("guided.warning.manifestMissing")],
            1_700_000_000_000,
        );
        crate::engines::golden::assert_golden("guided_setup_suggest", &suggestion);

        // 2b. SUGERENCIA SIN FAMILIA RECONOCIDA (T1.6B): los mismos hechos de
        //     referencia pero con un nombre NO documentado. El camino prudente
        //     de T1.6 debe serializar IDÉNTICO (valores prudentes, sin
        //     entradas de familia/ple-io, sin plan de memoria, sin la clave
        //     `memoryPlan`): este golden es la protección byte a byte de ese
        //     contrato. Al regenerarlo, la revisión debe confirmar que la
        //     FORMA es la de T1.6 (la única diferencia con el golden 2 son
        //     los nombres del modelo ficticio).
        let mut builder = CaseBuilder::new();
        builder.gpus = vec![
            gpu_compatible(0, "NVIDIA GeForce RTX 5060 Ti", 16),
            gpu_compatible(1, "NVIDIA GeForce RTX 5060 Ti", 16),
        ];
        builder.model_size = Some(20 * GIB);
        builder.model_name = "modelo-sin-documentar";
        let proposal = builder.propose();
        let suggestion = assemble_suggestion(
            "Basalt".to_string(),
            installation,
            GuidedModelDto {
                name: "modelo-sin-documentar.basalt".to_string(),
                path: r"C:\ficticio\modelos\modelo-sin-documentar.basalt".to_string(),
                folder: r"C:\ficticio\modelos".to_string(),
                size_bytes: Some(20 * GIB),
            },
            &proposal,
            // Aviso previo de ejemplo (un texto con código; antes, una frase).
            vec![UiText::new("guided.warning.manifestMissing")],
            1_700_000_000_000,
        );
        crate::engines::golden::assert_golden("guided_setup_suggest_unrecognized", &suggestion);

        // 3. ERRORES (`guided_setup_suggest`): la forma `{code, message}`
        //    con el ESPACIO COMPLETO de códigos estables (espejo de las
        //    construcciones de `build_suggestion` y `find_free_port`).
        let errors = vec![
            GuidedSetupError::new(
                "factsUnavailable",
                "No pudimos leer los datos de tu equipo.".into(),
            ),
            GuidedSetupError::new(
                "exeMissing",
                UiText::new("guided.error.exeMissing").text("path", "basalt.exe"),
            ),
            GuidedSetupError::new(
                "exeNotFile",
                UiText::new("guided.error.notFile").text("path", "basalt.exe"),
            ),
            GuidedSetupError::new(
                "exeNotRecognized",
                UiText::new("guided.error.exeNotRecognized").text("path", "otro.exe"),
            ),
            GuidedSetupError::new(
                "modelMissing",
                UiText::new("guided.error.modelMissing").text("path", "modelo.basalt"),
            ),
            GuidedSetupError::new(
                "modelNotFile",
                UiText::new("guided.error.notFile").text("path", "modelo.basalt"),
            ),
            GuidedSetupError::new("noFreePort", UiText::new("guided.error.noFreePort")),
            GuidedSetupError::new(
                "internalError",
                UiText::new("guided.error.suggestFailed").text("error", "error de prueba."),
            ),
        ];
        crate::engines::golden::assert_golden("guided_setup_error", &errors);
    }
}
