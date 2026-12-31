//! Evaluador de compatibilidad (T1.4A + dos ejes de T1.4B): manifiesto +
//! hechos del sistema + assets de una release del catálogo (T1.3) → paquete
//! recomendado + estado de cada requisito.
//!
//! # Qué es
//!
//! [`evaluate_release`] es una función PURA: no toca red, disco ni procesos, y
//! no conoce Tauri. Recibe un manifiesto YA validado ([`super::manifest`]),
//! los hechos del sistema de este equipo ([`super::system_facts`], sonreados
//! bajo demanda por [`crate::system`]) y una release ya extraída del
//! catálogo ([`super::catalog`]), y devuelve el estado de cada paquete de la
//! release frente a este equipo más el paquete recomendado (si lo hay).
//!
//! # Honestidad de los veredictos
//!
//! - **Tri-estado + no aplicable**: un requisito se evalúa como
//!   `met`/`notMet` solo con hechos definitorios de este equipo; sin hecho
//!   verificable es `unknown` (jamás se afirma lo contrario sin evidencia) y
//!   si el alcance del requisito apunta a otra plataforma conocida es
//!   `notApplicable`.
//! - **Dos ejes por paquete** (T1.4B): el veredicto de un paquete que casa
//!   con este equipo se compone de DOS ejes independientes:
//!   - `hardware`: plataforma + requisitos de SO/CPU/RAM/disco + acelerador
//!     (GPUs sonreadas en T1.4B) → `compatible`/`incompatible`/`unverified`.
//!   - `dependencies`: requisitos `runtimeDependency` → en T1.4B quedan
//!     `unverified` con motivo «comprobación de dependencias pendiente
//!     (T1.4C)»; si no hay ninguno aplicable, `compatible` (vacuamente).
//!   El estado GLOBAL del paquete se deriva de los ejes y conserva la regla
//!   «Unknown nunca es Compatible».
//! - **Fuera de rango**: una release cuya versión no está en `appliesTo` del
//!   manifiesto (o no es analizable) NO se evalúa con él: todos sus paquetes
//!   se declaran `outOfManifestRange`.
//! - **GPU sonreada en T1.4B**: los requisitos del acelerador se evalúan
//!   contra las GPUs NVIDIA sonreadas (NVML, carga dinámica). Detección no
//!   concluyente (NVML ausente) → `unverified`, NUNCA rechazo por ausencia.
//! - **Recomendación acotada**: solo se recomienda un paquete si la release
//!   está en rango, el asset coincide con un paquete declarado y la plataforma
//!   del paquete coincide con la de este equipo (conocida). Se prefiere el
//!   candidato `compatible` de versión MÁS ALTA parseada del nombre del asset
//!   (T1.7B-1, corrección T1.7A-1: el orden de la API no garantiza la versión
//!   más alta —la release v0.2.29 de Strata publica 0.1.77 y 0.1.78 y el orden
//!   de la API nombra el 0.1.77—); si no hay ninguno compatible, el
//!   `unverified` de versión más alta (con su estado declarado: se informa,
//!   no se promete). Sin versión reconocible el candidato queda último;
//!   empate → orden de la API.
//! - **Determinismo**: el orden de los assets es el del catálogo y el de los
//!   paquetes el del manifiesto; la misma entrada produce siempre el mismo
//!   informe.

use serde::Serialize;
use tauri::State;

use super::catalog::{CatalogAsset, CatalogCache, CatalogRelease};
use super::manifest::{
    Accelerator, Arch, EngineManifest, ManifestPackage, ManifestRequirement, Os, RequirementKind,
    RequirementScope, Vendor, compare_dotted_decimal, glob_matches,
};
use super::registry::{EngineDefinition, EngineId, EngineRegistry};
use super::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, SystemFacts};
use crate::system::cache::SystemFactsCache;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Estados (códigos cerrados serializados en camelCase)
// ---------------------------------------------------------------------------

/// Estado de un requisito frente a los hechos de este equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RequirementStatus {
    /// Cumplido por los hechos de este equipo (detección definitiva).
    Met,
    /// Rechazado por un hecho definitorio de este equipo.
    NotMet,
    /// Sin hecho verificable (o el hecho del alcance es desconocido).
    Unknown,
    /// El requisito no apunta a este equipo (alcance de SO/arquitectura
    /// conocido y distinto). No es un veredicto de compatibilidad.
    NotApplicable,
    /// La dependencia que respalda el requisito la prepara la app al
    /// instalar (dependencia `provisionable`). NO es «cumplido»: todavía no
    /// hay nada que verificar en el equipo (T1.5A, corrección: antes se
    /// mapeaba a `Met` y la interfaz lo mostraba como «cumplido»).
    Preparable,
}

/// Estado global de un paquete del catálogo frente a este equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageStatus {
    /// Coincide con este equipo (SO y arquitectura conocidos e iguales) y
    /// todos sus requisitos están cumplidos.
    Compatible,
    /// Coincide con este equipo pero algún requisito está rechazado.
    Incompatible,
    /// Coincide con este equipo pero hay requisitos sin hecho verificable
    /// (p. ej. la GPU, que se sondea en T1.4B).
    Unverified,
    /// El paquete es para otra plataforma (SO/arquitectura de este equipo
    /// conocidos y distintos).
    OtherPlatform,
    /// Ningún paquete declarado por el manifiesto casa con este nombre de
    /// asset.
    NoPackage,
    /// El SO o la arquitectura de este equipo son desconocidos: no puede
    /// determinarse si el paquete es para él.
    MachineUnknown,
    /// La versión de la release queda fuera del rango `appliesTo` del
    /// manifiesto (o no es analizable): el manifiesto no respalda ningún
    /// paquete de esta release.
    OutOfManifestRange,
}

// ---------------------------------------------------------------------------
// DTOs del informe (serializados hacia el frontend)
// ---------------------------------------------------------------------------

/// Evaluación de un requisito del manifiesto frente a este equipo, con su
/// trazabilidad (fuente de la evidencia o suposición declarada).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequirementEvaluation {
    pub id: String,
    pub kind: RequirementKind,
    pub status: RequirementStatus,
    /// Descripción legible del estado (español).
    pub detail: UiText,
    /// Fuente de la evidencia del requisito; `None` si es supuesto.
    pub evidence_source: Option<UiText>,
    pub assumed: bool,
    /// Aclaración opcional del requisito (obligatoria si es supuesto).
    pub note: Option<UiText>,
}

/// Estado de un eje del veredicto de un paquete (T1.4B). Tri-estado:
/// `unknown` NUNCA es `compatible` (misma regla que los requisitos).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AxisStatus {
    /// Todo lo evaluado del eje está cumplido por hechos definitorios.
    Compatible,
    /// Algún elemento del eje está rechazado por un hecho definitorio.
    Incompatible,
    /// Hay elementos del eje sin hecho verificable (o el eje entero queda
    /// pendiente de una fase posterior, p. ej. dependencias en T1.4C).
    Unverified,
}

/// Veredicto de UN eje (hardware o dependencias) de un paquete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisVerdict {
    pub status: AxisStatus,
    /// Descripción legible del eje (español): qué se cumplió, qué falta o
    /// qué queda pendiente de comprobar.
    pub detail: UiText,
}

/// Evaluación de un asset de la release frente a este equipo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageEvaluation {
    pub asset_name: String,
    /// Índice del paquete del manifiesto que casa con el asset (glob);
    /// `None` = ningún paquete declarado casa con este nombre.
    pub package_index: Option<usize>,
    pub status: PackageStatus,
    pub detail: UiText,
    /// Eje HARDWARE del veredicto (T1.4B): plataforma + requisitos de
    /// SO/CPU/RAM/disco + acelerador. `None` = eje no evaluado (fuera de
    /// rango, sin paquete declarado, otra plataforma o máquina desconocida:
    /// no hay veredicto de hardware que dar).
    pub hardware: Option<AxisVerdict>,
    /// Eje DEPENDENCIAS del veredicto (T1.4B): requisitos `runtimeDependency`
    /// (comprobación pendiente hasta T1.4C). Mismas reglas de `None` que
    /// [`hardware`](Self::hardware).
    pub dependencies: Option<AxisVerdict>,
}

/// Paquete recomendado para este equipo en una release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageRecommendation {
    pub asset_name: String,
    pub package_index: usize,
    /// Nombres de los otros paquetes que se descargan con él (ver
    /// `companions` del manifiesto). Ausente = va solo.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<String>,
    /// Estado del paquete recomendado (`compatible` o `unverified`; nunca se
    /// recomienda un paquete rechazado o fuera de plataforma).
    pub status: PackageStatus,
    pub detail: UiText,
}

/// Evaluación completa de UNA release del catálogo frente a un manifiesto y
/// los hechos de este equipo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseCompatibility {
    pub release_id: u64,
    pub tag: String,
    /// Versión analizada de la release; `None` = tag no analizable.
    pub version: Option<String>,
    /// La versión es analizable para comparar con el rango del manifiesto.
    pub version_recognized: bool,
    /// La release está dentro del rango `appliesTo` del manifiesto.
    pub in_range: bool,
    /// Paquete recomendado para este equipo; `None` = ninguno (declarado).
    pub recommended: Option<PackageRecommendation>,
    /// T6 (1c): paquete que el usuario puede instalar BAJO SU RESPONSABILIDAD
    /// cuando no hay ninguno recomendado: es de esta plataforma, está en el
    /// rango del manifiesto y lo ÚNICO que falla es la tarjeta gráfica (o su
    /// controlador). No es una recomendación; `None` = no se ofrece.
    pub installable_anyway: Option<PackageRecommendation>,
    /// Evaluación de cada asset de la release (en orden de catálogo).
    pub assets: Vec<PackageEvaluation>,
}

/// Panorama de compatibilidad de un motor: requisitos evaluados una sola vez
/// (no dependen de la release) más la evaluación de cada release conservada
/// en el catálogo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityOverview {
    pub engine_id: String,
    pub schema_version: u32,
    /// Rango `appliesTo` del manifiesto (espejo, para transparencia).
    pub applies_to_min: Option<String>,
    pub applies_to_max: Option<String>,
    /// Hechos del sistema usados en la evaluación (transparencia: la
    /// interfaz muestra qué puede afirmar este equipo).
    pub facts: SystemFacts,
    /// Estado de cada requisito del manifiesto frente a este equipo.
    pub requirements: Vec<RequirementEvaluation>,
    /// Estado de cada dependencia de runtime del manifiesto frente a este
    /// equipo (T1.4C): contexto de catálogo (paquete NO instalado) —las
    /// dependencias del equipo se evalúan de verdad y las de instalación son
    /// `provisionable` (la app las prepara al instalar). Los requisitos cuyo
    /// alcance no aplica a este equipo NO están aquí (son `notApplicable` en
    /// [`requirements`](Self::requirements)).
    pub dependencies: Vec<super::dependencies::DependencyCheckResult>,
    /// Avisos de la comprobación de dependencias (T1.4C): directorios de
    /// búsqueda omitidos o ilegibles, límites. Nunca descargan el informe.
    pub dependency_notes: Vec<UiText>,
    /// Evaluación de cada release conservada en el catálogo (T1.3).
    pub releases: Vec<ReleaseCompatibility>,
}

// ---------------------------------------------------------------------------
// Etiquetas legibles (español) para los detalles del informe
// ---------------------------------------------------------------------------

pub(crate) fn os_label(os: Os) -> &'static str {
    match os {
        Os::Windows => "Windows",
        Os::Linux => "Linux",
        Os::MacOS => "macOS",
    }
}

fn arch_label(arch: Arch) -> &'static str {
    match arch {
        Arch::X64 => "x64",
        Arch::Arm64 => "arm64",
    }
}

fn extension_label(extension: super::manifest::CpuExtension) -> &'static str {
    match extension {
        super::manifest::CpuExtension::Avx2 => "AVX2",
        super::manifest::CpuExtension::Avx512F => "AVX-512 (avx512f)",
    }
}

fn scope_label(scope: Option<RequirementScope>) -> UiText {
    match scope {
        None => UiText::new("compat.scope.all"),
        Some(scope) => {
            let mut parts: Vec<&str> = Vec::new();
            if let Some(os) = scope.os {
                parts.push(os_label(os));
            }
            if let Some(arch) = scope.arch {
                parts.push(arch_label(arch));
            }
            UiText::new("compat.scope.platform").text("platform", parts.join(" "))
        }
    }
}

// ---------------------------------------------------------------------------
// Evaluación de requisitos (nível máquina: no depende de la release)
// ---------------------------------------------------------------------------

/// Veredicto de aplicabilidad de un requisito a este equipo según su alcance.
/// Compartido con la comprobación de dependencias (T1.4C): el mismo alcance
/// decide qué dependencias aplican a este equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScopeVerdict {
    /// El alcance aplica a este equipo (o no lo acota).
    Applicable,
    /// El alcance apunta a una plataforma conocida y distinta de esta.
    NotApplicable,
    /// El hecho del alcance (SO/arquitectura) es desconocido: no puede
    /// descartarse la aplicabilidad.
    Unknown,
}

pub(crate) fn scope_verdict(scope: Option<RequirementScope>, facts: &SystemFacts) -> ScopeVerdict {
    let Some(scope) = scope else {
        return ScopeVerdict::Applicable;
    };
    let mut unknown = false;
    if let Some(os) = scope.os {
        match facts.os {
            None => unknown = true,
            Some(current) if current != os => return ScopeVerdict::NotApplicable,
            Some(_) => {}
        }
    }
    if let Some(arch) = scope.arch {
        match facts.arch {
            None => unknown = true,
            Some(current) if current != arch => return ScopeVerdict::NotApplicable,
            Some(_) => {}
        }
    }
    if unknown {
        ScopeVerdict::Unknown
    } else {
        ScopeVerdict::Applicable
    }
}

