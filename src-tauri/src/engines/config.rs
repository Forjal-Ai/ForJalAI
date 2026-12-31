//! Configuración tipada del motor Basalt (Fase 2.1).
//!
//! Origen de los límites: `docs/BASALT_CAPABILITIES.md` (verificados contra la
//! instalación de Basalt 0.5.7) REVISADOS en T1.6 contra la documentación
//! EMPAQUETADA en la instalación de Basalt 0.7.2 (solo lectura: `README.md`,
//! `docs/configuration/index.md`, `docs/configuration/gpus.md`,
//! `docs/running.md`, `docs/models/index.md` y changelogs). Lo que cambió
//! entre ambas versiones se ajusta AQUÍ con su evidencia; lo que no puede
//! verificarse se declara, sin inventar:
//!
//! - El perfil usa **argumentos separados**, nunca un JSON generado por la app.
//! - La validación solo impone los suelos que el propio motor rechaza;
//!   lo que no puede saberse sin cargar el modelo no se afirma como válido.
//! - `gpu-mode tensor` no existe en el perfil: el nombre sigue reservado y
//!   «no model runs it» en la documentación 0.7.2 (`docs/configuration/gpus.md`
//!   §Modes), igual que en 0.5.7.
//! - `--parallel` → `--max-running` (T1.6): el flag `--parallel` se RETIRÓ en
//!   0.7.0 (`docs/changelog/0.7.0.md`: «`--batch`, `--slots` and the config's
//!   `parallel` are gone … `--max-running` caps them (up to 64)») y desde
//!   0.7.2 su valor por defecto es 1 en todos los modelos
//!   (`docs/changelog/0.7.2.md`). El campo del perfil conserva el nombre
//!   histórico `parallel` (esquema persistido compatible: los perfiles
//!   guardados no cambian), pero la línea de comandos emite `--max-running`
//!   y el rango validado es 1..=64 (documentado).
//! - `--slot-full-context` se RETIRÓ en 0.6.0 (`docs/changelog/0.6.0.md`:
//!   «`--slot-full-context` and the per-slot split are gone … Slots take their
//!   context from a shared KV pool»). El campo del perfil se conserva (el
//!   esquema persistido no cambia) pero ya NO se emite; si está activo se
//!   DECLARA con un aviso (el valor se ignora).
//! - `--vram-reserve-mib` por debajo del suelo YA NO se rechaza: la
//!   documentación 0.7.2 (`docs/running.md` §Memory floors) documenta que un
//!   valor por debajo del suelo (256 MiB en Windows y WSL2, 128 en Linux) se
//!   ELEVA al suelo al arrancar y el registro lo dice («`--vram-reserve-mib`
//!   below 256 is raised to 256 on Windows and WSL2 (128 on Linux), and the
//!   start log says so»). La validación lo declara como AVISO.
//! - `--peer-reserve-mib`: el suelo de 128 MiB sigue siendo error y ahora
//!   está documentado (`docs/configuration/gpus.md` §Two 16 GB cards:
//!   «`peer-reserve-mib` (default 600 MiB, at least 128)»).
//! - `--max-context`: el suelo de 1024 se conserva; la documentación 0.7.2 lo
//!   documenta como mínimo explícito para DeepSeek y ERNIE
//!   (`docs/models/index.md`: «1,024 to 1,048,576»); los demás modelos no
//!   documentan suelo (se mantiene el suelo conservador ya verificado).
//! - `--kv` con `--kv-resident`: la documentación 0.7.2 documenta la
//!   incompatibilidad de `k8v4` (`docs/configuration/index.md`: «`k8v4` does
//!   not run with `kv-resident`»); la de `q4_0` NO se documentó en 0.7.x ni
//!   se desmiente, así que se conserva el rechazo verificado en 0.5.7
//!   (declarado: sin evidencia nueva en contra).

use std::path::{Path, PathBuf};

use super::tuning::{self, Tuning};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};
use serde::{Deserialize, Serialize};

/// Selección de GPUs para `--gpu`.
///
/// - `Auto`: la app no pasa `--gpu` (comportamiento por defecto del motor).
/// - `All`: `--gpu all`.
/// - `Cards`: números como los reporta `nvidia-smi`, en orden (el primero es
///   la tarjeta principal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum GpuSelection {
    Auto,
    All,
    Cards { cards: Vec<u32> },
}

/// Modo multi-GPU para `--gpu-mode`. `tensor` omitido deliberadamente:
/// reservado y rechazado por todos los modelos en Basalt 0.5.7.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuMode {
    /// La tarjeta principal ejecuta todas las capas; las demás ayudan.
    Peer,
    /// Capas divididas entre tarjetas.
    Split,
}

/// Cuantización de la caché KV para `--kv` (valores confirmados en la ayuda
/// instalada de 0.5.7). Cada modelo acepta solo un subconjunto: eso lo valida
/// el motor al arrancar, no esta app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KvCache {
    Fp16,
    Int8,
    /// Hadamard. No compatible con `--kv-resident`.
    #[serde(rename = "q4_0")]
    Q4_0,
    /// K int8 + V Q4_0. No compatible con `--kv-resident`.
    #[serde(rename = "k8v4")]
    K8V4,
    Fp8,
    Nvfp4,
}

impl KvCache {
    /// Argumento literal para la línea de órdenes.
    fn flag_value(self) -> &'static str {
        match self {
            Self::Fp16 => "fp16",
            Self::Int8 => "int8",
            Self::Q4_0 => "q4_0",
            Self::K8V4 => "k8v4",
            Self::Fp8 => "fp8",
            Self::Nvfp4 => "nvfp4",
        }
    }

    /// `q4_0` y `k8v4` no son compatibles con `--kv-resident`. Evidencia:
    /// `k8v4` documentado en Basalt 0.7.2 (`docs/configuration/index.md`:
    /// «`k8v4` does not run with `kv-resident`»); `q4_0` verificado en 0.5.7 y
    /// NO desmentido por la documentación 0.7.x (se conserva el rechazo,
    /// declarado: sin evidencia nueva).
    fn incompatible_with_resident_kv(self) -> bool {
        matches!(self, Self::Q4_0 | Self::K8V4)
    }
}

/// Valor de `--expert-cache`: `auto` o una cifra exacta de blobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "mode", content = "value")]
pub enum ExpertCache {
    Auto,
    Count(u32),
}

/// Valor de `--ple-io` (T1.6B): lectura de la tabla n-gram del disco o fijada
/// en RAM. Documentado en `docs/configuration/index.md` §Expert cache and
/// memory: `direct` (defecto: las filas se leen del SSD en lecturas de 4 KiB,
/// la tabla no toma RAM propia) o `ram` (la tabla entera se fija en RAM al
/// inicio y sus filas se leen más rápido; «A rotational disk needs ram»).
/// Solo aplica a las familias que la documentación nombra (Qwen4-35B-A3B,
/// DeepSeek y Hy4-flash): el campo del perfil es OPCIONAL (`None` = sin
/// valor: los perfiles existentes no cambian y `build_args` no emite el flag).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PleIo {
    Direct,
    Ram,
}

