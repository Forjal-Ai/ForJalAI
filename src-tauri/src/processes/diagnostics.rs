//! Motor de diagnóstico determinista sobre registros ya procesados (Fase 2.1D.3C).
//!
//! Consumido por el supervisor desde la Fase 2.1D.3D.3
//! ([`super::supervisor::Supervisor::diagnose_generation`]), que le entrega
//! exclusivamente [`LogRecord`] copiados del [`LogBuffer`] real (texto ya
//! ensamblado, saneado y redactado: el original nunca llegó aquí) y recibe
//! hallazgos ([`Diagnostic`]) con explicación legible en español. Sin acceso
//! directo a procesos ni a la interfaz: el análisis solo se ejecuta bajo
//! demanda del consumidor.
//!
//! ## Principios rectores (obligatorios al ampliar este módulo)
//!
//! - **Solo lo que dicen los registros**: cada hallazgo se apoya en texto
//!   literalmente presente; nada se infiere del canal (stderr no implica
//!   error) ni del estado del sistema.
//! - **Observación ≠ causa**: la observación describe el hecho confirmado
//!   («N registros dicen X»); la causa se redacta siempre como hipótesis
//!   («posible causa: … los registros no la confirman»).
//! - **No se vuelve a almacenar texto**: un hallazgo referencia registros por
//!   su `sequence`; el contenido sigue viviendo solo en el buffer.
//! - **Determinista y sin efectos**: sin red, sin comandos, sin tocar
//!   configuración, sin reloj. Misma entrada ⇒ misma salida.
//! - **Precisión antes que cantidad**: reglas conservadoras con patrones
//!   específicos en inglés (el texto que emiten los motores). Se aceptan
//!   falsos negativos antes que emitir diagnósticos dudosos. Los motores
//!   pueden localizarse; entonces fallará el patrón, no la app.
//!
//! ## Falsos positivos/negativos conocidos (documentados, no corregidos a ciegas)
//!
//! - «unsupported model …» se interpreta como problema de formato/versión,
//!   aunque el motor usara esa frase para otra cosa.
//! - «invalid argument» también puede aparecer en errores internos ajenos a
//!   la línea de comandos.
//! - Frases equivalentes en otros idiomas o propias de cada motor no se
//!   reconocen (p. ej. «no devices were detected» sin la palabra «CUDA»: se
//!   prefiere no atribuir una frase genérica).
//! - Un registro truncado puede perder el término que confirmaba el patrón:
//!   se omite el hallazgo y se deja constancia con `evidence_incomplete`.

// Aviso acotado a este módulo: `as_str` y parte de los tipos esperan a la
// futura capa IPC; no deben confundirse con código muerto, pero tampoco
// usarse «porque sí». El consumidor real del motor es
// `Supervisor::diagnose_generation` (Fase 2.1D.3D.3).
#![allow(dead_code)]

use serde::Serialize;

use super::logs::LogRecord;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Máximo de hallazgos devueltos en una pasada (acota la salida).
pub const DEFAULT_MAX_FINDINGS: usize = 32;
/// Máximo de referencias a registros que conserva cada hallazgo.
pub const DEFAULT_MAX_EVIDENCE_PER_FINDING: usize = 8;

/// Código estable del tipo de hallazgo. Un valor se conserva para siempre,
/// aunque cambie el texto explicativo: es el identificador que consumirá la
/// interfaz y cualquier historial futuro.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticCode {
    /// El motor no pudo escuchar: dirección o puerto ya en uso.
    PortInUse,
    /// Fallo de asignación de memoria (RAM o VRAM: los registros no las distinguen).
    OutOfMemory,
    /// Error explícito al inicializar CUDA.
    CudaInitFailed,
    /// Ningún dispositivo CUDA visible para el motor.
    NoCudaDevice,
    /// El controlador de la tarjeta rechaza el trabajo que se le manda (T11).
    CardNotResponding,
    /// El archivo o identificador del modelo no existe donde se esperaba.
    ModelNotFound,
    /// El sistema operativo denegó el acceso a un recurso.
    PermissionDenied,
    /// El motor no acepta el formato/versión del archivo de modelo.
    ModelFormatIncompatible,
    /// El motor rechazó un argumento de su línea de comandos.
    UnrecognizedArgument,
    /// La carga del modelo falló sin que el registro concrete el motivo.
    ModelLoadFailed,
}