/// Evalúa un requisito frente a los hechos de este equipo. Función pura: el
/// manifiesto ya viene validado (la carga lo garantiza); los campos que la
/// validación exige se tratan como presentes, con una ruta defensiva
/// `Unknown` si un manifiesto no validado llegara hasta aquí. Las
/// dependencias de runtime se resuelven con su resultado de comprobación
/// (T1.4C): sin resultado para el requisito no se afirma nada.
fn evaluate_requirement(
    requirement: &ManifestRequirement,
    facts: &SystemFacts,
    dependencies: &[super::dependencies::DependencyCheckResult],
) -> RequirementEvaluation {
    let with = |status: RequirementStatus, detail: UiText| RequirementEvaluation {
        id: requirement.id.clone(),
        kind: requirement.kind,
        status,
        detail,
        evidence_source: requirement
            .evidence
            .as_ref()
            .map(|evidence| super::manifest::manifest_text(&evidence.source)),
        assumed: requirement.assumed.unwrap_or(false),
        note: requirement
            .note
            .as_deref()
            .map(super::manifest::manifest_text),
    };
    match scope_verdict(requirement.scope, facts) {
        ScopeVerdict::NotApplicable => with(
            RequirementStatus::NotApplicable,
            UiText::new("compat.requirement.notApplicable")
                .ui("scope", scope_label(requirement.scope))
                .ui("machine", machine_label(facts)),
        ),
        ScopeVerdict::Unknown => with(
            RequirementStatus::Unknown,
            UiText::new("compat.requirement.scopeUnknown")
                .ui("scope", scope_label(requirement.scope)),
        ),
        ScopeVerdict::Applicable => match requirement.kind {
            RequirementKind::OsVersion => {
                match (&requirement.min_version, &facts.os_version) {
                    (Some(min), Some(version)) => {
                        match (
                            super::catalog::parse_version(min),
                            super::catalog::parse_version(version),
                        ) {
                            (Some(min_parsed), Some(version_parsed)) => {
                                let met =
                                    super::catalog::compare_versions(&version_parsed, &min_parsed)
                                        != std::cmp::Ordering::Less;
                                with(
                                    if met {
                                        RequirementStatus::Met
                                    } else {
                                        RequirementStatus::NotMet
                                    },
                                    if met {
                                        UiText::new("compat.requirement.osMet")
                                            .text("version", version.to_string())
                                            .text("minimum", min.to_string())
                                    } else {
                                        UiText::new("compat.requirement.osNotMet")
                                            .text("version", version.to_string())
                                            .text("minimum", min.to_string())
                                    },
                                )
                            }
                            _ => with(
                                RequirementStatus::Unknown,
                                UiText::new("compat.requirement.osNotComparable")
                                    .text("version", version.to_string())
                                    .text("minimum", min.to_string()),
                            ),
                        }
                    }
                    // La versión del SO la sondea T1.4B: si llega `None` es
                    // que el sondeo no la pudo determinar (motivo declarado
                    // en los avisos del sondeo).
                    _ => with(
                        RequirementStatus::Unknown,
                        UiText::new("compat.requirement.osUnknown"),
                    ),
                }
            }
            RequirementKind::CpuExtension => match requirement.extension {
                Some(extension) => {
                    let met = facts.cpu_extensions.contains(&extension);
                    with(
                        if met {
                            RequirementStatus::Met
                        } else {
                            RequirementStatus::NotMet
                        },
                        if met {
                            UiText::new("compat.requirement.cpuMet")
                                .text("extension", extension_label(extension).to_string())
                        } else {
                            UiText::new("compat.requirement.cpuNotMet")
                                .text("extension", extension_label(extension).to_string())
                        },
                    )
                }
                // La validación lo exige; ruta defensiva (manifiesto no
                // validado): sin dato no se afirma cumplimiento.
                None => with(
                    RequirementStatus::Unknown,
                    UiText::new("compat.requirement.cpuUndeclared"),
                ),
            },
            // Mínimos de RAM/disco (T1.4B): se comparan contra los hechos
            // sonreados. Sin hecho (no sondeado o lectura fallida) el
            // requisito queda desconocido, nunca rechazado.
            RequirementKind::MemoryMinimum | RequirementKind::DiskMinimum => {
                let (have, label) = match requirement.kind {
                    RequirementKind::MemoryMinimum => (
                        facts.ram_total_bytes,
                        UiText::new("compat.resource.totalRam"),
                    ),
                    RequirementKind::DiskMinimum => (
                        facts.disk_free_bytes,
                        UiText::new("compat.resource.freeDisk"),
                    ),
                    _ => unreachable!("la rama solo evalúa memoryMinimum/diskMinimum"),
                };
                match (requirement.bytes, have) {
                    (Some(required), Some(actual)) => {
                        let met = actual >= required;
                        with(
                            if met {
                                RequirementStatus::Met
                            } else {
                                RequirementStatus::NotMet
                            },
                            if met {
                                UiText::new("compat.requirement.resourceMet")
                                    .ui("resource", label)
                                    .int("actual", actual)
                                    .int("required", required)
                            } else {
                                UiText::new("compat.requirement.resourceNotMet")
                                    .ui("resource", label)
                                    .int("actual", actual)
                                    .int("required", required)
                            },
                        )
                    }
                    (Some(required), None) => with(
                        RequirementStatus::Unknown,
                        UiText::new("compat.requirement.resourceUnknown")
                            .int("required", required)
                            .ui("resource", label),
                    ),
                    // La validación lo exige; ruta defensiva: sin cifra no
                    // se afirma cumplimiento.
                    (None, _) => with(
                        RequirementStatus::Unknown,
                        UiText::new("compat.requirement.resourceUndeclared").ui("resource", label),
                    ),
                }
            }
            // Dependencias de runtime (T1.4C): el resultado de la
            // comprobación de dependencias fija el estado. Mapeo honesto:
            // `satisfied` es cumplido; `provisionable` NO es «cumplido» —
            // la app lo prepara al instalar y todavía no hay nada que
            // verificar en el equipo—, así que es `preparable` (T1.5A,
            // corrección: antes se mapeaba a `Met`); `missing` rechaza y
            // `unknown` duda.
            RequirementKind::RuntimeDependency => {
                match dependencies
                    .iter()
                    .find(|check| check.requirement_id == requirement.id)
                {
                    Some(check) => {
                        use super::dependencies::DependencyStatus;
                        let status = match check.status {
                            DependencyStatus::Satisfied => RequirementStatus::Met,
                            DependencyStatus::Provisionable => RequirementStatus::Preparable,
                            DependencyStatus::Missing => RequirementStatus::NotMet,
                            DependencyStatus::Unknown => RequirementStatus::Unknown,
                        };
                        with(status, check.detail.clone())
                    }
                    // Ruta defensiva: un requisito aplicable sin resultado de
                    // comprobación no puede afirmarse.
                    None => with(
                        RequirementStatus::Unknown,
                        UiText::new("compat.requirement.dependencyUnchecked"),
                    ),
                }
            }
        },
    }
}

/// Estado de cada requisito del manifiesto frente a este equipo (en orden
/// declarativo). Función pura, independiente de la release. Las dependencias
/// de runtime se resuelven con `dependencies` (el resultado de su
/// comprobación, T1.4C).
pub fn evaluate_requirements(
    manifest: &EngineManifest,
    facts: &SystemFacts,
    dependencies: &[super::dependencies::DependencyCheckResult],
) -> Vec<RequirementEvaluation> {
    manifest
        .requirements
        .iter()
        .map(|requirement| evaluate_requirement(requirement, facts, dependencies))
        .collect()
}

fn machine_label(facts: &SystemFacts) -> UiText {
    match (facts.os.map(os_label), facts.arch.map(arch_label)) {
        (Some(os), Some(arch)) => UiText::new("compat.machine.known")
            .text("os", os)
            .text("arch", arch),
        (Some(os), None) => UiText::new("compat.machine.unknownArch").text("os", os),
        (None, Some(arch)) => UiText::new("compat.machine.unknownOs").text("arch", arch),
        (None, None) => UiText::new("compat.machine.unknown"),
    }
}

// ---------------------------------------------------------------------------
// Evaluación del acelerador (T1.4B: GPUs NVIDIA sonreadas vía NVML; T11: AMD)
// ---------------------------------------------------------------------------

/// Evalúa los requisitos del acelerador de un paquete contra las GPUs
/// sonreadas de este equipo.
///
/// Semántica (decisión de T1.4B):
/// - Paquete sin acelerador o sin requisitos numéricos: no aporta veredicto
///   (`None`).
/// - Detección NVIDIA NO concluyente (NVML ausente o falló) y ninguna GPU
///   NVIDIA en los hechos: `unknown` con motivo. La ausencia NO se convierte
///   nunca en rechazo: «no sé» no es «no tiene».
/// - Detección concluyente sin GPUs NVIDIA: `notMet` («este equipo no tiene
///   GPUs NVIDIA» es un hecho definitivo en ese caso).
/// - Con GPUs NVIDIA: se evalúa CADA gpu y se agrega —basta una que cumpla
///   todo para `met` (el paquete puede ejecutarse en ella); sin ninguna que
///   cumpla, si alguna quedó `unknown` el eje es `unknown`; si todas fueron
///   rechazadas, `notMet` con el motivo de cada una.
/// - Compute capability por GPU (intervalo `[min, max]` del manifiesto):
///   por debajo del mínimo → `notMet`; dentro → cumple; POR ENCIMA del
///   máximo documentado → `unknown` («arquitectura más nueva que la
///   documentada»: no se afirma compatibilidad con lo no documentado).
/// - API CUDA del driver: por debajo del mínimo → `notMet` con una
///   sugerencia genérica de actualizar el driver (texto, nunca enlaces
///   inventados).
///
/// AMD (T11): lo mismo, con las tarjetas AMD y las arquitecturas para las que se
/// compiló el paquete. La que va en el procesador no cuenta: esos paquetes no se han
/// probado con ella.
pub(crate) fn evaluate_accelerator(
    accelerator: Option<&Accelerator>,
    facts: &SystemFacts,
) -> Option<(RequirementStatus, UiText)> {
    let accelerator = accelerator?;
    if !accelerator.has_requirements() {
        return None;
    }
    if accelerator.vendor == Vendor::Amd {
        let radeons: Vec<&GpuFacts> = facts
            .gpus
            .iter()
            .filter(|gpu| gpu.vendor == GpuVendor::Amd && gpu.memory_kind == GpuMemoryKind::Vram)
            .collect();
        if radeons.is_empty() {
            let known = !facts.gpus.is_empty() || facts.nvidia_detection_conclusive;
            return Some(if known {
                (
                    RequirementStatus::NotMet,
                    UiText::new("compat.accelerator.noRadeon"),
                )
            } else {
                (
                    RequirementStatus::Unknown,
                    UiText::new("compat.accelerator.gpusNotProbed"),
                )
            });
        }
        return Some(best_of(&radeons, |gpu| evaluate_radeon(gpu, accelerator)));
    }
    // Los requisitos numéricos son conceptos de GPU NVIDIA (la validación
    // del manifiesto lo exige); ruta defensiva para un manifiesto no
    // validado: sin hecho verificable no se afirma nada.
    if accelerator.vendor != Vendor::Nvidia {
        return Some((
            RequirementStatus::Unknown,
            UiText::new("compat.accelerator.notNvidia"),
        ));
    }

    let nvidia_gpus: Vec<&GpuFacts> = facts
        .gpus
        .iter()
        .filter(|gpu| gpu.vendor == GpuVendor::Nvidia)
        .collect();
    if nvidia_gpus.is_empty() {
        if facts.nvidia_detection_conclusive {
            return Some((
                RequirementStatus::NotMet,
                UiText::new("compat.accelerator.noNvidiaGpu"),
            ));
        }
        return Some((
            RequirementStatus::Unknown,
            UiText::new("compat.accelerator.gpusNotProbed"),
        ));
    }

    Some(best_of(&nvidia_gpus, |gpu| evaluate_gpu(gpu, accelerator)))
}

/// ¿Sirve el paquete para las tarjetas de este equipo? Con que valga para una, vale; si no, se
/// cuenta lo que le falta a la que hay, y no que no es de otro fabricante (T11).
pub(crate) fn evaluate_card(
    package: &ManifestPackage,
    facts: &SystemFacts,
) -> Option<(RequirementStatus, UiText)> {
    let owned = |accelerator: &Accelerator| {
        facts.gpus.iter().any(|gpu| {
            matches!(
                (accelerator.vendor, gpu.vendor),
                (Vendor::Nvidia, GpuVendor::Nvidia) | (Vendor::Amd, GpuVendor::Amd)
            )
        })
    };
    package
        .accelerators()
        .filter_map(|accelerator| {
            let verdict = evaluate_accelerator(Some(accelerator), facts)?;
            let rank = match verdict.0 {
                RequirementStatus::Met => 4,
                RequirementStatus::Unknown => 2,
                _ => 0,
            };
            Some((rank + i32::from(owned(accelerator)), verdict))
        })
        // El primero de los mejores: el fabricante principal del paquete.
        .reduce(|best, next| if next.0 > best.0 { next } else { best })
        .map(|(_, verdict)| verdict)
}

/// Evalúa cada GPU y agrega: cualquier `met` manda; sin ninguno, si hay `unknown` el eje es
/// `unknown`; si todo fue rechazado, `notMet`.
fn best_of(
    gpus: &[&GpuFacts],
    evaluate: impl Fn(&GpuFacts) -> (RequirementStatus, Vec<UiText>),
) -> (RequirementStatus, UiText) {
    let evaluated: Vec<(RequirementStatus, Vec<UiText>)> =
        gpus.iter().map(|gpu| evaluate(gpu)).collect();
    // Detalles legibles por GPU (con su nombre cuando se conoce).
    let clauses: Vec<UiText> = evaluated
        .iter()
        .enumerate()
        .map(|(position, (_status, clauses))| {
            let gpu = gpus[position];
            match gpu.name.as_deref() {
                Some(name) => UiText::new("compat.gpu.named")
                    .text("name", name)
                    .list("clauses", clauses.clone()),
                None => UiText::new("compat.gpu.unnamed").list("clauses", clauses.clone()),
            }
        })
        .collect();

    let any_met = evaluated
        .iter()
        .any(|(status, _)| *status == RequirementStatus::Met);
    let any_unknown = evaluated
        .iter()
        .any(|(status, _)| *status == RequirementStatus::Unknown);
    if any_met {
        (
            RequirementStatus::Met,
            UiText::new("compat.accelerator.someMeet").list("clauses", clauses),
        )
    } else if any_unknown {
        (
            RequirementStatus::Unknown,
            UiText::new("compat.accelerator.noneConfirmed").list("clauses", clauses),
        )
    } else {
        (
            RequirementStatus::NotMet,
            UiText::new("compat.accelerator.noneMeet").list("clauses", clauses),
        )
    }
}

/// Una AMD: ¿es su arquitectura una de las que lleva el paquete?
fn evaluate_radeon(gpu: &GpuFacts, accelerator: &Accelerator) -> (RequirementStatus, Vec<UiText>) {
    let (status, clause) = match &gpu.architecture {
        Some(own) if accelerator.architectures.contains(own) => {
            (RequirementStatus::Met, UiText::new("compat.gpu.meets"))
        }
        Some(own) => (
            RequirementStatus::NotMet,
            UiText::new("compat.gpu.architectureNotCovered").text("architecture", own.as_str()),
        ),
        None => (
            RequirementStatus::Unknown,
            UiText::new("compat.gpu.architectureUnknown"),
        ),
    };
    (status, vec![clause])
}

/// Evalúa UNA GPU NVIDIA frente a los requisitos del acelerador del
/// paquete. Estado por GPU: el peor de sus requisitos (notMet > unknown >
/// met) con la cláusula legible de cada fallo o duda.
fn evaluate_gpu(gpu: &GpuFacts, accelerator: &Accelerator) -> (RequirementStatus, Vec<UiText>) {
    let mut status = RequirementStatus::Met;
    let mut clauses: Vec<UiText> = Vec::new();
    // Compute capability: intervalo documentado [min, max].
    if let Some(minimum) = &accelerator.min_compute_capability {
        match &gpu.compute_capability {
            Some(capability) => {
                match compare_dotted_decimal(capability, minimum) {
                    Some(std::cmp::Ordering::Less) => {
                        status = RequirementStatus::NotMet;
                        clauses.push(
                            UiText::new("compat.gpu.capabilityBelow")
                                .text("capability", capability.to_string())
                                .text("minimum", minimum.to_string()),
                        );
                    }
                    Some(_) => {
                        // Dentro o por encima del mínimo: ¿por encima del
                        // máximo DOCUMENTADO? (arquitectura más nueva que la
                        // documentada → sin verificar, nunca afirmado).
                        if let Some(maximum) = &accelerator.max_compute_capability {
                            if compare_dotted_decimal(capability, maximum)
                                == Some(std::cmp::Ordering::Greater)
                            {
                                status = worst(status, RequirementStatus::Unknown);
                                clauses.push(
                                    UiText::new("compat.gpu.capabilityNewer")
                                        .text("capability", capability.to_string())
                                        .text("maximum", maximum.to_string()),
                                );
                            }
                        }
                    }
                    None => {
                        status = worst(status, RequirementStatus::Unknown);
                        clauses.push(
                            UiText::new("compat.gpu.capabilityNotComparable")
                                .text("capability", capability.to_string())
                                .text("minimum", minimum.to_string()),
                        );
                    }
                }
            }
            None => {
                status = worst(status, RequirementStatus::Unknown);
                clauses.push(UiText::new("compat.gpu.capabilityUnreported"));
            }
        }
    }
    // API CUDA del driver: versión MAYOR (nunca número de driver).
    if let Some(minimum_api) = &accelerator.min_cuda_driver_api {
        match gpu.cuda_driver_api {
            Some(api) if api >= *minimum_api => {}
            Some(api) => {
                status = RequirementStatus::NotMet;
                clauses.push(
                    UiText::new("compat.gpu.driverBelow")
                        .int("api", api)
                        .int("minimum", *minimum_api),
                );
            }
            None => {
                status = worst(status, RequirementStatus::Unknown);
                clauses.push(UiText::new("compat.gpu.driverUnreported"));
            }
        }
    }
    if clauses.is_empty() {
        // GPU que cumple todo: clauses lleva el cumplimiento (el detalle
        // agregado por GPU nunca queda vacío).
        clauses.push(UiText::new("compat.gpu.meets"));
    }
    (status, clauses)
}