impl PleIo {
    /// Argumento literal para la línea de órdenes.
    fn flag_value(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Ram => "ram",
        }
    }
}

/// Perfil de arranque de Basalt: campos tipados que mapean 1:1 con flags
/// verificados de `basalt.exe serve`. Los campos desconocidos se rechazan al
/// deserializar (`deny_unknown_fields`), para no tolerar parámetros inventados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EngineProfile {
    /// Identificador estable del perfil (lo asigna la app).
    #[serde(default)]
    pub id: String,
    /// Nombre legible elegido por el usuario.
    #[serde(default)]
    pub name: String,
    /// Ruta a `basalt.exe`.
    pub exe_path: PathBuf,
    /// Intérprete Python para `--python`. Si falta, se autodetecta junto a la
    /// instalación (`.venv\Scripts\python.exe` subiendo dos niveles del exe).
    #[serde(default)]
    pub python_path: Option<PathBuf>,
    /// Ruta al archivo `.basalt`.
    pub model_path: PathBuf,
    /// Puerto TCP de escucha (loopback solo: el host lo fija la app).
    pub port: u16,
    /// Tokens de contexto (`--max-context`).
    pub max_context: u32,
    /// Selección de GPUs (`--gpu`).
    pub gpu: GpuSelection,
    /// Modo multi-GPU (`--gpu-mode`); obligatorio con 2+ tarjetas.
    #[serde(default)]
    pub gpu_mode: Option<GpuMode>,
    /// Reparto por tarjeta (`--gpu-share`), en el orden de `--gpu`.
    #[serde(default)]
    pub gpu_share: Vec<u32>,
    /// MiB que la tarjeta peer deja libres (`--peer-reserve-mib`).
    pub peer_reserve_mib: u32,
    /// Cuantización KV (`--kv`).
    pub kv: KvCache,
    /// Celdas de KV en VRAM (`--kv-resident`): 0 o ≥ 20480.
    pub kv_resident: u32,
    /// Blobs de expertos en VRAM (`--expert-cache`).
    pub expert_cache: ExpertCache,
    /// MiB libres en la GPU principal (`--vram-reserve-mib`); mínimo 256 en
    /// Windows, rechazado por debajo.
    pub vram_reserve_mib: u32,
    /// MiB de RAM libres para el sistema (`--ram-reserve-mib`); 0 apaga el guard.
    pub ram_reserve_mib: u32,
    /// Expertos residentes (`--resident-experts`).
    pub resident_experts: bool,
    /// Solicitudes simultáneas. Campo con nombre histórico (`parallel`): el
    /// esquema persistido no cambia. Desde Basalt 0.7.0 el flag del motor es
    /// `--max-running` (1..64; `--parallel` se retiró): [`build_args`] emite
    /// `--max-running` y [`validate`] valida 1..=64 (documentado en
    /// `docs/changelog/0.7.0.md` y `docs/configuration/index.md` §Slots).
    pub parallel: u8,
    /// Cada slot recibe el contexto completo (`--slot-full-context`). Campo
    /// HISTÓRICO: el flag se retiró del motor en 0.6.0 (los slots toman su
    /// contexto del pool KV compartido). Se conserva en el esquema persistido
    /// (los perfiles guardados no cambian) pero NO se emite; si está activo,
    /// [`validate`] lo declara con un aviso.
    pub slot_full_context: bool,
    /// Lectura de la tabla n-gram del disco o fijada en RAM (`--ple-io`,
    /// T1.6B). OPCIONAL: `None` = sin valor (el motor usa su defecto
    /// documentado `direct` y [`build_args`] NO emite el flag —así los
    /// perfiles existentes, que no tienen este campo, conservan EXACTAMENTE
    /// sus argumentos—). Solo lo fija la propuesta guiada cuando la
    /// documentación lo exige (disco mecánico → `ram`) o la familia lo
    /// documenta. `skip_serializing_if`: un perfil sin valor se serializa
    /// igual que en T1.6 (sin la clave), sin migración.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ple_io: Option<PleIo>,
    /// Ajustes finos ([`super::tuning`]). Vacío = no se guarda ni se emite
    /// nada: los perfiles existentes conservan exactamente sus argumentos.
    #[serde(default, skip_serializing_if = "Tuning::is_empty")]
    pub tuning: Tuning,
}

/// Gravedad de un hallazgo de validación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// Impide arrancar: el motor rechazaría la configuración o la app no puede
    /// construirla de forma segura.
    Error,
    /// No impide arrancar, pero el usuario debe saberlo (no verificable sin
    /// cargar el modelo, o comportamiento por defecto del motor).
    Warning,
}

/// Un hallazgo concreto sobre un campo del perfil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationIssue {
    /// Campo implicado (en camelCase, como el perfil).
    pub field: String,
    /// Código estable para la interfaz (p. ej. `portTooLow`).
    pub code: String,
    /// Mensaje del hallazgo (código y datos; lo redacta el front).
    pub message: UiText,
    pub severity: Severity,
}

/// Resultado de validar un perfil. Nunca fabrica «todo correcto»: los límites
/// que no pueden comprobarse localmente aparecen como avisos, no como errores.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    /// true solo si no hay ningún hallazgo de severidad `Error`.
    pub ok: bool,
    pub issues: Vec<ValidationIssue>,
}

impl ValidationReport {
    fn push_error(&mut self, field: &str, code: &str, message: UiText) {
        self.ok = false;
        self.issues.push(ValidationIssue {
            field: field.to_string(),
            code: code.to_string(),
            message,
            severity: Severity::Error,
        });
    }

    fn push_warning(&mut self, field: &str, code: &str, message: UiText) {
        self.issues.push(ValidationIssue {
            field: field.to_string(),
            code: code.to_string(),
            message,
            severity: Severity::Warning,
        });
    }
}

/// Suelo elegido por la app para `--peer-reserve-mib`: documentado por Basalt
/// 0.7.2 (`docs/configuration/gpus.md` §Two 16 GB cards: «at least 128»).
const PEER_RESERVE_FLOOR_MIB: u32 = 128;
/// Suelo de `--vram-reserve-mib` en Windows y WSL2. Desde Basalt 0.7.x un
/// valor por debajo del suelo NO se rechaza: el motor lo eleva al suelo al
/// arrancar y lo dice en el registro (`docs/running.md` §Memory floors), así
/// que la validación lo declara como aviso, no como error.
const VRAM_RESERVE_FLOOR_MIB: u32 = 256;
/// Mínimo de celdas para `--kv-resident` distinto de 0 (Flash-Next y
/// Qwen4-35B-A3B, documentado en `docs/configuration/index.md` §Context and KV
/// cache: «min 20,480»).
const KV_RESIDENT_FLOOR_CELLS: u32 = 20_480;
/// Máximo de solicitudes simultáneas: `--max-running` admite hasta 64
/// (`docs/configuration/index.md` §Slots y `docs/changelog/0.7.0.md`: «up to
/// 64»). Cada modelo puede rechazar por encima de su propio límite al arrancar
/// (lo valida el motor, no esta app).
const MAX_RUNNING_CAP: u8 = 64;

