//! Manifiestos de motor (T1.4A): tipos, carga y validación.
//!
//! # Qué es un manifiesto
//!
//! Un manifiesto es el conocimiento DECLARATIVO y VERSIONADO de qué paquete de
//! una release de un motor sirve para este equipo y qué requisitos debe
//! cumplir. Vive en `src-tauri/manifests/<engine-id>.json`, se incrusta en el
//! binario con [`include_str!`] y se valida en el arranque y en las pruebas.
//!
//! Reglas de contenido (compromisos de T1.4A):
//! - El manifiesto referencia al motor por su identificador del registro de
//!   T1.1 ([`super::registry::EngineId`]) y NO duplica la fuente `EngineSource`
//!   de T1.3: el catálogo (qué releases existen) y el manifiesto (qué paquete
//!   sirve y con qué requisitos) son piezas separadas que se cruzan en el
//!   evaluador ([`super::requirements`]).
//! - Cada requisito numérico lleva `evidence` (fuente + fecha de verificación)
//!   o `assumed: true` con nota. PROHIBIDO inventar cifras: un mínimo no
//!   documentado NO se pone.
//! - `appliesTo` acota el rango de versiones del motor al que aplica el
//!   manifiesto; una versión fuera de rango no se evalúa con este manifiesto
//!   (el evaluador lo declara, nunca afirma compatibilidad).
//!
//! # Glob acotado del nombre del paquete
//!
//! El patrón de nombre de asset es un glob SIMPLE y acotado: solo el comodín
//! `*` (secuencia arbitraria, incluida la vacía). No hay regex: se descarta a
//! propósito (superficie de parsing mayor sin necesidad —los nombres de
//! paquete publicados son datos no confiables y un matcher propio acotado es
//! más seguro y suficiente). La validación rechaza cualquier otro carácter
//! especial (`?`, `[`, `]`, `\`…): el matcher no tiene sorpresas.
//!
//! # Validación
//!
//! `EngineManifest::validate` es exhaustivo y fail-closed: esquema
//! desconocido, identificador de motor inválido, rangos incoherentes,
//! patrones/entrypoints inseguros, requisitos sin respaldo, campos fuera del
//! contrato (`deny_unknown_fields` en todo el esquema). Un manifiesto
//! incorporado que no valide NO se anuncia: el error se declara.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

use super::catalog::{compare_versions, parse_version};
use super::registry::EngineId;
#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

/// Versión del esquema de manifiesto admitida por esta compilación de la app.
/// Un manifiesto con cualquier otro `schemaVersion` se rechaza
/// (`unsupportedSchemaVersion`): no se interpretan esquemas desconocidos.
pub const SUPPORTED_SCHEMA_VERSION: u32 = 1;

/// Límite de longitud del patrón glob del nombre del paquete (acotamiento
/// deliberado: los patrones reales son cortos; acota el trabajo del matcher).
pub const MAX_NAME_PATTERN_LEN: usize = 256;

/// Límite de longitud del entrypoint relativo de un paquete.
pub const MAX_ENTRYPOINT_LEN: usize = 256;

/// Máximo de patrones por comprobación de bibliotecas compartidas (T1.4C):
/// acota la búsqueda de archivos (las comprobaciones reales declaran dos:
/// runtime y cuBLAS).
pub const MAX_SHARED_LIBRARY_PATTERNS: usize = 16;

// ---------------------------------------------------------------------------
// Tipos del esquema (serialización camelCase espejo del JSON)
// ---------------------------------------------------------------------------

/// Sistema operativo de un paquete del manifiesto. Catálogo cerrado del
/// producto multiplataforma (Windows, Linux, macOS): una plataforma futura se
/// añade aquí CON evidencia real (mismo principio de catálogo cerrado que
/// [`super::registry::Platform`] y [`super::registry::EngineSource`]); no se
/// aceptan cadenas sueltas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Windows,
    Linux,
    MacOS,
}

/// Arquitectura de un paquete del manifiesto. Catálogo cerrado (x64, arm64):
/// las arquitecturas reales de los motores de inferencia del producto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arch {
    X64,
    Arm64,
}

/// Vendor del acelerador de un paquete. Catálogo cerrado con los vendors del
/// producto (NVIDIA, AMD, Intel, Apple, CPU); un vendor futuro se añade con
/// evidencia real, no como cadena suelta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Apple,
    /// Sin acelerador dedicado: el paquete funciona por CPU.
    Cpu,
}

/// Formato del archive publicado. Catálogo cerrado: se añade una variante con
/// un archive real que la use (no se aceptan cadenas sueltas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArchiveKind {
    Zip,
    #[serde(rename = "tar.gz")]
    TarGz,
}

/// Extensión de CPU que un requisito puede exigir. Catálogo cerrado con las
/// extensiones x86 detectables con `std::is_x86_feature_detected!`
/// (`avx512f` es la base de AVX-512). Una extensión futura se añade con
/// evidencia real y su detección correspondiente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CpuExtension {
    Avx2,
    #[serde(rename = "avx512f")]
    Avx512F,
}

/// Respaldo de un dato del manifiesto: fuente (URL o ruta del README
/// empaquetado) y fecha de verificación (ISO `YYYY-MM-DD`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Evidence {
    pub source: String,
    pub verified_at: String,
}

/// Rango de versiones del motor al que aplica el manifiesto (`appliesTo`).
/// Límites inclusivos y opcionales; las versiones se comparan NUMÉRICAMENTE
/// (el analizador del catálogo T1.3, jamás lexicográfica).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionRange {
    #[serde(default)]
    pub min_version: Option<String>,
    #[serde(default)]
    pub max_version: Option<String>,
}

impl VersionRange {
    /// ¿Cubre este rango la versión dada? Una versión no analizable NO está
    /// cubierta (no se afirma alcance sobre lo irreconocible). Los límites se
    /// validan al cargar el manifiesto (forma y coherencia), por lo que aquí
    /// su análisis no puede fallar; si llegara a fallar, el rango no cubre
    /// (fail-closed, nunca se afirma alcance a ciegas).
    pub fn contains(&self, version: &str) -> bool {
        let Some(parsed) = parse_version(version) else {
            return false;
        };
        if let Some(min) = &self.min_version {
            let Some(min_parsed) = parse_version(min) else {
                return false;
            };
            if compare_versions(&parsed, &min_parsed) == std::cmp::Ordering::Less {
                return false;
            }
        }
        if let Some(max) = &self.max_version {
            let Some(max_parsed) = parse_version(max) else {
                return false;
            };
            if compare_versions(&parsed, &max_parsed) == std::cmp::Ordering::Greater {
                return false;
            }
        }
        true
    }
}

/// Acelerador de un paquete: vendor y sus requisitos propios. Los requisitos
/// numéricos (`minComputeCapability`, `maxComputeCapability`,
/// `minCudaDriverApi`) exigen `evidence`: toda cifra del manifiesto es
/// trazable. `minCudaDriverApi` es la versión MAYOR de la API CUDA del
/// driver (lo que se lee en T1.4B), nunca un número de driver.
///
/// `maxComputeCapability` (opcional, T1.4B): la compute capability MÁS
/// NUEVA que la fuente documenta para este paquete. Semántica de evaluación
/// (T1.4B): una GPU por debajo del mínimo no cumple; dentro de
/// `[min, max]` cumple; por ENCIMA del máximo documentado queda
/// `unverified` («arquitectura más nueva que la documentada»: nunca se
/// afirma compatibilidad con lo no documentado). Sin `max`, el criterio es
/// solo el mínimo (`>= min` cumple).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Accelerator {
    pub vendor: Vendor,
    #[serde(default)]
    pub min_compute_capability: Option<String>,
    #[serde(default)]
    pub max_compute_capability: Option<String>,
    #[serde(default)]
    pub min_cuda_driver_api: Option<u32>,
    /// Para qué arquitecturas de AMD está compilado, como las nombra ROCm
    /// («gfx1032»). El código de una no vale para otra (T11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub architectures: Vec<String>,
    #[serde(default)]
    pub evidence: Option<Evidence>,
}

impl Accelerator {
    /// ¿Pide algo que se pueda comprobar en la tarjeta?
    pub fn has_requirements(&self) -> bool {
        self.has_numeric_requirements() || !self.architectures.is_empty()
    }

    /// `true` si el acelerador tiene algún requisito numérico propio.
    pub fn has_numeric_requirements(&self) -> bool {
        self.min_compute_capability.is_some()
            || self.max_compute_capability.is_some()
            || self.min_cuda_driver_api.is_some()
    }
}

/// Paquete declarado por el manifiesto: qué asset de una release sirve, para
/// qué plataforma y con qué acelerador, y qué entrypoint relativo contiene.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestPackage {
    /// Glob acotado del nombre del asset (solo `*` como comodín).
    pub name_pattern: String,
    pub os: Os,
    pub arch: Arch,
    #[serde(default)]
    pub accelerator: Option<Accelerator>,
    /// El mismo paquete vale también con estas tarjetas (T11). El de Strata trae el
    /// programa, y luego baja el motor de la que haya.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_for: Vec<Accelerator>,
    /// Ruta relativa del ejecutable dentro del archive (p. ej.
    /// `bin/basalt.exe`); validada como relativa y segura.
    pub entrypoint: String,
    pub archive_kind: ArchiveKind,
    /// Otros paquetes de la MISMA release que hacen falta con este (llama.cpp
    /// para NVIDIA: las bibliotecas CUDA van aparte). Glob del nombre, mismo
    /// tipo de archivo, y se extraen en la misma carpeta. Cada patrón tiene que
    /// casar con un solo asset; si no, el paquete no se puede instalar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<String>,
    /// Bibliotecas que también hacen falta y publica otro.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub libraries: Vec<PinnedLibrary>,
}

impl ManifestPackage {
    /// Las tarjetas para las que es, la principal primero.
    pub fn accelerators(&self) -> impl Iterator<Item = &Accelerator> {
        self.accelerator.iter().chain(&self.also_for)
    }

    /// Las bibliotecas que necesita en un equipo con tarjetas de esas arquitecturas.
    pub fn libraries_for(&self, architectures: &[String]) -> Vec<&PinnedLibrary> {
        self.libraries
            .iter()
            .filter(|library| {
                library
                    .architecture
                    .as_ref()
                    .is_none_or(|needed| architectures.contains(needed))
            })
            .collect()
    }
}

/// Biblioteca que hace falta con un paquete y no va en su release (T11): el llama.cpp para
/// ROCm necesita las de AMD, y desde agosto de 2026 ya no las trae.
///
/// AMD no publica la firma de sus archivos, así que el manifiesto fija cada uno: de dónde se
/// baja, cuánto ocupa y su SHA-256. Un archivo que cambie deja de valer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PinnedLibrary {
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
    /// Solo para las tarjetas de esta arquitectura. Ausente = para todas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub architecture: Option<String>,
    /// Carpeta del archivo (un `.zip`) de la que se saca, y a cuál de la instalación va.
    pub from: String,
    pub into: String,
    /// Lo que se saca de `from`: archivos, o carpetas enteras. Lo demás no se extrae.
    pub only: Vec<String>,
}

impl PinnedLibrary {
    /// El nombre del archivo.
    pub fn name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or_default()
    }
}

/// Tipo de requisito de un manifiesto. Catálogo cerrado:
/// - `osVersion`: versión mínima de SO para el alcance indicado.
/// - `cpuExtension`: extensión de CPU exigida (debe acotarse a `x64`: las
///   extensiones del catálogo son concepts de x86).
/// - `runtimeDependency`: dependencia de runtime documentada (nombre tal cual
///   la documenta la fuente; SOLO si está documentada).
/// - `memoryMinimum` / `diskMinimum`: mínimos de RAM/disco en bytes; SOLO si
///   están documentados con cifra (PROHIBIDO inventar cifras).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RequirementKind {
    OsVersion,
    CpuExtension,
    RuntimeDependency,
    MemoryMinimum,
    DiskMinimum,
}

/// Alcance de un requisito: a qué SO/arquitectura aplica. Sin campos = a
/// todos los paquetes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequirementScope {
    #[serde(default)]
    pub os: Option<Os>,
    #[serde(default)]
    pub arch: Option<Arch>,
}

impl RequirementScope {
    /// `true` si el alcance no fija ninguna condición (aplica a todos).
    pub fn is_empty(&self) -> bool {
        self.os.is_none() && self.arch.is_none()
    }
}

/// Cómo se comprueba una dependencia de runtime (T1.4C). Catálogo cerrado de
/// comprobaciones con evidencia de ARCHIVO (nunca se ejecuta nada): cada tipo
/// dice qué se lee y dónde. Un requisito `runtimeDependency` SIN `check` no
/// tiene forma de comprobarse declarativamente: el evaluador lo declara
/// «sin comprobación declarada» (desconocido, nunca cumplido).
///
/// Los campos son `deny_unknown_fields` y las variantes se discriminan con
/// `"type"` (catálogo cerrado: una variante futura se añade con su verificador
/// real, no como cadena suelta).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum DependencyCheck {
    /// Python BASE del equipo: candidatos en el PATH y en los directorios de
    /// instalación conocidos derivados del entorno. La versión solo se afirma
    /// con evidencia de archivo (la DLL `python3XY.dll` junto al ejecutable en
    /// Windows; el nombre `python3.X` en Unix).
    PythonBase {
        /// Versión mínima (p. ej. «3.12»), analizable con el comparador del
        /// catálogo.
        #[serde(rename = "minVersion")]
        min_version: String,
    },
    /// Python de la INSTALACIÓN del motor: el directorio `.venv` (relativo a
    /// la raíz de la instalación) y su versión leída de `pyvenv.cfg`.
    PythonVenv {
        /// Directorio de la venv relativo a la raíz de la instalación (p. ej.
        /// `.venv`); ruta relativa segura.
        dir: String,
        /// Versión mínima del intérprete de la venv (p. ej. «3.12»).
        #[serde(rename = "minVersion")]
        min_version: String,
    },
    /// Requisitos de INSTALACIÓN del motor: las líneas con paquete fijado de
    /// un archivo de requisitos (p. ej. `requirements.txt`) contrastadas con
    /// los `<nombre>-<versión>.dist-info` presentes en el `site-packages` de
    /// la venv (nombres normalizados según PEP 503).
    PythonRequirements {
        /// Archivo de requisitos relativo a la raíz de la instalación.
        file: String,
        /// Directorio de la venv donde está el `site-packages` (p. ej.
        /// `.venv`); ruta relativa segura.
        #[serde(rename = "venvDir")]
        venv_dir: String,
    },
    /// Bibliotecas compartidas del sistema: archivos que casa el glob
    /// acotado de T1.4A (solo `*`) en los directorios de búsqueda de
    /// bibliotecas del equipo (rutas de biblioteca documentadas: PATH y
    /// directorios de CUDA en Windows; `LD_LIBRARY_PATH` y
    /// `/usr/local/cuda/lib64` en Linux). Se informa DÓNDE se encontró cada
    /// una.
    SharedLibrary {
        /// Plataforma para la que valen los patrones (nombres de biblioteca
        /// distintos por SO).
        os: Os,
        /// Patrones glob acotado (p. ej. `cudart64_13*.dll`,
        /// `libcudart.so.13*`): no vacíos, validados con la política del glob
        /// de paquetes.
        patterns: Vec<String>,
    },
}