impl DiagnosticCode {
    /// Cadena pública y estable (idéntica a la serialización JSON).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PortInUse => "PORT_IN_USE",
            Self::OutOfMemory => "OUT_OF_MEMORY",
            Self::CudaInitFailed => "CUDA_INIT_FAILED",
            Self::NoCudaDevice => "NO_CUDA_DEVICE",
            Self::CardNotResponding => "CARD_NOT_RESPONDING",
            Self::ModelNotFound => "MODEL_NOT_FOUND",
            Self::PermissionDenied => "PERMISSION_DENIED",
            Self::ModelFormatIncompatible => "MODEL_FORMAT_INCOMPATIBLE",
            Self::UnrecognizedArgument => "UNRECOGNIZED_ARGUMENT",
            Self::ModelLoadFailed => "MODEL_LOAD_FAILED",
        }
    }

    /// Importancia del tipo de hallazgo (independiente del canal del registro).
    pub fn severity(self) -> DiagnosticSeverity {
        match self {
            // El motor puede seguir funcionando en CPU: molestia seria, no
            // imposibilidad; los demás impiden el servicio.
            Self::NoCudaDevice => DiagnosticSeverity::Warning,
            _ => DiagnosticSeverity::Error,
        }
    }
}

/// Severidad del hallazgo para la futura interfaz.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticSeverity {
    /// El problema serio no impide necesariamente todo el servicio.
    Warning,
    /// El problema descrito impide el funcionamiento normal.
    Error,
}

/// Un hallazgo emitido por [`diagnose`]: el hecho confirmado, la hipótesis de
/// la causa, una recomendación accionable y las referencias a la evidencia.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub code: DiagnosticCode,
    pub severity: DiagnosticSeverity,
    /// Título corto para la interfaz (código; lo redacta el front, como el
    /// resto de textos del hallazgo).
    pub title: UiText,
    /// Hecho **confirmado**: cuántos registros lo dicen y dónde están.
    /// Nunca afirma causas ni el estado real del sistema.
    pub observation: UiText,
    /// **Hipótesis** de la causa, siempre redactada como posible: los
    /// registros no la confirman ni la descartan.
    pub possible_cause: UiText,
    /// Recomendación accionable para principiante y avanzado, sin prometer
    /// que resolverá el problema.
    pub recommendation: UiText,
    /// Generación de ejecución a la que pertenecen todos los registros citados.
    pub generation: u64,
    /// Secuencias de los registros de evidencia (el texto vive solo en el
    /// [`LogBuffer`]; aquí no se copia nada). Ordenadas.
    pub evidence: Vec<u64>,
    /// Total de registros que coincidieron con la regla (puede ser mayor que
    /// `evidence` por el límite, o estar sesgado por registros descartados del
    /// buffer).
    pub evidence_total: usize,
    /// `true` si la evidencia está incompleta: se truncó el listado por el
    /// límite, algún registro citado estaba truncado, o la coincidencia
    /// ocurrió en un registro truncado sin cita (posible causa de menos
    /// referencias de las esperadas).
    pub evidence_incomplete: bool,
}

/// Límites de la salida de [`diagnose`]. Acotan la cantidad de hallazgos y
/// de referencias almacenadas, no el consumo total del proceso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiagnosticsLimits {
    pub max_findings: usize,
    pub max_evidence_per_finding: usize,
}

impl Default for DiagnosticsLimits {
    fn default() -> Self {
        Self {
            max_findings: DEFAULT_MAX_FINDINGS,
            max_evidence_per_finding: DEFAULT_MAX_EVIDENCE_PER_FINDING,
        }
    }
}

impl DiagnosticsLimits {
    /// Evita límites nulos que harían imposible emitir cualquier hallazgo.
    fn normalized(self) -> Self {
        Self {
            max_findings: self.max_findings.max(1),
            max_evidence_per_finding: self.max_evidence_per_finding.max(1),
        }
    }
}