/// Valida la coherencia del perfil contra los límites del motor, revisados en
/// T1.6 contra la documentación empaquetada de Basalt 0.7.2 (ver el cabecero
/// del módulo). No comprueba existencia de rutas ni puertos libres: eso
/// corresponde al preflight del gestor de procesos, junto al sistema real.
pub fn validate(profile: &EngineProfile) -> ValidationReport {
    let mut report = ValidationReport {
        ok: true,
        issues: Vec::new(),
    };

    if profile.name.trim().is_empty() {
        report.push_error("name", "nameEmpty", UiText::new("profile.issue.nameEmpty"));
    }
    if profile.id.trim().is_empty() {
        report.push_error("id", "idEmpty", UiText::new("profile.issue.idEmpty"));
    }
    if profile.exe_path.file_name().is_none() {
        report.push_error(
            "exePath",
            "exePathInvalid",
            UiText::new("profile.issue.exePathInvalid"),
        );
    }
    match profile.model_path.file_name().and_then(|n| n.to_str()) {
        None => report.push_error(
            "modelPath",
            "modelPathInvalid",
            UiText::new("profile.issue.modelPathInvalid"),
        ),
        Some(name) if !name.to_ascii_lowercase().ends_with(".basalt") => report.push_warning(
            "modelPath",
            "modelPathExtension",
            UiText::new("profile.issue.modelExtension"),
        ),
        Some(_) => {}
    }
    if let Some(python) = &profile.python_path
        && python.file_name().is_none()
    {
        report.push_error(
            "pythonPath",
            "pythonPathInvalid",
            UiText::new("profile.issue.pythonPathInvalid"),
        );
    }

    if profile.port < 1024 {
        report.push_error(
            "port",
            "portTooLow",
            UiText::new("profile.issue.portTooLow").int("port", profile.port),
        );
    }

    if profile.max_context < 1024 {
        // Suelo conservador ya verificado en 0.5.7; la documentación 0.7.2 lo
        // documenta como mínimo explícito para DeepSeek y ERNIE
        // (`docs/models/index.md`: «1,024 to 1,048,576»); los demás modelos
        // no documentan suelo (declarado: se mantiene el suelo conservador).
        report.push_error(
            "maxContext",
            "maxContextTooLow",
            UiText::new("profile.issue.contextTooLow").int("tokens", profile.max_context),
        );
    } else if profile.max_context < 8192 {
        report.push_warning(
            "maxContext",
            "maxContextBelowDefault",
            UiText::new("profile.issue.contextBelowDefault").int("tokens", profile.max_context),
        );
    }

    validate_gpu(profile, &mut report);

    if profile.kv_resident != 0 && profile.kv_resident < KV_RESIDENT_FLOOR_CELLS {
        report.push_error(
            "kvResident",
            "kvResidentTooLow",
            UiText::new("profile.issue.residentKvTooLow")
                .int("minimum", KV_RESIDENT_FLOOR_CELLS)
                .int("value", profile.kv_resident),
        );
    }
    if profile.kv.incompatible_with_resident_kv() && profile.kv_resident != 0 {
        report.push_error(
            "kv",
            "kvResidentIncompatible",
            UiText::new("profile.issue.residentKvIncompatible")
                .text("kv", profile.kv.flag_value().to_string()),
        );
    }

    if profile.vram_reserve_mib < VRAM_RESERVE_FLOOR_MIB {
        // Basalt 0.7.x NO rechaza este valor: lo eleva al suelo al arrancar y
        // lo dice en el registro (`docs/running.md` §Memory floors y
        // `docs/configuration/index.md` §Expert cache and memory). Se declara
        // como aviso, no como error.
        report.push_warning(
            "vramReserveMib",
            "vramReserveBelowFloor",
            UiText::new("profile.issue.vramReserveBelowFloor")
                .int("value", profile.vram_reserve_mib)
                .int("floor", VRAM_RESERVE_FLOOR_MIB),
        );
    }

    if profile.parallel == 0 || profile.parallel > MAX_RUNNING_CAP {
        report.push_error(
            "parallel",
            "parallelOutOfRange",
            UiText::new("profile.issue.parallelOutOfRange")
                .int("maximum", MAX_RUNNING_CAP)
                .int("value", profile.parallel),
        );
    }

    if profile.slot_full_context {
        // El flag `--slot-full-context` se retiró del motor en 0.6.0
        // (`docs/changelog/0.6.0.md`): los slots toman su contexto del pool KV
        // compartido. El campo del perfil se conserva (esquema persistido) pero
        // no se emite: se declara que el valor se ignora.
        report.push_warning(
            "slotFullContext",
            "slotFullContextRemoved",
            UiText::new("profile.issue.slotFullContextRemoved"),
        );
    }

    if profile.resident_experts {
        report.push_warning(
            "residentExperts",
            "residentExpertsModelDependent",
            UiText::new("profile.issue.residentExpertsModel"),
        );
    }

    for issue in tuning::validate_basalt(&profile.model_path, &profile.tuning) {
        report.ok = false;
        report.issues.push(issue);
    }

    report
}