/// Quién resuelve una dependencia de runtime (T1.4C). Catálogo cerrado:
/// - `appManaged`: la app podrá prepararlo al instalar (T1.5: la venv y los
///   paquetes de requirements.txt).
/// - `userAction`: el usuario debe instalarlo; la app solo orienta (Python
///   base del equipo, bibliotecas de runtime de CUDA si hicieran falta).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProvisionKind {
    AppManaged,
    UserAction,
}

/// Requisito del manifiesto. Forma del JSON (campos planos; la validación
/// exige exactamente los de su `kind`):
///
/// ```json
/// { "id": "linux-x64-avx2", "kind": "cpuExtension", "extension": "avx2",
///   "scope": { "os": "linux", "arch": "x64" },
///   "evidence": { "source": "…", "verifiedAt": "2026-12-09" } }
/// ```
///
/// Respaldo: `evidence` O `assumed: true` con `note`. `note` es una
/// aclaración opcional en cualquiera de las dos formas.
///
/// Los requisitos `runtimeDependency` pueden declarar además (T1.4C, ambos
/// OPCIONALES y retrocompatibles —sin bump de `schemaVersion`—):
/// - `check`: cómo se comprueba con evidencia de archivo ([`DependencyCheck`]).
/// - `provision`: quién lo resuelve ([`ProvisionKind`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestRequirement {
    /// Identificador estable del requisito dentro del manifiesto.
    pub id: String,
    pub kind: RequirementKind,
    #[serde(default)]
    pub scope: Option<RequirementScope>,
    // Campos específicos por kind (la validación exige exactamente los del kind):
    /// Versión mínima (requisito `osVersion`).
    #[serde(default)]
    pub min_version: Option<String>,
    /// Extensión exigida (requisito `cpuExtension`).
    #[serde(default)]
    pub extension: Option<CpuExtension>,
    /// Nombre de la dependencia tal cual la documenta la fuente
    /// (requisito `runtimeDependency`).
    #[serde(default)]
    pub name: Option<String>,
    /// Bytes mínimos (requisitos `memoryMinimum`/`diskMinimum`).
    #[serde(default)]
    pub bytes: Option<u64>,
    // Campos de comprobación de dependencias (T1.4C; solo
    // `runtimeDependency`, opcionales):
    /// Cómo se comprueba la dependencia con evidencia de archivo
    /// (requisito `runtimeDependency`). Sin él, el requisito se declara
    /// «sin comprobación declarada» (desconocido).
    #[serde(default)]
    pub check: Option<DependencyCheck>,
    /// Quién resuelve la dependencia si falta (requisito
    /// `runtimeDependency`): la app al instalar o el usuario.
    #[serde(default)]
    pub provision: Option<ProvisionKind>,
    // Respaldo del requisito:
    #[serde(default)]
    pub evidence: Option<Evidence>,
    #[serde(default)]
    pub assumed: Option<bool>,
    /// Aclaración opcional (obligatoria si `assumed: true`).
    #[serde(default)]
    pub note: Option<String>,
}

/// Manifiesto completo de un motor: esquema versionado, rango de versiones
/// al que aplica, paquetes declarados y requisitos con respaldo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EngineManifest {
    /// Versión del esquema (debe ser [`SUPPORTED_SCHEMA_VERSION`]).
    pub schema_version: u32,
    /// Identificador estable del motor del registro de T1.1 (NO duplica la
    /// fuente `EngineSource` de T1.3: catálogo y manifiesto son piezas
    /// separadas).
    pub engine_id: String,
    /// Rango de versiones del motor al que aplica el manifiesto.
    pub applies_to: VersionRange,
    /// Paquetes declarados (qué asset sirve, para qué plataforma y con qué
    /// acelerador/entrypoint).
    pub packages: Vec<ManifestPackage>,
    /// Requisitos comunes con respaldo (evidencia o suposición declarada).
    pub requirements: Vec<ManifestRequirement>,
}

// ---------------------------------------------------------------------------
// Error del manifiesto (código estable + mensaje legible en español)
// ---------------------------------------------------------------------------

/// Error de un manifiesto: forma inválida, contenido incoherente o esquema
/// no admitido. Nunca representa un fallo de IPC: viaja dentro del informe de
/// compatibilidad (o se declara en el arranque) para que nada se afirme sin
/// un manifiesto válido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// El JSON del manifiesto no se puede analizar (sintaxis o tipos).
    Unparseable(String),
    /// El `schemaVersion` no es el admitido por esta compilación.
    UnsupportedSchemaVersion(u32),
    /// El identificador de motor no cumple la política de identificadores
    /// estables del registro (T1.1).
    InvalidEngineId(String),
    /// El identificador del manifiesto no coincide con el del registro al que
    /// se va a cargar (la clave del archivo es la fuente esperada).
    EngineIdMismatch {
        manifest_id: String,
        expected_id: String,
    },
    /// Un campo del esquema no existe en el contrato (`deny_unknown_fields`).
    UnknownField(String),
    /// El rango `appliesTo` es incoherente (versión no analizable o mínimo
    /// mayor que el máximo).
    IncoherentRange(String),
    /// La lista de paquetes está vacía o contiene un paquete inválido.
    InvalidPackage(String),
    /// El glob del nombre del paquete no cumple la política acotada.
    InvalidNamePattern(String),
    /// Dos paquetes declaran el mismo patrón (ambigüedad: un asset no puede
    /// tener dos paquetes).
    DuplicateNamePattern(String),
    /// El entrypoint no es una ruta relativa segura.
    InvalidEntrypoint(String),
    /// La lista de requisitos está vacía o contiene un requisito inválido.
    InvalidRequirement(String),
    /// Identificadores de requisito duplicados dentro del manifiesto.
    DuplicateRequirementId(String),
    /// La fecha de verificación (`verifiedAt`) no es ISO `YYYY-MM-DD`.
    InvalidVerifiedDate(String),
}

impl ManifestError {
    /// Código estable (camelCase) para que la interfaz diferencie el fallo.
    ///
    /// Contrato deliberado (mismo patrón que `RegistryError::code` /
    /// `CatalogError::code`): el comando IPC actual rechaza con el mensaje
    /// legible (vía consistente con la resolución de motores del catálogo),
    /// y el código lo consumen las pruebas y el futuro informe estructurado
    /// de compatibilidad.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unparseable(_) => "unparseable",
            Self::UnsupportedSchemaVersion(_) => "unsupportedSchemaVersion",
            Self::InvalidEngineId(_) => "invalidEngineId",
            Self::EngineIdMismatch { .. } => "engineIdMismatch",
            Self::UnknownField(_) => "unknownField",
            Self::IncoherentRange(_) => "incoherentRange",
            Self::InvalidPackage(_) => "invalidPackage",
            Self::InvalidNamePattern(_) => "invalidNamePattern",
            Self::DuplicateNamePattern(_) => "duplicateNamePattern",
            Self::InvalidEntrypoint(_) => "invalidEntrypoint",
            Self::InvalidRequirement(_) => "invalidRequirement",
            Self::DuplicateRequirementId(_) => "duplicateRequirementId",
            Self::InvalidVerifiedDate(_) => "invalidVerifiedDate",
        }
    }
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::Unparseable(detail) => {
                format!("El manifiesto del motor no es un JSON válido: {detail}.")
            }
            Self::UnsupportedSchemaVersion(version) => format!(
                "El manifiesto declara el esquema de versión {version}, pero esta aplicación solo admite el esquema {SUPPORTED_SCHEMA_VERSION}: no se interpretan esquemas desconocidos."
            ),
            Self::InvalidEngineId(id) => {
                format!(
                    "El identificador de motor «{id}» del manifiesto no es válido: usa letras, números, «-» o «_», empieza y termina por letra o número, y no pases de 64 caracteres."
                )
            }
            Self::EngineIdMismatch {
                manifest_id,
                expected_id,
            } => format!(
                "El manifiesto se carga para el motor «{expected_id}» pero declara el identificador «{manifest_id}\": no coincide con el registro de motores."
            ),
            Self::UnknownField(detail) => {
                format!("El manifiesto contiene un campo fuera del contrato: {detail}.")
            }
            Self::IncoherentRange(detail) => {
                format!(
                    "El rango de versiones «appliesTo» del manifiesto es incoherente: {detail}."
                )
            }
            Self::InvalidPackage(detail) => {
                format!("Un paquete del manifiesto es inválido: {detail}.")
            }
            Self::InvalidNamePattern(pattern) => {
                format!(
                    "El patrón de nombre de paquete «{pattern}» no es un glob válido: solo se permite el comodín «*», sin caracteres especiales, y con un máximo de {MAX_NAME_PATTERN_LEN} caracteres."
                )
            }
            Self::DuplicateNamePattern(pattern) => {
                format!(
                    "El patrón de nombre de paquete «{pattern}» está declarado por más de un paquete: un asset no puede tener dos paquetes."
                )
            }
            Self::InvalidEntrypoint(entrypoint) => {
                format!(
                    "El entrypoint «{entrypoint}» no es una ruta relativa segura: se requiere una ruta relativa con componentes seguros (sin «..», sin rutas absolutas ni unidades)."
                )
            }
            Self::InvalidRequirement(detail) => {
                format!("Un requisito del manifiesto es inválido: {detail}.")
            }
            Self::DuplicateRequirementId(id) => {
                format!("El identificador de requisito «{id}» está duplicado en el manifiesto.")
            }
            Self::InvalidVerifiedDate(date) => {
                format!(
                    "La fecha de verificación «{date}» del manifiesto no es una fecha ISO (YYYY-MM-DD)."
                )
            }
        };
        f.write_str(&message)
    }
}

impl std::error::Error for ManifestError {}

// ---------------------------------------------------------------------------
// Validación exhaustiva (fail-closed)
// ---------------------------------------------------------------------------

impl EngineManifest {
    /// Valida el manifiesto completo. Devuelve el primer hallazgo (en orden
    /// declarativo); un manifiesto inválido NO se usa nunca: el error se
    /// declara con código estable.
    ///
    /// `expected_engine_id`: identificador del registro para el que se carga
    /// el manifiesto (la clave del archivo incrustado). `None` en validaciones
    /// aisladas (pruebas de esquema) que no cruzan con el registro.
    pub fn validate(&self, expected_engine_id: Option<&str>) -> Result<(), ManifestError> {
        if self.schema_version != SUPPORTED_SCHEMA_VERSION {
            return Err(ManifestError::UnsupportedSchemaVersion(self.schema_version));
        }
        // Identificador de motor: política estable del registro (T1.1) y
        // coincidencia con el motor para el que se carga.
        let engine_id = EngineId::parse(&self.engine_id)
            .map_err(|_| ManifestError::InvalidEngineId(self.engine_id.clone()))?;
        if let Some(expected) = expected_engine_id {
            if engine_id.as_str() != expected {
                return Err(ManifestError::EngineIdMismatch {
                    manifest_id: self.engine_id.clone(),
                    expected_id: expected.to_string(),
                });
            }
        }
        self.validate_range()?;
        self.validate_packages()?;
        self.validate_requirements()?;
        Ok(())
    }

    fn validate_range(&self) -> Result<(), ManifestError> {
        // Límites opcionales e inclusivos: cada uno presente se analiza; con
        // los dos presentes, el mínimo no puede ser posterior al máximo. Sin
        // límites, el rango es abierto (la cobertura la declara el manifiesto;
        // el evaluador la usa tal cual).
        if let Some(min_raw) = &self.applies_to.min_version {
            let min = parse_version(min_raw).ok_or_else(|| {
                ManifestError::IncoherentRange(format!(
                    "el mínimo «{min_raw}» no es una versión analizable"
                ))
            })?;
            if let Some(max_raw) = &self.applies_to.max_version {
                let max = parse_version(max_raw).ok_or_else(|| {
                    ManifestError::IncoherentRange(format!(
                        "el máximo «{max_raw}» no es una versión analizable"
                    ))
                })?;
                if compare_versions(&min, &max) == std::cmp::Ordering::Greater {
                    return Err(ManifestError::IncoherentRange(format!(
                        "el mínimo «{min_raw}» es posterior al máximo «{max_raw}»"
                    )));
                }
            }
        } else if let Some(max_raw) = &self.applies_to.max_version {
            if parse_version(max_raw).is_none() {
                return Err(ManifestError::IncoherentRange(format!(
                    "el máximo «{max_raw}» no es una versión analizable"
                )));
            }
        }
        Ok(())
    }