// ---------------------------------------------------------------------------
// Patrones
// ---------------------------------------------------------------------------

/// Regla de coincidencia: `alternatives` es una lista de conjuntos de
/// subcadenas; el patrón se cumple si **todas** las subcadenas de alguna
/// alternativa aparecen en el texto (ya en minúsculas ASCII). Las subcadenas
/// no requieren contigüidad ni orden; se eligen deliberadamente largas y
/// específicas para evitar falsos positivos.
struct MessageRule {
    code: DiagnosticCode,
    alternatives: &'static [&'static [&'static str]],
    /// Códigos de los textos de la regla (los redacta el front).
    title: &'static str,
    /// Frase que completa: «Los registros indican que …».
    observation: &'static str,
    possible_cause: &'static str,
    recommendation: &'static str,
}

/// Tabla de reglas: máxima especificidad razonable sobre el texto que emiten
/// los motores (inglés). Ampliar solo con frases verificadas y una prueba de
/// falso positivo que acote la regla.
const MESSAGE_RULES: &[MessageRule] = &[
    MessageRule {
        code: DiagnosticCode::PortInUse,
        alternatives: &[
            &["address already in use"],
            &["only one usage of each socket address"],
            &["already in use", "port"],
        ],
        title: "diagnosis.title.portInUse",
        observation: "diagnosis.observation.portInUse",
        possible_cause: "diagnosis.possibleCause.portInUse",
        recommendation: "diagnosis.recommendation.portInUse",
    },
    MessageRule {
        code: DiagnosticCode::OutOfMemory,
        alternatives: &[
            &["out of memory"],
            &["failed to allocate"],
            &["cannot allocate"],
            &["could not allocate"],
            &["allocation failed"],
        ],
        title: "diagnosis.title.outOfMemory",
        observation: "diagnosis.observation.outOfMemory",
        // Deliberadamente NO se atribuye a VRAM: los patrones anteriores
        // aparecen igual por falta de RAM o por el límite del proceso.
        possible_cause: "diagnosis.possibleCause.outOfMemory",
        recommendation: "diagnosis.recommendation.outOfMemory",
    },
    MessageRule {
        code: DiagnosticCode::CudaInitFailed,
        alternatives: &[&["cuda", "fail", "initializ"]],
        title: "diagnosis.title.cudaInitFailed",
        observation: "diagnosis.observation.cudaInitFailed",
        possible_cause: "diagnosis.possibleCause.cudaInitFailed",
        recommendation: "diagnosis.recommendation.cudaInitFailed",
    },
    MessageRule {
        code: DiagnosticCode::NoCudaDevice,
        alternatives: &[
            &["no cuda-capable device"],
            &["no cuda device"],
            &["no cuda devices"],
            &["cuda", "no devices"],
        ],
        title: "diagnosis.title.noCudaDevice",
        observation: "diagnosis.observation.noCudaDevice",
        possible_cause: "diagnosis.possibleCause.noCudaDevice",
        recommendation: "diagnosis.recommendation.noCudaDevice",
    },
    // Visto el 2026-12-26 en una RX 6650 XT: otro programa colgó el controlador, y
    // hasta reiniciar no respondía ni a ROCm ni a Vulkan. «launch failure» es también
    // el nombre que le da CUDA.
    MessageRule {
        code: DiagnosticCode::CardNotResponding,
        alternatives: &[
            &["unspecified launch failure"],
            &["errordevicelost"],
            &["device lost on"],
            &["gpu is lost"],
        ],
        title: "diagnosis.title.cardNotResponding",
        observation: "diagnosis.observation.cardNotResponding",
        possible_cause: "diagnosis.possibleCause.cardNotResponding",
        recommendation: "diagnosis.recommendation.cardNotResponding",
    },
    MessageRule {
        code: DiagnosticCode::ModelNotFound,
        alternatives: &[
            &["model", "not found"],
            &["model", "does not exist"],
            &["model", "no such file"],
        ],
        title: "diagnosis.title.modelNotFound",
        observation: "diagnosis.observation.modelNotFound",
        possible_cause: "diagnosis.possibleCause.modelNotFound",
        recommendation: "diagnosis.recommendation.modelNotFound",
    },
    MessageRule {
        code: DiagnosticCode::PermissionDenied,
        alternatives: &[
            &["permission denied"],
            &["access denied"],
            &["access is denied"],
        ],
        title: "diagnosis.title.permissionDenied",
        observation: "diagnosis.observation.permissionDenied",
        possible_cause: "diagnosis.possibleCause.permissionDenied",
        recommendation: "diagnosis.recommendation.permissionDenied",
    },
    MessageRule {
        code: DiagnosticCode::ModelFormatIncompatible,
        alternatives: &[
            &["unsupported", "model"],
            &["model", "not supported"],
            &["invalid", "gguf"],
            &["gguf", "not valid"],
            &["corrupt", "model"],
            &["model", "corrupted"],
        ],
        title: "diagnosis.title.modelFormatIncompatible",
        observation: "diagnosis.observation.modelFormatIncompatible",
        possible_cause: "diagnosis.possibleCause.modelFormatIncompatible",
        recommendation: "diagnosis.recommendation.modelFormatIncompatible",
    },
    MessageRule {
        code: DiagnosticCode::UnrecognizedArgument,
        alternatives: &[
            &["unknown argument"],
            &["unrecognized argument"],
            &["invalid argument"],
            &["unknown option"],
            &["unrecognized option"],
        ],
        title: "diagnosis.title.unrecognizedArgument",
        observation: "diagnosis.observation.unrecognizedArgument",
        possible_cause: "diagnosis.possibleCause.unrecognizedArgument",
        recommendation: "diagnosis.recommendation.unrecognizedArgument",
    },
    MessageRule {
        code: DiagnosticCode::ModelLoadFailed,
        alternatives: &[
            &["failed to load model"],
            &["failed to load llama model"],
            &["error loading model"],
            &["could not load model"],
            &["unable to load model"],
        ],
        title: "diagnosis.title.modelLoadFailed",
        observation: "diagnosis.observation.modelLoadFailed",
        // Regla de cierre: se emite además de otras reglas, pero su texto
        // deriva al usuario a la línea concreta en lugar de inventar causas.
        possible_cause: "diagnosis.possibleCause.modelLoadFailed",
        recommendation: "diagnosis.recommendation.modelLoadFailed",
    },
];

/// Comprueba si todas las subcadenas de `needles` aparecen en `haystack`
/// (texto ya en minúsculas ASCII). Agujas más largas que el texto no caben.
fn contains_all(haystack: &str, needles: &[&str]) -> bool {
    needles
        .iter()
        .all(|n| n.len() <= haystack.len() && haystack.contains(n))
}

// ---------------------------------------------------------------------------
// Motor
// ---------------------------------------------------------------------------

/// Estado acumulador por combinación (generación, código). Un vector ordenado
/// por clave: con menos de una decena de códigos por generación es más simple
/// que un mapa y conserva el orden de emisión.
struct MatchGroup {
    generation: u64,
    code: DiagnosticCode,
    /// Secuencias citadas como evidencia, ordenadas y sin duplicados.
    evidence: Vec<u64>,
    /// Nº total de registros que coincidieron (puede superar el límite de citas).
    matches: usize,
    /// Algún registro que coincidió estaba truncado (la evidencia pudo perder
    /// el término final del patrón).
    any_truncated: bool,
    /// El listado de evidencia se quedó por el límite.
    capped: bool,
}

impl MatchGroup {
    fn add(&mut self, sequence: u64, limits: &DiagnosticsLimits) {
        self.matches += 1;
        if self.evidence.len() >= limits.max_evidence_per_finding {
            self.capped = true;
            return;
        }
        match self.evidence.binary_search(&sequence) {
            Ok(_) => {
                self.matches -= 1; // duplicado real: no cuenta
            }
            Err(pos) => self.evidence.insert(pos, sequence),
        }
    }
}

/// ¿Dice este texto que la tarjeta no responde? La misma regla que con los
/// registros, para lo que escribe un programa que no pasa por ellos.
pub fn card_not_responding(text: &str) -> bool {
    MESSAGE_RULES
        .iter()
        .filter(|rule| rule.code == DiagnosticCode::CardNotResponding)
        .flat_map(|rule| rule.alternatives)
        .any(|words| {
            text.lines()
                .any(|line| contains_all(&line.to_ascii_lowercase(), words))
        })
}

/// Analiza registros ya redactados y devuelve los hallazgos, ordenados por
/// generación y, dentro de cada una, por secuencia del primer registro que
/// los confirmó. Nunca mezcla generaciones: un hallazgo solo cita registros
/// de la suya.
///
/// Entrada: registros procedentes de [`LogBuffer`] (ya ensamblados, saneados
/// y redactados). Este motor no accede a red ni a procesos, no ejecuta nada,
/// no modifica la configuración y no vuelve a almacenar texto.
pub fn diagnose(records: &[LogRecord]) -> Vec<Diagnostic> {
    diagnose_with_limits(records, &DiagnosticsLimits::default())
}

/// [`diagnose`] con límites explícitos de hallazgos y de evidencia.
pub fn diagnose_with_limits(records: &[LogRecord], limits: &DiagnosticsLimits) -> Vec<Diagnostic> {
    let limits = limits.normalized();
    let mut groups: Vec<MatchGroup> = Vec::new();

    for record in records {
        // Minúsculas ASCII: los patrones son ASCII y evita el plegado
        // multibyte de `to_lowercase` (p. ej. la «İ» turca).
        let text = record.message.to_ascii_lowercase();
        for rule in MESSAGE_RULES {
            if !rule.alternatives.iter().any(|alt| contains_all(&text, alt)) {
                continue;
            }
            // Un mismo registro puede confirmar varias reglas legítimamente
            // (p. ej. «failed to load model: cannot allocate memory»); no se
            // corta al primer patrón. La deduplicación es por (generación,
            // código), no por registro.
            match groups
                .iter_mut()
                .find(|g| g.generation == record.generation && g.code == rule.code)
            {
                Some(group) => {
                    group.add(record.sequence, &limits);
                    if record.truncated {
                        group.any_truncated = true;
                    }
                }
                None => groups.push(MatchGroup {
                    generation: record.generation,
                    code: rule.code,
                    evidence: vec![record.sequence],
                    matches: 1,
                    any_truncated: record.truncated,
                    capped: false,
                }),
            }
            // El orden de `groups` es el de primera coincidencia por
            // (generación, código); la emisión lo reordena de forma estable.
        }
    }

    // Orden determinista de emisión: generación y primera secuencia.
    groups.sort_by(|a, b| {
        a.generation
            .cmp(&b.generation)
            .then_with(|| a.evidence[0].cmp(&b.evidence[0]))
    });

    groups
        .into_iter()
        .take(limits.max_findings)
        .map(|group| {
            let rule = MESSAGE_RULES
                .iter()
                .find(|r| r.code == group.code)
                .expect("cada código de la tabla tiene su regla");
            let incomplete = group.capped || group.any_truncated;
            let sequences: Vec<String> = group.evidence.iter().map(|s| s.to_string()).collect();
            let mut notes = Vec::new();
            if group.capped {
                notes.push(
                    UiText::new("diagnosis.note.capped")
                        .int("cited", limits.max_evidence_per_finding)
                        .int("matches", group.matches),
                );
            }
            if group.any_truncated {
                notes.push(UiText::new("diagnosis.note.truncated"));
            }
            let observation = UiText::new("diagnosis.observation.records")
                .ui("fact", UiText::new(rule.observation))
                .int("matches", group.matches)
                .text("sequences", sequences.join(", "))
                .list("notes", notes);
            Diagnostic {
                code: group.code,
                severity: group.code.severity(),
                title: UiText::new(rule.title),
                observation,
                possible_cause: UiText::new(rule.possible_cause),
                recommendation: UiText::new(rule.recommendation),
                generation: group.generation,
                evidence: group.evidence,
                evidence_total: group.matches,
                evidence_incomplete: incomplete,
            }
        })
        .collect()
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("diagnosis.title.portInUse", &[]),
    UiCode::new("diagnosis.observation.portInUse", &[]),
    UiCode::new("diagnosis.possibleCause.portInUse", &[]),
    UiCode::new("diagnosis.recommendation.portInUse", &[]),
    UiCode::new("diagnosis.title.outOfMemory", &[]),
    UiCode::new("diagnosis.observation.outOfMemory", &[]),
    UiCode::new("diagnosis.possibleCause.outOfMemory", &[]),
    UiCode::new("diagnosis.recommendation.outOfMemory", &[]),
    UiCode::new("diagnosis.title.cudaInitFailed", &[]),
    UiCode::new("diagnosis.observation.cudaInitFailed", &[]),
    UiCode::new("diagnosis.possibleCause.cudaInitFailed", &[]),
    UiCode::new("diagnosis.recommendation.cudaInitFailed", &[]),
    UiCode::new("diagnosis.title.noCudaDevice", &[]),
    UiCode::new("diagnosis.observation.noCudaDevice", &[]),
    UiCode::new("diagnosis.possibleCause.noCudaDevice", &[]),
    UiCode::new("diagnosis.recommendation.noCudaDevice", &[]),
    UiCode::new("diagnosis.title.cardNotResponding", &[]),
    UiCode::new("diagnosis.observation.cardNotResponding", &[]),
    UiCode::new("diagnosis.possibleCause.cardNotResponding", &[]),
    UiCode::new("diagnosis.recommendation.cardNotResponding", &[]),
    UiCode::new("diagnosis.title.modelNotFound", &[]),
    UiCode::new("diagnosis.observation.modelNotFound", &[]),
    UiCode::new("diagnosis.possibleCause.modelNotFound", &[]),
    UiCode::new("diagnosis.recommendation.modelNotFound", &[]),
    UiCode::new("diagnosis.title.permissionDenied", &[]),
    UiCode::new("diagnosis.observation.permissionDenied", &[]),
    UiCode::new("diagnosis.possibleCause.permissionDenied", &[]),
    UiCode::new("diagnosis.recommendation.permissionDenied", &[]),
    UiCode::new("diagnosis.title.modelFormatIncompatible", &[]),
    UiCode::new("diagnosis.observation.modelFormatIncompatible", &[]),
    UiCode::new("diagnosis.possibleCause.modelFormatIncompatible", &[]),
    UiCode::new("diagnosis.recommendation.modelFormatIncompatible", &[]),
    UiCode::new("diagnosis.title.unrecognizedArgument", &[]),
    UiCode::new("diagnosis.observation.unrecognizedArgument", &[]),
    UiCode::new("diagnosis.possibleCause.unrecognizedArgument", &[]),
    UiCode::new("diagnosis.recommendation.unrecognizedArgument", &[]),
    UiCode::new("diagnosis.title.modelLoadFailed", &[]),
    UiCode::new("diagnosis.observation.modelLoadFailed", &[]),
    UiCode::new("diagnosis.possibleCause.modelLoadFailed", &[]),
    UiCode::new("diagnosis.recommendation.modelLoadFailed", &[]),
    UiCode::new(
        "diagnosis.observation.records",
        &[
            ("fact", ParamKind::UiText),
            ("matches", ParamKind::Int),
            ("sequences", ParamKind::Text),
            ("notes", ParamKind::UiTextList),
        ],
    ),
    UiCode::new(
        "diagnosis.note.capped",
        &[("cited", ParamKind::Int), ("matches", ParamKind::Int)],
    ),
    UiCode::new("diagnosis.note.truncated", &[]),
];

// Nota Git: el `.gitignore` de plantilla ignora cualquier ruta llamada
// `logs`; por coherencia con `logs.rs`, las pruebas viven en un archivo plano
// `diagnostics_tests.rs` declarado con `#[path]`.
#[cfg(test)]
#[path = "diagnostics_tests.rs"]
mod tests;