/// Peor estado de dos (notMet rechaza; unknown duda; met cumple).
fn worst(left: RequirementStatus, right: RequirementStatus) -> RequirementStatus {
    use RequirementStatus::*;
    match (left, right) {
        (NotMet, _) | (_, NotMet) => NotMet,
        (Unknown, _) | (_, Unknown) => Unknown,
        _ => Met,
    }
}

// ---------------------------------------------------------------------------
// Evaluación pura de una release
// ---------------------------------------------------------------------------

/// Evalúa los assets de una release del catálogo frente al manifiesto y los
/// hechos de este equipo. Función PURA (sin red, sin disco, sin Tauri): la
/// release ya viene del catálogo (T1.3), el manifiesto ya viene validado
/// (la carga lo garantiza) y las dependencias de runtime ya vienen
/// comprobadas (T1.4C: [`super::dependencies::evaluate_dependencies`]).
pub fn evaluate_release(
    manifest: &EngineManifest,
    facts: &SystemFacts,
    release: &CatalogRelease,
    dependencies: &[super::dependencies::DependencyCheckResult],
) -> ReleaseCompatibility {
    // ¿La release está en el rango del manifiesto? Sin versión analizable no
    // se afirma alcance (el manifiesto no respalda la release).
    let version_recognized = release
        .version
        .as_deref()
        .and_then(super::catalog::parse_version)
        .is_some();
    let in_range = release
        .version
        .as_deref()
        .is_some_and(|version| manifest.applies_to.contains(version));

    // Estado de los requisitos una vez (lo usan las evaluaciones de paquete).
    let requirement_statuses = evaluate_requirements(manifest, facts, dependencies);

    let mut assets: Vec<PackageEvaluation> = release
        .assets
        .iter()
        .map(|asset| {
            evaluate_asset(
                manifest,
                facts,
                asset,
                in_range,
                &requirement_statuses,
                dependencies,
            )
        })
        .collect();

    check_companions(manifest, release, &mut assets);

    let with_companions = |mut chosen: PackageRecommendation| {
        chosen.companions = companion_assets(&manifest.packages[chosen.package_index], release)
            .unwrap_or_default()
            .into_iter()
            .map(|asset| asset.name.clone())
            .collect();
        chosen
    };
    let recommended = recommend(&assets).map(with_companions);
    // Lo demás del equipo (SO, CPU, memoria, disco) se evalúa SIN el
    // acelerador: si algo de eso falla o se desconoce, no se ofrece.
    let installable_anyway = if recommended.is_none()
        && evaluate_hardware_axis(&requirement_statuses, None).status == AxisStatus::Compatible
    {
        installable_anyway(&assets).map(with_companions)
    } else {
        None
    };

    ReleaseCompatibility {
        release_id: release.id,
        tag: release.tag.clone(),
        version: release.version.clone(),
        version_recognized,
        in_range,
        recommended,
        installable_anyway,
        assets,
    }
}

/// Los paquetes que hacen falta con `package`: uno por patrón declarado. `Err`
/// con el patrón que no casa con ningún asset, o que casa con varios (no se
/// adivina cuál).
pub(crate) fn companion_assets<'a>(
    package: &'a ManifestPackage,
    release: &'a CatalogRelease,
) -> Result<Vec<&'a CatalogAsset>, &'a str> {
    package
        .companions
        .iter()
        .map(|pattern| {
            let mut matching = release
                .assets
                .iter()
                .filter(|asset| glob_matches(pattern, &asset.name));
            match (matching.next(), matching.next()) {
                (Some(asset), None) => Ok(asset),
                _ => Err(&**pattern),
            }
        })
        .collect()
}

/// Paquetes que van de dos en dos: sin su pareja publicada, el principal no se
/// puede instalar; y la pareja no es un paquete suelto, sino parte del otro.
fn check_companions(
    manifest: &EngineManifest,
    release: &CatalogRelease,
    assets: &mut [PackageEvaluation],
) {
    let mut parts: Vec<(String, String)> = Vec::new();
    for evaluation in assets.iter_mut() {
        let Some(index) = evaluation.package_index else {
            continue;
        };
        match companion_assets(&manifest.packages[index], release) {
            Ok(companions) => parts.extend(
                companions
                    .into_iter()
                    .map(|asset| (asset.name.clone(), evaluation.asset_name.clone())),
            ),
            Err(pattern) => {
                evaluation.status = PackageStatus::Incompatible;
                evaluation.detail =
                    UiText::new("compat.asset.companionMissing").text("pattern", pattern);
                evaluation.hardware = None;
                evaluation.dependencies = None;
            }
        }
    }
    for evaluation in assets.iter_mut() {
        if let Some((_, main)) = parts
            .iter()
            .find(|(name, _)| *name == evaluation.asset_name)
        {
            evaluation.detail = UiText::new("compat.asset.companion").text("name", main);
        }
    }
}

/// Evalúa un asset de la release. Orden de veredictos (el primero que
/// aplica manda): rango del manifiesto → paquete declarado → plataforma de
/// este equipo → requisitos del paquete.
fn evaluate_asset(
    manifest: &EngineManifest,
    facts: &SystemFacts,
    asset: &CatalogAsset,
    in_range: bool,
    requirement_statuses: &[RequirementEvaluation],
    dependencies: &[super::dependencies::DependencyCheckResult],
) -> PackageEvaluation {
    let base = |status: PackageStatus, detail: UiText| PackageEvaluation {
        asset_name: asset.name.clone(),
        package_index: None,
        status,
        detail,
        // Sin paquete declarado casa el asset (fuera de rango o sin
        // paquete): ningún eje tiene veredicto que dar.
        hardware: None,
        dependencies: None,
    };
    if !in_range {
        return base(
            PackageStatus::OutOfManifestRange,
            UiText::new("compat.asset.outOfRange"),
        );
    }
    let Some(index) = manifest
        .packages
        .iter()
        .position(|package| glob_matches(&package.name_pattern, &asset.name))
    else {
        return base(
            PackageStatus::NoPackage,
            UiText::new("compat.asset.noPackage"),
        );
    };
    let package = &manifest.packages[index];

    // Plataforma del paquete frente a la de este equipo.
    let (facts_os, facts_arch) = (facts.os, facts.arch);
    let (Some(facts_os), Some(facts_arch)) = (facts_os, facts_arch) else {
        return PackageEvaluation {
            asset_name: asset.name.clone(),
            package_index: Some(index),
            status: PackageStatus::MachineUnknown,
            detail: UiText::new("compat.asset.machineUnknown")
                .text("os", os_label(package.os).to_string())
                .text("arch", arch_label(package.arch).to_string()),
            // Sin plataforma determinada: ningún eje tiene veredicto.
            hardware: None,
            dependencies: None,
        };
    };
    if package.os != facts_os || package.arch != facts_arch {
        return PackageEvaluation {
            asset_name: asset.name.clone(),
            package_index: Some(index),
            status: PackageStatus::OtherPlatform,
            detail: UiText::new("compat.asset.otherPlatform")
                .text("os", os_label(package.os).to_string())
                .text("arch", arch_label(package.arch).to_string())
                .ui("machine", machine_label(facts)),
            // Paquete de otra plataforma: ningún eje de ESTE equipo aplica.
            hardware: None,
            dependencies: None,
        };
    }

    // Coincide con este equipo: evalúa los DOS ejes del veredicto (T1.4B,
    // con las dependencias comprobadas de T1.4C). El estado global se deriva
    // de los ejes y conserva la regla «Unknown nunca es Compatible».
    let hardware = evaluate_hardware_axis(requirement_statuses, evaluate_card(package, facts));
    let dependencies = evaluate_dependencies_axis(dependencies);
    let status = global_package_status(&hardware, &dependencies);
    let detail = UiText::new("compat.asset.matches")
        .text("os", os_label(package.os).to_string())
        .text("arch", arch_label(package.arch).to_string())
        .ui("hardware", hardware.detail.clone())
        .ui("dependencies", dependencies.detail.clone());
    PackageEvaluation {
        asset_name: asset.name.clone(),
        package_index: Some(index),
        status,
        detail,
        hardware: Some(hardware),
        dependencies: Some(dependencies),
    }
}

/// Eje HARDWARE de un paquete que casa con este equipo: requisitos de
/// plataforma (SO, CPU, RAM, disco) + acelerador (T1.4B). Agrega: cualquier
/// rechazo manda; sin rechazos, cualquier duda es `unverified`; todo lo
/// demás es `compatible` (incluso sin requisitos aplicables: la plataforma
/// ya coincidió).
fn evaluate_hardware_axis(
    requirement_statuses: &[RequirementEvaluation],
    card: Option<(RequirementStatus, UiText)>,
) -> AxisVerdict {
    let mut not_met: Vec<UiText> = Vec::new();
    let mut unknown: Vec<UiText> = Vec::new();
    let requirement = |evaluation: &RequirementEvaluation| {
        UiText::new("compat.axis.requirement").text("id", evaluation.id.clone())
    };
    let accelerator_detail =
        |detail: UiText| UiText::new("compat.axis.accelerator").ui("detail", detail);
    for evaluation in requirement_statuses {
        let belongs = matches!(
            evaluation.kind,
            RequirementKind::OsVersion
                | RequirementKind::CpuExtension
                | RequirementKind::MemoryMinimum
                | RequirementKind::DiskMinimum
        );
        if !belongs {
            continue;
        }
        match evaluation.status {
            RequirementStatus::NotMet => not_met.push(requirement(evaluation)),
            RequirementStatus::Unknown => unknown.push(requirement(evaluation)),
            // `Preparable` solo nace de requisitos `runtimeDependency`
            // (filtrados arriba por `belongs`): inalcanzable en este eje.
            RequirementStatus::Met
            | RequirementStatus::NotApplicable
            | RequirementStatus::Preparable => {}
        }
    }
    // El acelerador es requisito de hardware del paquete.
    if let Some((status, detail)) = card {
        match status {
            RequirementStatus::NotMet => not_met.push(accelerator_detail(detail)),
            RequirementStatus::Unknown => unknown.push(accelerator_detail(detail)),
            // `Preparable` no lo produce el evaluador del acelerador:
            // inalcanzable aquí.
            RequirementStatus::Met
            | RequirementStatus::NotApplicable
            | RequirementStatus::Preparable => {}
        }
    }
    if !not_met.is_empty() {
        AxisVerdict {
            status: AxisStatus::Incompatible,
            detail: UiText::new("compat.hardware.incompatible").list("items", not_met),
        }
    } else if !unknown.is_empty() {
        AxisVerdict {
            status: AxisStatus::Unverified,
            detail: UiText::new("compat.hardware.unverified").list("items", unknown),
        }
    } else {
        AxisVerdict {
            status: AxisStatus::Compatible,
            detail: UiText::new("compat.hardware.compatible"),
        }
    }
}

/// Eje DEPENDENCIAS de un paquete que casa con este equipo (T1.4C): las
/// comprobaciones de dependencias ya hechas. Agregación honesta: cualquier
/// `missing` rechaza («el usuario debe resolverlo»); sin rechazos, cualquier
/// `unknown` duda; todo lo demás (`satisfied` o `provisionable`: la app
/// prepara lo provisionable al instalar) es `compatible`. Sin comprobaciones
/// aplicables, el eje es `compatible` vacuamente (no se afirma nada que
/// comprobar).
fn evaluate_dependencies_axis(
    dependencies: &[super::dependencies::DependencyCheckResult],
) -> AxisVerdict {
    let mut missing: Vec<UiText> = Vec::new();
    let mut unknown: Vec<UiText> = Vec::new();
    for check in dependencies {
        use super::dependencies::DependencyStatus;
        match check.status {
            DependencyStatus::Missing => missing.push(check.simple_label.clone()),
            DependencyStatus::Unknown => unknown.push(check.simple_label.clone()),
            DependencyStatus::Satisfied | DependencyStatus::Provisionable => {}
        }
    }
    if !missing.is_empty() {
        AxisVerdict {
            status: AxisStatus::Incompatible,
            detail: UiText::new("compat.dependencies.missing").list("items", missing),
        }
    } else if !unknown.is_empty() {
        AxisVerdict {
            status: AxisStatus::Unverified,
            detail: UiText::new("compat.dependencies.unverified").list("items", unknown),
        }
    } else {
        AxisVerdict {
            status: AxisStatus::Compatible,
            detail: UiText::new("compat.dependencies.compatible"),
        }
    }
}

/// Estado GLOBAL de un paquete: el peor de sus dos ejes («Unknown nunca es
/// Compatible» se conserva: el global hereda la duda de cualquier eje).
fn global_package_status(hardware: &AxisVerdict, dependencies: &AxisVerdict) -> PackageStatus {
    use AxisStatus::*;
    match (hardware.status, dependencies.status) {
        (Incompatible, _) | (_, Incompatible) => PackageStatus::Incompatible,
        (Unverified, _) | (_, Unverified) => PackageStatus::Unverified,
        (Compatible, Compatible) => PackageStatus::Compatible,
    }
}

/// Paquete recomendado: el candidato `compatible` del primer paquete que
/// declara el manifiesto y, si varios assets son de ese paquete, el de versión
/// MÁS ALTA (T1.7B-1, corrección T1.7A-1: antes era el PRIMERO compatible en
/// orden de la API, y la release v0.2.29 de Strata publica dos controles
/// Windows —0.1.77 y 0.1.78— y el orden de la API nombra el 0.1.77, mientras
/// el `install-manifest.txt` oficial nombra el 0.1.78). Si no hay ninguno
/// compatible, el `unverified` de versión MÁS ALTA (con su estado declarado:
/// se informa, no se promete). Fuera de eso no se recomienda nada.
///
/// Criterio de versión (declarado): la versión parseada del nombre del asset
/// (primer número con componentes separados por puntos; ver
/// [`parse_asset_version`]), comparada NUMÉRICAMENTE componente a componente
/// (`0.1.10 > 0.1.9`; componentes ausentes equivalen a 0). Sin versión
/// reconocible el candidato queda ÚLTIMO (tras los que sí la tienen; entre
/// sí, en orden de la API). Empate de versión → orden de la API (gana el
/// primero). El estado manda antes que todo lo demás: ningún `unverified` se
/// recomienda habiendo un `compatible`.
///
/// Orden del manifiesto (T7, fase 2b): llama.cpp publica cuatro paquetes que
/// sirven a la vez para un mismo equipo (CUDA 13, CUDA 12, Vulkan, procesador)
/// y el manifiesto los declara de mejor a peor. El número del nombre no
/// decide entre ellos («cuda-12.4» no es una versión del motor).
fn recommend(assets: &[PackageEvaluation]) -> Option<PackageRecommendation> {
    let candidates = |status: PackageStatus| {
        assets
            .iter()
            .enumerate()
            .filter(|(_, evaluation)| {
                evaluation.status == status && evaluation.package_index.is_some()
            })
            .collect::<Vec<(usize, &PackageEvaluation)>>()
    };
    let mut chosen = candidates(PackageStatus::Compatible);
    if chosen.is_empty() {
        chosen = candidates(PackageStatus::Unverified);
    }
    newest_package(chosen)
}

/// T6 (1c): paquete instalable «de todos modos» (ver
/// [`ReleaseCompatibility::installable_anyway`]): hardware rechazado y
/// dependencias en regla.
fn installable_anyway(assets: &[PackageEvaluation]) -> Option<PackageRecommendation> {
    let axis = |verdict: &Option<AxisVerdict>| verdict.as_ref().map(|axis| axis.status);
    let candidates: Vec<(usize, &PackageEvaluation)> = assets
        .iter()
        .enumerate()
        .filter(|(_, evaluation)| {
            evaluation.package_index.is_some()
                && axis(&evaluation.hardware) == Some(AxisStatus::Incompatible)
                && axis(&evaluation.dependencies) == Some(AxisStatus::Compatible)
        })
        .collect();
    newest_package(candidates)
}