    fn validate_packages(&self) -> Result<(), ManifestError> {
        if self.packages.is_empty() {
            return Err(ManifestError::InvalidPackage(
                "el manifiesto no declara ningún paquete".to_string(),
            ));
        }
        let mut seen_patterns: Vec<&str> = Vec::new();
        for (index, package) in self.packages.iter().enumerate() {
            let context = format!("paquete #{index}");
            if !is_valid_name_pattern(&package.name_pattern) {
                return Err(ManifestError::InvalidNamePattern(
                    package.name_pattern.clone(),
                ));
            }
            if seen_patterns.contains(&package.name_pattern.as_str()) {
                return Err(ManifestError::DuplicateNamePattern(
                    package.name_pattern.clone(),
                ));
            }
            seen_patterns.push(&package.name_pattern);
            for companion in &package.companions {
                if !is_valid_name_pattern(companion) {
                    return Err(ManifestError::InvalidNamePattern(companion.clone()));
                }
                if *companion == package.name_pattern {
                    return Err(ManifestError::DuplicateNamePattern(companion.clone()));
                }
            }
            if !is_valid_entrypoint(&package.entrypoint) {
                return Err(ManifestError::InvalidEntrypoint(package.entrypoint.clone()));
            }
            if package.accelerator.is_none() && !package.also_for.is_empty() {
                return Err(ManifestError::InvalidPackage(format!(
                    "{context}: «alsoFor» amplía las tarjetas de «accelerator», y no lo hay"
                )));
            }
            for accelerator in package.accelerators() {
                validate_accelerator(accelerator, &context)?;
            }
            validate_libraries(package, &context)?;
        }
        Ok(())
    }

    fn validate_requirements(&self) -> Result<(), ManifestError> {
        if self.requirements.is_empty() {
            return Err(ManifestError::InvalidRequirement(
                "el manifiesto no declara ningún requisito".to_string(),
            ));
        }
        let mut seen_ids: Vec<&str> = Vec::new();
        for (index, requirement) in self.requirements.iter().enumerate() {
            let context = format!("requisito #{index}");
            if requirement.id.is_empty() {
                return Err(ManifestError::InvalidRequirement(format!(
                    "{context}: el identificador del requisito está vacío"
                )));
            }
            if seen_ids.contains(&requirement.id.as_str()) {
                return Err(ManifestError::DuplicateRequirementId(
                    requirement.id.clone(),
                ));
            }
            seen_ids.push(&requirement.id);
            validate_requirement(requirement, &context)?;
        }
        Ok(())
    }
}

/// Valida un bloque de respaldo (`evidence` o `assumed` con nota). Exactamente
/// una forma: `evidence` XOR `assumed: true`. La nota es opcional en cualquier
/// forma (aclaración) y OBLIGATORIA cuando el respaldo es una suposición.
fn validate_support(
    evidence: &Option<Evidence>,
    assumed: &Option<bool>,
    note: &Option<String>,
    context: &str,
) -> Result<(), ManifestError> {
    let is_assumed = assumed.unwrap_or(false);
    match (evidence, is_assumed) {
        (Some(evidence), false) => {
            if evidence.source.trim().is_empty() {
                return Err(ManifestError::InvalidRequirement(format!(
                    "{context}: la fuente de la evidencia está vacía"
                )));
            }
            if !is_iso_date(&evidence.verified_at) {
                return Err(ManifestError::InvalidVerifiedDate(
                    evidence.verified_at.clone(),
                ));
            }
            Ok(())
        }
        (None, true) => match note {
            Some(note) if !note.trim().is_empty() => Ok(()),
            _ => Err(ManifestError::InvalidRequirement(format!(
                "{context}: un requisito supuesto (assumed) exige una nota que explique la suposición"
            ))),
        },
        (Some(_), true) => Err(ManifestError::InvalidRequirement(format!(
            "{context}: un requisito no puede llevar a la vez evidencia y «assumed: true»"
        ))),
        (None, false) => Err(ManifestError::InvalidRequirement(format!(
            "{context}: todo requisito lleva evidencia (fuente y fecha de verificación) o «assumed: true» con nota; sin respaldo alguno no se afirma el requisito"
        ))),
    }
}

/// Cada biblioteca, fijada del todo: la descarga y la extracción se fían de esto. Y ninguna
/// arquitectura declarada se queda sin las suyas.
fn validate_libraries(package: &ManifestPackage, context: &str) -> Result<(), ManifestError> {
    let invalid = |message: String| {
        Err(ManifestError::InvalidPackage(format!(
            "{context}: {message}"
        )))
    };
    let architectures = package
        .accelerator
        .as_ref()
        .map_or(&[][..], |accelerator| &accelerator.architectures);
    for library in &package.libraries {
        let name = library.name();
        if let Some(reason) = super::download::library_block(&library.url) {
            return invalid(format!(
                "la biblioteca «{name}» no sale de AMD ({})",
                reason.code
            ));
        }
        let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
        if library.sha256.len() != 64 || !library.sha256.chars().all(hex) {
            return invalid(format!("la biblioteca «{name}» no lleva un SHA-256"));
        }
        if library.size_bytes == 0 {
            return invalid(format!("la biblioteca «{name}» no dice cuánto ocupa"));
        }
        let mut paths = library.only.iter().chain([&library.from, &library.into]);
        if library.only.is_empty() || !paths.all(|path| is_valid_entrypoint(path)) {
            return invalid(format!("la biblioteca «{name}» no dice bien qué se extrae"));
        }
        if let Some(needed) = &library.architecture
            && !architectures.contains(needed)
        {
            return invalid(format!(
                "«{name}» es para {needed}, que el paquete no admite"
            ));
        }
    }
    let without = architectures.iter().find(|wanted| {
        !package.libraries.is_empty()
            && !package
                .libraries
                .iter()
                .any(|library| library.architecture.as_ref() == Some(wanted))
    });
    match without {
        Some(architecture) => invalid(format!("faltan las bibliotecas de {architecture}")),
        None => Ok(()),
    }
}

/// Las arquitecturas son de AMD, tienen la forma en que las nombra ROCm y no se repiten.
fn validate_architectures(accelerator: &Accelerator, context: &str) -> Result<(), ManifestError> {
    let invalid = |message: String| {
        Err(ManifestError::InvalidPackage(format!(
            "{context}: {message}"
        )))
    };
    if accelerator.architectures.is_empty() {
        return Ok(());
    }
    if accelerator.vendor != Vendor::Amd {
        return invalid(format!(
            "las arquitecturas «gfx» son de AMD; el vendor «{:?}» no puede llevarlas",
            accelerator.vendor
        ));
    }
    if accelerator.evidence.is_none() {
        return invalid("las arquitecturas que admite un paquete exigen evidencia".to_string());
    }
    for (index, architecture) in accelerator.architectures.iter().enumerate() {
        let named = architecture.strip_prefix("gfx").is_some_and(|number| {
            (3..=5).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_hexdigit())
        });
        if !named {
            return invalid(format!("«{architecture}» no es una arquitectura de ROCm"));
        }
        if accelerator.architectures[..index].contains(architecture) {
            return invalid(format!("la arquitectura {architecture} está repetida"));
        }
    }
    Ok(())
}

/// Valida la coherencia de un acelerador: los requisitos numéricos son
/// conceptos de GPU NVIDIA (compute capability y API CUDA del driver) y exigen
/// evidencia; un vendor sin GPU no puede llevarlos.
fn validate_accelerator(accelerator: &Accelerator, context: &str) -> Result<(), ManifestError> {
    validate_architectures(accelerator, context)?;
    if accelerator.has_numeric_requirements() {
        if accelerator.vendor != Vendor::Nvidia {
            return Err(ManifestError::InvalidPackage(format!(
                "{context}: la compute capability y la API CUDA del driver son requisitos de GPU NVIDIA; el vendor «{:?}» no puede llevarlos",
                accelerator.vendor
            )));
        }
        match &accelerator.evidence {
            Some(evidence) => {
                if evidence.source.trim().is_empty() {
                    return Err(ManifestError::InvalidPackage(format!(
                        "{context}: la fuente de la evidencia del acelerador está vacía"
                    )));
                }
                if !is_iso_date(&evidence.verified_at) {
                    return Err(ManifestError::InvalidVerifiedDate(
                        evidence.verified_at.clone(),
                    ));
                }
            }
            None => {
                return Err(ManifestError::InvalidPackage(format!(
                    "{context}: un acelerador con requisitos numéricos exige evidencia (toda cifra del manifiesto es trazable)"
                )));
            }
        }
        if let Some(capability) = &accelerator.min_compute_capability {
            if !is_dotted_decimal(capability) {
                return Err(ManifestError::InvalidPackage(format!(
                    "{context}: la compute capability «{capability}» no es un número decimal con puntos (p. ej. «12.0»)"
                )));
            }
        }
        if let Some(maximum) = &accelerator.max_compute_capability {
            if !is_dotted_decimal(maximum) {
                return Err(ManifestError::InvalidPackage(format!(
                    "{context}: la compute capability máxima «{maximum}» no es un número decimal con puntos (p. ej. «12.0»)"
                )));
            }
            // Coherencia del intervalo documentado: max ≥ min.
            if let Some(minimum) = &accelerator.min_compute_capability {
                if compare_dotted_decimal(maximum, minimum) == Some(std::cmp::Ordering::Less) {
                    return Err(ManifestError::InvalidPackage(format!(
                        "{context}: la compute capability máxima documentada «{maximum}» es menor que el mínimo «{minimum}»: el intervalo documentado no es coherente"
                    )));
                }
            }
        }
    } else if let Some(evidence) = &accelerator.evidence {
        // Sin requisitos numéricos, una evidencia adjunta debe seguir siendo
        // bien formada (no se admite basura trazable a medias).
        if evidence.source.trim().is_empty() || !is_iso_date(&evidence.verified_at) {
            return Err(ManifestError::InvalidPackage(format!(
                "{context}: la evidencia del acelerador está mal formada"
            )));
        }
    }
    if let Some(api) = accelerator.min_cuda_driver_api {
        if api == 0 {
            return Err(ManifestError::InvalidPackage(format!(
                "{context}: la API CUDA del driver debe ser ≥ 1 (una versión mayor cero no significa nada)"
            )));
        }
    }
    Ok(())
}

/// Valida un requisito: campos exactos según su `kind`, respaldo presente y
/// coherencia del alcance.
fn validate_requirement(
    requirement: &ManifestRequirement,
    context: &str,
) -> Result<(), ManifestError> {
    // Campos específicos: exactamente los del kind (nada de campos huérfanos).
    let field_rules: Vec<FieldRule> = match requirement.kind {
        RequirementKind::OsVersion => vec![
            FieldRule::Required("min_version"),
            FieldRule::Forbidden("extension"),
            FieldRule::Forbidden("name"),
            FieldRule::Forbidden("bytes"),
            FieldRule::Forbidden("check"),
            FieldRule::Forbidden("provision"),
        ],
        RequirementKind::CpuExtension => vec![
            FieldRule::Forbidden("min_version"),
            FieldRule::Required("extension"),
            FieldRule::Forbidden("name"),
            FieldRule::Forbidden("bytes"),
            FieldRule::Forbidden("check"),
            FieldRule::Forbidden("provision"),
        ],
        RequirementKind::RuntimeDependency => vec![
            FieldRule::Forbidden("min_version"),
            FieldRule::Forbidden("extension"),
            FieldRule::Required("name"),
            FieldRule::Forbidden("bytes"),
            // T1.4C: opcionales y retrocompatibles (un manifiesto sin ellos
            // sigue siendo válido; el requisito queda «sin comprobación
            // declarada»).
            FieldRule::Optional("check"),
            FieldRule::Optional("provision"),
        ],
        RequirementKind::MemoryMinimum | RequirementKind::DiskMinimum => vec![
            FieldRule::Forbidden("min_version"),
            FieldRule::Forbidden("extension"),
            FieldRule::Forbidden("name"),
            FieldRule::Required("bytes"),
            FieldRule::Forbidden("check"),
            FieldRule::Forbidden("provision"),
        ],
    };
    for rule in field_rules {
        let present = match rule.field() {
            "min_version" => requirement.min_version.is_some(),
            "extension" => requirement.extension.is_some(),
            "name" => requirement.name.is_some(),
            "bytes" => requirement.bytes.is_some(),
            "check" => requirement.check.is_some(),
            "provision" => requirement.provision.is_some(),
            _ => unreachable!("campos del contrato de requisitos"),
        };
        if rule.is_required() && !present {
            return Err(ManifestError::InvalidRequirement(format!(
                "{context} ({}): falta el campo obligatorio «{}»",
                requirement.id,
                rule.field()
            )));
        }
        if rule.is_forbidden() && present {
            return Err(ManifestError::InvalidRequirement(format!(
                "{context} ({}): el campo «{}» no pertenece a un requisito de tipo {}",
                requirement.id,
                rule.field(),
                serde_json::to_value(requirement.kind)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_else(|| "desconocido".to_string())
            )));
        }
    }
    // Valores específicos con forma.
    if let Some(min_version) = &requirement.min_version {
        if parse_version(min_version).is_none() {
            return Err(ManifestError::InvalidRequirement(format!(
                "{context} ({}): la versión mínima «{min_version}» no es analizable",
                requirement.id
            )));
        }
    }
    if let Some(name) = &requirement.name {
        if name.trim().is_empty() {
            return Err(ManifestError::InvalidRequirement(format!(
                "{context} ({}): el nombre de la dependencia está vacío",
                requirement.id
            )));
        }
    }
    // Comprobación de dependencias (T1.4C): forma de cada tipo cerrado.
    if let Some(check) = &requirement.check {
        validate_dependency_check(check, &format!("{context} ({})", requirement.id))?;
    }
    // Coherencia del alcance: una extensión de CPU (concepto de x86) no puede
    // acotarse a arm64; el alcance no puede estar vacío (eso es «sin scope»).
    if let Some(scope) = &requirement.scope {
        if scope.is_empty() {
            return Err(ManifestError::InvalidRequirement(format!(
                "{context} ({}): el alcance del requisito no fija ninguna condición; omite «scope» para aplicar a todos los paquetes",
                requirement.id
            )));
        }
        if requirement.kind == RequirementKind::CpuExtension && scope.arch == Some(Arch::Arm64) {
            return Err(ManifestError::InvalidRequirement(format!(
                "{context} ({}): las extensiones de CPU del catálogo son concepts de x86; un requisito de extensión no puede acotarse a arm64",
                requirement.id
            )));
        }
    }
    validate_support(
        &requirement.evidence,
        &requirement.assumed,
        &requirement.note,
        &format!("{context} ({})", requirement.id),
    )
}