/// Comprueba la coherencia entre `--gpu`, `--gpu-mode` y `--gpu-share`.
fn validate_gpu(profile: &EngineProfile, report: &mut ValidationReport) {
    match &profile.gpu {
        GpuSelection::Auto => {
            if profile.gpu_mode.is_some() {
                report.push_error(
                    "gpuMode",
                    "gpuModeWithoutGpu",
                    UiText::new("profile.issue.gpuModeWithoutGpu"),
                );
            }
            if !profile.gpu_share.is_empty() {
                report.push_error(
                    "gpuShare",
                    "gpuShareWithoutGpu",
                    UiText::new("profile.issue.gpuShareWithoutGpu"),
                );
            }
        }
        GpuSelection::All => {
            if profile.gpu_mode.is_none() {
                report.push_error(
                    "gpuMode",
                    "gpuModeRequired",
                    UiText::new("profile.issue.gpuModeRequiredAll"),
                );
            }
            if !profile.gpu_share.is_empty() {
                report.push_error(
                    "gpuShare",
                    "gpuShareCountUnknown",
                    UiText::new("profile.issue.gpuShareCountUnknown"),
                );
            }
        }
        GpuSelection::Cards { cards } => {
            if cards.is_empty() {
                report.push_error(
                    "gpu",
                    "gpuCardsEmpty",
                    UiText::new("profile.issue.gpuCardsEmpty"),
                );
            }
            let mut sorted = cards.clone();
            sorted.sort_unstable();
            if sorted.windows(2).any(|w| w[0] == w[1]) {
                report.push_error(
                    "gpu",
                    "gpuCardsDuplicated",
                    UiText::new("profile.issue.gpuCardsDuplicated"),
                );
            }
            // Errores confirmados del motor 0.5.7: lista con un solo número
            // «con modo», y lista de 2+ sin modo.
            if cards.len() == 1 && profile.gpu_mode.is_some() {
                report.push_error(
                    "gpuMode",
                    "gpuModeWithOneCard",
                    UiText::new("profile.issue.gpuModeWithOneCard"),
                );
            }
            if cards.len() > 1 && profile.gpu_mode.is_none() {
                report.push_error(
                    "gpuMode",
                    "gpuModeRequired",
                    UiText::new("profile.issue.gpuModeRequired"),
                );
            }
            if !profile.gpu_share.is_empty() {
                if profile.gpu_mode.is_none() {
                    report.push_error(
                        "gpuShare",
                        "gpuShareWithoutMode",
                        UiText::new("profile.issue.gpuShareWithoutMode"),
                    );
                }
                if profile.gpu_share.len() != cards.len() {
                    report.push_error(
                        "gpuShare",
                        "gpuShareCountMismatch",
                        UiText::new("profile.issue.gpuShareCountMismatch")
                            .int("values", profile.gpu_share.len())
                            .int("cards", cards.len()),
                    );
                }
                if profile.gpu_share.contains(&0) {
                    report.push_error(
                        "gpuShare",
                        "gpuShareZero",
                        UiText::new("profile.issue.gpuShareZero"),
                    );
                }
            }
        }
    }

    if profile.peer_reserve_mib < PEER_RESERVE_FLOOR_MIB {
        report.push_error(
            "peerReserveMib",
            "peerReserveTooLow",
            UiText::new("profile.issue.peerReserveTooLow")
                .int("minimum", PEER_RESERVE_FLOOR_MIB)
                .int("value", profile.peer_reserve_mib),
        );
    }
}

/// Autodetección del intérprete Python junto a la instalación de Basalt.
///
/// Se derivan dos candidatos **relativos al exe** (nunca se recorre el disco
/// ni se inventan ubicaciones absolutas), en orden de preferencia:
/// 1. `<exe>\..\.venv\Scripts\python.exe` — diseño verificado en
///    BASALT_CAPABILITIES.md: el ejecutable vive en `bin/` y la venv está en
///    la raíz de la instalación.
/// 2. `<exe>\.venv\Scripts\python.exe` — instalación alternativa: el
///    ejecutable está directamente en la raíz junto a su venv.
///
/// Se comprueba en disco cuál existe (solo `metadata`, sin ejecutar nada) y
/// se devuelve el primero que exista. Si ninguno existe, se devuelve el
/// candidato documentado (el 1) para que el preflight reporte su ausencia con
/// mensaje propio; así `build_args` nunca fabrica una ruta arbitraria cuando
/// sí hay una venv real. Devuelve `None` solo si la ruta del exe no tiene
/// suficientes niveles para derivar (p. ej. `basalt.exe` sin carpeta).
pub fn detect_python(exe_path: &Path) -> Option<PathBuf> {
    let candidates = python_candidates(exe_path);
    let documented = candidates.first().cloned()?;
    Some(
        candidates
            .into_iter()
            .find(|candidate| std::fs::metadata(candidate).is_ok_and(|m| m.is_file()))
            .unwrap_or(documented),
    )
}

/// Directorios `.venv` candidatos de una instalación (T1.4C: función
/// compartida entre la autodetección de los perfiles y la comprobación de
/// dependencias), en orden de preferencia:
/// 1. `<exe>\..\.venv` — diseño documentado: el ejecutable vive en `bin/` y
///    la venv en la raíz de la instalación.
/// 2. `<exe>\.venv` — instalación alternativa: el ejecutable está en la raíz.
///
/// Vacío si la ruta del exe no tiene suficientes niveles (no se deriva nada).
pub fn venv_dirs(exe_path: &Path) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    // Requisito histórico del diseño documentado: dos niveles por encima del
    // exe (raíz de instalación). Sin eso no se puede derivar nada.
    let Some(install_root) = exe_path.parent().and_then(Path::parent) else {
        return candidates;
    };
    candidates.push(install_root.join(".venv"));
    if let Some(exe_dir) = exe_path.parent() {
        let sibling = exe_dir.join(".venv");
        if candidates.last() != Some(&sibling) {
            candidates.push(sibling);
        }
    }
    candidates
}

/// Ruta relativa del intérprete dentro de una venv, según plataforma
/// (Windows: `Scripts\python.exe`; Unix: `bin/python`). Compartida con la
/// comprobación de dependencias (T1.4C).
pub(crate) fn venv_python_rel() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from("Scripts").join("python.exe")
    }
    #[cfg(unix)]
    {
        PathBuf::from("bin").join("python")
    }
}

/// Deriva los candidatos de venv descritos en [`detect_python`], en orden de
/// preferencia, sin tocar el sistema de archivos. Vacío si no hay suficientes
/// niveles de carpeta (la interfaz debe entonces pedir la ruta a mano).
pub fn python_candidates(exe_path: &Path) -> Vec<PathBuf> {
    let python_rel = venv_python_rel();
    venv_dirs(exe_path)
        .into_iter()
        .map(|venv| venv.join(&python_rel))
        .collect()
}

/// Error al construir los argumentos de arranque: el perfil no es válido o
/// falta un dato imprescindible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildArgsError {
    pub issues: Vec<ValidationIssue>,
}

impl BuildArgsError {
    /// Texto del primer hallazgo (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        self.issues.first().map_or_else(
            || UiText::new("profile.error.invalidProfile"),
            |i| i.message.clone(),
        )
    }
}

impl std::fmt::Display for BuildArgsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for BuildArgsError {}