/// De los candidatos del primer paquete declarado, el de versión más alta
/// (criterio declarado en [`recommend`]); en empate, el primero de la lista.
fn newest_package(candidates: Vec<(usize, &PackageEvaluation)>) -> Option<PackageRecommendation> {
    let first = candidates
        .iter()
        .filter_map(|(_, evaluation)| evaluation.package_index)
        .min()?;
    let chosen = candidates
        .into_iter()
        .filter(|(_, evaluation)| evaluation.package_index == Some(first))
        .min_by(|(_index_a, a), (_index_b, b)| {
            use std::cmp::Ordering;
            match (
                parse_asset_version(&a.asset_name),
                parse_asset_version(&b.asset_name),
            ) {
                (Some(version_a), Some(version_b)) => {
                    compare_version_parts(&version_a, &version_b).reverse()
                } // la versión MÁS ALTA es «menor» para min_by
                (Some(_), None) => Ordering::Less, // con versión gana a sin versión
                (None, Some(_)) => Ordering::Greater, // sin versión queda último
                // Sin versión ninguna de las dos: empatan y `min_by` conserva el
                // PRIMERO (orden de la API).
                (None, None) => Ordering::Equal,
            }
        })?;
    Some(PackageRecommendation {
        asset_name: chosen.1.asset_name.clone(),
        package_index: first,
        // Los pone `evaluate_release`, que tiene la release delante.
        companions: Vec::new(),
        status: chosen.1.status,
        detail: chosen.1.detail.clone(),
    })
}

/// Versión parseada de un nombre de asset: el PRIMER número con componentes
/// separados por puntos (`0.7.1`, `0.1.78`, `0.1.75.2`); el prefijo `v` no
/// forma parte (`basalt-v0.7.1-…` → `0.7.1`). Cada componente se parsea como
/// `u64`; un componente que desborda hace que ese token NO sea versión
/// reconocible (se sigue buscando el siguiente; si no lo hay, `None`).
/// `None` = sin versión reconocible en el nombre (el candidato queda último:
/// ver [`recommend`]).
fn parse_asset_version(asset_name: &str) -> Option<Vec<u64>> {
    let bytes = asset_name.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        // Inicio de un candidato: recolecta el token completo (dígitos y
        // puntos; un token que ACABE en punto no es un número de versión).
        let start = index;
        let mut end = index;
        let mut saw_dot = false;
        while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
            if bytes[end] == b'.' {
                saw_dot = true;
            }
            end += 1;
        }
        let token = &asset_name[start..end];
        // Un token que ACABE en punto no es un número de versión (el punto
        // pertenecía al nombre, p. ej. «x64.zip»: «64.» no es versión).
        if saw_dot && !token.ends_with('.') {
            let parts: Option<Vec<u64>> = token
                .split('.')
                .map(|part| part.parse::<u64>().ok())
                .collect();
            if let Some(parts) = parts {
                if !parts.is_empty() {
                    return Some(parts);
                }
            }
        }
        index = end.max(start + 1);
    }
    None
}