/// Valida la forma de una comprobación de dependencia (T1.4C): versiones
/// analizables, rutas relativas seguras y patrones glob válidos. Fail-closed:
/// cualquier forma fuera del contrato se rechaza con código estable.
fn validate_dependency_check(check: &DependencyCheck, context: &str) -> Result<(), ManifestError> {
    match check {
        DependencyCheck::PythonBase { min_version } => {
            validate_min_version(min_version, context)?;
        }
        DependencyCheck::PythonVenv { dir, min_version } => {
            validate_dependency_path(dir, "dir", context)?;
            validate_min_version(min_version, context)?;
        }
        DependencyCheck::PythonRequirements { file, venv_dir } => {
            validate_dependency_path(file, "file", context)?;
            validate_dependency_path(venv_dir, "venvDir", context)?;
        }
        DependencyCheck::SharedLibrary { os, patterns } => {
            let _ = os; // el SO es un catálogo cerrado (serde lo garantiza).
            if patterns.is_empty() {
                return Err(ManifestError::InvalidRequirement(format!(
                    "{context}: la comprobación de bibliotecas compartidas necesita al menos un patrón (sin patrones no se comprueba nada)"
                )));
            }
            if patterns.len() > MAX_SHARED_LIBRARY_PATTERNS {
                return Err(ManifestError::InvalidRequirement(format!(
                    "{context}: la comprobación de bibliotecas compartidas declara {} patrones (máximo {MAX_SHARED_LIBRARY_PATTERNS}): acota la búsqueda",
                    patterns.len()
                )));
            }
            for pattern in patterns {
                if !is_valid_name_pattern(pattern) {
                    return Err(ManifestError::InvalidRequirement(format!(
                        "{context}: el patrón «{pattern}» no es un glob válido: solo se permite el comodín «*», sin caracteres especiales, y con un máximo de {MAX_NAME_PATTERN_LEN} caracteres"
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Versión mínima de una comprobación de dependencia: analizable con el
/// comparador numérico del catálogo.
fn validate_min_version(min_version: &str, context: &str) -> Result<(), ManifestError> {
    if parse_version(min_version).is_none() {
        return Err(ManifestError::InvalidRequirement(format!(
            "{context}: la versión mínima «{min_version}» de la comprobación de dependencias no es analizable"
        )));
    }
    Ok(())
}

/// Ruta relativa de una comprobación de dependencia (directorios y archivos
/// del manifiesto): misma política que los entrypoints de paquete (relativa,
/// componentes seguros, sin unidades ni `..`).
fn validate_dependency_path(path: &str, field: &str, context: &str) -> Result<(), ManifestError> {
    if path.is_empty() || path.len() > MAX_ENTRYPOINT_LEN {
        return Err(ManifestError::InvalidRequirement(format!(
            "{context}: el campo «{field}» de la comprobación de dependencias está vacío o supera {MAX_ENTRYPOINT_LEN} caracteres"
        )));
    }
    if !is_valid_entrypoint(path) {
        return Err(ManifestError::InvalidRequirement(format!(
            "{context}: el campo «{field}» de la comprobación de dependencias («{path}») no es una ruta relativa segura: se requiere una ruta con componentes seguros (sin «..», sin rutas absolutas ni unidades)"
        )));
    }
    Ok(())
}

/// Regla de un campo de requisito según su `kind`: obligatorio, prohibido u
/// opcional.
enum FieldRule {
    Required(&'static str),
    Forbidden(&'static str),
    Optional(&'static str),
}

impl FieldRule {
    fn field(&self) -> &'static str {
        match self {
            Self::Required(name) | Self::Forbidden(name) | Self::Optional(name) => name,
        }
    }

    fn is_required(&self) -> bool {
        matches!(self, Self::Required(_))
    }

    fn is_forbidden(&self) -> bool {
        matches!(self, Self::Forbidden(_))
    }
}

/// Glob acotado válido: no vacío, ≤ [`MAX_NAME_PATTERN_LEN`] bytes, solo
/// caracteres ASCII imprimibles (espacios incluidos) y el comodín `*`.
/// Cualquier otro carácter (`?`, `[`, `]`, `\`, no-ASCII, control) lo hace
/// inválido: el matcher se mantiene simple y sin sorpresas.
pub fn is_valid_name_pattern(pattern: &str) -> bool {
    !pattern.is_empty()
        && pattern.len() <= MAX_NAME_PATTERN_LEN
        && pattern.chars().all(|c| {
            (c.is_ascii_graphic() || c == ' ') && c != '?' && c != '[' && c != ']' && c != '\\'
        })
}

/// Entrypoint relativo seguro: ruta relativa con componentes seguros. Se
/// rechazan: ruta vacía, absoluta (Unix o Windows: `/…`, `C:…`, unidad con
/// dos puntos), componentes `..` o `.` sueltos, separadores de Windows
/// (contrabarra) y longitud excesiva. La forma canónica usa `/`.
pub fn is_valid_entrypoint(entrypoint: &str) -> bool {
    if entrypoint.is_empty() || entrypoint.len() > MAX_ENTRYPOINT_LEN {
        return false;
    }
    if entrypoint.contains('\\') || entrypoint.contains(':') {
        return false;
    }
    if entrypoint.starts_with('/') {
        return false;
    }
    entrypoint
        .split('/')
        .all(|component| !component.is_empty() && component != "." && component != "..")
}

/// Fecha ISO `YYYY-MM-DD` con month/day plausibles (año ≥ 1970 para no
/// admitir fechas absurdas; el techo no se fija: una verificación futura
/// legítima puede ser cualquier fecha posterior).
pub fn is_iso_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(|b| b.is_ascii_digit())
        || !bytes[5..7].iter().all(|b| b.is_ascii_digit())
        || !bytes[8..10].iter().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    let year: u32 = date[..4].parse().unwrap_or(0);
    let month: u32 = date[5..7].parse().unwrap_or(0);
    let day: u32 = date[8..10].parse().unwrap_or(0);
    if year < 1970 || !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    day <= days_in_month(year, month)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 0,
    }
}

/// Número decimal con puntos (p. ej. `12.0`, `12`): segmentos decimales no
/// vacíos separados por puntos. Forma de la compute capability documentada.
pub fn is_dotted_decimal(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 16
        && value
            .split('.')
            .all(|segment| !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit()))
}

/// Compara dos números decimales con puntos (compute capability) segmento a
/// segmento, rellenando el núcleo más corto con ceros («12» = «12.0»).
/// `None` si alguno no tiene forma decimal válida (fail-closed: quien
/// compara decide qué hace el `None`, nunca se improvisa un orden).
pub fn compare_dotted_decimal(left: &str, right: &str) -> Option<std::cmp::Ordering> {
    if !is_dotted_decimal(left) || !is_dotted_decimal(right) {
        return None;
    }
    let left: Vec<u64> = left
        .split('.')
        .map(|s| s.parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    let right: Vec<u64> = right
        .split('.')
        .map(|s| s.parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    let len = left.len().max(right.len());
    for index in 0..len {
        let l = left.get(index).copied().unwrap_or(0);
        let r = right.get(index).copied().unwrap_or(0);
        match l.cmp(&r) {
            std::cmp::Ordering::Equal => {}
            other => return Some(other),
        }
    }
    Some(std::cmp::Ordering::Equal)
}

// ---------------------------------------------------------------------------
// Glob acotado del nombre del paquete (matcher propio, sin dependencias)
// ---------------------------------------------------------------------------

/// ¿Coincide el asset `name` con el patrón glob `name_pattern`?
///
/// Semántica: `*` coincide con cualquier secuencia (incluida la vacía); el
/// resto de los caracteres coinciden LITERALMENTE (sensible a mayúsculas: los
/// nombres de asset publicados son datos, no se normalizan). El patrón debe
/// ser válido ([`is_valid_name_pattern`]); un patrón inválido NO coincide
/// nunca (fail-closed: se descarta el emparejamiento, no se interpreta).
///
/// Algoritmo: los segmentos literales (lo que hay entre `*`) deben aparecer en
/// el nombre en orden —el primero como prefijo, el último como sufijo y los
/// intermedios en cualquier posición—; la primera ocurrencia de cada segmento
/// intermedio es la óptima (deja el máximo margen a los siguientes), por lo
/// que no hace falta backtracking.
pub fn glob_matches(name_pattern: &str, name: &str) -> bool {
    if !is_valid_name_pattern(name_pattern) {
        return false;
    }
    let segments: Vec<&str> = name_pattern.split('*').collect();
    if segments.len() == 1 {
        // Sin comodines: coincidencia literal exacta.
        return segments[0] == name;
    }
    // Prefijo: el primer segmento literal debe abrir el nombre.
    if !name.starts_with(segments[0]) {
        return false;
    }
    let mut rest = &name[segments[0].len()..];
    // Segmentos intermedios: en orden, cualquier posición.
    for segment in &segments[1..segments.len() - 1] {
        match rest.find(segment) {
            Some(index) => rest = &rest[index + segment.len()..],
            None => return false,
        }
    }
    // Sufijo: el último segmento literal debe cerrar el nombre.
    let last = segments[segments.len() - 1];
    rest.len() >= last.len() && rest.ends_with(last)
}

// ---------------------------------------------------------------------------
// Manifiestos incorporados (include_str!) y carga
// ---------------------------------------------------------------------------

/// Manifiestos incorporados en el binario: `(engine_id, JSON)`. La CLAVE es
/// la fuente esperada del identificador declarado dentro del JSON
/// ([`EngineManifest::validate`] con `expected_engine_id` las cruza).
///
/// Añadir un motor aquí exige su manifiesto validado (el arranque lo verifica:
/// [`validate_builtins`]). Las integraciones planificadas del registro NO
/// tienen manifiesto: sin fuente oficial verificada no hay paquetes que
/// declarar, y no se inventa ninguno.
const BUILT_IN_MANIFESTS: &[(&str, &str)] = &[
    ("basalt", include_str!("../../manifests/basalt.json")),
    // Strata (T1.7A): el segundo motor funcional. Su manifiesto declara los
    // paquetes del Terminal por plataforma (documentados) y los requisitos
    // CON evidencia por cifra (NVIDIA por compute capability y driver, AVX2,
    // disco del Terminal; AMD/Intel DECLARADOS sin comprobación: la detección
    // de GPUs no-NVIDIA en Windows no existe en esta fase). Linux/macOS se
    // declaran SIN validación real en esta tarea (docs/ARCHITECTURE.md).
    ("strata", include_str!("../../manifests/strata.json")),
    // llama.cpp (T7, fase 2b; T11): cinco paquetes para el mismo equipo, en orden
    // de preferencia (CUDA 13, CUDA 12, ROCm, Vulkan y solo procesador).
    ("llama-cpp", include_str!("../../manifests/llama-cpp.json")),
];

/// JSON incorporado de un motor; `None` si el motor no tiene manifiesto
/// incorporado (las integraciones planificadas y los motores sin evidencia).
pub fn builtin_manifest_json(engine_id: &str) -> Option<&'static str> {
    BUILT_IN_MANIFESTS
        .iter()
        .find(|(id, _)| *id == engine_id)
        .map(|(_, json)| *json)
}

/// Analiza y valida el JSON de un manifiesto para el motor `expected_id`.
/// Todo fallo se reporta con código estable (`ManifestError`): un manifiesto
/// que no valide NO se devuelve nunca como usable.
pub fn parse_manifest(json: &str, expected_id: &str) -> Result<EngineManifest, ManifestError> {
    let manifest: EngineManifest = serde_json::from_str(json).map_err(|error| {
        let message = error.to_string();
        // Un campo fuera del contrato (`deny_unknown_fields`) no es un JSON
        // inválido: es una forma desconocida. Se distingue para que el
        // rechazo sea exacto (dato del propio manifiesto en el detalle).
        if message.contains("unknown field") {
            ManifestError::UnknownField(message)
        } else {
            ManifestError::Unparseable(message)
        }
    })?;
    manifest.validate(Some(expected_id))?;
    Ok(manifest)
}

/// Carga y valida el manifiesto incorporado de un motor. `None` si el motor
/// no tiene manifiesto incorporado; `Err` si lo tiene pero es inválido (el
/// error se declara, nunca se usa un manifiesto roto).
pub fn load_builtin(engine_id: &str) -> Result<Option<EngineManifest>, ManifestError> {
    match builtin_manifest_json(engine_id) {
        Some(json) => parse_manifest(json, engine_id).map(Some),
        None => Ok(None),
    }
}

/// Campo con prosa de un manifiesto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ManifestField {
    /// `name` de un requisito.
    Name,
    /// `note` de un requisito.
    Note,
    /// `evidence.source` de un requisito o del acelerador de un paquete.
    Source,
    /// `evidence.source` de las otras tarjetas de un paquete (`alsoFor`).
    OtherCards,
}

/// Códigos de los textos de los manifiestos incorporados (T3b, 4b-4; D6 A):
/// motor, requisito (o patrón del paquete, para su acelerador), campo y
/// código. El JSON sigue siendo la fuente y conserva su redacción; el front
/// la tiene en cada idioma y el golden `manifest_texts` obliga a que la
/// española sea, palabra por palabra, la del JSON.
const MANIFEST_TEXTS: &[(&str, &str, ManifestField, &str)] = &[
    (
        "basalt",
        "basalt-v*-windows-x64.zip",
        ManifestField::Source,
        "manifest.basaltSource.cudaWindowsX64",
    ),
    (
        "basalt",
        "basalt-v*-linux-x64.tar.gz",
        ManifestField::Source,
        "manifest.basaltSource.cudaLinuxX64",
    ),
    (
        "basalt",
        "basalt-v*-linux-arm64.tar.gz",
        ManifestField::Source,
        "manifest.basaltSource.cudaLinuxArm64",
    ),
    (
        "basalt",
        "windows-os-minimum",
        ManifestField::Note,
        "manifest.basaltNote.windowsOs",
    ),
    (
        "basalt",
        "windows-os-minimum",
        ManifestField::Source,
        "manifest.basaltSource.windowsOs",
    ),
    (
        "basalt",
        "linux-x64-avx2",
        ManifestField::Note,
        "manifest.basaltNote.linuxAvx2",
    ),
    (
        "basalt",
        "linux-x64-avx2",
        ManifestField::Source,
        "manifest.basaltSource.linuxAvx2",
    ),
    (
        "basalt",
        "cuda-13-runtime-libraries-windows",
        ManifestField::Name,
        "manifest.basaltName.cudaLibrariesWindows",
    ),
    (
        "basalt",
        "cuda-13-runtime-libraries-windows",
        ManifestField::Note,
        "manifest.basaltNote.cudaLibrariesWindows",
    ),
    (
        "basalt",
        "cuda-13-runtime-libraries-windows",
        ManifestField::Source,
        "manifest.basaltSource.cudaLibrariesWindows",
    ),
    (
        "basalt",
        "cuda-13-runtime-libraries-linux",
        ManifestField::Name,
        "manifest.basaltName.cudaLibrariesLinux",
    ),
    (
        "basalt",
        "cuda-13-runtime-libraries-linux",
        ManifestField::Note,
        "manifest.basaltNote.cudaLibrariesLinux",
    ),
    (
        "basalt",
        "cuda-13-runtime-libraries-linux",
        ManifestField::Source,
        "manifest.basaltSource.cudaLibrariesLinux",
    ),
    (
        "basalt",
        "python-base",
        ManifestField::Name,
        "manifest.basaltName.pythonBase",
    ),
    (
        "basalt",
        "python-base",
        ManifestField::Note,
        "manifest.basaltNote.pythonBase",
    ),
    (
        "basalt",
        "python-base",
        ManifestField::Source,
        "manifest.basaltSource.pythonBase",
    ),
    (
        "basalt",
        "python-venv",
        ManifestField::Name,
        "manifest.basaltName.pythonVenv",
    ),
    (
        "basalt",
        "python-venv",
        ManifestField::Note,
        "manifest.basaltNote.pythonVenv",
    ),
    (
        "basalt",
        "python-venv",
        ManifestField::Source,
        "manifest.basaltSource.pythonVenv",
    ),
    (
        "basalt",
        "python-requirements",
        ManifestField::Name,
        "manifest.basaltName.pythonRequirements",
    ),
    (
        "basalt",
        "python-requirements",
        ManifestField::Note,
        "manifest.basaltNote.pythonRequirements",
    ),
    (
        "basalt",
        "python-requirements",
        ManifestField::Source,
        "manifest.basaltSource.pythonRequirements",
    ),
    (
        "basalt",
        "linux-glibc-libstdcxx",
        ManifestField::Name,
        "manifest.basaltName.glibc",
    ),
    (
        "basalt",
        "linux-glibc-libstdcxx",
        ManifestField::Note,
        "manifest.basaltNote.glibc",
    ),
    (
        "basalt",
        "linux-glibc-libstdcxx",
        ManifestField::Source,
        "manifest.basaltSource.glibc",
    ),
    (
        "strata",
        "windows-os-minimum",
        ManifestField::Note,
        "manifest.strataNote.windowsOs",
    ),
    (
        "strata",
        "windows-os-minimum",
        ManifestField::Source,
        "manifest.strataSource.windowsOs",
    ),
    (
        "strata",
        "macos-os-minimum",
        ManifestField::Note,
        "manifest.strataNote.macOs",
    ),
    (
        "strata",
        "macos-os-minimum",
        ManifestField::Source,
        "manifest.strataSource.macOs",
    ),
    (
        "strata",
        "x64-cpu-avx2",
        ManifestField::Note,
        "manifest.strataNote.cpuAvx2",
    ),
    (
        "strata",
        "x64-cpu-avx2",
        ManifestField::Source,
        "manifest.strataSource.cpuAvx2",
    ),
    (
        "strata",
        "terminal-disk-windows",
        ManifestField::Note,
        "manifest.strataNote.diskWindows",
    ),
    (
        "strata",
        "terminal-disk-windows",
        ManifestField::Source,
        "manifest.strataSource.diskWindows",
    ),
    (
        "strata",
        "terminal-disk-linux-x64",
        ManifestField::Note,
        "manifest.strataNote.diskLinux",
    ),
    (
        "strata",
        "terminal-disk-linux-x64",
        ManifestField::Source,
        "manifest.strataSource.diskLinux",
    ),
    (
        "strata",
        "strata-control-*-windows-x86_64.zip",
        ManifestField::Source,
        "manifest.strataSource.cudaWindowsX64",
    ),
    (
        "strata",
        "strata-control-*-windows-x86_64.zip",
        ManifestField::OtherCards,
        "manifest.strataSource.hipWindowsX64",
    ),
    (
        "strata",
        "strata-control-*-linux-x86_64.tar.gz",
        ManifestField::Source,
        "manifest.strataSource.cudaLinuxX64",
    ),
    (
        "strata",
        "strata-control-*-macos-arm64.tar.gz",
        ManifestField::Source,
        "manifest.strataSource.macOsArm64",
    ),
    (
        "llama-cpp",
        "llama-*-bin-win-cuda-13.*-x64.zip",
        ManifestField::Source,
        "manifest.llamaSource.cuda13",
    ),
    (
        "llama-cpp",
        "llama-*-bin-win-cuda-12.*-x64.zip",
        ManifestField::Source,
        "manifest.llamaSource.cuda12",
    ),
    (
        "llama-cpp",
        "llama-*-bin-win-rocm-10.0-x64.zip",
        ManifestField::Source,
        "manifest.llamaSource.rocm",
    ),
    (
        "llama-cpp",
        "windows-10",
        ManifestField::Note,
        "manifest.llamaNote.windowsOs",
    ),
    (
        "llama-cpp",
        "windows-10",
        ManifestField::Source,
        "manifest.llamaSource.windowsOs",
    ),
    (
        "llama-cpp",
        "visual-cpp-runtime-windows",
        ManifestField::Name,
        "manifest.llamaName.visualCpp",
    ),
    (
        "llama-cpp",
        "visual-cpp-runtime-windows",
        ManifestField::Note,
        "manifest.llamaNote.visualCpp",
    ),
    (
        "llama-cpp",
        "visual-cpp-runtime-windows",
        ManifestField::Source,
        "manifest.llamaSource.visualCpp",
    ),
];

/// Texto de un campo de un manifiesto para la interfaz: el código de ese
/// texto si es uno de los incorporados; si no (manifiestos de las pruebas),
/// el texto tal cual, como dato.
pub fn manifest_text(text: &str) -> UiText {
    static CODES: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let codes = CODES.get_or_init(|| {
        MANIFEST_TEXTS
            .iter()
            .filter_map(|(engine_id, id, field, code)| {
                let manifest = load_builtin(engine_id).ok().flatten()?;
                builtin_field(&manifest, id, *field).map(|text| (text, *code))
            })
            .collect()
    });
    match codes.get(text) {
        Some(code) => UiText::new(code),
        None => UiText::literal(text),
    }
}

fn builtin_field(manifest: &EngineManifest, id: &str, field: ManifestField) -> Option<String> {
    if let Some(package) = manifest.packages.iter().find(|p| p.name_pattern == id) {
        let accelerator = match field {
            ManifestField::Source => package.accelerator.as_ref(),
            ManifestField::OtherCards => package.also_for.first(),
            ManifestField::Name | ManifestField::Note => None,
        }?;
        return Some(accelerator.evidence.as_ref()?.source.clone());
    }
    let requirement = manifest.requirements.iter().find(|r| r.id == id)?;
    match field {
        ManifestField::Name => requirement.name.clone(),
        ManifestField::Note => requirement.note.clone(),
        ManifestField::Source => requirement.evidence.as_ref().map(|e| e.source.clone()),
        ManifestField::OtherCards => None,
    }
}

/// Validación de TODOS los manifiestos incorporados (arranque y pruebas).
/// Recoge el primer error con el contexto del motor. Un error aquí es un
/// error de programación (los JSON están incrustados en el binario): las
/// pruebas lo detectan antes de cualquier ejecución; el arranque lo declara
/// por stderr sin romper el resto de la aplicación (T0, perfiles y
/// supervisor quedan intactos: la superficie de compatibilidad es la única
/// que depende de los manifiestos).
///
/// T0.I3.3-B: en la compilación experimental la validación de arranque NO se
/// ejecuta (el `setup` de producción no corre); la función sigue compilada y
/// este allow declara la exclusión deliberada sin tocar la compilación
/// normal. Las pruebas la ejecutan en ambas compilaciones.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
pub fn validate_builtins() -> Result<(), ManifestError> {
    for (engine_id, json) in BUILT_IN_MANIFESTS {
        parse_manifest(json, engine_id).map_err(|error| {
            // El contexto del motor se antepone: el error señala QUÉ manifiesto
            // falló, no solo cómo.
            match error {
                ManifestError::Unparseable(detail) => {
                    ManifestError::Unparseable(format!("manifiesto «{engine_id}»: {detail}"))
                }
                ManifestError::UnknownField(detail) => {
                    ManifestError::UnknownField(format!("manifiesto «{engine_id}»: {detail}"))
                }
                other => other,
            }
        })?;
    }
    Ok(())
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("manifest.basaltSource.cudaWindowsX64", &[]),
    UiCode::new("manifest.basaltSource.cudaLinuxX64", &[]),
    UiCode::new("manifest.basaltSource.cudaLinuxArm64", &[]),
    UiCode::new("manifest.basaltNote.windowsOs", &[]),
    UiCode::new("manifest.basaltSource.windowsOs", &[]),
    UiCode::new("manifest.basaltNote.linuxAvx2", &[]),
    UiCode::new("manifest.basaltSource.linuxAvx2", &[]),
    UiCode::new("manifest.basaltName.cudaLibrariesWindows", &[]),
    UiCode::new("manifest.basaltNote.cudaLibrariesWindows", &[]),
    UiCode::new("manifest.basaltSource.cudaLibrariesWindows", &[]),
    UiCode::new("manifest.basaltName.cudaLibrariesLinux", &[]),
    UiCode::new("manifest.basaltNote.cudaLibrariesLinux", &[]),
    UiCode::new("manifest.basaltSource.cudaLibrariesLinux", &[]),
    UiCode::new("manifest.basaltName.pythonBase", &[]),
    UiCode::new("manifest.basaltNote.pythonBase", &[]),
    UiCode::new("manifest.basaltSource.pythonBase", &[]),
    UiCode::new("manifest.basaltName.pythonVenv", &[]),
    UiCode::new("manifest.basaltNote.pythonVenv", &[]),
    UiCode::new("manifest.basaltSource.pythonVenv", &[]),
    UiCode::new("manifest.basaltName.pythonRequirements", &[]),
    UiCode::new("manifest.basaltNote.pythonRequirements", &[]),
    UiCode::new("manifest.basaltSource.pythonRequirements", &[]),
    UiCode::new("manifest.basaltName.glibc", &[]),
    UiCode::new("manifest.basaltNote.glibc", &[]),
    UiCode::new("manifest.basaltSource.glibc", &[]),
    UiCode::new("manifest.strataNote.windowsOs", &[]),
    UiCode::new("manifest.strataSource.cudaWindowsX64", &[]),
    UiCode::new("manifest.strataSource.hipWindowsX64", &[]),
    UiCode::new("manifest.strataSource.cudaLinuxX64", &[]),
    UiCode::new("manifest.strataSource.macOsArm64", &[]),
    UiCode::new("manifest.strataSource.windowsOs", &[]),
    UiCode::new("manifest.strataNote.macOs", &[]),
    UiCode::new("manifest.strataSource.macOs", &[]),
    UiCode::new("manifest.strataNote.cpuAvx2", &[]),
    UiCode::new("manifest.strataSource.cpuAvx2", &[]),
    UiCode::new("manifest.strataNote.diskWindows", &[]),
    UiCode::new("manifest.strataSource.diskWindows", &[]),
    UiCode::new("manifest.strataNote.diskLinux", &[]),
    UiCode::new("manifest.strataSource.diskLinux", &[]),
    UiCode::new("manifest.llamaSource.cuda13", &[]),
    UiCode::new("manifest.llamaSource.cuda12", &[]),
    UiCode::new("manifest.llamaSource.rocm", &[]),
    UiCode::new("manifest.llamaNote.windowsOs", &[]),
    UiCode::new("manifest.llamaSource.windowsOs", &[]),
    UiCode::new("manifest.llamaName.visualCpp", &[]),
    UiCode::new("manifest.llamaNote.visualCpp", &[]),
    UiCode::new("manifest.llamaSource.visualCpp", &[]),
];

#[cfg(test)]
mod tests {
    /// T3b 4b-4 (D6 A): toda la prosa de los manifiestos incorporados
    /// (`name`, `note` y `evidence.source` de cada requisito; `evidence.source`
    /// del acelerador de cada paquete) sale como texto con código, nunca como
    /// el dato literal de reserva; y cada código de la tabla corresponde a un
    /// campo real. El golden `manifest_texts` publica código → texto del JSON:
    /// la prueba de TS exige que el diccionario español sea ese texto.
    #[test]
    fn la_prosa_de_los_manifiestos_incorporados_sale_con_codigo() {
        let mut published = std::collections::BTreeMap::new();
        for (engine_id, _) in BUILT_IN_MANIFESTS {
            let manifest = load_builtin(engine_id).unwrap().unwrap();
            let mut texts: Vec<String> = Vec::new();
            for package in &manifest.packages {
                texts.extend(
                    package
                        .accelerators()
                        .filter_map(|accelerator| accelerator.evidence.as_ref())
                        .map(|evidence| evidence.source.clone()),
                );
            }
            for requirement in &manifest.requirements {
                texts.extend(requirement.name.clone());
                texts.extend(requirement.note.clone());
                texts.extend(requirement.evidence.as_ref().map(|e| e.source.clone()));
            }
            assert!(!texts.is_empty(), "{engine_id}");
            for text in texts {
                let ui = manifest_text(&text);
                assert_ne!(
                    ui.code, "common.data.literal",
                    "{engine_id}: sin código: {text}"
                );
                assert!(ui.params.is_empty(), "{}", ui.code);
                published.insert(ui.code.to_string(), text);
            }
        }
        // Cada código de la tabla es de un campo que existe.
        for (_, _, _, code) in MANIFEST_TEXTS {
            assert!(published.contains_key(*code), "código sin campo: {code}");
        }
        crate::engines::golden::assert_golden("manifest_texts", &published);
    }

    use super::*;

    /// Manifiesto sintético válido (motor de prueba): base mutable para las
    /// pruebas de validación. No usa ningún motor real.
    fn valid_manifest_json() -> String {
        serde_json::json!({
            "schemaVersion": 1,
            "engineId": "motor-prueba",
            "appliesTo": { "minVersion": "0.6.2" },
            "packages": [
                {
                    "namePattern": "motor-v*-windows-x64.zip",
                    "os": "windows",
                    "arch": "x64",
                    "accelerator": {
                        "vendor": "nvidia",
                        "minComputeCapability": "12.0",
                        "minCudaDriverApi": 13,
                        "evidence": { "source": "README.md del paquete oficial", "verifiedAt": "2026-12-09" }
                    },
                    "entrypoint": "bin/motor.exe",
                    "archiveKind": "zip"
                },
                {
                    "namePattern": "motor-v*-linux-x64.tar.gz",
                    "os": "linux",
                    "arch": "x64",
                    "entrypoint": "bin/motor",
                    "archiveKind": "tar.gz"
                }
            ],
            "requirements": [
                {
                    "id": "cpu-avx2",
                    "kind": "cpuExtension",
                    "extension": "avx2",
                    "scope": { "os": "linux", "arch": "x64" },
                    "evidence": { "source": "docs/platforms.md", "verifiedAt": "2026-12-09" }
                },
                {
                    "id": "python-312",
                    "kind": "runtimeDependency",
                    "name": "Python 3.12+",
                    "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" }
                }
            ]
        })
        .to_string()
    }

    fn parse_valid() -> EngineManifest {
        serde_json::from_str(&valid_manifest_json()).expect("el manifiesto sintético es válido")
    }

    // -----------------------------------------------------------------------
    // Manifiestos incorporados
    // -----------------------------------------------------------------------

    #[test]
    fn el_manifiesto_incorporado_de_basalt_carga_y_valida() {
        let manifest = load_builtin("basalt")
            .expect("la carga no falla")
            .expect("Basalt tiene manifiesto incorporado");
        assert_eq!(manifest.schema_version, SUPPORTED_SCHEMA_VERSION);
        assert_eq!(manifest.engine_id, "basalt");
        // Validación aislada (sin cruce con el registro): pasa.
        manifest.validate(None).expect("el manifiesto valide");
    }

    #[test]
    fn el_manifiesto_incorporado_de_strata_carga_y_valida() {
        let manifest = load_builtin("strata")
            .expect("la carga no falla")
            .expect("Strata tiene manifiesto incorporado");
        assert_eq!(manifest.schema_version, SUPPORTED_SCHEMA_VERSION);
        assert_eq!(manifest.engine_id, "strata");
        // Validación aislada (sin cruce con el registro): pasa. La carga ya
        // cruzó con el registro (la clave del archivo es la fuente esperada:
        // `parse_manifest` valida la coincidencia del identificador).
        manifest.validate(None).expect("el manifiesto valide");
    }

    #[test]
    fn el_manifiesto_de_strata_fija_los_valores_documentados() {
        // Regresión deliberada (mismo patrón que el de Basalt): el contenido
        // del manifiesto de Strata es conocimiento verificable. Si alguien lo
        // cambia, esta prueba obliga a justificarlo contra la evidencia
        // documentada (README/docs de Niko1221/Strata, install.ps1 y el feed
        // firmado de la release v0.2.29, verificados el 2026-12-12).
        let manifest = load_builtin("strata")
            .expect("la carga no falla")
            .expect("Strata tiene manifiesto");
        // Rango: desde 0.2.0-beta (las releases anteriores no publican feed
        // firmado ni install-manifest.txt: no hay paquete verificable).
        assert_eq!(
            manifest.applies_to.min_version.as_deref(),
            Some("0.2.0-beta")
        );
        assert_eq!(manifest.applies_to.max_version, None);
        // Paquetes: los cuatro del install-manifest.txt de la release v0.2.29.
        let patterns: Vec<&str> = manifest
            .packages
            .iter()
            .map(|p| p.name_pattern.as_str())
            .collect();
        assert_eq!(
            patterns,
            vec![
                "strata-control-*-windows-x86_64.zip",
                "strata-control-*-linux-x86_64.tar.gz",
                "strata-control-*-linux-aarch64.tar.gz",
                "strata-control-*-macos-arm64.tar.gz",
            ]
        );
        // Entrypoints documentados (Windows: lanzador de lotes; Unix: binario).
        let entrypoints: Vec<&str> = manifest
            .packages
            .iter()
            .map(|p| p.entrypoint.as_str())
            .collect();
        assert_eq!(
            entrypoints,
            vec!["bin/strata.cmd", "bin/strata", "bin/strata", "bin/strata"]
        );
        // Aceleradores: NVIDIA con cifras documentadas (windows/linux x64);
        // Apple sin cifras (macOS); linux-aarch64 sin acelerador declarado.
        let windows = &manifest.packages[0];
        let accelerator = windows.accelerator.as_ref().expect("acelerador");
        assert_eq!(accelerator.vendor, Vendor::Nvidia);
        assert_eq!(accelerator.min_compute_capability.as_deref(), Some("7.5"));
        assert_eq!(accelerator.max_compute_capability.as_deref(), Some("12.0"));
        assert_eq!(accelerator.min_cuda_driver_api, Some(12));
        assert!(accelerator.evidence.is_some());
        assert!(manifest.packages[2].accelerator.is_none());
        // Requisitos: SO Windows/macOS, AVX2 (x64) y disco del Terminal con
        // las cifras instaladas del feed (windows + linux x64).
        let ids: Vec<&str> = manifest
            .requirements
            .iter()
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "windows-os-minimum",
                "macos-os-minimum",
                "x64-cpu-avx2",
                "terminal-disk-windows",
                "terminal-disk-linux-x64",
            ]
        );
        // T1.7A — SIN dependencias de runtime: el Terminal de Strata trae su
        // PROPIO runtime incluido (python/python.exe, disposición documentada
        // del paquete): no hay Python del equipo ni requisitos que preparar.
        // La declaración AMD/Intel NO es un requisito aquí (una dependencia
        // sin comprobación siempre queda «desconocido» y bloquearía el
        // veredicto en todo su alcance): vive en la evidencia del acelerador
        // (camino NVIDIA con cifras; los equipos sin NVIDIA verificable
        // quedan SIN VERIFICAR, nunca compatibles) y en docs/ARCHITECTURE.md.
        assert!(
            manifest
                .requirements
                .iter()
                .all(|r| r.kind != RequirementKind::RuntimeDependency),
            "Strata no declara dependencias de runtime (trae su propio runtime)"
        );
        // Disco: cifras instaladas del feed firmado (no archive comprimido).
        let disk_windows = manifest
            .requirements
            .iter()
            .find(|r| r.id == "terminal-disk-windows")
            .expect("requisito");
        assert_eq!(disk_windows.bytes, Some(208_509_610));
        let disk_linux = manifest
            .requirements
            .iter()
            .find(|r| r.id == "terminal-disk-linux-x64")
            .expect("requisito");
        assert_eq!(disk_linux.bytes, Some(340_573_075));
    }

    #[test]
    fn el_manifiesto_de_basalt_fija_los_valores_documentados() {
        // Regresión deliberada: el contenido del manifiesto de Basalt es
        // conocimiento verificable. Si alguien lo cambia, esta prueba obliga
        // a justificar la cambio contra la evidencia documentada (README y
        // docs/platforms.md de los paquetes oficiales 0.6.2/0.7.0).
        let manifest = load_builtin("basalt")
            .expect("la carga no falla")
            .expect("presente");
        // appliesTo: mínimo 0.6.2 (versión más antigua con documentación
        // empaquetada verificada), máximo abierto.
        assert_eq!(manifest.applies_to.min_version.as_deref(), Some("0.6.2"));
        assert_eq!(manifest.applies_to.max_version, None);
        // Paquetes: los tres archives publicados por release.
        assert_eq!(manifest.packages.len(), 3);
        let windows = &manifest.packages[0];
        assert_eq!(windows.name_pattern, "basalt-v*-windows-x64.zip");
        assert_eq!(windows.os, Os::Windows);
        assert_eq!(windows.arch, Arch::X64);
        assert_eq!(windows.entrypoint, "bin/basalt.exe");
        assert_eq!(windows.archive_kind, ArchiveKind::Zip);
        let linux_x64 = &manifest.packages[1];
        assert_eq!(linux_x64.name_pattern, "basalt-v*-linux-x64.tar.gz");
        assert_eq!(linux_x64.os, Os::Linux);
        assert_eq!(linux_x64.arch, Arch::X64);
        assert_eq!(linux_x64.entrypoint, "bin/basalt");
        assert_eq!(linux_x64.archive_kind, ArchiveKind::TarGz);
        let linux_arm64 = &manifest.packages[2];
        assert_eq!(linux_arm64.name_pattern, "basalt-v*-linux-arm64.tar.gz");
        assert_eq!(linux_arm64.os, Os::Linux);
        assert_eq!(linux_arm64.arch, Arch::Arm64);
        // Acelerador NVIDIA: compute capability documentada (12.0 en x64,
        // 12.1 en arm64) y API CUDA del driver ≥ 13 (NO número de driver).
        let accel = windows.accelerator.as_ref().expect("acelerador");
        assert_eq!(accel.vendor, Vendor::Nvidia);
        assert_eq!(accel.min_compute_capability.as_deref(), Some("12.0"));
        assert_eq!(accel.max_compute_capability.as_deref(), Some("12.0"));
        assert_eq!(accel.min_cuda_driver_api, Some(13));
        assert!(accel.evidence.is_some(), "toda cifra lleva evidencia");
        assert_eq!(
            linux_arm64
                .accelerator
                .as_ref()
                .and_then(|a| a.min_compute_capability.as_deref()),
            Some("12.1")
        );
        assert_eq!(
            linux_arm64
                .accelerator
                .as_ref()
                .and_then(|a| a.max_compute_capability.as_deref()),
            Some("12.1")
        );
        // Requisitos: los ocho documentados (T1.4C desdobló `python-3-12` en
        // Python base / venv / requisitos de la instalación y
        // `cuda-13-runtime-libraries` en sus variantes Windows/Linux, porque
        // cada comprobación declara UNA forma: los nombres de las bibliotecas
        // de runtime son distintos por SO), con respaldo.
        let ids: Vec<&str> = manifest
            .requirements
            .iter()
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "windows-os-minimum",
                "linux-x64-avx2",
                "cuda-13-runtime-libraries-windows",
                "cuda-13-runtime-libraries-linux",
                "python-base",
                "python-venv",
                "python-requirements",
                "linux-glibc-libstdcxx"
            ]
        );
        for requirement in &manifest.requirements {
            assert!(
                requirement.evidence.is_some(),
                "el requisito «{}» lleva evidencia",
                requirement.id
            );
            assert_eq!(requirement.assumed, None);
        }
        // La versión mínima de Windows es el build documentado (1903 → 18362).
        let windows_os = &manifest.requirements[0];
        assert_eq!(windows_os.kind, RequirementKind::OsVersion);
        assert_eq!(windows_os.min_version.as_deref(), Some("10.0.18362"));
        assert_eq!(
            windows_os.scope,
            Some(RequirementScope {
                os: Some(Os::Windows),
                arch: None
            })
        );
        // AVX2 acotado a linux x64 (AVX-512 NO es requisito: documento).
        let avx2 = &manifest.requirements[1];
        assert_eq!(avx2.kind, RequirementKind::CpuExtension);
        assert_eq!(avx2.extension, Some(CpuExtension::Avx2));
        assert_eq!(
            avx2.scope,
            Some(RequirementScope {
                os: Some(Os::Linux),
                arch: Some(Arch::X64)
            })
        );
        // T1.4C — comprobaciones declarativas de las dependencias (cada una
        // con su `provision` documentado): CUDA se busca por glob acotado en
        // las rutas de bibliotecas; Python base/venv/requisitos con evidencia
        // de archivo. `provision` de CUDA es `userAction` CON NOTA (los
        // documentos oficiales no aclaran quién lo provee); los de la venv y
        // los requisitos son `appManaged` (la app los prepara al instalar,
        // T1.5); el Python base es `userAction` (el usuario lo instala).
        let by_id = |id: &str| {
            manifest
                .requirements
                .iter()
                .find(|r| r.id == id)
                .unwrap_or_else(|| panic!("requisito «{id}» presente"))
        };
        let cuda_windows = by_id("cuda-13-runtime-libraries-windows");
        assert_eq!(
            cuda_windows.check,
            Some(DependencyCheck::SharedLibrary {
                os: Os::Windows,
                patterns: vec![
                    "cudart64_13*.dll".to_string(),
                    "cublas64_13*.dll".to_string()
                ],
            })
        );
        assert_eq!(cuda_windows.provision, Some(ProvisionKind::UserAction));
        assert_eq!(
            cuda_windows.scope,
            Some(RequirementScope {
                os: Some(Os::Windows),
                arch: None
            })
        );
        assert!(
            cuda_windows
                .note
                .as_deref()
                .is_some_and(|n| n.contains("userAction")),
            "el userAction de CUDA lleva nota que lo justifica"
        );
        let cuda_linux = by_id("cuda-13-runtime-libraries-linux");
        assert_eq!(
            cuda_linux.check,
            Some(DependencyCheck::SharedLibrary {
                os: Os::Linux,
                patterns: vec![
                    "libcudart.so.13*".to_string(),
                    "libcublas.so.13*".to_string()
                ],
            })
        );
        assert_eq!(cuda_linux.provision, Some(ProvisionKind::UserAction));
        let python_base = by_id("python-base");
        assert_eq!(
            python_base.check,
            Some(DependencyCheck::PythonBase {
                min_version: "3.12".to_string()
            })
        );
        assert_eq!(python_base.provision, Some(ProvisionKind::UserAction));
        let python_venv = by_id("python-venv");
        assert_eq!(
            python_venv.check,
            Some(DependencyCheck::PythonVenv {
                dir: ".venv".to_string(),
                min_version: "3.12".to_string()
            })
        );
        assert_eq!(python_venv.provision, Some(ProvisionKind::AppManaged));
        let python_reqs = by_id("python-requirements");
        assert_eq!(
            python_reqs.check,
            Some(DependencyCheck::PythonRequirements {
                file: "requirements.txt".to_string(),
                venv_dir: ".venv".to_string()
            })
        );
        assert_eq!(python_reqs.provision, Some(ProvisionKind::AppManaged));
        // glibc: SIN comprobación declarada (fuera del alcance de T1.4C):
        // el evaluador lo declara desconocido, nunca cumplido.
        let glibc = by_id("linux-glibc-libstdcxx");
        assert_eq!(glibc.check, None);
        assert_eq!(glibc.provision, None);
        // RAM/disco: el README solo documenta «enough system RAM» SIN cifra →
        // el manifiesto NO lleva requisitos memoryMinimum/diskMinimum
        // (PROHIBIDO inventar cifras).
        assert!(
            manifest
                .requirements
                .iter()
                .all(|r| r.kind != RequirementKind::MemoryMinimum
                    && r.kind != RequirementKind::DiskMinimum),
            "sin cifra documentada no hay requisito de RAM/disco"
        );
    }

    #[test]
    fn validate_builtins_pasa_y_los_motores_sin_manifiesto_devuelven_none() {
        validate_builtins().expect("todos los manifiestos incorporados validan");
        // T1.7A: Strata es motor funcional CON manifiesto incorporado
        // (validado por `validate_builtins`: si su JSON fallara, la prueba
        // ya habría paniqueado antes de llegar aquí).
        assert!(
            load_builtin("strata")
                .expect("sin error")
                .expect("Strata tiene manifiesto (T1.7A)")
                .engine_id
                == "strata"
        );
        // Un motor sin manifiesto no se inventa.
        assert!(load_builtin("ollama").expect("sin error").is_none());
        assert!(builtin_manifest_json("llama-cpp").is_some());
        assert!(builtin_manifest_json("basalt").is_some());
        assert!(builtin_manifest_json("strata").is_some());
        assert!(builtin_manifest_json("desconocido").is_none());
    }

    // -----------------------------------------------------------------------
    // Comprobaciones de dependencias (T1.4C): `check` y `provision`
    // -----------------------------------------------------------------------

    /// Mutación centrada en el requisito `python-312` (índice 1 del
    /// manifiesto sintético): un `runtimeDependency` CON evidencia, base de
    /// las pruebas de comprobación de dependencias (T1.4C).
    fn mutate_python_requirement(edit: impl FnOnce(&mut serde_json::Value)) -> String {
        mutated_manifest(edit)
    }

    #[test]
    fn las_comprobaciones_de_dependencias_validas_se_admiten() {
        // pythonBase + userAction.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] =
                serde_json::json!({ "type": "pythonBase", "minVersion": "3.12" });
            value["requirements"][1]["provision"] = serde_json::json!("userAction");
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        manifest.validate(None).expect("pythonBase válido");
        // pythonVenv + appManaged.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] = serde_json::json!({
                "type": "pythonVenv", "dir": ".venv", "minVersion": "3.12"
            });
            value["requirements"][1]["provision"] = serde_json::json!("appManaged");
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        manifest.validate(None).expect("pythonVenv válido");
        // pythonRequirements.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] = serde_json::json!({
                "type": "pythonRequirements", "file": "requirements.txt", "venvDir": ".venv"
            });
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        manifest.validate(None).expect("pythonRequirements válido");
        // sharedLibrary con glob acotado (el mismo de los nombres de asset).
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] = serde_json::json!({
                "type": "sharedLibrary", "os": "windows",
                "patterns": ["cudart64_13*.dll", "cublas64_13*.dll"]
            });
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        manifest.validate(None).expect("sharedLibrary válido");
    }

    #[test]
    fn un_requisito_sin_comprobacion_sigue_siendo_valido() {
        // Retrocompatibilidad: `check` y `provision` son OPCIONALES; un
        // manifiesto sin ellos (esquema T1.4A) sigue siendo válido y no se
        //sube `schemaVersion`.
        let manifest = parse_valid();
        manifest
            .validate(None)
            .expect("manifiesto sin check/provision válido");
        assert_eq!(manifest.requirements[1].check, None);
        assert_eq!(manifest.requirements[1].provision, None);
        assert_eq!(manifest.schema_version, SUPPORTED_SCHEMA_VERSION);
    }

    #[test]
    fn un_tipo_de_comprobacion_o_provision_desconocido_se_rechaza() {
        // Tipo de comprobación fuera del catálogo cerrado.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] =
                serde_json::json!({ "type": "inventado", "minVersion": "3.12" });
        });
        let error = serde_json::from_str::<EngineManifest>(&json)
            .expect_err("un tipo desconocido no se interpreta");
        assert!(
            error.to_string().contains("unknown variant"),
            "rechazo exacto del tipo: {error}"
        );
        // Valor de `provision` fuera del catálogo.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] =
                serde_json::json!({ "type": "pythonBase", "minVersion": "3.12" });
            value["requirements"][1]["provision"] = serde_json::json!("algo-mas");
        });
        let error = serde_json::from_str::<EngineManifest>(&json)
            .expect_err("una provision desconocida no se interpreta");
        assert!(error.to_string().contains("unknown variant"));
        // Campo inventado DENTRO de la comprobación (deny_unknown_fields).
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] = serde_json::json!({
                "type": "pythonBase", "minVersion": "3.12", "campoInventado": true
            });
        });
        let error = serde_json::from_str::<EngineManifest>(&json)
            .expect_err("un campo ajeno no se interpreta");
        assert!(error.to_string().contains("unknown field"));
    }

    #[test]
    fn un_patron_de_biblioteca_vacio_o_ajeno_al_glob_se_rechaza() {
        // Sin patrones no se comprueba nada.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] = serde_json::json!({
                "type": "sharedLibrary", "os": "windows", "patterns": []
            });
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidRequirement(_))
        ));
        // Patrones fuera de la política del glob acotado (solo `*`).
        for pattern in ["cudart?.dll", "cudart[0-9].dll", "cudart\\64.dll", ""] {
            let json = mutate_python_requirement(|value| {
                value["requirements"][1]["check"] = serde_json::json!({
                    "type": "sharedLibrary", "os": "windows", "patterns": [pattern]
                });
            });
            let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
            assert!(
                matches!(
                    manifest.validate(None),
                    Err(ManifestError::InvalidRequirement(_))
                ),
                "el patrón «{pattern}» debe rechazarse"
            );
        }
    }

    #[test]
    fn una_dependencia_con_check_sin_evidencia_se_rechaza() {
        // La comprobación NO sustituye al respaldo del requisito: sin
        // evidencia (ni suposición declarada) se rechaza igual que en T1.4A.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] =
                serde_json::json!({ "type": "pythonBase", "minVersion": "3.12" });
            value["requirements"][1]
                .as_object_mut()
                .expect("objeto")
                .remove("evidence");
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidRequirement(_))
        ));
    }

    #[test]
    fn check_y_provision_solo_pertenecen_a_runtime_dependency() {
        // Un requisito que no es dependencia no puede declarar comprobación.
        let json = mutated_manifest(|value| {
            value["requirements"][0]["check"] =
                serde_json::json!({ "type": "pythonBase", "minVersion": "3.12" });
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidRequirement(_))
        ));
        let json = mutated_manifest(|value| {
            value["requirements"][0]["provision"] = serde_json::json!("userAction");
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidRequirement(_))
        ));
    }

    #[test]
    fn las_rutas_y_las_versiones_de_la_comprobacion_se_validan() {
        // Rutas relativas inseguras (entrypoints con «..», absolutos, unidades).
        for dir in ["..\\.venv", "C:\\absolute", "/absoluto", ".venv\\.."] {
            let json = mutate_python_requirement(|value| {
                value["requirements"][1]["check"] = serde_json::json!({
                    "type": "pythonVenv", "dir": dir, "minVersion": "3.12"
                });
            });
            let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
            assert!(
                matches!(
                    manifest.validate(None),
                    Err(ManifestError::InvalidRequirement(_))
                ),
                "la ruta «{dir}» debe rechazarse"
            );
        }
        // Versión mínima no analizable.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] = serde_json::json!({
                "type": "pythonBase", "minVersion": "no-es-version"
            });
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidRequirement(_))
        ));
        // Archivo de requisitos vacío.
        let json = mutate_python_requirement(|value| {
            value["requirements"][1]["check"] = serde_json::json!({
                "type": "pythonRequirements", "file": "", "venvDir": ".venv"
            });
        });
        let manifest: EngineManifest = serde_json::from_str(&json).expect("analizable");
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidRequirement(_))
        ));
    }

    // -----------------------------------------------------------------------
    // Validación de esquema
    // -----------------------------------------------------------------------

    /// Mutación robusta de un manifiesto sintético: se manipula el JSON ya
    /// ANALIZADO (no hay sustitución de cadenas sobre la serialización
    /// compacta, que no trae espacios).
    fn mutated_manifest(edit: impl FnOnce(&mut serde_json::Value)) -> String {
        let mut value: serde_json::Value =
            serde_json::from_str(&valid_manifest_json()).expect("manifiesto sintético válido");
        edit(&mut value);
        serde_json::to_string(&value).expect("re-serialización determinista")
    }

    #[test]
    fn un_esquema_no_admitido_se_rechaza() {
        let json = mutated_manifest(|value| {
            value["schemaVersion"] = serde_json::json!(2);
        });
        let manifest: EngineManifest = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::UnsupportedSchemaVersion(2))
        ));
    }

    #[test]
    fn un_identificador_de_motor_invalido_o_distinto_se_rechaza() {
        let json = mutated_manifest(|value| {
            value["engineId"] = serde_json::json!("Motor Prueba!");
        });
        let manifest: EngineManifest = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidEngineId(_))
        ));
        // Cargado para otro motor: la clave del archivo manda.
        let manifest = parse_valid();
        assert!(matches!(
            manifest.validate(Some("otro-motor")),
            Err(ManifestError::EngineIdMismatch { .. })
        ));
        assert!(manifest.validate(Some("motor-prueba")).is_ok());
    }

    #[test]
    fn un_campo_fuera_del_contrato_se_rechaza() {
        let json = mutated_manifest(|value| {
            value["campoInventado"] = serde_json::json!(true);
        });
        let error = serde_json::from_str::<EngineManifest>(&json).expect_err("debe rechazarse");
        assert!(error.to_string().contains("unknown field"));
    }

    #[test]
    fn un_rango_apliesto_incoherente_se_rechaza() {
        // Mínimo posterior al máximo.
        let json = mutated_manifest(|value| {
            value["appliesTo"]["minVersion"] = serde_json::json!("1.0.0");
            value["appliesTo"]["maxVersion"] = serde_json::json!("0.9.0");
        });
        let manifest: EngineManifest = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::IncoherentRange(_))
        ));
        // Versión no analizable.
        let json = mutated_manifest(|value| {
            value["appliesTo"]["minVersion"] = serde_json::json!("abc");
        });
        let manifest: EngineManifest = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::IncoherentRange(_))
        ));
        // Rango abierto (sin límites) es estructuralmente válido.
        let json = mutated_manifest(|value| {
            value["appliesTo"] = serde_json::json!({});
        });
        let manifest: EngineManifest = serde_json::from_str(&json).unwrap();
        assert!(manifest.validate(None).is_ok());
    }

    #[test]
    fn version_range_contiene_comparacion_numerica_nunca_lexicografica() {
        let range = VersionRange {
            min_version: Some("0.6.2".to_string()),
            max_version: None,
        };
        assert!(range.contains("0.6.2"));
        assert!(!range.contains("0.6.1"));
        assert!(range.contains("0.7.1"));
        // 0.10.0 > 0.9.0 numéricamente (jamás lexicográfica).
        assert!(range.contains("0.10.0"));
        // Prerelease anterior a la estable mínima: fuera.
        assert!(!range.contains("0.6.2-rc1"));
        // No analizable: no se afirma alcance.
        assert!(!range.contains("abc"));
        let bounded = VersionRange {
            min_version: Some("1.0".to_string()),
            max_version: Some("2.0".to_string()),
        };
        assert!(bounded.contains("1.0"));
        assert!(bounded.contains("1.5"));
        assert!(bounded.contains("2.0"), "los límites son inclusivos");
        assert!(!bounded.contains("2.0.1"));
        assert!(!bounded.contains("0.9"));
    }

    // -----------------------------------------------------------------------
    // Glob acotado
    // -----------------------------------------------------------------------

    #[test]
    fn el_glob_empareja_nombres_de_asset_reales() {
        assert!(glob_matches(
            "basalt-v*-windows-x64.zip",
            "basalt-v0.7.1-windows-x64.zip"
        ));
        assert!(glob_matches(
            "basalt-v*-windows-x64.zip",
            "basalt-v0.10.2-windows-x64.zip"
        ));
        assert!(!glob_matches(
            "basalt-v*-windows-x64.zip",
            "basalt-v0.7.1-linux-x64.tar.gz"
        ));
        assert!(!glob_matches(
            "basalt-v*-windows-x64.zip",
            "otro-motor-v0.7.1-windows-x64.zip"
        ));
        // Sensible a mayúsculas: los nombres publicados son datos.
        assert!(!glob_matches(
            "basalt-v*-windows-x64.zip",
            "Basalt-v0.7.1-windows-x64.zip"
        ));
        // Varios comodines: los segmentos literales en orden.
        assert!(glob_matches("a*b*c", "axbxc"));
        assert!(glob_matches("a*b*c", "a*b*c"));
        assert!(!glob_matches("a*b*c", "axcxb"));
        assert!(!glob_matches("a*b*c", "ab"));
        // Comodín vacío permitido; el patrón entero es literal.
        assert!(glob_matches("*", "cualquiera"));
        assert!(glob_matches("literal.zip", "literal.zip"));
        assert!(!glob_matches("literal.zip", "literal.zipx"));
        // Un patrón inválido no coincide nunca (fail-closed).
        assert!(!glob_matches("a?b", "axb"));
    }

    #[test]
    fn la_politica_de_patrones_rechaza_formas_no_acotadas() {
        assert!(is_valid_name_pattern("basalt-v*-windows-x64.zip"));
        assert!(is_valid_name_pattern("a b*c")); // espacios permitidos
        assert!(!is_valid_name_pattern(""));
        assert!(!is_valid_name_pattern("a?b"));
        assert!(!is_valid_name_pattern("a[b"));
        assert!(!is_valid_name_pattern("a]b"));
        assert!(!is_valid_name_pattern("a\\b"));
        assert!(!is_valid_name_pattern("árbol")); // no-ASCII
        assert!(!is_valid_name_pattern(
            &"a".repeat(MAX_NAME_PATTERN_LEN + 1)
        ));
        assert!(is_valid_name_pattern(&"a".repeat(MAX_NAME_PATTERN_LEN)));
    }

    // -----------------------------------------------------------------------
    // Entrypoints y fechas
    // -----------------------------------------------------------------------

    #[test]
    fn la_politica_de_entrypoints_solo_admite_rutas_relatorias_seguras() {
        assert!(is_valid_entrypoint("bin/basalt.exe"));
        assert!(is_valid_entrypoint("basalt"));
        assert!(is_valid_entrypoint("bin/sub/motor"));
        assert!(!is_valid_entrypoint(""));
        assert!(!is_valid_entrypoint(".."));
        assert!(!is_valid_entrypoint("a/../b"));
        assert!(!is_valid_entrypoint("./x"));
        assert!(!is_valid_entrypoint("/abs/basalt"));
        assert!(!is_valid_entrypoint("C:\\Windows\\basalt.exe"));
        assert!(!is_valid_entrypoint("bin\\basalt.exe"));
        assert!(!is_valid_entrypoint("a//b"));
        assert!(!is_valid_entrypoint(&format!(
            "bin/{}",
            "a".repeat(MAX_ENTRYPOINT_LEN)
        )));
    }

    #[test]
    fn las_fechas_de_verificacion_son_iso_plausibles() {
        assert!(is_iso_date("2026-12-09"));
        assert!(is_iso_date("2024-02-29"), "año bisiesto");
        assert!(!is_iso_date("2026-12-32"));
        assert!(!is_iso_date("2026-13-01"));
        assert!(!is_iso_date("2026-00-10"));
        assert!(!is_iso_date("2026-02-30"));
        assert!(!is_iso_date("2023-02-29"), "no bisiesto");
        assert!(!is_iso_date("09-12-2026"));
        assert!(!is_iso_date("2026-12-09T00:00:00Z"));
        assert!(!is_iso_date("1969-12-31"));
    }

    // -----------------------------------------------------------------------
    // Requisitos: respaldo, campos por kind y coherencia
    // -----------------------------------------------------------------------

    fn manifest_con_requisitos(requisitos: serde_json::Value) -> Result<(), ManifestError> {
        let mut manifest = parse_valid();
        manifest.requirements = serde_json::from_value(requisitos).expect("requisitos con forma");
        manifest.validate(None)
    }

    #[test]
    fn todo_requisito_lleva_evidencia_o_suposicion_declarada() {
        // Sin respaldo alguno: rechazado.
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "runtimeDependency", "name": "algo" }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
        // Suposición sin nota: rechazada.
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "runtimeDependency", "name": "algo", "assumed": true }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
        // Suposición con nota: aceptada.
        assert!(
            manifest_con_requisitos(serde_json::json!([
                { "id": "r1", "kind": "runtimeDependency", "name": "algo", "assumed": true,
                  "note": "Dependencia documentada como redistribuible; versión no fijada." }
            ]))
            .is_ok()
        );
        // Evidencia y suposición a la vez: rechazada.
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "runtimeDependency", "name": "algo", "assumed": true,
              "note": "x",
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
    }

    #[test]
    fn los_campos_especificos_son_exactos_segun_el_kind() {
        // osVersion con campo de otra clase: rechazado.
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "osVersion", "minVersion": "10.0.18362", "extension": "avx2",
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
        // cpuExtension sin extensión: rechazado.
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "cpuExtension",
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
        // memoryMinimum sin cifra: rechazado (PROHIBIDO inventar cifras: el
        // campo obligatorio forces la cifra documentada).
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "memoryMinimum",
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
        // memoryMinimum con cifra documentada: aceptado.
        assert!(
            manifest_con_requisitos(serde_json::json!([
                { "id": "r1", "kind": "memoryMinimum", "bytes": 1073741824,
                  "evidence": { "source": "docs/requisitos.md", "verifiedAt": "2026-12-09" } }
            ]))
            .is_ok()
        );
    }

    #[test]
    fn el_alcance_de_un_requisito_es_coherente() {
        // Scope vacío: rechazado (para «todos» se omite scope).
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "runtimeDependency", "name": "algo", "scope": {},
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
        // Extensión de CPU acotada a arm64: incoherente (concepts de x86).
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "cpuExtension", "extension": "avx2",
              "scope": { "os": "linux", "arch": "arm64" },
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
    }

    #[test]
    fn los_ids_de_requisito_unicos_y_no_vacios() {
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "r1", "kind": "runtimeDependency", "name": "a",
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } },
            { "id": "r1", "kind": "runtimeDependency", "name": "b",
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::DuplicateRequirementId(_)));
        let error = manifest_con_requisitos(serde_json::json!([
            { "id": "", "kind": "runtimeDependency", "name": "a",
              "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
        ]))
        .expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
        // Lista vacía de requisitos: rechazada.
        let error = manifest_con_requisitos(serde_json::json!([])).expect_err("debe rechazarse");
        assert!(matches!(error, ManifestError::InvalidRequirement(_)));
    }

    // -----------------------------------------------------------------------
    // Paquetes y aceleradores
    // -----------------------------------------------------------------------

    #[test]
    fn los_patrones_de_paquete_no_se_duplican() {
        let mut manifest = parse_valid();
        manifest.packages[1].name_pattern = manifest.packages[0].name_pattern.clone();
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::DuplicateNamePattern(_))
        ));
    }

    #[test]
    fn una_lista_de_paquetes_vacia_se_rechaza() {
        let mut manifest = parse_valid();
        manifest.packages.clear();
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidPackage(_))
        ));
    }

    #[test]
    fn el_acelerador_nvidia_con_cifras_exige_evidencia() {
        let base = |vendor: Vendor, capability: Option<&str>| Accelerator {
            vendor,
            min_compute_capability: capability.map(str::to_string),
            max_compute_capability: None,
            min_cuda_driver_api: Some(13),
            architectures: Vec::new(),
            evidence: None,
        };
        // NVIDIA con cifras sin evidencia: rechazado.
        let mut manifest = parse_valid();
        manifest.packages[0].accelerator = Some(base(Vendor::Nvidia, Some("12.0")));
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidPackage(_))
        ));
        // Vendor sin GPU con cifras: incoherente.
        manifest.packages[0].accelerator = Some(base(Vendor::Cpu, Some("12.0")));
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidPackage(_))
        ));
        // API CUDA del driver cero: sin sentido.
        manifest.packages[0].accelerator = Some(Accelerator {
            vendor: Vendor::Nvidia,
            min_compute_capability: None,
            max_compute_capability: None,
            min_cuda_driver_api: Some(0),
            architectures: Vec::new(),
            evidence: Some(Evidence {
                source: "README.md".to_string(),
                verified_at: "2026-12-09".to_string(),
            }),
        });
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidPackage(_))
        ));
        // Compute capability con forma inválida: rechazada.
        manifest.packages[0].accelerator = Some(Accelerator {
            vendor: Vendor::Nvidia,
            min_compute_capability: Some("doce".to_string()),
            max_compute_capability: None,
            min_cuda_driver_api: None,
            architectures: Vec::new(),
            evidence: Some(Evidence {
                source: "README.md".to_string(),
                verified_at: "2026-12-09".to_string(),
            }),
        });
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidPackage(_))
        ));
    }

    #[test]
    fn el_maximo_de_compute_capability_se_valida() {
        // T1.4B: `maxComputeCapability` es opcional; si existe, debe ser un
        // decimal con puntos y no puede ser menor que el mínimo.
        let con_max = |min: Option<&str>, max: Option<&str>| Accelerator {
            vendor: Vendor::Nvidia,
            min_compute_capability: min.map(str::to_string),
            max_compute_capability: max.map(str::to_string),
            min_cuda_driver_api: None,
            architectures: Vec::new(),
            evidence: Some(Evidence {
                source: "README.md".to_string(),
                verified_at: "2026-12-09".to_string(),
            }),
        };
        // Intervalo coherente [12.0, 12.1]: válido.
        let mut manifest = parse_valid();
        manifest.packages[0].accelerator = Some(con_max(Some("12.0"), Some("12.1")));
        assert!(manifest.validate(None).is_ok());
        // Máximo menor que el mínimo: intervalo incoherente, rechazado.
        manifest.packages[0].accelerator = Some(con_max(Some("12.1"), Some("12.0")));
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidPackage(_))
        ));
        // Máximo con forma inválida: rechazado.
        manifest.packages[0].accelerator = Some(con_max(Some("12.0"), Some("doce")));
        assert!(matches!(
            manifest.validate(None),
            Err(ManifestError::InvalidPackage(_))
        ));
        // Máximo sin mínimo pero con forma válida: aceptado (intervalo
        // acotado solo por arriba).
        manifest.packages[0].accelerator = Some(con_max(None, Some("12.1")));
        assert!(manifest.validate(None).is_ok());
        // Comparación numérica con relleno de ceros: [12, 12.0] es
        // coherente («12» = «12.0»).
        manifest.packages[0].accelerator = Some(con_max(Some("12"), Some("12.0")));
        assert!(manifest.validate(None).is_ok());
    }

    #[test]
    fn comparar_decimales_con_puntos_es_numerica_y_fail_closed() {
        use std::cmp::Ordering::*;
        assert_eq!(compare_dotted_decimal("12.0", "12.0"), Some(Equal));
        assert_eq!(compare_dotted_decimal("12", "12.0"), Some(Equal));
        assert_eq!(compare_dotted_decimal("12.1", "12.0"), Some(Greater));
        assert_eq!(compare_dotted_decimal("8.9", "12.0"), Some(Less));
        assert_eq!(compare_dotted_decimal("13.0", "12.0"), Some(Greater));
        // Forma inválida: sin orden improvisado.
        assert_eq!(compare_dotted_decimal("doce", "12.0"), None);
        assert_eq!(compare_dotted_decimal("12.0", ""), None);
    }

    #[test]
    fn los_codigos_de_error_son_estables() {
        assert_eq!(
            ManifestError::UnsupportedSchemaVersion(2).code(),
            "unsupportedSchemaVersion"
        );
        assert_eq!(
            ManifestError::InvalidEngineId("x".into()).code(),
            "invalidEngineId"
        );
        assert_eq!(
            ManifestError::DuplicateNamePattern("p".into()).code(),
            "duplicateNamePattern"
        );
        assert_eq!(
            ManifestError::InvalidVerifiedDate("x".into()).code(),
            "invalidVerifiedDate"
        );
    }

    #[test]
    fn un_paquete_para_amd_dice_sus_arquitecturas_y_fija_sus_bibliotecas() {
        let real = || load_builtin("llama-cpp").unwrap().unwrap();
        let at = real()
            .packages
            .iter()
            .position(|package| !package.libraries.is_empty())
            .expect("el de AMD");
        let check = |change: &dyn Fn(&mut ManifestPackage)| {
            let mut manifest = real();
            change(&mut manifest.packages[at]);
            manifest.validate(None)
        };
        assert!(check(&|_| {}).is_ok());
        let changes: [(&str, &dyn Fn(&mut ManifestPackage)); 11] = [
            ("sin evidencia", &|p| {
                p.accelerator.as_mut().unwrap().evidence = None;
            }),
            ("de otro fabricante", &|p| {
                p.accelerator.as_mut().unwrap().vendor = Vendor::Intel;
            }),
            ("mal escrita", &|p| {
                p.accelerator.as_mut().unwrap().architectures[0] = "gfx10.3".into();
            }),
            ("repetida", &|p| {
                let list = &mut p.accelerator.as_mut().unwrap().architectures;
                let first = list[0].clone();
                list.push(first);
            }),
            ("sin las suyas", &|p| {
                p.libraries.pop();
            }),
            ("para una que no admite", &|p| {
                p.accelerator.as_mut().unwrap().architectures.pop();
            }),
            ("de otro servidor", &|p| {
                p.libraries[0].url = p.libraries[0].url.replace("amd.com", "ejemplo.com");
            }),
            ("sin firma", &|p| p.libraries[0].sha256.clear()),
            ("sin tamaño", &|p| p.libraries[0].size_bytes = 0),
            ("fuera de su sitio", &|p| {
                p.libraries[0].into = "../otra".into();
            }),
            ("sin decir qué se saca", &|p| p.libraries[0].only.clear()),
        ];
        for (why, change) in changes {
            assert!(
                matches!(check(change), Err(ManifestError::InvalidPackage(_))),
                "{why}"
            );
        }
    }
}