/// Construye los argumentos para `basalt.exe` (sin incluir el propio exe).
///
/// Formato verificado: `serve MODEL --python PY --host 127.0.0.1 --port N …`.
/// El host se fija siempre en loopback: la app nunca expone la red.
pub fn build_args(profile: &EngineProfile) -> Result<Vec<String>, BuildArgsError> {
    let report = validate(profile);
    let mut errors = report
        .issues
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect::<Vec<_>>();

    let python = match &profile.python_path {
        Some(p) => Some(p.clone()),
        None => match detect_python(&profile.exe_path) {
            Some(p) => Some(p),
            None => None,
        },
    };
    let python = match python {
        Some(p) => p,
        None => {
            errors.push(ValidationIssue {
                field: "pythonPath".into(),
                code: "pythonNotDetected".into(),
                message: UiText::new("profile.issue.pythonNotDetected"),
                severity: Severity::Error,
            });
            return Err(BuildArgsError { issues: errors });
        }
    };

    if !errors.is_empty() {
        return Err(BuildArgsError { issues: errors });
    }

    let mut args = vec![
        "serve".to_string(),
        profile.model_path.to_string_lossy().into_owned(),
        "--python".to_string(),
        python.to_string_lossy().into_owned(),
        "--host".to_string(),
        "127.0.0.1".to_string(),
        "--port".to_string(),
        profile.port.to_string(),
        "--max-context".to_string(),
        profile.max_context.to_string(),
    ];

    if let Some(gpu) = gpu_flag_value(&profile.gpu) {
        args.extend(["--gpu".to_string(), gpu]);
        if let Some(mode) = profile.gpu_mode {
            let mode_value = match mode {
                GpuMode::Peer => "peer",
                GpuMode::Split => "split",
            };
            args.extend(["--gpu-mode".to_string(), mode_value.to_string()]);
            if !profile.gpu_share.is_empty() {
                let share = profile
                    .gpu_share
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                args.extend(["--gpu-share".to_string(), share]);
            }
            args.extend([
                "--peer-reserve-mib".to_string(),
                profile.peer_reserve_mib.to_string(),
            ]);
        }
    }

    args.extend([
        "--kv".to_string(),
        profile.kv.flag_value().to_string(),
        "--expert-cache".to_string(),
        match profile.expert_cache {
            ExpertCache::Auto => "auto".to_string(),
            ExpertCache::Count(n) => n.to_string(),
        },
        "--vram-reserve-mib".to_string(),
        profile.vram_reserve_mib.to_string(),
        "--ram-reserve-mib".to_string(),
        profile.ram_reserve_mib.to_string(),
    ]);

    if profile.kv_resident != 0 {
        args.extend(["--kv-resident".to_string(), profile.kv_resident.to_string()]);
    }
    // Dónde viven los expertos lo dice el ajuste nuevo si se ha elegido.
    if profile.resident_experts && !profile.tuning.contains_key(tuning::EXPERT_STORE) {
        args.push("--resident-experts".to_string());
    }
    // `--ple-io` solo se emite cuando el perfil tiene un valor explícito
    // (T1.6B): un perfil antiguo (sin el campo) conserva EXACTAMENTE sus
    // argumentos (el motor usa su defecto documentado `direct`).
    if let Some(ple_io) = profile.ple_io {
        args.extend(["--ple-io".to_string(), ple_io.flag_value().to_string()]);
    }
    if profile.parallel > 1 {
        // Desde Basalt 0.7.0 el flag es `--max-running` (`--parallel` se
        // retiró: `docs/changelog/0.7.0.md`). Con 1 no se emite nada:
        // «`--max-running 1` is the same as leaving it out»
        // (`docs/running.md` §Concurrent requests).
        args.extend(["--max-running".to_string(), profile.parallel.to_string()]);
    }
    args.extend(tuning::basalt_args(&profile.model_path, &profile.tuning));
    // `--slot-full-context` NO se emite: el flag se retiró del motor en 0.6.0
    // (`docs/changelog/0.6.0.md`). El campo del perfil es histórico y [`validate`]
    // lo declara; emitir un flag retirado rompería el arranque del motor.

    Ok(args)
}

/// Valor literal de `--gpu`, o `None` para no pasar el flag (`Auto`).
fn gpu_flag_value(gpu: &GpuSelection) -> Option<String> {
    match gpu {
        GpuSelection::Auto => None,
        GpuSelection::All => Some("all".to_string()),
        GpuSelection::Cards { cards } => Some(
            cards
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(","),
        ),
    }
}

/// Une argumentos en una sola línea de órdenes para `CreateProcessW`, siguiendo
/// las reglas de análisis de `CommandLineToArgvW`:
/// - un argumento se entrecomilla si contiene espacio, tabulación, comillas o
///   está vacío;
/// - cada comilla interior se precede de una secuencia `\ "` (las contrabarras
///   que preceden a una comilla se doblan);
/// - las contrabarras no adyacentes a comillas se pasan literales.
pub fn join_command_line(program: &Path, args: &[String]) -> String {
    let mut line = quote_arg(&program.to_string_lossy());
    for arg in args {
        line.push(' ');
        line.push_str(&quote_arg(arg));
    }
    line
}