/// Comparación NUMÉRICA componente a componente de dos versiones parseadas
/// (`0.1.10 > 0.1.9`; `0.1.78 > 0.1.77`). Componentes ausentes equivalen a
/// cero (`0.1` = `0.1.0`).
fn compare_version_parts(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let length = a.len().max(b.len());
    for index in 0..length {
        let left = a.get(index).copied().unwrap_or(0);
        let right = b.get(index).copied().unwrap_or(0);
        match left.cmp(&right) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    Ordering::Equal
}

/// Construye el panorama completo de un motor: requisitos evaluados una vez
/// (no dependen de la release) + comprobación de dependencias (T1.4C) +
/// evaluación de cada release del catálogo. Función pura (la composición del
/// evaluador para el comando IPC): las dependencias ya vienen comprobadas
/// ([`super::dependencies::evaluate_dependencies`]) y los avisos de su
/// búsqueda vienen recolectados.
pub fn build_overview(
    engine_id: &str,
    manifest: &EngineManifest,
    facts: &SystemFacts,
    dependencies: &[super::dependencies::DependencyCheckResult],
    dependency_notes: &[UiText],
    releases: &[CatalogRelease],
) -> CompatibilityOverview {
    CompatibilityOverview {
        engine_id: engine_id.to_string(),
        schema_version: manifest.schema_version,
        applies_to_min: manifest.applies_to.min_version.clone(),
        applies_to_max: manifest.applies_to.max_version.clone(),
        facts: facts.clone(),
        requirements: evaluate_requirements(manifest, facts, dependencies),
        dependencies: dependencies.to_vec(),
        dependency_notes: dependency_notes.to_vec(),
        releases: releases
            .iter()
            .map(|release| evaluate_release(manifest, facts, release, dependencies))
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Comando IPC
// ---------------------------------------------------------------------------

/// Comando IPC: compatibilidad del catálogo conservado de un motor con este
/// equipo (T1.4A + sondeo real de T1.4B). Solo lectura y SIN red: lee el
/// estado conservado del catálogo (T1.3) y lo evalúa contra el manifiesto
/// incorporado del motor y los hechos del sistema de este equipo —sonreados
/// bajo demanda y conservados en memoria ([`crate::system`])—. Nunca descarga
/// paquetes: lo que no tiene hecho verificable se declara desconocido.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_compatibility(
    app: tauri::AppHandle,
    cache: State<'_, CatalogCache>,
    facts_cache: State<'_, SystemFactsCache>,
    engine_id: String,
) -> Result<CompatibilityOverview, UiText> {
    // Resolución del motor en el registro (misma vía que el catálogo):
    // rechazo explícito, nunca selección silenciosa.
    let id = EngineId::parse(&engine_id).map_err(|_| {
        UiText::new("compat.error.invalidEngineId").text("engine", engine_id.to_string())
    })?;
    let registry = EngineRegistry::builtin();
    let definition: EngineDefinition = registry
        .get(&id)
        .ok_or_else(|| {
            UiText::new("compat.error.unknownEngine").text("engine", engine_id.to_string())
        })?
        .clone();

    // Manifiesto incorporado del motor: sin él no se evalúa nada (no se
    // improvisan paquetes ni requisitos).
    let manifest = match super::manifest::load_builtin(definition.id.as_str()) {
        Ok(Some(manifest)) => manifest,
        Ok(None) => {
            return Err(UiText::new("compat.error.noManifest")
                .text("engine", definition.display_name.to_string()));
        }
        Err(error) => {
            return Err(UiText::new("compat.error.invalidManifest")
                .text("engine", definition.display_name.to_string())
                .text("error", error.to_string()));
        }
    };

    // Hechos de este equipo: lo leído hace un momento o un sondeo real
    // bajo demanda (spawn_blocking). Lo desconocido queda
    // declarado como tal (fallos parciales con motivo, nunca error global).
    let facts = crate::system::ipc::resolve_system_facts(&app, &facts_cache, false)
        .await?
        .facts;
    // Releases conservadas del catálogo (SIN red).
    let releases = cache.cached_releases(definition.id.as_str());

    // Comprobación de dependencias del EQUIPO (T1.4C): el MISMO contexto que
    // consume el instalador (T1.5A) vía [`machine_dependency_context`] —una
    // sola fuente de verdad para ambos consumidores—.
    let (dependencies, dependency_notes) = machine_dependency_context(&manifest, &facts).await?;

    Ok(build_overview(
        definition.id.as_str(),
        &manifest,
        &facts,
        &dependencies,
        &dependency_notes,
        &releases,
    ))
}

/// Contexto de dependencias del EQUIPO compartido por los consumidores de la
/// evaluación de compatibilidad: búsqueda de las bibliotecas compartidas
/// declaradas por el manifiesto en las rutas de búsqueda sonreadas (E/S
/// acotada fuera del hilo del runtime) + evaluación pura. Las dependencias de
/// INSTALACIÓN son `provisionable` (el paquete todavía no está instalado: la
/// app las prepara al instalar, T1.5).
///
/// Lo consumen `engine_compatibility` (T1.4A/T1.4C) y el instalador (T1.5A):
/// una sola fuente de verdad para ambos —el veredicto de compatibilidad que
/// ve la interfaz es el mismo que revalida la instalación—.
pub async fn machine_dependency_context(
    manifest: &EngineManifest,
    facts: &SystemFacts,
) -> Result<(Vec<super::dependencies::DependencyCheckResult>, Vec<UiText>), UiText> {
    let patterns = shared_library_patterns(manifest);
    let facts_for_scan = facts.clone();
    let (machine_libraries, dependency_notes) = tauri::async_runtime::spawn_blocking(move || {
        let mut notes = Vec::new();
        let hits = super::dependencies::find_shared_libraries(
            &patterns,
            &facts_for_scan.library_search_directories,
            &mut notes,
        );
        #[cfg(windows)]
        let hits = super::dependencies::usable_libraries(&patterns, true, hits, &mut notes);
        (hits, notes)
    })
    .await
    .map_err(|error| {
        UiText::new("compat.error.librarySearchFailed").text("error", error.to_string())
    })?;
    let dependencies =
        super::dependencies::evaluate_dependencies(manifest, facts, &machine_libraries, None);
    Ok((dependencies, dependency_notes))
}

/// Patrones glob de las comprobaciones `sharedLibrary` del manifiesto
/// (deduplicados, en orden declarativo): lo que se busca en las rutas de
/// bibliotecas del equipo.
fn shared_library_patterns(manifest: &EngineManifest) -> Vec<String> {
    let mut patterns: Vec<String> = Vec::new();
    for requirement in &manifest.requirements {
        if requirement.kind != RequirementKind::RuntimeDependency {
            continue;
        }
        if let Some(super::manifest::DependencyCheck::SharedLibrary {
            patterns: declared, ..
        }) = requirement.check.as_ref()
        {
            for pattern in declared {
                if !patterns.contains(pattern) {
                    patterns.push(pattern.clone());
                }
            }
        }
    }
    patterns
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("compat.scope.all", &[]),
    UiCode::new("compat.scope.platform", &[("platform", ParamKind::Text)]),
    UiCode::new("compat.resource.totalRam", &[]),
    UiCode::new("compat.resource.freeDisk", &[]),
    UiCode::new(
        "compat.machine.known",
        &[("os", ParamKind::Text), ("arch", ParamKind::Text)],
    ),
    UiCode::new("compat.machine.unknownArch", &[("os", ParamKind::Text)]),
    UiCode::new("compat.machine.unknownOs", &[("arch", ParamKind::Text)]),
    UiCode::new("compat.machine.unknown", &[]),
    UiCode::new(
        "compat.gpu.named",
        &[
            ("name", ParamKind::Text),
            ("clauses", ParamKind::UiTextList),
        ],
    ),
    UiCode::new("compat.gpu.unnamed", &[("clauses", ParamKind::UiTextList)]),
    UiCode::new("compat.axis.requirement", &[("id", ParamKind::Text)]),
    UiCode::new("compat.axis.accelerator", &[("detail", ParamKind::UiText)]),
    UiCode::new(
        "compat.requirement.notApplicable",
        &[("scope", ParamKind::UiText), ("machine", ParamKind::UiText)],
    ),
    UiCode::new(
        "compat.requirement.scopeUnknown",
        &[("scope", ParamKind::UiText)],
    ),
    UiCode::new(
        "compat.requirement.osMet",
        &[("version", ParamKind::Text), ("minimum", ParamKind::Text)],
    ),
    UiCode::new(
        "compat.requirement.osNotMet",
        &[("version", ParamKind::Text), ("minimum", ParamKind::Text)],
    ),
    UiCode::new(
        "compat.requirement.osNotComparable",
        &[("version", ParamKind::Text), ("minimum", ParamKind::Text)],
    ),
    UiCode::new("compat.requirement.osUnknown", &[]),
    UiCode::new(
        "compat.requirement.cpuMet",
        &[("extension", ParamKind::Text)],
    ),
    UiCode::new(
        "compat.requirement.cpuNotMet",
        &[("extension", ParamKind::Text)],
    ),
    UiCode::new("compat.requirement.cpuUndeclared", &[]),
    UiCode::new(
        "compat.requirement.resourceMet",
        &[
            ("resource", ParamKind::UiText),
            ("actual", ParamKind::Int),
            ("required", ParamKind::Int),
        ],
    ),
    UiCode::new(
        "compat.requirement.resourceNotMet",
        &[
            ("resource", ParamKind::UiText),
            ("actual", ParamKind::Int),
            ("required", ParamKind::Int),
        ],
    ),
    UiCode::new(
        "compat.requirement.resourceUnknown",
        &[
            ("required", ParamKind::Int),
            ("resource", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "compat.requirement.resourceUndeclared",
        &[("resource", ParamKind::UiText)],
    ),
    UiCode::new("compat.requirement.dependencyUnchecked", &[]),
    UiCode::new("compat.accelerator.notNvidia", &[]),
    UiCode::new("compat.accelerator.noNvidiaGpu", &[]),
    UiCode::new("compat.accelerator.noRadeon", &[]),
    UiCode::new(
        "compat.gpu.architectureNotCovered",
        &[("architecture", ParamKind::Text)],
    ),
    UiCode::new("compat.gpu.architectureUnknown", &[]),
    UiCode::new("compat.accelerator.gpusNotProbed", &[]),
    UiCode::new(
        "compat.accelerator.someMeet",
        &[("clauses", ParamKind::UiTextList)],
    ),
    UiCode::new(
        "compat.accelerator.noneConfirmed",
        &[("clauses", ParamKind::UiTextList)],
    ),
    UiCode::new(
        "compat.accelerator.noneMeet",
        &[("clauses", ParamKind::UiTextList)],
    ),
    UiCode::new(
        "compat.gpu.capabilityBelow",
        &[
            ("capability", ParamKind::Text),
            ("minimum", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "compat.gpu.capabilityNewer",
        &[
            ("capability", ParamKind::Text),
            ("maximum", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "compat.gpu.capabilityNotComparable",
        &[
            ("capability", ParamKind::Text),
            ("minimum", ParamKind::Text),
        ],
    ),
    UiCode::new("compat.gpu.capabilityUnreported", &[]),
    UiCode::new(
        "compat.gpu.driverBelow",
        &[("api", ParamKind::Int), ("minimum", ParamKind::Int)],
    ),
    UiCode::new("compat.gpu.driverUnreported", &[]),
    UiCode::new("compat.gpu.meets", &[]),
    UiCode::new("compat.asset.outOfRange", &[]),
    UiCode::new("compat.asset.noPackage", &[]),
    UiCode::new("compat.asset.companion", &[("name", ParamKind::Text)]),
    UiCode::new(
        "compat.asset.companionMissing",
        &[("pattern", ParamKind::Text)],
    ),
    UiCode::new(
        "compat.asset.machineUnknown",
        &[("os", ParamKind::Text), ("arch", ParamKind::Text)],
    ),
    UiCode::new(
        "compat.asset.otherPlatform",
        &[
            ("os", ParamKind::Text),
            ("arch", ParamKind::Text),
            ("machine", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "compat.asset.matches",
        &[
            ("os", ParamKind::Text),
            ("arch", ParamKind::Text),
            ("hardware", ParamKind::UiText),
            ("dependencies", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "compat.hardware.incompatible",
        &[("items", ParamKind::UiTextList)],
    ),
    UiCode::new(
        "compat.hardware.unverified",
        &[("items", ParamKind::UiTextList)],
    ),
    UiCode::new("compat.hardware.compatible", &[]),
    UiCode::new(
        "compat.dependencies.missing",
        &[("items", ParamKind::UiTextList)],
    ),
    UiCode::new(
        "compat.dependencies.unverified",
        &[("items", ParamKind::UiTextList)],
    ),
    UiCode::new("compat.dependencies.compatible", &[]),
    UiCode::new(
        "compat.error.invalidEngineId",
        &[("engine", ParamKind::Text)],
    ),
    UiCode::new("compat.error.unknownEngine", &[("engine", ParamKind::Text)]),
    UiCode::new("compat.error.noManifest", &[("engine", ParamKind::Text)]),
    UiCode::new(
        "compat.error.invalidManifest",
        &[("engine", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "compat.error.librarySearchFailed",
        &[("error", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::manifest::load_builtin;
    use crate::engines::registry::basalt_id;

    // -----------------------------------------------------------------------
    // Fixtures (catálogo y hechos sintéticos; ninguna prueba toca la red)
    // -----------------------------------------------------------------------

    /// Hechos de una máquina Windows x64 con AVX2 (la de referencia del
    /// proyecto): hechos sintéticos, no los de la máquina de pruebas. Sin
    /// sondeo de GPU: la detección NVIDIA NO concluyó (campos de sondeo =
    /// desconocidos declarados).
    fn facts_windows_x64() -> SystemFacts {
        SystemFacts {
            os: Some(Os::Windows),
            os_version: None,
            arch: Some(Arch::X64),
            cpu_extensions: vec![super::super::manifest::CpuExtension::Avx2],
            ..crate::engines::system_facts::current()
        }
    }

    /// Hechos con versión de SO sonreada (T1.4B): la forma comparable de
    /// Windows es «10.0.{build}» (ver la política en `crate::system::real`).
    fn facts_windows_x64_con_so(version: &str) -> SystemFacts {
        SystemFacts {
            os_version: Some(version.to_string()),
            ..facts_windows_x64()
        }
    }

    fn asset(name: &str) -> CatalogAsset {
        CatalogAsset {
            // Identificador determinista a partir del nombre (los tests no
            // dependen de identificadores reales de la fuente).
            asset_id: 853_000_000 + name.bytes().map(u64::from).sum::<u64>(),
            name: name.to_string(),
            size_bytes: Some(113_947_537),
            download_url: format!("https://example.invalid/{name}"),
            digest: None,
            platform: None,
        }
    }

    fn release(
        id: u64,
        tag: &str,
        version: Option<&str>,
        assets: Vec<CatalogAsset>,
    ) -> CatalogRelease {
        CatalogRelease {
            id,
            tag: tag.to_string(),
            name: None,
            version: version.map(str::to_string),
            published_at_ms: Some(1_700_000_000_000),
            channel: super::super::catalog::ReleaseChannel::Stable,
            compatibility: super::super::registry::CapabilitySupport::Unknown,
            assets,
        }
    }

    fn basalt_manifest() -> EngineManifest {
        load_builtin("basalt")
            .expect("la carga no falla")
            .expect("Basalt tiene manifiesto")
    }

    // -----------------------------------------------------------------------
    // llama.cpp (T7, 2b): varios paquetes para el mismo equipo
    // -----------------------------------------------------------------------

    /// Los paquetes de Windows x64 de la compilación b13368 que cuentan aquí,
    /// en el orden de la API (alfabético), con uno que no se ofrece.
    fn llama_release() -> CatalogRelease {
        release(
            1,
            "b13368",
            Some("1.2.0"),
            [
                "cudart-llama-bin-win-cuda-12.4-x64.zip",
                "cudart-llama-bin-win-cuda-13.5-x64.zip",
                "llama-b13368-bin-win-cpu-x64.zip",
                "llama-b13368-bin-win-cuda-12.4-x64.zip",
                "llama-b13368-bin-win-cuda-13.5-x64.zip",
                "llama-b13368-bin-win-rocm-10.0-x64.zip",
                "llama-b13368-bin-win-sycl-x64.zip",
                "llama-b13368-bin-win-vulkan-x64.zip",
            ]
            .map(asset)
            .to_vec(),
        )
    }

    fn llama_choice(facts: &SystemFacts, release: &CatalogRelease) -> PackageRecommendation {
        let manifest = load_builtin("llama-cpp")
            .expect("la carga no falla")
            .expect("llama.cpp tiene manifiesto");
        evaluate_release(&manifest, facts, release, &[])
            .recommended
            .expect("siempre hay un paquete para Windows x64")
    }

    /// Equipo Windows 10+ con una tarjeta NVIDIA (o ninguna).
    fn llama_facts(card: Option<(&str, u32)>) -> SystemFacts {
        let mut facts = facts_rtx_3060();
        facts.os_version = Some("10.0.26100".to_string());
        match card {
            Some((capability, api)) => {
                facts.gpus.truncate(1);
                facts.gpus[0].compute_capability = Some(capability.to_string());
                facts.gpus[0].cuda_driver_api = Some(api);
            }
            None => facts.gpus.clear(),
        }
        facts
    }

    /// Una AMD como la da Windows. `None` = de arquitectura desconocida.
    fn radeon(architecture: Option<&str>) -> GpuFacts {
        GpuFacts {
            vendor: GpuVendor::Amd,
            compute_capability: None,
            cuda_driver_api: None,
            architecture: architecture.map(str::to_string),
            ..llama_facts(Some(("8.6", 13))).gpus.remove(0)
        }
    }

    #[test]
    fn a_una_radeon_se_le_da_rocm_si_se_ha_compilado_para_ella() {
        let release = llama_release();
        let mut in_cpu = radeon(Some("gfx1036"));
        in_cpu.memory_kind = GpuMemoryKind::Unified;
        let geforce = || llama_facts(Some(("8.6", 13))).gpus.remove(0);
        for (gpus, expected) in [
            (vec![radeon(Some("gfx1032"))], "rocm-10.0"),
            (vec![radeon(Some("gfx1201"))], "rocm-10.0"),
            // La del procesador al lado no estorba.
            (vec![in_cpu.clone(), radeon(Some("gfx1030"))], "rocm-10.0"),
            // Anterior a RDNA, o que ForJalAI no conoce: lo que vale para cualquiera.
            (vec![radeon(Some("gfx906"))], "vulkan"),
            (vec![radeon(None)], "vulkan"),
            // Solo la del procesador: con ella no se ha probado ROCm.
            (vec![in_cpu], "vulkan"),
            // Con una NVIDIA al lado, la NVIDIA.
            (vec![radeon(Some("gfx1032")), geforce()], "cuda-13.5"),
        ] {
            let facts = SystemFacts {
                gpus: gpus.clone(),
                ..llama_facts(None)
            };
            let choice = llama_choice(&facts, &release);
            assert_eq!(
                choice.asset_name,
                format!("llama-b13368-bin-win-{expected}-x64.zip"),
                "{gpus:?}"
            );
            assert_eq!(choice.status, PackageStatus::Compatible);
        }
        // Y a una NVIDIA nunca se le da el de AMD.
        let facts = llama_facts(Some(("8.6", 13)));
        let manifest = load_builtin("llama-cpp").unwrap().unwrap();
        let verdict = evaluate_release(&manifest, &facts, &release, &[])
            .assets
            .into_iter()
            .find(|asset| asset.asset_name.contains("rocm"))
            .expect("está en la lista");
        assert_eq!(verdict.status, PackageStatus::Incompatible);
    }

    #[test]
    fn cada_tarjeta_recibe_su_paquete_de_llama_cpp() {
        let release = llama_release();
        for (card, expected) in [
            // RTX 30, 40 y 50 con driver al día.
            (Some(("8.6", 13)), "cuda-13.5"),
            (Some(("8.9", 13)), "cuda-13.5"),
            (Some(("12.0", 13)), "cuda-13.5"),
            // RTX 30 con driver antiguo, GTX 10 y RTX 20.
            (Some(("8.6", 12)), "cuda-12.4"),
            (Some(("6.1", 12)), "cuda-12.4"),
            (Some(("7.5", 13)), "cuda-12.4"),
            // Driver que no llega a CUDA 12, tarjeta demasiado antigua, más
            // nueva que lo documentado, y ninguna NVIDIA.
            (Some(("8.6", 11)), "vulkan"),
            (Some(("3.5", 11)), "vulkan"),
            (Some(("13.0", 14)), "vulkan"),
            (None, "vulkan"),
        ] {
            let choice = llama_choice(&llama_facts(card), &release);
            assert_eq!(
                choice.asset_name,
                format!("llama-b13368-bin-win-{expected}-x64.zip"),
                "{card:?}"
            );
            assert_eq!(choice.status, PackageStatus::Compatible, "{card:?}");
            let libraries: Vec<String> = expected
                .starts_with("cuda")
                .then(|| format!("cudart-llama-bin-win-{expected}-x64.zip"))
                .into_iter()
                .collect();
            assert_eq!(choice.companions, libraries, "{card:?}");
        }
    }

    /// Sus programas necesitan el runtime de Visual C++, que el paquete no
    /// trae: sin él no se ofrece, y se dice qué instalar.
    #[test]
    fn sin_el_runtime_de_visual_cpp_se_dice_que_instalar() {
        use crate::engines::dependencies::{LibraryHit, evaluate_dependencies};
        let manifest = load_builtin("llama-cpp").unwrap().unwrap();
        let facts = llama_facts(Some(("8.6", 13)));
        let hits =
            ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"].map(|name| LibraryHit {
                pattern: name.to_string(),
                file_name: name.to_string(),
                directory: "C:\\Windows\\System32".to_string(),
            });
        let recommended = |found: &[LibraryHit]| {
            let checks = evaluate_dependencies(&manifest, &facts, found, None);
            let guidance = checks[0].guidance.as_ref().map(|text| text.code);
            let release = evaluate_release(&manifest, &facts, &llama_release(), &checks);
            (guidance, release.recommended.is_some())
        };
        assert_eq!(recommended(&hits), (None, true));
        assert_eq!(
            recommended(&hits[..2]),
            (Some("dependency.guidance.visualCpp"), false)
        );
    }

    #[test]
    fn sin_sus_bibliotecas_el_paquete_de_cuda_no_se_ofrece() {
        let mut release = llama_release();
        release
            .assets
            .retain(|asset| asset.name != "cudart-llama-bin-win-cuda-13.5-x64.zip");
        let facts = llama_facts(Some(("8.6", 13)));
        assert_eq!(
            llama_choice(&facts, &release).asset_name,
            "llama-b13368-bin-win-cuda-12.4-x64.zip"
        );
        // Y las bibliotecas no son un paquete suelto: se dice de quién son.
        let manifest = load_builtin("llama-cpp").unwrap().unwrap();
        let evaluated = evaluate_release(&manifest, &facts, &release, &[]);
        let detail = |name: &str| {
            let found = evaluated.assets.iter().find(|a| a.asset_name == name);
            found.expect("evaluado").detail.code
        };
        assert_eq!(
            detail("cudart-llama-bin-win-cuda-12.4-x64.zip"),
            "compat.asset.companion"
        );
        assert_eq!(
            detail("llama-b13368-bin-win-cuda-13.5-x64.zip"),
            "compat.asset.companionMissing"
        );
    }

    fn basalt_release_v071() -> CatalogRelease {
        release(
            471_621_045,
            "v0.7.1",
            Some("0.7.1"),
            vec![
                asset("basalt-v0.7.1-windows-x64.zip"),
                asset("basalt-v0.7.1-linux-x64.tar.gz"),
                asset("basalt-v0.7.1-linux-arm64.tar.gz"),
            ],
        )
    }

    // -----------------------------------------------------------------------
    // Evaluación pura de una release (Basalt real)
    // -----------------------------------------------------------------------

    #[test]
    fn basalt_en_windows_x64_recomienda_el_paquete_windows_con_veredicto_por_ejes() {
        let manifest = basalt_manifest();
        // Máquina de referencia SIN sondeo de GPU: la detección NVIDIA no
        // concluyó (T1.4B: sin NVML sondeado no se afirma nada).
        let facts = facts_windows_x64();
        let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);

        assert!(result.version_recognized);
        assert!(result.in_range, "0.7.1 está en [0.6.2, abierto)");
        assert_eq!(result.assets.len(), 3);

        // El asset Windows x64 casa con el paquete declarado (índice 0) y
        // coincide con la plataforma de este equipo. Dos ejes (T1.4B +
        // T1.4C):
        // - hardware: sin GPUs sondeadas y detección no concluyente → sin
        //   verificar (NUNCA rechazado por ausencia).
        // - dependencias: SIN comprobaciones en este test (vacías): el eje es
        //   compatible vacuamente («no se afirma nada que comprobar»); lo que
        //   impide el veredicto global es el hardware.
        let windows = &result.assets[0];
        assert_eq!(windows.asset_name, "basalt-v0.7.1-windows-x64.zip");
        assert_eq!(windows.package_index, Some(0));
        assert_eq!(windows.status, PackageStatus::Unverified);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert_eq!(hardware.status, AxisStatus::Unverified);
        assert!(
            hardware.detail.has("compat.accelerator.gpusNotProbed"),
            "declara el límite del sondeo de GPU: {}",
            hardware.detail
        );
        let dependencies = windows.dependencies.as_ref().expect("eje dependencias");
        assert_eq!(dependencies.status, AxisStatus::Compatible);
        assert!(
            dependencies.detail.has("compat.dependencies.compatible"),
            "sin comprobaciones: el eje lo declara: {}",
            dependencies.detail
        );

        // Los packages Linux son de otra plataforma (conocida y distinta):
        // ningún eje tiene veredicto que dar.
        assert_eq!(result.assets[1].status, PackageStatus::OtherPlatform);
        assert_eq!(result.assets[2].status, PackageStatus::OtherPlatform);
        assert_eq!(result.assets[1].package_index, Some(1));
        assert_eq!(result.assets[2].package_index, Some(2));
        assert!(result.assets[1].hardware.is_none());
        assert!(result.assets[1].dependencies.is_none());

        // Recomendado: el único paquete de la plataforma de este equipo, con
        // su estado declarado (se informa, no se promete).
        let recommended = result.recommended.as_ref().expect("hay recomendado");
        assert_eq!(recommended.asset_name, "basalt-v0.7.1-windows-x64.zip");
        assert_eq!(recommended.package_index, 0);
        assert_eq!(recommended.status, PackageStatus::Unverified);
    }

    #[test]
    fn una_release_fuera_de_rango_no_se_respalda() {
        let manifest = basalt_manifest();
        let facts = facts_windows_x64();
        // 0.5.7 es anterior al mínimo del manifiesto (0.6.2).
        let old = release(
            1,
            "v0.5.7",
            Some("0.5.7"),
            vec![asset("basalt-v0.5.7-windows-x64.zip")],
        );
        let result = evaluate_release(&manifest, &facts, &old, &[]);
        assert!(result.version_recognized);
        assert!(!result.in_range);
        assert_eq!(result.assets[0].status, PackageStatus::OutOfManifestRange);
        assert!(result.recommended.is_none());
    }

    #[test]
    fn una_version_no_analyzable_no_se_respalda() {
        let manifest = basalt_manifest();
        let facts = facts_windows_x64();
        let weird = release(
            2,
            "no-es-version",
            None,
            vec![asset("basalt-vX-windows-x64.zip")],
        );
        let result = evaluate_release(&manifest, &facts, &weird, &[]);
        assert!(!result.version_recognized);
        assert!(!result.in_range);
        assert_eq!(result.assets[0].status, PackageStatus::OutOfManifestRange);
        assert!(result.recommended.is_none());
    }

    #[test]
    fn un_asset_sin_paquete_declarado_se_declara() {
        let manifest = basalt_manifest();
        let facts = facts_windows_x64();
        let strange = release(
            3,
            "v0.7.1",
            Some("0.7.1"),
            vec![asset("basalt-v0.7.1-windows-x64.zip.exe")],
        );
        let result = evaluate_release(&manifest, &facts, &strange, &[]);
        assert!(result.in_range);
        assert_eq!(result.assets[0].package_index, None);
        assert_eq!(result.assets[0].status, PackageStatus::NoPackage);
        assert!(result.recommended.is_none());
    }

    #[test]
    fn con_el_so_de_la_maquina_desconocido_no_se_afirma_plataforma() {
        let manifest = basalt_manifest();
        let facts = SystemFacts {
            os: None,
            ..facts_windows_x64()
        };
        let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);
        // El asset Windows casa con un paquete, pero el SO de este equipo se
        // desconoce: no puede determinarse (nunca se afirma plataforma).
        assert_eq!(result.assets[0].package_index, Some(0));
        assert_eq!(result.assets[0].status, PackageStatus::MachineUnknown);
        assert!(result.recommended.is_none());
    }

    #[test]
    fn la_comparacion_de_rangos_es_numerica() {
        let manifest = basalt_manifest();
        let facts = facts_windows_x64();
        // 0.10.0 > 0.9.0 numéricamente: dentro del rango [0.6.2, abierto).
        let next = release(4, "v0.10.0", Some("0.10.0"), vec![]);
        let result = evaluate_release(&manifest, &facts, &next, &[]);
        assert!(
            result.in_range,
            "0.10.0 > 0.9.0: nunca comparación lexicográfica"
        );
    }

    // -----------------------------------------------------------------------
    // Evaluación de requisitos
    // -----------------------------------------------------------------------

    #[test]
    fn los_requisitos_de_basalt_se_evaluan_con_trazabilidad_en_windows() {
        let manifest = basalt_manifest();
        let facts = facts_windows_x64();
        let evaluations = evaluate_requirements(&manifest, &facts, &[]);
        assert_eq!(evaluations.len(), 8);
        let by_id = |id: &str| evaluations.iter().find(|e| e.id == id).expect("presente");

        // Versión mínima de Windows: aplicable (máquina Windows) pero sin
        // hecho de versión de SO en T1.4A → desconocido (no rechazado).
        let windows_os = by_id("windows-os-minimum");
        assert_eq!(windows_os.status, RequirementStatus::Unknown);
        assert_eq!(windows_os.kind, RequirementKind::OsVersion);
        assert!(windows_os.evidence_source.is_some(), "trazabilidad");
        assert!(!windows_os.assumed);

        // AVX2 acotado a linux x64: no aplicable a una máquina Windows.
        let avx2 = by_id("linux-x64-avx2");
        assert_eq!(avx2.status, RequirementStatus::NotApplicable);

        // Dependencias de runtime SIN resultado de comprobación (el catálogo
        // aún no comprobó): desconocidas, nunca afirmadas.
        assert_eq!(
            by_id("cuda-13-runtime-libraries-windows").status,
            RequirementStatus::Unknown
        );
        assert_eq!(
            by_id("cuda-13-runtime-libraries-linux").status,
            RequirementStatus::NotApplicable
        );
        assert_eq!(by_id("python-base").status, RequirementStatus::Unknown);
        assert_eq!(by_id("python-venv").status, RequirementStatus::Unknown);
        assert_eq!(
            by_id("python-requirements").status,
            RequirementStatus::Unknown
        );
        // glibc acotado a linux: no aplicable a Windows.
        assert_eq!(
            by_id("linux-glibc-libstdcxx").status,
            RequirementStatus::NotApplicable
        );
    }

    /// Manifiesto sintético con requisitos de extensión de CPU para probar
    /// cumplimiento y rechazo con hechos definitorios.
    fn cpu_manifest() -> EngineManifest {
        serde_json::from_str(
            r#"{
            "schemaVersion": 1,
            "engineId": "motor-prueba",
            "appliesTo": {},
            "packages": [
                { "namePattern": "motor-v*-windows-x64.zip", "os": "windows", "arch": "x64",
                  "entrypoint": "bin/motor.exe", "archiveKind": "zip" },
                { "namePattern": "motor-v*-windows-x64-lite.zip", "os": "windows", "arch": "x64",
                  "entrypoint": "bin/motor-lite.exe", "archiveKind": "zip" }
            ],
            "requirements": [
                { "id": "necesita-avx2", "kind": "cpuExtension", "extension": "avx2",
                  "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
            ]
        }"#,
        )
        .expect("manifiesto sintético válido")
    }

    #[test]
    fn una_extension_de_cpu_se_evalua_con_deteccion_definitoria() {
        let manifest = cpu_manifest();
        // Máquina x64 CON AVX2: cumplido.
        let con = facts_windows_x64();
        let evaluations = evaluate_requirements(&manifest, &con, &[]);
        assert_eq!(evaluations[0].status, RequirementStatus::Met);

        // Máquina x64 SIN AVX2: rechazado (detección definitiva en x86).
        let sin = SystemFacts {
            cpu_extensions: Vec::new(),
            ..con.clone()
        };
        let evaluations = evaluate_requirements(&manifest, &sin, &[]);
        assert_eq!(evaluations[0].status, RequirementStatus::NotMet);
    }

    #[test]
    fn un_alcance_con_hecho_desconocido_no_descarta_el_requisito() {
        let manifest = cpu_manifest();
        // Requisito sin alcance (aplica a todos) + máquina con SO
        // desconocido: el requisito se evalúa por su hecho (extensiones).
        let facts = SystemFacts {
            os: None,
            ..facts_windows_x64()
        };
        let evaluations = evaluate_requirements(&manifest, &facts, &[]);
        assert_eq!(evaluations[0].status, RequirementStatus::Met);

        // Requisito acotado a Windows + SO desconocido: no puede descartarse
        // la aplicabilidad → desconocido.
        let scoped: EngineManifest = serde_json::from_str(
            r#"{
            "schemaVersion": 1,
            "engineId": "motor-prueba",
            "appliesTo": {},
            "packages": [
                { "namePattern": "motor-v*-windows-x64.zip", "os": "windows", "arch": "x64",
                  "entrypoint": "bin/motor.exe", "archiveKind": "zip" }
            ],
            "requirements": [
                { "id": "solo-windows", "kind": "osVersion", "minVersion": "10.0.18362",
                  "scope": { "os": "windows" },
                  "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
            ]
        }"#,
        )
        .expect("manifiesto acotado válido");
        let evaluations = evaluate_requirements(&scoped, &facts, &[]);
        assert_eq!(evaluations[0].status, RequirementStatus::Unknown);
    }

    // -----------------------------------------------------------------------
    // Recomendación y aceleradores
    // -----------------------------------------------------------------------

    #[test]
    fn entre_candidatos_compatibles_se_recomienda_el_primero_en_orden() {
        // Dos paquetes que casan con la misma plataforma, ambos sin
        // requisitos sin verificar: compatibles los dos. Mismo número de
        // versión (1.0.0): el empate lo decide el orden determinista del
        // catálogo (T1.7B-1: la versión más alta manda; sin diferencia de
        // versión, el primero en orden de la API).
        let manifest = cpu_manifest();
        let facts = facts_windows_x64();
        let result = evaluate_release(
            &manifest,
            &facts,
            &release(
                5,
                "v1.0.0",
                Some("1.0.0"),
                vec![
                    asset("motor-v1.0.0-windows-x64.zip"),
                    asset("motor-v1.0.0-windows-x64-lite.zip"),
                ],
            ),
            &[],
        );
        assert_eq!(result.assets[0].status, PackageStatus::Compatible);
        assert_eq!(result.assets[1].status, PackageStatus::Compatible);
        // Sin requisitos sin verificar: los dos son compatibles y se
        // recomienda el primero (orden determinista del catálogo).
        let recommended = result.recommended.expect("hay recomendado");
        assert_eq!(recommended.asset_name, "motor-v1.0.0-windows-x64.zip");
        assert_eq!(recommended.status, PackageStatus::Compatible);
    }

    // -----------------------------------------------------------------------
    // T1.7B-1 (corrección T1.7A-1): versión MÁS ALTA entre candidatos del
    // mismo estado (el orden de la API no garantiza la versión más alta)
    // -----------------------------------------------------------------------

    #[test]
    fn la_version_se_parsea_del_nombre_del_asset() {
        // Nombres reales verificados de solo lectura el 2026-12-12.
        assert_eq!(
            parse_asset_version("basalt-v0.7.1-windows-x64.zip"),
            Some(vec![0, 7, 1])
        );
        assert_eq!(
            parse_asset_version("strata-control-0.1.78-windows-x86_64.zip"),
            Some(vec![0, 1, 78])
        );
        // Versiones de cuatro componentes (la release v0.2.29 publica
        // `strata-control-0.1.75.2-macos-arm64.tar.gz`).
        assert_eq!(
            parse_asset_version("strata-control-0.1.75.2-macos-arm64.tar.gz"),
            Some(vec![0, 1, 75, 2])
        );
        // Sin versión reconocible: None (el candidato queda último).
        assert_eq!(parse_asset_version("motor-prueba.zip"), None);
        assert_eq!(parse_asset_version("strata-feed.json"), None);
        // Un componente que desborda u64 no es versión reconocible.
        assert_eq!(
            parse_asset_version("motor-99999999999999999999.1.zip"),
            None
        );
    }

    #[test]
    fn la_comparacion_de_versiones_es_numerica_no_lexicografica() {
        // 0.1.10 > 0.1.9 (numérica) y 0.1.78 > 0.1.77; componentes ausentes
        // equivalen a cero.
        use std::cmp::Ordering;
        assert_eq!(
            compare_version_parts(&[0, 1, 10], &[0, 1, 9]),
            Ordering::Greater
        );
        assert_eq!(
            compare_version_parts(&[0, 1, 78], &[0, 1, 77]),
            Ordering::Greater
        );
        assert_eq!(compare_version_parts(&[0, 1], &[0, 1, 0]), Ordering::Equal);
        assert_eq!(
            compare_version_parts(&[0, 1, 75, 2], &[0, 1, 78]),
            Ordering::Less
        );
    }

    #[test]
    fn entre_controles_de_strata_gana_el_de_version_mas_alta() {
        // Release FICTICIA con los dos controles Windows que la release real
        // v0.2.29 de Strata publica (verificado de solo lectura el
        // 2026-12-12 contra la GitHub API): el orden de la API nombra
        // primero 0.1.77 (subido antes) y después 0.1.78; el criterio de la
        // app (versión MÁS ALTA del mismo estado) debe recomendar 0.1.78 —
        // el que nombra el `install-manifest.txt` oficial—.
        let manifest = strata_manifest();
        let facts = facts_strata_equipo(vec![gpu_rtx_5060_ti()], true);
        let result = evaluate_release(
            &manifest,
            &facts,
            &release(
                471_621_048,
                "v0.2.29",
                Some("0.2.29"),
                vec![
                    asset("strata-control-0.1.77-windows-x86_64.zip"),
                    asset("strata-control-0.1.78-windows-x86_64.zip"),
                ],
            ),
            &[],
        );
        assert_eq!(result.assets[0].status, PackageStatus::Compatible);
        assert_eq!(result.assets[1].status, PackageStatus::Compatible);
        let recommended = result.recommended.expect("hay recomendado");
        assert_eq!(
            recommended.asset_name,
            "strata-control-0.1.78-windows-x86_64.zip"
        );
        assert_eq!(recommended.status, PackageStatus::Compatible);
    }

    fn evaluacion(asset_name: &str, status: PackageStatus) -> PackageEvaluation {
        PackageEvaluation {
            asset_name: asset_name.to_string(),
            package_index: Some(0),
            status,
            detail: "detalle ficticio".into(),
            hardware: None,
            dependencies: None,
        }
    }

    #[test]
    fn sin_version_reconocible_el_candidato_queda_ultimo() {
        // Con versión gana al que no la tiene, sea cual sea el orden.
        let con = evaluacion("motor-1.2.3-windows-x64.zip", PackageStatus::Compatible);
        let sin = evaluacion("motor-windows-x64.zip", PackageStatus::Compatible);
        let elegido = recommend(&[sin.clone(), con.clone()]).expect("hay recomendado");
        assert_eq!(elegido.asset_name, "motor-1.2.3-windows-x64.zip");
        let elegido = recommend(&[con.clone(), sin.clone()]).expect("hay recomendado");
        assert_eq!(elegido.asset_name, "motor-1.2.3-windows-x64.zip");
        // Sin versión ninguna: gana el primero (orden de la API).
        let otro = evaluacion("motor-windows-x64-lite.zip", PackageStatus::Compatible);
        let elegido = recommend(&[sin, otro]).expect("hay recomendado");
        assert_eq!(elegido.asset_name, "motor-windows-x64.zip");
    }

    #[test]
    fn el_estado_manda_antes_que_la_version() {
        // Un `compatible` de versión baja se recomienda ANTES que un
        // `unverified` de versión alta (el estado es el criterio primario).
        let compatible_bajo = evaluacion("motor-0.9.0-windows-x64.zip", PackageStatus::Compatible);
        let unverified_alto = evaluacion("motor-9.0.0-windows-x64.zip", PackageStatus::Unverified);
        let elegido = recommend(&[compatible_bajo.clone(), unverified_alto.clone()])
            .expect("hay recomendado");
        assert_eq!(elegido.asset_name, "motor-0.9.0-windows-x64.zip");
        assert_eq!(elegido.status, PackageStatus::Compatible);
        // Sin compatible: el unverified de versión más alta.
        let elegido = recommend(&[
            unverified_alto.clone(),
            evaluacion("motor-1.0.0-windows-x64.zip", PackageStatus::Unverified),
        ])
        .expect("hay recomendado");
        assert_eq!(elegido.asset_name, "motor-9.0.0-windows-x64.zip");
        assert_eq!(elegido.status, PackageStatus::Unverified);
    }

    #[test]
    fn un_acelerador_cpu_no_aporta_veredicto_de_gpu() {
        // Paquete sin acelerador: no aporta requisitos de GPU; con los
        // requisitos del manifiesto cumplidos es compatible.
        let manifest = cpu_manifest();
        let facts = facts_windows_x64();
        let result = evaluate_release(
            &manifest,
            &facts,
            &release(
                6,
                "v1.0.0",
                Some("1.0.0"),
                vec![asset("motor-v1.0.0-windows-x64-lite.zip")],
            ),
            &[],
        );
        // El requisito «necesita-avx2» no tiene alcance: se evalúa contra la
        // máquina (con AVX2 → cumplido) → paquete compatible.
        assert_eq!(result.assets[0].status, PackageStatus::Compatible);
        assert_eq!(result.assets[0].package_index, Some(1));
    }

    #[test]
    fn un_paquete_incompatible_por_requisito_no_se_recomienda() {
        // Máquina x64 SIN AVX2 + requisito sin alcance: el paquete que casa
        // es incompatible y NO se recomienda.
        let manifest = cpu_manifest();
        let facts = SystemFacts {
            cpu_extensions: Vec::new(),
            ..facts_windows_x64()
        };
        let result = evaluate_release(
            &manifest,
            &facts,
            &release(
                7,
                "v1.0.0",
                Some("1.0.0"),
                vec![asset("motor-v1.0.0-windows-x64.zip")],
            ),
            &[],
        );
        assert_eq!(result.assets[0].status, PackageStatus::Incompatible);
        assert!(result.recommended.is_none());
    }

    // -----------------------------------------------------------------------
    // Tabla de máquinas del sondeo real (T1.4B): hechos falsos, sin GPU real
    // -----------------------------------------------------------------------

    /// La máquina de referencia del proyecto con sus dos GPUs sonreadas.
    fn facts_referencia_sondeada() -> SystemFacts {
        crate::system::fake::con_gpus_nvidia(
            facts_windows_x64_con_so("10.0.26100"),
            vec![
                crate::system::fake::gpu_nvidia(
                    0,
                    "NVIDIA GeForce RTX 5060 Ti",
                    Some("12.0"),
                    Some(13),
                    Some(17_179_869_184),
                ),
                crate::system::fake::gpu_nvidia(
                    1,
                    "NVIDIA GeForce RTX 5060 Ti",
                    Some("12.0"),
                    Some(13),
                    Some(17_179_869_184),
                ),
            ],
        )
    }

    #[test]
    fn dos_rtx_5060_ti_dejan_el_hardware_compatible_y_las_dependencias_pendientes() {
        // 2× RTX 5060 Ti (cc 12.0, CUDA 13), Windows x64 + AVX2, SO
        // 10.0.26100: el eje HARDWARE queda compatible; el eje
        // DEPENDENCIAS queda pendiente (sin comprobaciones en este test: el
        // eje es compatible vacuamente); el estado GLOBAL queda Unverified
        // (Unknown de hardware no... — aquí el hardware es compatible; el
        // paquete pasa a ser compatible y recomendado con su estado).
        let manifest = basalt_manifest();
        let facts = facts_referencia_sondeada();
        let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);

        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Compatible);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert_eq!(
            hardware.status,
            AxisStatus::Compatible,
            "{}",
            hardware.detail
        );
        let dependencies = windows.dependencies.as_ref().expect("eje dependencias");
        assert_eq!(dependencies.status, AxisStatus::Compatible);
        assert!(
            dependencies.detail.has("compat.dependencies.compatible"),
            "sin comprobaciones: el eje lo declara: {}",
            dependencies.detail
        );
        // Global: los dos ejes compatible → paquete compatible y recomendado.
        let recommended = result.recommended.as_ref().expect("hay recomendado");
        assert_eq!(recommended.status, PackageStatus::Compatible);
    }

    #[test]
    fn una_gpu_con_compute_capability_mas_nueva_que_la_documentada_no_se_afirma() {
        // cc 13.0 por ENCIMA del máximo documentado (12.0): arquitectura
        // más nueva que la documentada → sin verificar, nunca afirmado.
        let manifest = basalt_manifest();
        let facts = crate::system::fake::con_gpus_nvidia(
            facts_windows_x64_con_so("10.0.26100"),
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce RTX 5090",
                Some("13.0"),
                Some(13),
                None,
            )],
        );
        let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Unverified);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert_eq!(
            hardware.status,
            AxisStatus::Unverified,
            "{}",
            hardware.detail
        );
        assert!(
            hardware.detail.has("compat.gpu.capabilityNewer"),
            "{}",
            hardware.detail
        );
    }

    #[test]
    fn una_rtx_4090_queda_rechazada_por_su_compute_capability() {
        // RTX 4090 (cc 8.9): por DEBAJO del mínimo documentado (12.0) →
        // rechazo con el motivo de compute capability.
        let manifest = basalt_manifest();
        let facts = crate::system::fake::con_gpus_nvidia(
            facts_windows_x64_con_so("10.0.26100"),
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce RTX 4090",
                Some("8.9"),
                Some(13),
                Some(25_769_803_776),
            )],
        );
        let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Incompatible);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert_eq!(
            hardware.status,
            AxisStatus::Incompatible,
            "{}",
            hardware.detail
        );
        assert!(
            hardware.detail.has("compat.gpu.capabilityBelow") && hardware.detail.carries("8.9"),
            "el motivo cita la compute capability de la GPU: {}",
            hardware.detail
        );
        // Un paquete rechazado no se recomienda.
        assert!(result.recommended.is_none());
    }

    // -----------------------------------------------------------------------
    // T6 (1c): «Instalar de todos modos»
    // -----------------------------------------------------------------------

    /// Equipo Windows x64 al día con una RTX 3060 (Ampere, cc 8.6).
    fn facts_rtx_3060() -> SystemFacts {
        crate::system::fake::con_gpus_nvidia(
            facts_windows_x64_con_so("10.0.26100"),
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce RTX 3060",
                Some("8.6"),
                Some(13),
                Some(12_884_901_888),
            )],
        )
    }

    #[test]
    fn si_solo_falla_la_tarjeta_se_declara_el_paquete_que_el_usuario_puede_forzar() {
        let result = evaluate_release(
            &basalt_manifest(),
            &facts_rtx_3060(),
            &basalt_release_v071(),
            &[],
        );
        // Sigue sin recomendarse: son cosas distintas.
        assert!(result.recommended.is_none());
        let forced = result.installable_anyway.expect("solo falla la tarjeta");
        assert_eq!(forced.asset_name, "basalt-v0.7.1-windows-x64.zip");
        assert_eq!(forced.status, PackageStatus::Incompatible);
    }

    #[test]
    fn con_paquete_recomendado_no_hay_nada_que_forzar() {
        let manifest = basalt_manifest();
        for facts in [
            facts_referencia_sondeada(),
            // Tarjeta sin sondear: `unverified`, no incompatible.
            facts_windows_x64_con_so("10.0.26100"),
        ] {
            let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);
            assert!(result.recommended.is_some());
            assert_eq!(result.installable_anyway, None);
        }
    }

    #[test]
    fn si_falla_algo_mas_que_la_tarjeta_no_se_puede_forzar() {
        let manifest = basalt_manifest();
        let release = basalt_release_v071();
        let forced =
            |facts: &SystemFacts,
             release: &CatalogRelease,
             checks: &[crate::engines::dependencies::DependencyCheckResult]| {
                evaluate_release(&manifest, facts, release, checks).installable_anyway
            };
        // Windows anterior al mínimo, o sin determinar.
        let mut facts = facts_rtx_3060();
        facts.os_version = Some("10.0.10240".to_string());
        assert_eq!(forced(&facts, &release, &[]), None);
        facts.os_version = None;
        assert_eq!(forced(&facts, &release, &[]), None);
        // Procesador sin AVX2 (el manifiesto solo lo exige en Linux).
        let mut facts = facts_rtx_3060();
        facts.os = Some(Os::Linux);
        assert!(forced(&facts, &release, &[]).is_some());
        facts.cpu_extensions.clear();
        assert_eq!(forced(&facts, &release, &[]), None);
        // Componentes que debe poner el usuario (Python, CUDA) ausentes.
        let checks = crate::engines::dependencies::evaluate_dependencies(
            &manifest,
            &facts_rtx_3060(),
            &[],
            None,
        );
        assert_eq!(forced(&facts_rtx_3060(), &release, &checks), None);
        // Versión fuera del rango del manifiesto.
        let old = self::release(
            1,
            "v0.1.0",
            Some("0.1.0"),
            vec![asset("basalt-v0.1.0-windows-x64.zip")],
        );
        assert_eq!(forced(&facts_rtx_3060(), &old, &[]), None);
        // Solo paquetes de otra plataforma.
        let linux = self::release(
            2,
            "v0.7.1",
            Some("0.7.1"),
            vec![asset("basalt-v0.7.1-linux-x64.tar.gz")],
        );
        assert_eq!(forced(&facts_rtx_3060(), &linux, &[]), None);
    }

    #[test]
    fn un_driver_con_cuda_anterior_a_la_exigida_se_rechaza_con_sugerencia_de_actualizacion() {
        // RTX 5070 (cc 12.0, dentro del intervalo) pero su driver sirve
        // CUDA 12.x (< 13 exigido): rechazo con motivo de driver y una
        // sugerencia genérica de actualización (texto, sin enlaces).
        let manifest = basalt_manifest();
        let facts = crate::system::fake::con_gpus_nvidia(
            facts_windows_x64_con_so("10.0.26100"),
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce RTX 5070",
                Some("12.0"),
                Some(12),
                None,
            )],
        );
        let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Incompatible);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert_eq!(
            hardware.status,
            AxisStatus::Incompatible,
            "{}",
            hardware.detail
        );
        assert!(
            hardware.detail.has("compat.gpu.driverBelow"),
            "incluye la sugerencia de actualizar el driver: {}",
            hardware.detail
        );
        assert!(result.recommended.is_none());
    }

    #[test]
    fn sin_nvml_sondeable_el_veredicto_nunca_es_compatible() {
        let manifest = basalt_manifest();
        // Caso 1: detección NO concluyente (NVML ausente) y ninguna GPU en
        // los hechos → el acelerador queda SIN VERIFICAR (la ausencia no es
        // rechazo: «no sé» no es «no tiene»).
        let facts = facts_windows_x64_con_so("10.0.26100");
        let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);
        assert_eq!(result.assets[0].status, PackageStatus::Unverified);
        let hardware = result.assets[0].hardware.as_ref().expect("eje hardware");
        assert_eq!(hardware.status, AxisStatus::Unverified);
        assert_ne!(result.assets[0].status, PackageStatus::Compatible);

        // Caso 2: detección CONCLUYENTE sin GPUs NVIDIA (hecho definitivo:
        // el equipo no tiene GPUs NVIDIA) → el paquete que exige una se
        // rechaza; tampoco es compatible.
        let sin_gpus = SystemFacts {
            nvidia_detection_conclusive: true,
            ..facts
        };
        let result = evaluate_release(&manifest, &sin_gpus, &basalt_release_v071(), &[]);
        assert_eq!(result.assets[0].status, PackageStatus::Incompatible);
        let hardware = result.assets[0].hardware.as_ref().expect("eje hardware");
        assert_eq!(hardware.status, AxisStatus::Incompatible);
        assert!(
            hardware.detail.has("compat.accelerator.noNvidiaGpu"),
            "{}",
            hardware.detail
        );
        assert_ne!(result.assets[0].status, PackageStatus::Compatible);
    }

    #[test]
    fn en_macos_arm64_no_hay_paquete_de_basalt_que_recomendar() {
        // El manifiesto de Basalt solo declara paquetes Windows y Linux:
        // en una máquina macOS arm64 ningún asset casa con su plataforma y
        // no hay nada que recomendar (los ejes no se evalúan).
        let manifest = basalt_manifest();
        let facts = SystemFacts {
            os: Some(Os::MacOS),
            arch: Some(Arch::Arm64),
            nvidia_detection_conclusive: true,
            ..crate::engines::system_facts::current()
        };
        let result = evaluate_release(&manifest, &facts, &basalt_release_v071(), &[]);
        assert_eq!(result.assets[0].status, PackageStatus::OtherPlatform);
        assert!(result.recommended.is_none());
        assert!(
            result
                .assets
                .iter()
                .all(|a| a.hardware.is_none() && a.dependencies.is_none())
        );
    }

    #[test]
    fn la_version_de_so_sondeada_se_compara_numericamente() {
        let manifest = basalt_manifest();
        // Win 11 (build 26100 → «10.0.26100»): cumple el mínimo 10.0.18362.
        let nuevo = evaluate_requirements(&manifest, &facts_windows_x64_con_so("10.0.26100"), &[]);
        let so_nuevo = nuevo
            .iter()
            .find(|e| e.id == "windows-os-minimum")
            .expect("presente");
        assert_eq!(
            so_nuevo.status,
            RequirementStatus::Met,
            "{}",
            so_nuevo.detail
        );
        // Win 10 1809 (build 17134): ANTERIOR a 1903 (18362) → rechazado.
        let viejo = evaluate_requirements(&manifest, &facts_windows_x64_con_so("10.0.17134"), &[]);
        let so_viejo = viejo
            .iter()
            .find(|e| e.id == "windows-os-minimum")
            .expect("presente");
        assert_eq!(
            so_viejo.status,
            RequirementStatus::NotMet,
            "{}",
            so_viejo.detail
        );
        // Sin versión sonreada: desconocido, nunca rechazado.
        let desconocida = evaluate_requirements(&manifest, &facts_windows_x64(), &[]);
        let so = desconocida
            .iter()
            .find(|e| e.id == "windows-os-minimum")
            .expect("presente");
        assert_eq!(so.status, RequirementStatus::Unknown);
    }

    // -----------------------------------------------------------------------
    // Strata (T1.7A): tabla de máquinas del segundo motor (hechos FICTICIOS,
    // sin GPU real ni red). El manifiesto es el real (cifras documentadas);
    // los hechos de equipo son sintéticos.
    // -----------------------------------------------------------------------

    fn strata_manifest() -> EngineManifest {
        load_builtin("strata")
            .expect("la carga no falla")
            .expect("Strata tiene manifiesto")
    }

    fn strata_release_v0229() -> CatalogRelease {
        release(
            471_621_047,
            "v0.2.29",
            Some("0.2.29"),
            vec![asset("strata-control-0.1.78-windows-x86_64.zip")],
        )
    }

    /// Equipo Windows x64 con AVX2 + SO sonreado + disco libre EXPLÍCITO
    /// (determinista: el requisito del Terminal se compara contra esta cifra)
    /// + las GPUs dadas (con o sin detección NVIDIA concluyente).
    fn facts_strata_equipo(
        gpus: Vec<crate::engines::system_facts::GpuFacts>,
        conclusive: bool,
    ) -> SystemFacts {
        SystemFacts {
            gpus,
            nvidia_detection_conclusive: conclusive,
            disk_free_bytes: Some(53_687_091_200),
            ..facts_windows_x64_con_so("10.0.26100")
        }
    }

    fn gpu_rtx_5060_ti() -> crate::engines::system_facts::GpuFacts {
        crate::system::fake::gpu_nvidia(
            0,
            "NVIDIA GeForce RTX 5060 Ti",
            Some("12.0"),
            Some(13),
            Some(17_179_869_184),
        )
    }

    #[test]
    fn strata_en_la_maquina_de_referencia_es_compatible() {
        // RTX 5060 Ti (cc 12.0, API CUDA 13), Windows x64 + AVX2, SO
        // 10.0.26100, 50 GB libres: el paquete es compatible y recomendado
        // (las cifras documentadas se cumplen: cc dentro de [7.5, 12.0],
        // API ≥ 12, SO ≥ 10.0, AVX2 presente, disco ≥ 208 MB instalados).
        let manifest = strata_manifest();
        let facts = facts_strata_equipo(vec![gpu_rtx_5060_ti()], true);
        let result = evaluate_release(&manifest, &facts, &strata_release_v0229(), &[]);
        assert!(result.in_range, "0.2.29 ≥ 0.2.0-beta");
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Compatible);
        let recommended = result.recommended.as_ref().expect("hay recomendado");
        assert_eq!(recommended.status, PackageStatus::Compatible);
    }

    #[test]
    fn strata_acepta_la_serie_mas_antigua_documentada() {
        // RTX 2060 (Turing, cc 7.5 = el MÍNIMO documentado, API CUDA 12):
        // compatible (la serie más antigua soportada con motor preparado:
        // docs/OLDER_GPUS.md «RTX 20 (Turing) | 7.5 | supported»).
        let manifest = strata_manifest();
        let facts = facts_strata_equipo(
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce RTX 2060",
                Some("7.5"),
                Some(12),
                Some(6_442_450_944),
            )],
            true,
        );
        let result = evaluate_release(&manifest, &facts, &strata_release_v0229(), &[]);
        let windows = &result.assets[0];
        assert_eq!(
            windows.status,
            PackageStatus::Compatible,
            "{}",
            windows.detail
        );
        assert!(result.recommended.is_some());
    }

    #[test]
    fn strata_rechaza_las_tarjetas_anteriores_a_la_serie_soportada() {
        // GTX 1080 (Pascal, cc 6.1 < 7.5): incompatible. Las tarjetas
        // anteriores son una ruta EXPERIMENTAL opt-in (docs/OLDER_GPUS.md),
        // no el camino soportado: no se afirma compatibilidad.
        let manifest = strata_manifest();
        let facts = facts_strata_equipo(
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce GTX 1080",
                Some("6.1"),
                Some(12),
                Some(8_589_934_592),
            )],
            true,
        );
        let result = evaluate_release(&manifest, &facts, &strata_release_v0229(), &[]);
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Incompatible);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert_eq!(hardware.status, AxisStatus::Incompatible);
        assert!(
            hardware.detail.has("compat.gpu.capabilityBelow"),
            "{}",
            hardware.detail
        );
        assert!(result.recommended.is_none());
    }

    #[test]
    fn strata_rechaza_un_driver_antiguo() {
        // RTX 5060 Ti con un driver que solo sirve la API CUDA 11 (< 12):
        // incompatible (el driver mínimo documentado sirve CUDA 12).
        let manifest = strata_manifest();
        let facts = facts_strata_equipo(
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce RTX 5060 Ti",
                Some("12.0"),
                Some(11),
                Some(17_179_869_184),
            )],
            true,
        );
        let result = evaluate_release(&manifest, &facts, &strata_release_v0229(), &[]);
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Incompatible);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert!(
            hardware.detail.has("compat.gpu.driverBelow"),
            "{}",
            hardware.detail
        );
        assert!(result.recommended.is_none());
    }

    #[test]
    fn strata_con_gpu_amd_desconocida_no_es_compatible() {
        // GPU AMD (RX 7800 XT) SIN sondeo NVIDIA concluyente (NVML ausente:
        // equipo solo-AMD) y sin saber su arquitectura: queda SIN VERIFICAR
        // —nunca se afirma compatible—. Desde T11 el motivo es ese, y no que
        // falte la NVIDIA: el paquete también vale para las AMD.
        let manifest = strata_manifest();
        use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor};
        let amd = GpuFacts {
            index: 0,
            vendor: GpuVendor::Amd,
            name: Some("AMD Radeon RX 7800 XT".to_string()),
            memory_kind: GpuMemoryKind::Vram,
            memory_total_bytes: Some(17_179_869_184),
            memory_free_bytes: None,
            compute_capability: None,
            architecture: None,
            driver_version: Some("31.0.21914.5008".to_string()),
            cuda_driver_api: None,
            pci_bus: Some("0000:03:00.0".to_string()),
            unknown_reason: None,
        };
        let facts = facts_strata_equipo(vec![amd.clone()], false);
        let result = evaluate_release(&manifest, &facts, &strata_release_v0229(), &[]);
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Unverified);
        assert_ne!(windows.status, PackageStatus::Compatible);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert_eq!(hardware.status, AxisStatus::Unverified);
        assert!(
            hardware.detail.has("compat.gpu.architectureUnknown"),
            "{}",
            hardware.detail
        );
        // Sabiéndola, vale la que tiene motor y no la que no.
        for (architecture, expected) in [
            ("gfx1101", PackageStatus::Compatible),
            ("gfx906", PackageStatus::Incompatible),
        ] {
            let mut known = amd.clone();
            known.architecture = Some(architecture.to_string());
            let facts = facts_strata_equipo(vec![known], true);
            let result = evaluate_release(&manifest, &facts, &strata_release_v0229(), &[]);
            assert_eq!(result.assets[0].status, expected, "{architecture}");
        }
        // El recomendador compartido admite candidatos SIN VERIFICAR como
        // último recurso (comportamiento existente, no se toca en T1.7A),
        // pero el estado declarado es «sin verificar»: NUNCA compatible.
        let recommended = result
            .recommended
            .as_ref()
            .expect("el recomendador admite candidatos sin verificar");
        assert_eq!(recommended.status, PackageStatus::Unverified);
        assert_ne!(recommended.status, PackageStatus::Compatible);
    }

    /// T11: de un paquete que vale para dos fabricantes se cuenta lo que le falta a la
    /// tarjeta que hay, y no que no es del otro. Con las dos, basta con que valga una.
    #[test]
    fn un_paquete_para_dos_fabricantes_mira_la_tarjeta_que_hay() {
        let manifest = strata_manifest();
        let package = &manifest.packages[0];
        let mut radeon = gpu_rtx_5060_ti();
        radeon.vendor = GpuVendor::Amd;
        radeon.compute_capability = None;
        radeon.cuda_driver_api = None;
        radeon.architecture = Some("gfx906".to_string());
        let verdict = |gpus| evaluate_card(package, &facts_strata_equipo(gpus, true)).unwrap();
        let (status, detail) = verdict(vec![radeon.clone()]);
        assert_eq!(status, RequirementStatus::NotMet);
        assert!(!detail.has("compat.accelerator.noNvidiaGpu"), "{detail}");
        let (status, _) = verdict(vec![radeon.clone(), gpu_rtx_5060_ti()]);
        assert_eq!(status, RequirementStatus::Met);
        radeon.architecture = Some("gfx1032".to_string());
        assert_eq!(verdict(vec![radeon]).0, RequirementStatus::Met);
        // Sin ninguna, se habla del fabricante principal del paquete.
        let (status, detail) = verdict(Vec::new());
        assert_eq!(status, RequirementStatus::NotMet);
        assert!(detail.has("compat.accelerator.noNvidiaGpu"), "{detail}");
    }

    #[test]
    fn strata_rechaza_una_cpu_sin_avx2() {
        // RTX 5060 Ti pero CPU SIN AVX2: incompatible (el motor muere con
        // instrucción ilegal; diagnóstico documentado en TROUBLESHOOTING.md).
        let manifest = strata_manifest();
        let facts = SystemFacts {
            cpu_extensions: Vec::new(),
            ..facts_strata_equipo(vec![gpu_rtx_5060_ti()], true)
        };
        let result = evaluate_release(&manifest, &facts, &strata_release_v0229(), &[]);
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Incompatible);
        let evaluations = evaluate_requirements(&manifest, &facts, &[]);
        let avx2 = evaluations
            .iter()
            .find(|e| e.id == "x64-cpu-avx2")
            .expect("presente");
        assert_eq!(avx2.status, RequirementStatus::NotMet, "{}", avx2.detail);
        assert!(result.recommended.is_none());
    }

    #[test]
    fn strata_rechaza_si_falta_el_disco_del_terminal() {
        // Máquina de referencia pero con 100 MB libres (< los 208 MB
        // instalados documentados del Terminal): incompatible.
        let manifest = strata_manifest();
        let facts = SystemFacts {
            disk_free_bytes: Some(104_857_600),
            ..facts_strata_equipo(vec![gpu_rtx_5060_ti()], true)
        };
        let result = evaluate_release(&manifest, &facts, &strata_release_v0229(), &[]);
        let windows = &result.assets[0];
        assert_eq!(windows.status, PackageStatus::Incompatible);
        let hardware = windows.hardware.as_ref().expect("eje hardware");
        assert!(
            hardware.detail.carries("terminal-disk-windows"),
            "el rechazo nombra el requisito: {}",
            hardware.detail
        );
        assert!(result.recommended.is_none());
    }

    /// Manifiesto sintético con mínimos de RAM/disco (T1.4B).
    fn recursos_manifest() -> EngineManifest {
        serde_json::from_str(
            r#"{
            "schemaVersion": 1,
            "engineId": "motor-prueba",
            "appliesTo": {},
            "packages": [
                { "namePattern": "motor-v*-windows-x64.zip", "os": "windows", "arch": "x64",
                  "entrypoint": "bin/motor.exe", "archiveKind": "zip" }
            ],
            "requirements": [
                { "id": "ram-minima", "kind": "memoryMinimum", "bytes": 8589934592,
                  "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } },
                { "id": "disco-minimo", "kind": "diskMinimum", "bytes": 1073741824,
                  "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
            ]
        }"#,
        )
        .expect("manifiesto sintético válido")
    }

    #[test]
    fn los_minimos_de_ram_y_disco_se_comprueban_contra_los_hechos_sondeados() {
        let manifest = recursos_manifest();
        // Máquina con 16 GB de RAM y 50 GB libres: ambos mínimos cumplidos.
        let con_recursos = SystemFacts {
            ram_total_bytes: Some(17_179_869_184),
            disk_free_bytes: Some(53_687_091_200),
            ..facts_windows_x64()
        };
        let evaluations = evaluate_requirements(&manifest, &con_recursos, &[]);
        assert_eq!(evaluations[0].status, RequirementStatus::Met);
        assert_eq!(evaluations[1].status, RequirementStatus::Met);

        // Máquina con 4 GB de RAM: el mínimo de 8 GB no se cumple
        // (rechazo con hecho definitorio); el de disco sigue sin hecho.
        let poca_ram = SystemFacts {
            ram_total_bytes: Some(4_294_967_296),
            ..facts_windows_x64()
        };
        let evaluations = evaluate_requirements(&manifest, &poca_ram, &[]);
        assert_eq!(evaluations[0].status, RequirementStatus::NotMet);
        assert_eq!(evaluations[1].status, RequirementStatus::Unknown);

        // Máquina SIN sondeo: ambos mínimos desconocidos, nunca rechazados.
        let evaluations = evaluate_requirements(&manifest, &facts_windows_x64(), &[]);
        assert_eq!(evaluations[0].status, RequirementStatus::Unknown);
        assert_eq!(evaluations[1].status, RequirementStatus::Unknown);
    }

    #[test]
    fn los_ejes_del_veredicto_serializan_en_camelcase_estable() {
        // Contrato del frontend: `hardware`/`dependencies` con `status`
        // tri-estado en camelCase y su `detail`.
        let manifest = basalt_manifest();
        let result = evaluate_release(
            &manifest,
            &facts_referencia_sondeada(),
            &basalt_release_v071(),
            &[],
        );
        let json = serde_json::to_value(&result.assets[0]).expect("serializable");
        assert_eq!(json["hardware"]["status"], serde_json::json!("compatible"));
        assert_eq!(
            json["dependencies"]["status"],
            serde_json::json!("compatible")
        );
        // T3b 4b-3 (D6 A): texto con código, ya no una frase.
        assert!(json["hardware"]["detail"]["code"].is_string());
        // Un paquete de otra plataforma no lleva ejes (null).
        let json_otro = serde_json::to_value(&result.assets[1]).expect("serializable");
        assert!(json_otro["hardware"].is_null());
        assert!(json_otro["dependencies"].is_null());
    }

    // -----------------------------------------------------------------------
    // Panorama compuesto
    // -----------------------------------------------------------------------

    #[test]
    fn el_panorama_compone_requisitos_y_releases_sin_red() {
        let manifest = basalt_manifest();
        let facts = facts_windows_x64();
        let releases = vec![basalt_release_v071()];
        let overview = build_overview("basalt", &manifest, &facts, &[], &[], &releases);
        assert_eq!(overview.engine_id, "basalt");
        assert_eq!(overview.schema_version, 1);
        assert_eq!(overview.applies_to_min.as_deref(), Some("0.6.2"));
        assert_eq!(overview.facts, facts);
        assert_eq!(overview.requirements.len(), 8);
        assert_eq!(overview.releases.len(), 1);
        assert!(overview.releases[0].recommended.is_some());
        // Sin releases conservadas: panorama vacío declarado (sin red).
        let empty = build_overview("basalt", &manifest, &facts, &[], &[], &[]);
        assert!(empty.releases.is_empty());
    }

    #[test]
    fn el_motor_resuelto_del_comando_es_el_del_registro() {
        // Cohesión registro↔manifiesto: el identificador del manifiesto
        // incorporado es el del registro (cruce que exige `parse_manifest`).
        let manifest = basalt_manifest();
        assert_eq!(manifest.engine_id, basalt_id().as_str());
    }

    // -----------------------------------------------------------------------
    // Golden file del contrato IPC `engine_compatibility` (T1.4C)
    // -----------------------------------------------------------------------

    /// Hechos ficticios Windows x64 con un candidato de Python base
    /// (con o sin evidencia de versión) y un directorio de búsqueda de
    /// bibliotecas. `version` = `None` simula «candidato sin evidencia».
    fn facts_golden(python_version: Option<&str>) -> SystemFacts {
        let mut facts = facts_windows_x64_con_so("10.0.26100");
        facts.python_base = vec![crate::engines::system_facts::PythonBaseCandidate {
            exe_path: "C:\\ficticio\\Python312\\python.exe".to_string(),
            source: crate::engines::system_facts::PythonBaseSource::KnownDirectory,
            version: python_version.map(str::to_string),
            version_evidence: python_version
                .map(|_| UiText::new("probe.python.dll").int("minor", 12)),
        }];
        facts.library_search_directories = vec!["C:\\ficticio\\cuda\\bin".to_string()];
        facts
    }

    /// Hits de bibliotecas CUDA satisfechas (cudart + cuBLAS).
    fn cudart_hits_golden() -> Vec<crate::engines::dependencies::LibraryHit> {
        use crate::engines::dependencies::LibraryHit;
        vec![
            LibraryHit {
                pattern: "cudart64_13*.dll".to_string(),
                file_name: "cudart64_13.dll".to_string(),
                directory: "C:\\ficticio\\cuda\\bin".to_string(),
            },
            LibraryHit {
                pattern: "cublas64_13*.dll".to_string(),
                file_name: "cublas64_13.dll".to_string(),
                directory: "C:\\ficticio\\cuda\\bin".to_string(),
            },
        ]
    }

    #[test]
    fn engine_compatibility_deja_un_golden_para_el_contrato_ipc() {
        // El JSON REAL que consume el frontend: la MISMA serialización que
        // produce el comando IPC `engine_compatibility` (misma composición
        // pura: manifiesto real de Basalt + hechos + dependencias + release).
        // Esta prueba fija el contrato público y lo COMPARA contra el golden
        // file que la regresión TypeScript
        // (`src/lib/__tests__/engineCompatibility.test.ts`) lee para
        // comprobar la aceptación del JSON realmente serializado —no un
        // fixture escrito a mano—. La regeneración es un acto deliberado
        // (`LAWA_UPDATE_GOLDEN=1`).
        //
        // El golden es una MATRIZ de dos panoramas: en el contexto de
        // catálogo (paquete NO instalado) las dependencias de instalación son
        // siempre `provisionable`, así que un solo panorama no puede cubrir
        // los CUATRO estados. Panorama A (Python base con evidencia + CUDA
        // encontrada) aporta `satisfied`; panorama B (Python base sin
        // evidencia + CUDA ausente) aporta `unknown` y `missing`. La unión
        // cubre los cuatro.
        let manifest = basalt_manifest();
        let releases = vec![basalt_release_v071()];

        // Panorama A: dependencias del equipo satisfechas.
        let facts_a = facts_golden(Some("3.12"));
        let deps_a = crate::engines::dependencies::evaluate_dependencies(
            &manifest,
            &facts_a,
            &cudart_hits_golden(),
            None,
        );
        let overview_a = build_overview("basalt", &manifest, &facts_a, &deps_a, &[], &releases);

        // Panorama B: Python base sin evidencia (unknown) + CUDA ausente
        // (missing).
        let facts_b = facts_golden(None);
        let deps_b =
            crate::engines::dependencies::evaluate_dependencies(&manifest, &facts_b, &[], None);
        let overview_b = build_overview("basalt", &manifest, &facts_b, &deps_b, &[], &releases);

        // Panorama C (T6, 1c): una tarjeta no admitida con todo lo demás en
        // regla: nada recomendado y un paquete que el usuario puede forzar.
        let facts_c = crate::system::fake::con_gpus_nvidia(
            facts_golden(Some("3.12")),
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce RTX 3060",
                Some("8.6"),
                Some(13),
                Some(12_884_901_888),
            )],
        );
        let deps_c = crate::engines::dependencies::evaluate_dependencies(
            &manifest,
            &facts_c,
            &cudart_hits_golden(),
            None,
        );
        let overview_c = build_overview("basalt", &manifest, &facts_c, &deps_c, &[], &releases);
        assert!(overview_c.releases[0].installable_anyway.is_some());

        // Los cuatro estados de dependencia aparecen en la unión.
        let estados: std::collections::BTreeSet<String> = deps_a
            .iter()
            .chain(deps_b.iter())
            .map(|check| format!("{:?}", check.status))
            .collect();
        for esperado in ["Satisfied", "Provisionable", "Missing", "Unknown"] {
            assert!(
                estados.contains(esperado),
                "el golden debe cubrir el estado {esperado}: {estados:?}"
            );
        }

        // El contrato público: claves camelCase y los campos de T1.4C
        // presentes (la guarda TS los exige; su ausencia rompería la
        // compatibilidad con la interfaz).
        let json_a = serde_json::to_value(&overview_a).expect("serialización A");
        for clave in [
            "engineId",
            "schemaVersion",
            "appliesToMin",
            "facts",
            "requirements",
            "dependencies",
            "dependencyNotes",
            "releases",
        ] {
            assert!(
                json_a.get(clave).is_some(),
                "la clave pública `{clave}` debe existir"
            );
        }
        // `pythonBaseSource` se serializa en camelCase (`knownDirectory`),
        // NO en minúsculas: el desajuste que rompió la validación manual.
        let fuente = json_a["facts"]["pythonBase"][0]["source"]
            .as_str()
            .expect("fuente del candidato");
        assert_eq!(fuente, "knownDirectory", "fuente en camelCase");

        // T1.5A (corrección): las dependencias que la app prepara al
        // instalar (python-venv, python-requirements) NO son «cumplido»: su
        // requisito es `preparable` («se preparará al instalar»). El
        // contrato público lo fija aquí (la interfaz lo muestra con su
        // propia etiqueta; NUNCA «cumplido»).
        let requisitos = json_a["requirements"]
            .as_array()
            .expect("requisitos serializados");
        for id in ["python-venv", "python-requirements"] {
            let requisito = requisitos
                .iter()
                .find(|req| req["id"].as_str() == Some(id))
                .unwrap_or_else(|| panic!("el requisito {id} debe existir"));
            assert_eq!(
                requisito["status"].as_str(),
                Some("preparable"),
                "el requisito {id} no puede ser «cumplido»: la app lo prepara al instalar"
            );
        }

        // Golden file consumido por la regresión TypeScript del contrato IPC:
        // comparación con regeneración deliberada (LAWA_UPDATE_GOLDEN=1).
        let golden = serde_json::json!([overview_a, overview_b, overview_c]);
        crate::engines::golden::assert_golden("engine_compatibility", &golden);
    }
}