/// Entrecomilla un solo argumento según `CommandLineToArgvW`.
fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(c);
            }
        }
    }
    // Contrabarras finales: si el argumento queda entrecomillado, una cola de
    // `\` + cierre `"` las convertiría en escapes, así que se doblan.
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("profile.error.invalidProfile", &[]),
    UiCode::new("profile.issue.nameEmpty", &[]),
    UiCode::new("profile.issue.idEmpty", &[]),
    UiCode::new("profile.issue.exePathInvalid", &[]),
    UiCode::new("profile.issue.modelPathInvalid", &[]),
    UiCode::new("profile.issue.modelExtension", &[]),
    UiCode::new("profile.issue.pythonPathInvalid", &[]),
    UiCode::new("profile.issue.portTooLow", &[("port", ParamKind::Int)]),
    UiCode::new("profile.issue.contextTooLow", &[("tokens", ParamKind::Int)]),
    UiCode::new(
        "profile.issue.contextBelowDefault",
        &[("tokens", ParamKind::Int)],
    ),
    UiCode::new(
        "profile.issue.residentKvTooLow",
        &[("minimum", ParamKind::Int), ("value", ParamKind::Int)],
    ),
    UiCode::new(
        "profile.issue.residentKvIncompatible",
        &[("kv", ParamKind::Text)],
    ),
    UiCode::new(
        "profile.issue.vramReserveBelowFloor",
        &[("value", ParamKind::Int), ("floor", ParamKind::Int)],
    ),
    UiCode::new(
        "profile.issue.parallelOutOfRange",
        &[("maximum", ParamKind::Int), ("value", ParamKind::Int)],
    ),
    UiCode::new("profile.issue.slotFullContextRemoved", &[]),
    UiCode::new("profile.issue.residentExpertsModel", &[]),
    UiCode::new("profile.issue.gpuModeWithoutGpu", &[]),
    UiCode::new("profile.issue.gpuShareWithoutGpu", &[]),
    UiCode::new("profile.issue.gpuModeRequiredAll", &[]),
    UiCode::new("profile.issue.gpuShareCountUnknown", &[]),
    UiCode::new("profile.issue.gpuCardsEmpty", &[]),
    UiCode::new("profile.issue.gpuCardsDuplicated", &[]),
    UiCode::new("profile.issue.gpuModeWithOneCard", &[]),
    UiCode::new("profile.issue.gpuModeRequired", &[]),
    UiCode::new("profile.issue.gpuShareWithoutMode", &[]),
    UiCode::new(
        "profile.issue.gpuShareCountMismatch",
        &[("values", ParamKind::Int), ("cards", ParamKind::Int)],
    ),
    UiCode::new("profile.issue.gpuShareZero", &[]),
    UiCode::new(
        "profile.issue.peerReserveTooLow",
        &[("minimum", ParamKind::Int), ("value", ParamKind::Int)],
    ),
    UiCode::new("profile.issue.pythonNotDetected", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> EngineProfile {
        EngineProfile {
            id: "perf-1".into(),
            name: "Qwen split".into(),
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

    fn codes(report: &ValidationReport) -> Vec<String> {
        report.issues.iter().map(|i| i.code.clone()).collect()
    }

    #[test]
    fn perfil_valido_pasa_validacion() {
        let report = validate(&profile());
        assert!(report.ok, "errores inesperados: {:?}", codes(&report));
    }

    #[test]
    fn construye_argumentos_separados_completos() {
        let args = build_args(&profile()).expect("perfil válido");
        let line = join_command_line(Path::new("C:\\Basalt\\bin\\basalt.exe"), &args);
        assert_eq!(
            line,
            "C:\\Basalt\\bin\\basalt.exe serve D:\\modelos\\qwen.basalt \
             --python C:\\Basalt\\.venv\\Scripts\\python.exe --host 127.0.0.1 --port 8123 \
             --max-context 131072 --gpu 0,1 --gpu-mode split --peer-reserve-mib 600 \
             --kv int8 --expert-cache auto --vram-reserve-mib 700 --ram-reserve-mib 8192 \
             --kv-resident 32768 --resident-experts"
        );
    }

    /// T1.6B: `--ple-io` SOLO se emite cuando el perfil tiene un valor
    /// explícito. Un perfil sin valor (`None`, como los EXISTENTES) no emite
    /// el flag: sus argumentos son byte a byte los de siempre (la prueba
    /// anterior lo fija) y la línea de órdenes no cambia.
    #[test]
    fn ple_io_solo_se_emite_con_valor_explicito() {
        let mut p = profile();
        assert!(
            !build_args(&p)
                .expect("perfil válido")
                .contains(&"--ple-io".to_string()),
            "sin valor explícito no se emite el flag"
        );
        p.ple_io = Some(PleIo::Ram);
        let args = build_args(&p).expect("perfil válido");
        let pos = args
            .iter()
            .position(|arg| arg == "--ple-io")
            .expect("--ple-io emitido");
        assert_eq!(args[pos + 1], "ram");
        p.ple_io = Some(PleIo::Direct);
        let args = build_args(&p).expect("perfil válido");
        let pos = args
            .iter()
            .position(|arg| arg == "--ple-io")
            .expect("--ple-io emitido");
        assert_eq!(args[pos + 1], "direct");
    }

    #[test]
    fn auto_no_pasa_flags_de_gpu() {
        let mut p = profile();
        p.gpu = GpuSelection::Auto;
        p.gpu_mode = None;
        assert!(validate(&p).ok, "{:?}", codes(&validate(&p)));
        let args = build_args(&p).expect("auto válido");
        let joined = args.join(" ");
        assert!(
            !joined.contains("--gpu"),
            "Auto no debe emitir --gpu: {joined}"
        );
        assert!(!joined.contains("--peer-reserve-mib"));
        assert!(!joined.contains("--gpu-mode"));
    }

    #[test]
    fn all_exige_modo_y_rechaza_reparto() {
        let mut p = profile();
        p.gpu = GpuSelection::All;
        p.gpu_mode = None;
        p.gpu_share = vec![1, 1];
        let codes = codes(&validate(&p));
        assert!(codes.contains(&"gpuModeRequired".to_string()));
        assert!(codes.contains(&"gpuShareCountUnknown".to_string()));
        p.gpu_mode = Some(GpuMode::Peer);
        p.gpu_share = vec![];
        assert!(validate(&p).ok);
        assert_eq!(
            build_args(&p).unwrap()[args_positional_after_serve(&build_args(&p).unwrap(), "--gpu")],
            "all"
        );
    }

    /// Índice del valor que sigue a `flag` dentro de `args`.
    fn args_positional_after_serve(args: &[String], flag: &str) -> usize {
        args.iter().position(|a| a == flag).unwrap() + 1
    }

    #[test]
    fn dos_tarjetas_sin_modo_se_rechazan() {
        let mut p = profile();
        p.gpu_mode = None;
        let codes = codes(&validate(&p));
        assert!(codes.contains(&"gpuModeRequired".to_string()));
    }

    #[test]
    fn una_tarjeta_con_modo_se_rechaza() {
        // Comportamiento confirmado del motor 0.5.7: error con una sola tarjeta.
        let mut p = profile();
        p.gpu = GpuSelection::Cards { cards: vec![0] };
        p.peer_reserve_mib = 600;
        let codes = codes(&validate(&p));
        assert!(codes.contains(&"gpuModeWithOneCard".to_string()));
    }

    #[test]
    fn una_tarjeta_sin_modo_es_valida() {
        let mut p = profile();
        p.gpu = GpuSelection::Cards { cards: vec![1] };
        p.gpu_mode = None;
        assert!(validate(&p).ok, "{:?}", codes(&validate(&p)));
        let args = build_args(&p).unwrap();
        assert_eq!(args[args_positional_after_serve(&args, "--gpu")], "1");
    }

    #[test]
    fn reparto_con_contaje_erroneo_se_rechaza() {
        let mut p = profile();
        p.gpu_share = vec![3];
        let codes = codes(&validate(&p));
        assert!(codes.contains(&"gpuShareCountMismatch".to_string()));
    }

    #[test]
    fn reparto_valido_se_pasa_unido() {
        let mut p = profile();
        p.gpu_share = vec![3, 1];
        assert!(validate(&p).ok, "{:?}", codes(&validate(&p)));
        let args = build_args(&p).unwrap();
        assert_eq!(
            args[args_positional_after_serve(&args, "--gpu-share")],
            "3,1"
        );
    }

    #[test]
    fn tarjetas_duplicadas_se_rechazan() {
        let mut p = profile();
        p.gpu = GpuSelection::Cards { cards: vec![0, 0] };
        let codes = codes(&validate(&p));
        assert!(codes.contains(&"gpuCardsDuplicated".to_string()));
    }

    #[test]
    fn kv_resident_debajo_del_suelo_se_rechaza() {
        let mut p = profile();
        p.kv_resident = 1;
        let codes = codes(&validate(&p));
        assert!(codes.contains(&"kvResidentTooLow".to_string()));
    }

    #[test]
    fn kv_resident_cero_es_valido() {
        let mut p = profile();
        p.kv_resident = 0;
        assert!(validate(&p).ok, "{:?}", codes(&validate(&p)));
        let args = build_args(&p).unwrap();
        assert!(
            !args.iter().any(|a| a == "--kv-resident"),
            "0 no debe emitir --kv-resident"
        );
    }

    #[test]
    fn cuantizaciones_incompatibles_con_kv_resident_se_rechazan() {
        for kv in [KvCache::Q4_0, KvCache::K8V4] {
            let mut p = profile();
            p.kv = kv;
            let codes = codes(&validate(&p));
            assert!(
                codes.contains(&"kvResidentIncompatible".to_string()),
                "{kv:?} + kv_resident debería rechazarse"
            );
            p.kv_resident = 0;
            assert!(
                validate(&p).ok,
                "{kv:?} con kv_resident 0 debería ser válido"
            );
        }
    }

    #[test]
    fn reserva_vram_bajo_el_suelo_es_aviso_no_error() {
        // Basalt 0.7.x eleva al suelo un valor por debajo del mínimo en vez de
        // rechazarlo (`docs/running.md` §Memory floors): la validación lo
        // declara como aviso y el perfil sigue siendo válido.
        let mut p = profile();
        p.vram_reserve_mib = 128;
        let report = validate(&p);
        assert!(report.ok, "el aviso no debe impedir el guardado");
        let issue = report
            .issues
            .iter()
            .find(|i| i.code == "vramReserveBelowFloor")
            .expect("debe declararse el aviso del suelo");
        assert_eq!(issue.severity, Severity::Warning);
        assert!(!codes(&report).contains(&"vramReserveTooLow".to_string()));
        p.vram_reserve_mib = 256;
        assert!(validate(&p).ok, "256 es el suelo en Windows");
        assert!(
            !codes(&validate(&p)).contains(&"vramReserveBelowFloor".to_string()),
            "en el suelo no hay aviso"
        );
    }

    #[test]
    fn peer_reserve_bajo_suelo_de_app_se_rechaza() {
        let mut p = profile();
        p.peer_reserve_mib = 100;
        let codes = codes(&validate(&p));
        assert!(codes.contains(&"peerReserveTooLow".to_string()));
    }

    #[test]
    fn parallel_fuera_de_rango_se_rechaza() {
        // Rango documentado de `--max-running` en Basalt 0.7.x: 1..=64
        // (`docs/configuration/index.md` §Slots; `--parallel` se retiró en
        // 0.7.0). Cada modelo puede rechazar por encima de su propio límite al
        // arrancar (lo valida el motor, no esta app).
        for parallel in [0u8, 65] {
            let mut p = profile();
            p.parallel = parallel;
            let codes = codes(&validate(&p));
            assert!(codes.contains(&"parallelOutOfRange".to_string()));
        }
        let mut p = profile();
        p.parallel = 64;
        assert!(validate(&p).ok, "64 es el máximo documentado");
    }

    #[test]
    fn parallel_mayor_que_uno_emite_max_running() {
        // Desde 0.7.0 el flag es `--max-running` (`--parallel` se retiró).
        let mut p = profile();
        p.parallel = 4;
        let args = build_args(&p).expect("válido");
        assert_eq!(
            args[args_positional_after_serve(&args, "--max-running")],
            "4"
        );
        assert!(
            !args.iter().any(|a| a == "--parallel"),
            "no se debe emitir el flag retirado --parallel"
        );
        // Con 1 no se emite el flag: «--max-running 1 is the same as leaving
        // it out» (`docs/running.md` §Concurrent requests).
        let mut p = profile();
        p.parallel = 1;
        let args = build_args(&p).expect("válido");
        assert!(
            !args.iter().any(|a| a == "--max-running"),
            "1 no debe emitir --max-running"
        );
    }

    #[test]
    fn slot_full_context_se_declara_y_no_se_emite() {
        // El flag `--slot-full-context` se retiró en 0.6.0: el campo es
        // histórico, se declara con aviso y NUNCA se emite a la línea de
        // comandos (emitirlo rompería el arranque del motor).
        let mut p = profile();
        p.slot_full_context = true;
        let report = validate(&p);
        assert!(report.ok, "el aviso no debe impedir el guardado");
        let issue = report
            .issues
            .iter()
            .find(|i| i.code == "slotFullContextRemoved")
            .expect("debe declararse el aviso de retiro");
        assert_eq!(issue.severity, Severity::Warning);
        let args = build_args(&p).expect("válido");
        assert!(
            !args.iter().any(|a| a == "--slot-full-context"),
            "no se debe emitir el flag retirado: {args:?}"
        );
    }

    #[test]
    fn expert_cache_acepta_auto_y_cifra() {
        for cache in [ExpertCache::Auto, ExpertCache::Count(8192)] {
            let mut p = profile();
            p.expert_cache = cache;
            assert!(validate(&p).ok, "{cache:?} debería ser válido");
            let args = build_args(&p).unwrap();
            let value = &args[args_positional_after_serve(&args, "--expert-cache")];
            assert_eq!(
                value,
                if cache == ExpertCache::Auto {
                    "auto"
                } else {
                    "8192"
                }
            );
        }
    }

    #[test]
    fn python_se_autodetecta_junto_al_exe() {
        let mut p = profile();
        p.python_path = None;
        let args = build_args(&p).expect("autodetección válida");
        let detected = args_positional_after_serve(&args, "--python");
        assert_eq!(args[detected], "C:\\Basalt\\.venv\\Scripts\\python.exe");
    }

    #[test]
    fn serializacion_rechaza_campos_desconocidos() {
        let mut json = serde_json::to_value(&profile()).unwrap();
        json.as_object_mut()
            .unwrap()
            .insert("modoInventado".into(), serde_json::json!(1));
        let err = serde_json::from_value::<EngineProfile>(json).unwrap_err();
        assert!(err.to_string().contains("modoInventado"), "{err}");
    }

    #[test]
    fn valores_de_enum_desconocidos_se_rechazan() {
        // gpu-mode tensor no existe en el perfil (rechazado por todos los
        // modelos en 0.5.7): el JSON que lo intente debe fallar al deserializar.
        let mut json = serde_json::to_value(&profile()).unwrap();
        json.as_object_mut()
            .unwrap()
            .insert("gpuMode".into(), serde_json::json!("tensor"));
        assert!(serde_json::from_value::<EngineProfile>(json).is_err());
        // y una cuantización inventada tampoco pasa
        let mut json = serde_json::to_value(&profile()).unwrap();
        json.as_object_mut()
            .unwrap()
            .insert("kv".into(), serde_json::json!("int2"));
        assert!(serde_json::from_value::<EngineProfile>(json).is_err());
    }

    #[test]
    fn lineas_de_orden_con_espacios_y_comillas() {
        // Rutas con espacios se entrecomillan; las comillas interiores se escapan
        // con las reglas de CommandLineToArgvW; las contrabarras normales pasan.
        let args = vec![
            "C:\\Programas\\Basalt\\bin\\basalt.exe".to_string(),
            "D:\\modelos con espacios\\qwen.basalt".to_string(),
            "con\"comillas\"".to_string(),
            "C:\\sin\\espacios\\ruta.basalt".to_string(),
        ];
        let line = join_command_line(Path::new("C:\\Basalt\\bin\\basalt.exe"), &args);
        assert_eq!(
            line,
            "C:\\Basalt\\bin\\basalt.exe \
             C:\\Programas\\Basalt\\bin\\basalt.exe \
             \"D:\\modelos con espacios\\qwen.basalt\" \
             \"con\\\"comillas\\\"\" \
             C:\\sin\\espacios\\ruta.basalt"
        );
    }

    #[test]
    fn cola_de_contrabarras_no_rompe_el_entrecomillado() {
        // Un argumento con espacios que termina en `\`: si la contrabarra final
        // no se dobla, la comilla de cierre quedaría escapada.
        let args = vec!["a b\\".to_string()];
        let line = join_command_line(Path::new("exe"), &args);
        assert_eq!(line, "exe \"a b\\\\\"");
    }

    /* ── Autodetección de Python (Fase 2.1E.2B) ───────────────────────
     * Todos los árboles se montan en el directorio temporal del sistema:
     * no se usan rutas personales ni se ejecuta ningún binario. */

    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "lawa-config-detect-{tag}-{:x}-{n}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    /// Monta `<raíz>/bin/basalt.exe` y una venv en la ubicación pedida.
    /// `venv_in_bin` sitúa `.venv\Scripts\python.exe` junto al exe
    /// (instalación alternativa); `venv_in_root` la sitúa en la raíz de la
    /// instalación (diseño verificado en BASALT_CAPABILITIES.md).
    fn tree(tag: &str, bin: bool, root: bool) -> (TempDir, PathBuf) {
        let tmp = TempDir::new(tag);
        let exe_dir = tmp.path.join("bin");
        fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("basalt.exe");
        fs::write(&exe, b"MZ").unwrap();
        if root {
            let venv = tmp.path.join(".venv").join("Scripts");
            fs::create_dir_all(&venv).unwrap();
            fs::write(venv.join("python.exe"), b"py").unwrap();
        }
        if bin {
            let venv = exe_dir.join(".venv").join("Scripts");
            fs::create_dir_all(&venv).unwrap();
            fs::write(venv.join("python.exe"), b"py").unwrap();
        }
        (tmp, exe)
    }

    #[test]
    fn autodetecta_la_venv_de_la_raiz_con_el_exe_en_bin() {
        // Diseño documentado: <raíz>/bin/basalt.exe + <raíz>/.venv.
        let (_tmp, exe) = tree("doc", false, true);
        let detected = detect_python(&exe).expect("debe derivar una ruta");
        assert_eq!(
            detected,
            _tmp.path.join(".venv").join("Scripts").join("python.exe")
        );
        assert!(fs::metadata(&detected).is_ok_and(|m| m.is_file()));
    }

    #[test]
    fn autodetecta_la_venv_junto_al_exe_instalacion_alternativa() {
        // Instalación alternativa: la venv vive junto al exe (en `bin`) y no
        // hay nada en la raíz. La derivación clásica fallaría; el candidato
        // alternativo debe encontrarla.
        let (_tmp, exe) = tree("alt", true, false);
        let detected = detect_python(&exe).expect("debe derivar una ruta");
        assert_eq!(
            detected,
            _tmp.path
                .join("bin")
                .join(".venv")
                .join("Scripts")
                .join("python.exe")
        );
        assert!(fs::metadata(&detected).is_ok_and(|m| m.is_file()));
    }

    #[test]
    fn prefiere_el_diseno_documentado_cuando_ambas_venvs_existen() {
        let (_tmp, exe) = tree("both", true, true);
        let detected = detect_python(&exe).expect("debe derivar una ruta");
        assert_eq!(
            detected,
            _tmp.path.join(".venv").join("Scripts").join("python.exe")
        );
    }

    #[test]
    fn sin_venv_devuelve_el_candidato_documentado_aunque_no_exista() {
        // La existencia la reporta el preflight; el candidato se mantiene para
        // que la interfaz pueda decir «se esperaba Python aquí».
        let (_tmp, exe) = tree("no-venv", false, false);
        let detected = detect_python(&exe).expect("debe derivar una ruta");
        assert_eq!(
            detected,
            _tmp.path.join(".venv").join("Scripts").join("python.exe")
        );
        assert!(!detected.exists());
    }

    #[test]
    fn rutas_con_espacios_y_caracteres_se_autodetectan() {
        // El diseño con espacios («Program Files»-style) debe funcionar igual.
        let tmp = TempDir::new("spaces");
        let spaced = tmp
            .path
            .join("Programas con espacios")
            .join("Basalt Engine");
        let exe_dir = spaced.join("bin");
        fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("basalt.exe");
        fs::write(&exe, b"MZ").unwrap();
        let venv = spaced.join(".venv").join("Scripts");
        fs::create_dir_all(&venv).unwrap();
        let python = venv.join("python.exe");
        fs::write(&python, b"py").unwrap();

        assert_eq!(detect_python(&exe).as_deref(), Some(python.as_path()));
    }

    #[test]
    fn sin_niveles_suficientes_no_se_autodetecta() {
        // Un exe sin carpeta no permite derivar nada: la UI debe pedir la
        // ruta a mano (no se recorre el disco buscando venvs).
        assert_eq!(detect_python(Path::new("basalt.exe")), None);
        assert!(python_candidates(Path::new("basalt.exe")).is_empty());
    }

    #[test]
    fn los_argumentos_usan_el_python_personal_aunque_haya_venv() {
        // La ruta manual del usuario gana siempre: no se sobrescribe con la
        // autodetección ni con la venv documentada.
        let (_tmp, exe) = tree("custom", false, true);
        let mut p = profile();
        p.exe_path = exe;
        let custom = _tmp.path.join("mi-python").join("python.exe");
        fs::create_dir_all(custom.parent().unwrap()).unwrap();
        fs::write(&custom, b"py").unwrap();
        p.python_path = Some(custom.clone());
        let args = build_args(&p).expect("perfil válido");
        let value = &args[args_positional_after_serve(&args, "--python")];
        assert_eq!(value, &custom.to_string_lossy());
    }

    #[test]
    fn build_args_autodetecta_la_venv_real_de_la_instalacion() {
        // Con python_path vacío y la venv documentada en disco, `--python`
        // debe apuntar a la venv existente (no a una ruta inventada).
        let (_tmp, exe) = tree("build-args", false, true);
        let mut p = profile();
        p.exe_path = exe;
        p.python_path = None;
        let args = build_args(&p).expect("autodetección válida");
        let value = &args[args_positional_after_serve(&args, "--python")];
        assert_eq!(
            value,
            &_tmp.path.join(".venv").join("Scripts").join("python.exe")
        );
    }
}
