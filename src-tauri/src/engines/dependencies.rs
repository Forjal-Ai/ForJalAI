//! Comprobación de dependencias de los motores (T1.4C): hechos, evaluación y
//! comando IPC. **Solo lectura de archivos y del entorno: PROHIBIDO ejecutar
//! `python`, `py`, `pip`, `where`, PowerShell o cualquier otro programa**
//! (la regla se fija con una prueba estática al final de este módulo).
//!
//! # Dos niveles de dependencias
//!
//! - **Del EQUIPO** (los sondea [`crate::system::dependencies`] bajo demanda,
//!   viven en [`SystemFacts`]): el Python base (candidatos en el PATH y en
//!   los directorios de instalación conocidos derivados del entorno; versión
//!   SOLO con evidencia de archivo) y las bibliotecas compartidas (búsqueda
//!   por patrón en las rutas de biblioteca del equipo: PATH + `%CUDA_PATH%`
//!   en Windows; `LD_LIBRARY_PATH` + `/usr/local/cuda/lib64` en Linux).
//! - **De cada INSTALACIÓN** (las lee [`collect_installation_facts`] de su
//!   carpeta): la `.venv` (su `pyvenv.cfg` y su intérprete), los requisitos
//!   fijados de `requirements.txt` contrastados con los `<nombre>-<versión>
//!   .dist-info` del `site-packages` (nombres normalizados según PEP 503) y
//!   las bibliotecas dentro de la instalación (`bin\` del motor y
//!   `.venv\Lib\site-packages\nvidia\*\bin` o su equivalente Unix).
//!
//! # Estados de cada dependencia
//!
//! - `satisfied`: presente y verificado (evidencia de archivo).
//! - `provisionable`: falta, pero es `appManaged` (la app lo preparará al
//!   instalar en T1.5: la venv y los paquetes).
//! - `missing`: falta y es `userAction` (el usuario debe resolverlo; la app
//!   solo orienta con texto, SIN enlaces).
//! - `unknown`: no puede verificarse (sin comprobación declarada, sin
//!   evidencia, líneas no comprobables…). Nunca se afirma «cumplido» sobre
//!   lo no verificable.
//!
//! El paquete del catálogo NO instalado evalúa de verdad las dependencias del
//! equipo y declara `provisionable` las de instalación; una instalación
//! existente evalúa TODO contra su carpeta (y las bibliotecas también contra
//! las rutas de biblioteca del equipo: la documentación de Basalt exige las
//! runtime «on the library path (PATH on Windows)»).
//!
//! # Reutilización (sin duplicar lógica)
//!
//! - La derivación de la venv de una instalación es la compartida
//!   [`super::config::venv_dirs`] (la misma autodetección de los perfiles).
//! - El ámbito endurecido de T1.2 es [`crate::engines::scope`]: solo rutas
//!   locales, sin UNC ni unidades remotas; los puntos de reanálisis se omiten
//!   y se declaran.
//! - El glob acotado de los patrones es el de T1.4A
//!   ([`super::manifest::glob_matches`]).
//! - Límites: `requirements.txt` y `pyvenv.cfg` ≤ [`MAX_TEXT_FILE_BYTES`];
//!   listados de directorio acotados; el rango de versiones del Python base
//!   está acotado en [`crate::system::dependencies`].

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;

use super::config;
use super::manifest::{DependencyCheck, EngineManifest, Os, ProvisionKind, glob_matches};
use super::system_facts::SystemFacts;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Tamaño máximo leído de un archivo de texto de la comprobación
/// (`requirements.txt`, `pyvenv.cfg`): 64 KiB (acotamiento declarado).
pub const MAX_TEXT_FILE_BYTES: u64 = 64 * 1024;

/// Entradas máximas leídas por directorio listado (mismo espíritu que T1.2).
const MAX_DIR_ENTRIES: usize = 1024;

/// Instalaciones evaluadas por invocación del comando IPC (acotamiento).
const MAX_INSTALLATION_CHECKS: usize = 64;

/// Estado de una dependencia comprobada (T1.4C). Catálogo cerrado:
/// `provisionable` y `satisfied` NO bloquean el veredicto del paquete;
/// `missing` y `unknown` sí (la regla «Unknown nunca es Compatible» se
/// conserva).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DependencyStatus {
    /// Presente y verificado con evidencia de archivo.
    Satisfied,
    /// Falta, pero es `appManaged`: la app lo preparará al instalar (T1.5).
    Provisionable,
    /// Falta y es `userAction` (o no es reparable por la app): el usuario
    /// debe resolverlo; la app solo orienta.
    Missing,
    /// No puede verificarse (sin comprobación declarada, sin evidencia o con
    /// líneas no comprobables). Nunca se afirma cumplimiento.
    Unknown,
}

impl DependencyStatus {
    /// ¿Bloquea el veredicto (ni satisfied ni provisionable)?
    pub fn blocks(self) -> bool {
        !matches!(self, Self::Satisfied | Self::Provisionable)
    }
}

/// Tipo de comprobación de una dependencia (espejo serializable del
/// catálogo cerrado [`DependencyCheck`]; `"none"` = sin comprobación
/// declarada en el manifiesto).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DependencyCheckType {
    PythonBase,
    PythonVenv,
    PythonRequirements,
    SharedLibrary,
    None,
}

impl DependencyCheckType {
    pub fn of(check: Option<&DependencyCheck>) -> Self {
        match check {
            Some(DependencyCheck::PythonBase { .. }) => Self::PythonBase,
            Some(DependencyCheck::PythonVenv { .. }) => Self::PythonVenv,
            Some(DependencyCheck::PythonRequirements { .. }) => Self::PythonRequirements,
            Some(DependencyCheck::SharedLibrary { .. }) => Self::SharedLibrary,
            None => Self::None,
        }
    }
}

/// Una biblioteca compartida encontrada por patrón (T1.4C): glob acotado
/// (T1.4A) casado con el nombre de un archivo dentro de un directorio de
/// búsqueda. Se informa DÓNDE se encontró cada una.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryHit {
    /// Patrón glob que casó (p. ej. `cudart64_13*.dll`).
    pub pattern: String,
    /// Nombre del archivo encontrado (p. ej. `cudart64_13.dll`).
    pub file_name: String,
    /// Directorio donde se encontró.
    pub directory: String,
}

/// Resultado de comprobar UNA dependencia del manifiesto (T1.4C): estado,
/// dónde se encontró, evidencia y orientación cuando procede.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyCheckResult {
    pub requirement_id: String,
    /// Nombre de la dependencia tal cual la documenta la fuente.
    pub name: UiText,
    /// Tipo de comprobación declarada (`none` = sin comprobación).
    pub check_type: DependencyCheckType,
    /// Versión mínima de la comprobación (Python base / venv); `None` si no
    /// aplica.
    pub min_version: Option<String>,
    pub status: DependencyStatus,
    /// Quién la resuelve si falta (del manifiesto); `None` si no declara.
    pub provision: Option<ProvisionKind>,
    /// Descripción legible del estado (español).
    pub detail: UiText,
    /// Rutas DÓNDE se encontró (evidencia de la comprobación).
    pub found_paths: Vec<String>,
    /// Fuente de la evidencia del requisito (del manifiesto).
    pub evidence_source: Option<UiText>,
    /// Orientación accionable cuando falta y es `userAction`: qué falta y
    /// qué hacer, SIN enlaces (la app no abre URLs).
    pub guidance: Option<UiText>,
    /// Etiqueta sin jerga para el modo sencillo (nada de «venv»,
    /// «dist-info», «cudart» ni «runtime»).
    pub simple_label: UiText,
}

/// Informe de dependencias de UNA instalación existente (T1.4C).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationDependencyReport {
    /// Ruta del ejecutable evaluado (tal cual se solicitó).
    pub exe_path: String,
    /// Motor derivado del nombre del ejecutable; `None` = no reconocido o no
    /// evaluable (el motivo viaja en `notes`).
    pub engine_id: Option<String>,
    /// Versión INFERIDA del directorio de instalación (T1.5B, fix 3): el
    /// componente final de su raíz (`…\basalt\0.7.2\bin\basalt.exe` →
    /// «0.7.2»); `None` = no derivable. La versión inferida de un nombre de
    /// carpeta es SIEMPRE candidata (nunca un hecho verificado).
    pub version: Option<String>,
    /// ¿Instalación hecha por la app (T1.5B, fix 3)? `true` si su raíz lleva
    /// el recibo de instalación: lo que la app prepara es `appManaged` y la
    /// app puede rehacerlo («Preparar»). `false` = instalación detectada: no
    /// se toca nunca.
    pub app_managed: bool,
    /// ¿Lista para usarse? Exige TODAS las comprobaciones `satisfied`.
    pub ready: bool,
    /// Comprobaciones que no están `satisfied` (faltan o no se pudieron
    /// verificar): lo que la UI sencillo anuncia como «N componentes».
    pub pending_count: usize,
    /// Cada dependencia con su estado, ruta donde se encontró y evidencia.
    pub checks: Vec<DependencyCheckResult>,
    /// Avisos PROPIOS de esta instalación (ámbito de su ruta, nombre no
    /// reconocido, manifiesto ausente/inválido, lecturas fallidas de su
    /// carpeta, límites): nunca descargan el informe. Los avisos de la
    /// BÚSQUEDA en el equipo NO van aquí (son del equipo, no de la
    /// instalación): viajan en [`InstallationDependenciesCheck::search_notes`].
    pub notes: Vec<UiText>,
}

/// Resultado COMPLETO de la comprobación de dependencias de un lote
/// (T1.4C): un informe por ruta solicitada (en el orden pedido) MÁS los
/// avisos de la búsqueda de componentes en el EQUIPO (PATH y directorios de
/// bibliotecas). Esos avisos dependen del PATH del equipo, NO de cada
/// instalación, así que la interfaz los muestra UNA sola vez, a nivel de
/// tarjeta y solo en modo avanzado (agrupados y plegados). Un directorio del
/// PATH que no existe es habitual y NO es un fallo: se declara como aviso
/// informativo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationDependenciesCheck {
    /// Un informe por ruta solicitada (en el orden pedido).
    pub reports: Vec<InstallationDependencyReport>,
    /// Avisos de la búsqueda de bibliotecas en el equipo (una sola vez por
    /// lote): directorios omitidos/ilegibles/inexistentes, límites.
    pub search_notes: Vec<UiText>,
}

/// Una línea de `requirements.txt` (T1.4C).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequirementLine {
    /// Texto tal cual (para declarar lo no comprobable).
    pub raw: String,
    /// Nombre normalizado según PEP 503 (minúsculas, secuencias de `-`/`_`/
    /// `.` → un `-`); `None` si la línea no es un requisito de paquete
    /// reconocible.
    pub normalized_name: Option<String>,
    /// Versión fijada con `==`; `None` si la línea no fija versión exacta.
    pub pinned_version: Option<String>,
    /// ¿Línea NO comprobable (URLs, `-r`, opciones, otros especificadores)?
    /// Nunca se afirma «cumplido» sobre ellas.
    pub not_verifiable: bool,
}

/// Un `<nombre>-<versión>.dist-info` presente en el `site-packages` (T1.4C):
/// paquete instalado, con su versión leída del nombre del directorio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistInfo {
    /// Nombre normalizado según PEP 503.
    pub name: String,
    /// Versión tal cual la declara el directorio.
    pub version: String,
}

/// Hechos de archivo de UNA instalación existente (T1.4C), leídos de su
/// carpeta con límites acotados y el ámbito endurecido de T1.2. Nada se
/// ejecuta: todo es lectura de archivos.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstallationFacts {
    /// Directorio `.venv` que EXISTE en disco; `None` = ninguna venv
    /// candidata existe.
    pub venv_dir: Option<String>,
    /// `.venv` esperado (candidato documentado) para informar dónde se
    /// esperaba la venv cuando no existe.
    pub expected_venv_dir: String,
    /// Intérprete esperado dentro de la venv (`Scripts\python.exe` o
    /// `bin/python`, derivado compartido con los perfiles) para informar la
    /// ruta exacta cuando la venv está rota.
    pub expected_venv_python: String,
    /// Intérprete de la venv que existe (`Scripts\python.exe` o `bin/python`);
    /// `None` = no encontrado.
    pub venv_python: Option<String>,
    /// Versión leída de `pyvenv.cfg` (p. ej. «3.12.10»); `None` = sin
    /// pyvenv.cfg o sin su clave `version`.
    pub pyvenv_version: Option<String>,
    /// Ruta de `requirements.txt` leída; `None` = no encontrado/ilegible.
    pub requirements_file: Option<String>,
    /// Líneas del `requirements.txt` (vacío si no se leyó).
    pub requirement_lines: Vec<RequirementLine>,
    /// `site-packages` de la venv; `None` = no determinado.
    pub site_packages: Option<String>,
    /// `<nombre>-<versión>.dist-info` presentes en el `site-packages`.
    pub dist_infos: Vec<DistInfo>,
    /// Bibliotecas encontradas DENTRO de la instalación (`bin\` del motor y
    /// `nvidia` del `site-packages`).
    pub installation_libraries: Vec<LibraryHit>,
    /// ¿Instalación hecha por la app (T1.5B)? `true` si la raíz de la
    /// instalación lleva su recibo (`.forjalai-install.json`): lo
    /// que la app prepara (`.venv` y requisitos fijados) es `appManaged` y la
    /// app puede rehacerlo. `false` = instalación detectada (perfiles,
    /// directorios conocidos, PATH, carpetas del usuario): NO se toca nunca.
    pub app_managed: bool,
    /// ¿La `.venv` que existe tiene un marcador de preparación VÁLIDO
    /// (T1.5B)? Solo significativo con `app_managed`: en instalaciones de la
    /// app, una `.venv` sin marcador válido es INCOMPLETA (la comprobación la
    /// declara y «Preparar» la rehace). Las instalaciones detectadas conservan
    /// los criterios clásicos de la venv.
    pub venv_provisioned: bool,
    /// Avisos declarados de la lectura (fallo de lectura, límite, ámbito).
    pub notes: Vec<UiText>,
}

// ---------------------------------------------------------------------------
// Utilidades puras (normas PEP 503, etiquetas sin jerga, CUDA mayor)
// ---------------------------------------------------------------------------

/// Normaliza un nombre de paquete según PEP 503: minúsculas y toda secuencia
/// de `-`, `_` o `.` pasa a un único `-`.
pub fn normalize_package_name(name: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    let mut in_separator = false;
    for ch in name.chars() {
        if ch == '-' || ch == '_' || ch == '.' {
            in_separator = true;
            continue;
        }
        if in_separator && !normalized.is_empty() {
            normalized.push('-');
        }
        in_separator = false;
        normalized.extend(ch.to_lowercase());
    }
    // Los separadores iniciales/finales no producen `-` en los extremos.
    normalized
}

/// Etiqueta sin jerga de una comprobación (modo sencillo): nada de «venv»,
/// «dist-info», «cudart» ni «runtime».
fn simple_label(check: Option<&DependencyCheck>) -> UiText {
    match check {
        Some(DependencyCheck::PythonBase { min_version }) => {
            UiText::new("dependency.label.pythonBase").text("minimum", min_version.to_string())
        }
        Some(DependencyCheck::PythonVenv { .. }) => UiText::new("dependency.label.pythonVenv"),
        Some(DependencyCheck::PythonRequirements { .. }) => {
            UiText::new("dependency.label.pythonRequirements")
        }
        Some(DependencyCheck::SharedLibrary { patterns, .. }) => {
            match cuda_major_from_patterns(patterns) {
                Some(major) => {
                    UiText::new("dependency.label.cudaVersion").text("major", major.to_string())
                }
                None if is_visual_cpp(patterns) => UiText::new("dependency.label.visualCpp"),
                None => UiText::new("dependency.label.cuda"),
            }
        }
        None => UiText::new("dependency.label.components"),
    }
}

/// Extrae la versión MAYOR de CUDA de los patrones de una comprobación
/// (`cudart64_13*.dll` → «13», `libcudart.so.13*` → «13»): parseo acotado de
/// datos PROPIOS del manifiesto validado (no de datos remotos). `None` si
/// ningún patrón la declara.
fn cuda_major_from_patterns(patterns: &[String]) -> Option<String> {
    for pattern in patterns {
        let lowered = pattern.to_lowercase();
        let rest = if let Some(rest) = lowered.strip_prefix("cudart64_") {
            rest
        } else if let Some(rest) = lowered.strip_prefix("libcudart.so.") {
            rest
        } else {
            continue;
        };
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return Some(digits);
        }
    }
    None
}

/// ¿La comprobación es la del runtime de Microsoft Visual C++ (llama.cpp)?
fn is_visual_cpp(patterns: &[String]) -> bool {
    patterns.iter().any(|pattern| pattern == "msvcp140.dll")
}

/// Orientación accionable (SIN enlaces) cuando falta una dependencia
/// `userAction`: qué falta y qué hacer.
fn guidance_for(
    check: Option<&DependencyCheck>,
    status: DependencyStatus,
    provision: Option<ProvisionKind>,
) -> Option<UiText> {
    if status != DependencyStatus::Missing || provision != Some(ProvisionKind::UserAction) {
        return None;
    }
    match check {
        Some(DependencyCheck::PythonBase { min_version }) => {
            Some(UiText::new("dependency.guidance.python").text("minimum", min_version.to_string()))
        }
        Some(DependencyCheck::SharedLibrary { patterns, .. }) => {
            Some(match cuda_major_from_patterns(patterns) {
                Some(major) => UiText::new("dependency.guidance.cudaVersion").text("major", major),
                None if is_visual_cpp(patterns) => UiText::new("dependency.guidance.visualCpp"),
                None => UiText::new("dependency.guidance.cuda"),
            })
        }
        _ => Some(UiText::new("dependency.guidance.component")),
    }
}

/// ¿La versión leída cumple el mínimo? Comparación NUMÉRICA del analizador
/// del catálogo (nunca lexicográfica). Versiones no analizables: `None`
/// (quien compara decide; aquí implica «no verificable»).
///
/// `pub(crate)`: la reutiliza la preparación del entorno Python (T1.5B) para
/// decidir si una venv existente cumple el mínimo del manifiesto (una sola
/// fuente de verdad de la comparación).
pub(crate) fn version_meets(actual: &str, minimum: &str) -> Option<bool> {
    let (actual, minimum) = (
        super::catalog::parse_version(actual)?,
        super::catalog::parse_version(minimum)?,
    );
    Some(super::catalog::compare_versions(&actual, &minimum) != std::cmp::Ordering::Less)
}

/// ¿Las versiones son IGUALES (comparación `==` numérica del catálogo)?
/// `None` si alguna no es analizable (no se afirma igualdad a ciegas).
fn versions_equal(left: &str, right: &str) -> Option<bool> {
    let (left, right) = (
        super::catalog::parse_version(left)?,
        super::catalog::parse_version(right)?,
    );
    Some(super::catalog::compare_versions(&left, &right) == std::cmp::Ordering::Equal)
}

// ---------------------------------------------------------------------------
// Evaluación pura de las dependencias del manifiesto
// ---------------------------------------------------------------------------

/// Evalúa TODOS los requisitos `runtimeDependency` del manifiesto frente a
/// este equipo y (si se aporta) a una instalación existente. Función PURA:
/// los hechos ya vienen recolectados (hechos del equipo en [`SystemFacts`],
/// hechos de instalación en [`InstallationFacts`], bibliotecas encontradas en
/// los slices). Los requisitos cuyo alcance no aplica a este equipo se OMITE
/// de la lista (visibles en la lista de requisitos como `notApplicable`).
pub fn evaluate_dependencies(
    manifest: &EngineManifest,
    facts: &SystemFacts,
    machine_libraries: &[LibraryHit],
    installation: Option<&InstallationFacts>,
) -> Vec<DependencyCheckResult> {
    manifest
        .requirements
        .iter()
        .filter(|requirement| {
            requirement.kind == super::manifest::RequirementKind::RuntimeDependency
        })
        .filter_map(|requirement| {
            let scope = super::requirements::scope_verdict(requirement.scope, facts);
            if scope == super::requirements::ScopeVerdict::NotApplicable {
                return None;
            }
            Some(evaluate_one(
                requirement,
                facts,
                machine_libraries,
                installation,
                scope,
            ))
        })
        .collect()
}

/// Evalúa UNA dependencia del manifiesto (catálogo cerrado de comprobaciones).
fn evaluate_one(
    requirement: &super::manifest::ManifestRequirement,
    facts: &SystemFacts,
    machine_libraries: &[LibraryHit],
    installation: Option<&InstallationFacts>,
    scope: super::requirements::ScopeVerdict,
) -> DependencyCheckResult {
    let check = requirement.check.as_ref();
    let base = DependencyCheckResult {
        requirement_id: requirement.id.clone(),
        name: super::manifest::manifest_text(requirement.name.as_deref().unwrap_or_default()),
        check_type: DependencyCheckType::of(check),
        min_version: min_version_of(check),
        status: DependencyStatus::Unknown,
        provision: requirement.provision,
        // Cada rama fija su detalle con `finish`; este es el del alcance
        // desconocido, la primera de ellas.
        detail: UiText::new("dependency.detail.scopeUnknown"),
        found_paths: Vec::new(),
        evidence_source: requirement
            .evidence
            .as_ref()
            .map(|e| super::manifest::manifest_text(&e.source)),
        guidance: None,
        simple_label: simple_label(check),
    };
    if scope == super::requirements::ScopeVerdict::Unknown {
        return finish(
            base,
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.scopeUnknown"),
        );
    }
    let Some(check) = check else {
        return finish(
            base,
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.noCheck"),
        );
    };
    let mut result = match check {
        DependencyCheck::PythonBase { min_version } => {
            evaluate_python_base(&base, facts, min_version)
        }
        DependencyCheck::PythonVenv { min_version, .. } => {
            evaluate_python_venv(&base, installation, min_version)
        }
        DependencyCheck::PythonRequirements { .. } => {
            evaluate_python_requirements(&base, installation)
        }
        DependencyCheck::SharedLibrary { os, patterns } => {
            evaluate_shared_library(&base, facts, machine_libraries, installation, *os, patterns)
        }
    };
    // Orientación accionable (SIN enlaces) cuando falta y es userAction: la
    // comprobación está en alcance para nombrar qué falta.
    result.guidance = guidance_for(Some(check), result.status, result.provision);
    result
}

/// Versión mínima de una comprobación (Python base / venv).
fn min_version_of(check: Option<&DependencyCheck>) -> Option<String> {
    match check {
        Some(DependencyCheck::PythonBase { min_version })
        | Some(DependencyCheck::PythonVenv { min_version, .. }) => Some(min_version.clone()),
        _ => None,
    }
}

/// Fija estado y detalle de un resultado (la orientación la fija
/// `evaluate_one`, que tiene la comprobación en alcance).
fn finish(
    mut result: DependencyCheckResult,
    status: DependencyStatus,
    detail: UiText,
) -> DependencyCheckResult {
    result.status = status;
    result.detail = detail;
    result
}

/// Python BASE del equipo (T1.4C): candidatos sonreados con evidencia de
/// archivo. Sin candidato que cumpla no se afirma nada: versión desconocida →
/// `unknown`; ninguno encontrado → `missing` (con las ubicaciones buscadas
/// declaradas).
fn evaluate_python_base(
    base: &DependencyCheckResult,
    facts: &SystemFacts,
    min_version: &str,
) -> DependencyCheckResult {
    let candidates = &facts.python_base;
    let meets: Vec<&super::system_facts::PythonBaseCandidate> = candidates
        .iter()
        .filter(|candidate| {
            candidate
                .version
                .as_deref()
                .and_then(|version| version_meets(version, min_version))
                .unwrap_or(false)
        })
        .collect();
    if !meets.is_empty() {
        let found_paths: Vec<String> = meets.iter().map(|c| c.exe_path.clone()).collect();
        let versions: Vec<String> = meets
            .iter()
            .map(|c| c.version.clone().unwrap_or_default())
            .collect();
        let mut result = finish(
            base.clone(),
            DependencyStatus::Satisfied,
            if versions.len() == 1 {
                UiText::new("dependency.detail.pythonFoundOne")
                    .text("minimum", min_version.to_string())
                    .text("versions", versions.join(", "))
                    .text("paths", found_paths.join("; "))
            } else {
                UiText::new("dependency.detail.pythonFoundSeveral")
                    .text("minimum", min_version.to_string())
                    .text("versions", versions.join(", "))
                    .text("paths", found_paths.join("; "))
            },
        );
        result.found_paths = found_paths;
        return result;
    }
    if candidates.is_empty() {
        return finish(
            base.clone(),
            DependencyStatus::Missing,
            UiText::new("dependency.detail.pythonMissing").text("minimum", min_version.to_string()),
        );
    }
    if candidates.iter().any(|c| c.version.is_none()) {
        return finish(
            base.clone(),
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.pythonUnknown")
                .int("count", candidates.len())
                .text("minimum", min_version.to_string()),
        );
    }
    let found: Vec<UiText> = candidates
        .iter()
        .map(|c| {
            UiText::new("dependency.item.interpreter")
                .text("path", c.exe_path.clone())
                .text("version", c.version.as_deref().unwrap_or("?"))
        })
        .collect();
    finish(
        base.clone(),
        DependencyStatus::Missing,
        UiText::new("dependency.detail.pythonTooOld")
            .list("found", found)
            .text("minimum", min_version.to_string()),
    )
}

/// Python de la INSTALACIÓN (T1.4C): en el contexto de catálogo (paquete no
/// instalado) la dependencia es `provisionable` si es `appManaged`; en el de
/// instalación existente se evalúa contra su carpeta (`.venv`, `pyvenv.cfg`
/// e intérprete).
fn evaluate_python_venv(
    base: &DependencyCheckResult,
    installation: Option<&InstallationFacts>,
    min_version: &str,
) -> DependencyCheckResult {
    let Some(installation) = installation else {
        return provisioned(
            base.clone(),
            UiText::new("dependency.detail.venvNotYet"),
            UiText::new("dependency.detail.venvWillBePrepared"),
        );
    };
    let Some(venv_dir) = &installation.venv_dir else {
        return provisioned(
            base.clone(),
            UiText::new("dependency.detail.venvMissing")
                .text("expected", installation.expected_venv_dir.to_string()),
            UiText::new("dependency.detail.venvMissingPreparable")
                .text("expected", installation.expected_venv_dir.to_string()),
        );
    };
    // T1.5B (fix 2): en instalaciones HECHAS POR LA APP, una `.venv` sin
    // marcador de preparación válido es INCOMPLETA: la comprobación lo
    // declara («preparación incompleta», `provisionable`: la app la borra y
    // la rehace al preparar). Las instalaciones detectadas (sin recibo)
    // conservan los criterios clásicos de la venv.
    if installation.app_managed && !installation.venv_provisioned {
        let mut result = finish(
            base.clone(),
            DependencyStatus::Provisionable,
            UiText::new("dependency.detail.venvIncomplete").text("venv", venv_dir.to_string()),
        );
        result.found_paths = vec![venv_dir.clone()];
        return result;
    }
    let Some(version) = &installation.pyvenv_version else {
        return finish(
            base.clone(),
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.venvVersionUnreadable")
                .text("venv", venv_dir.to_string()),
        );
    };
    match version_meets(version, min_version) {
        None => finish(
            base.clone(),
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.venvNotComparable")
                .text("version", version.to_string())
                .text("minimum", min_version.to_string()),
        ),
        Some(false) => finish(
            base.clone(),
            DependencyStatus::Missing,
            UiText::new("dependency.detail.venvTooOld")
                .text("version", version.to_string())
                .text("minimum", min_version.to_string()),
        ),
        Some(true) => match &installation.venv_python {
            None => finish(
                base.clone(),
                DependencyStatus::Missing,
                UiText::new("dependency.detail.venvBroken")
                    .text("version", version.to_string())
                    .text("expected", installation.expected_venv_python.to_string()),
            ),
            Some(python) => {
                let mut result = finish(
                    base.clone(),
                    DependencyStatus::Satisfied,
                    UiText::new("dependency.detail.venvReady")
                        .text("version", version.to_string())
                        .text("minimum", min_version.to_string())
                        .text("venv", venv_dir.to_string())
                        .text("python", python.to_string()),
                );
                result.found_paths = vec![venv_dir.clone(), python.clone()];
                result
            }
        },
    }
}

/// Requisitos fijados de la instalación (T1.4C): en catálogo son
/// `provisionable` si son `appManaged`; en instalación existente se
/// contrastan las líneas de `requirements.txt` con los dist-info del
/// `site-packages`. Las líneas no reconocibles son «no comprobables»: nunca
/// «cumplido».
fn evaluate_python_requirements(
    base: &DependencyCheckResult,
    installation: Option<&InstallationFacts>,
) -> DependencyCheckResult {
    let Some(installation) = installation else {
        return provisioned(
            base.clone(),
            UiText::new("dependency.detail.pinnedNotYet"),
            UiText::new("dependency.detail.pinnedWillBeInstalled"),
        );
    };
    let Some(file) = &installation.requirements_file else {
        return finish(
            base.clone(),
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.requirementsUnreadable"),
        );
    };
    // T1.5B (fix 2): en instalaciones HECHAS POR LA APP los requisitos fijados
    // los prepara la app al preparar: si la venv todavía no está preparada
    // (falta o su marcador es incompleto), la comprobación declara «falta
    // preparar» (`provisionable`), NUNCA «falta» en rojo (el rojo queda
    // reservado para lo que debe resolver el usuario —`userAction`—).
    if installation.app_managed
        && (installation.venv_dir.is_none() || !installation.venv_provisioned)
    {
        return finish(
            base.clone(),
            DependencyStatus::Provisionable,
            UiText::new("dependency.detail.pinnedNotPrepared").text("file", file.to_string()),
        );
    }
    let dist_of = |name: &str| {
        installation
            .dist_infos
            .iter()
            .find(|dist| dist.name == name)
    };
    // Un paquete o una línea tal cual (datos del archivo).
    let item = |text: String| UiText::new("dependency.item.literal").text("text", text);
    let mut matched = 0usize;
    let mut mismatches: Vec<UiText> = Vec::new();
    let mut absent: Vec<UiText> = Vec::new();
    let mut not_verifiable: Vec<UiText> = Vec::new();
    let mut present_unverified: Vec<UiText> = Vec::new();
    for line in &installation.requirement_lines {
        let Some(name) = &line.normalized_name else {
            not_verifiable.push(item(line.raw.clone()));
            continue;
        };
        if line.not_verifiable {
            not_verifiable.push(item(line.raw.clone()));
            continue;
        }
        match (&line.pinned_version, dist_of(name)) {
            (Some(pinned), None) => absent.push(item(format!("{name}=={pinned}"))),
            (Some(pinned), Some(dist)) => match versions_equal(&dist.version, pinned) {
                Some(true) => matched += 1,
                Some(false) => mismatches.push(
                    UiText::new("dependency.item.mismatch")
                        .text("name", name.to_string())
                        .text("pinned", pinned.to_string())
                        .text("installed", dist.version.to_string()),
                ),
                None => present_unverified.push(
                    UiText::new("dependency.item.notComparable")
                        .text("name", name.to_string())
                        .text("installed", dist.version.to_string())
                        .text("pinned", pinned.to_string()),
                ),
            },
            (None, None) => {
                absent.push(UiText::new("dependency.item.unpinned").text("name", name.to_string()))
            }
            (None, Some(dist)) => present_unverified.push(
                UiText::new("dependency.item.unpinnedPresent")
                    .text("name", name.to_string())
                    .text("installed", dist.version.to_string()),
            ),
        }
    }
    if !mismatches.is_empty() || !absent.is_empty() {
        let items = join_capped([mismatches, absent].concat(), 6);
        return if installation.app_managed {
            finish(
                base.clone(),
                DependencyStatus::Provisionable,
                UiText::new("dependency.detail.pinnedMissingManaged")
                    .text("file", file.clone())
                    .ui("items", items),
            )
        } else {
            finish(
                base.clone(),
                DependencyStatus::Missing,
                UiText::new("dependency.detail.pinnedMissing")
                    .text("file", file.clone())
                    .ui("items", items),
            )
        };
    }
    if !not_verifiable.is_empty() || !present_unverified.is_empty() {
        let mut parts: Vec<UiText> = Vec::new();
        if !present_unverified.is_empty() {
            parts.push(
                UiText::new("dependency.detail.partPresentUnverified")
                    .ui("items", join_capped(present_unverified, 6)),
            );
        }
        if !not_verifiable.is_empty() {
            parts.push(
                UiText::new("dependency.detail.partNotVerifiable")
                    .ui("items", join_capped(not_verifiable, 6)),
            );
        }
        return finish(
            base.clone(),
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.notVerifiable")
                .list("parts", parts)
                .text("file", file.to_string()),
        );
    }
    if installation.requirement_lines.is_empty() {
        return finish(
            base.clone(),
            DependencyStatus::Satisfied,
            UiText::new("dependency.detail.noPackages").text("file", file.to_string()),
        );
    }
    let mut result = finish(
        base.clone(),
        DependencyStatus::Satisfied,
        UiText::new("dependency.detail.pinnedPresent")
            .int("count", matched)
            .text("file", file.to_string()),
    );
    if let Some(site_packages) = &installation.site_packages {
        result.found_paths.push(site_packages.clone());
    }
    result
}

/// Bibliotecas compartidas (T1.4C): glob acotado casado con los archivos de
/// los directorios de búsqueda. Se informa DÓNDE se encontró cada una; si
/// falta alguna, `missing` con las ubicaciones buscadas declaradas.
#[allow(clippy::too_many_arguments)]
fn evaluate_shared_library(
    base: &DependencyCheckResult,
    facts: &SystemFacts,
    machine_libraries: &[LibraryHit],
    installation: Option<&InstallationFacts>,
    os: Os,
    patterns: &[String],
) -> DependencyCheckResult {
    let machine_os = match facts.os {
        Some(machine_os) => machine_os,
        None => {
            return finish(
                base.clone(),
                DependencyStatus::Unknown,
                UiText::new("dependency.detail.osUnknown"),
            );
        }
    };
    if machine_os != os {
        return finish(
            base.clone(),
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.otherOs")
                .text("os", super::requirements::os_label(os).to_string())
                .text(
                    "machine",
                    super::requirements::os_label(machine_os).to_string(),
                ),
        );
    }
    let mut hits: Vec<&LibraryHit> = machine_libraries.iter().collect();
    if let Some(installation) = installation {
        hits.extend(installation.installation_libraries.iter());
    }
    let mut missing_patterns: Vec<String> = Vec::new();
    let mut found_details: Vec<UiText> = Vec::new();
    let mut found_paths: Vec<String> = Vec::new();
    for pattern in patterns {
        let matches: Vec<&&LibraryHit> =
            hits.iter().filter(|hit| hit.pattern == *pattern).collect();
        if matches.is_empty() {
            missing_patterns.push(pattern.clone());
            continue;
        }
        for hit in matches {
            found_details.push(
                UiText::new("dependency.item.library")
                    .text("file", hit.file_name.to_string())
                    .text("directory", hit.directory.to_string()),
            );
            if !found_paths.contains(&hit.directory) {
                found_paths.push(hit.directory.clone());
            }
        }
    }
    if !missing_patterns.is_empty() {
        let patterns = missing_patterns.join(", ");
        return finish(
            base.clone(),
            DependencyStatus::Missing,
            if facts.library_search_directories.is_empty() {
                UiText::new("dependency.detail.librariesNowhere").text("patterns", patterns)
            } else {
                UiText::new("dependency.detail.librariesMissing")
                    .text("patterns", patterns)
                    .text("searched", facts.library_search_directories.join("; "))
            },
        );
    }
    let mut result = finish(
        base.clone(),
        DependencyStatus::Satisfied,
        UiText::new("dependency.detail.librariesFound").list("items", found_details),
    );
    result.found_paths = found_paths;
    result
}

/// Dependencia de instalación en contexto de catálogo (paquete NO instalado):
/// `provisionable` si es `appManaged` (la app la prepara al instalar),
/// `missing` si es `userAction`, `unknown` si no declara quién la resuelve.
fn provisioned(
    mut result: DependencyCheckResult,
    absent_detail: UiText,
    prepared_detail: UiText,
) -> DependencyCheckResult {
    let (status, detail) = match result.provision {
        Some(ProvisionKind::AppManaged) => (DependencyStatus::Provisionable, prepared_detail),
        Some(ProvisionKind::UserAction) => (DependencyStatus::Missing, absent_detail),
        None => (
            DependencyStatus::Unknown,
            UiText::new("dependency.detail.noProvision").ui("detail", absent_detail),
        ),
    };
    result.status = status;
    result.detail = detail;
    result
}

/// Los primeros `max` elementos y cuántos quedan sin nombrar.
fn join_capped(mut items: Vec<UiText>, max: usize) -> UiText {
    let more = items.len().saturating_sub(max);
    if more == 0 {
        return UiText::new("dependency.item.all").list("items", items);
    }
    items.truncate(max);
    UiText::new("dependency.item.capped")
        .list("items", items)
        .int("more", more)
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("dependency.item.literal", &[("text", ParamKind::Text)]),
    UiCode::new("dependency.item.all", &[("items", ParamKind::UiTextList)]),
    UiCode::new(
        "dependency.item.capped",
        &[("items", ParamKind::UiTextList), ("more", ParamKind::Int)],
    ),
    UiCode::new(
        "dependency.item.interpreter",
        &[("path", ParamKind::Text), ("version", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.guidance.cudaVersion",
        &[("major", ParamKind::Text)],
    ),
    UiCode::new("dependency.guidance.cuda", &[]),
    UiCode::new("dependency.guidance.visualCpp", &[]),
    UiCode::new("dependency.detail.scopeUnknown", &[]),
    UiCode::new(
        "dependency.detail.pinnedMissing",
        &[("file", ParamKind::Text), ("items", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.detail.pinnedMissingManaged",
        &[("file", ParamKind::Text), ("items", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.detail.librariesMissing",
        &[("patterns", ParamKind::Text), ("searched", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.librariesNowhere",
        &[("patterns", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.noProvision",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.label.pythonBase",
        &[("minimum", ParamKind::Text)],
    ),
    UiCode::new("dependency.label.pythonVenv", &[]),
    UiCode::new("dependency.label.pythonRequirements", &[]),
    UiCode::new(
        "dependency.label.cudaVersion",
        &[("major", ParamKind::Text)],
    ),
    UiCode::new("dependency.label.cuda", &[]),
    UiCode::new("dependency.label.visualCpp", &[]),
    UiCode::new("dependency.label.components", &[]),
    UiCode::new(
        "dependency.guidance.python",
        &[("minimum", ParamKind::Text)],
    ),
    UiCode::new("dependency.guidance.component", &[]),
    UiCode::new("dependency.detail.noCheck", &[]),
    UiCode::new(
        "dependency.detail.pythonFoundOne",
        &[
            ("minimum", ParamKind::Text),
            ("versions", ParamKind::Text),
            ("paths", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "dependency.detail.pythonFoundSeveral",
        &[
            ("minimum", ParamKind::Text),
            ("versions", ParamKind::Text),
            ("paths", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "dependency.detail.pythonMissing",
        &[("minimum", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.pythonUnknown",
        &[("count", ParamKind::Int), ("minimum", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.pythonTooOld",
        &[
            ("found", ParamKind::UiTextList),
            ("minimum", ParamKind::Text),
        ],
    ),
    UiCode::new("dependency.detail.venvNotYet", &[]),
    UiCode::new("dependency.detail.venvWillBePrepared", &[]),
    UiCode::new(
        "dependency.detail.venvMissing",
        &[("expected", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.venvMissingPreparable",
        &[("expected", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.venvIncomplete",
        &[("venv", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.venvVersionUnreadable",
        &[("venv", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.venvNotComparable",
        &[("version", ParamKind::Text), ("minimum", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.venvTooOld",
        &[("version", ParamKind::Text), ("minimum", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.venvBroken",
        &[("version", ParamKind::Text), ("expected", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.venvReady",
        &[
            ("version", ParamKind::Text),
            ("minimum", ParamKind::Text),
            ("venv", ParamKind::Text),
            ("python", ParamKind::Text),
        ],
    ),
    UiCode::new("dependency.detail.pinnedNotYet", &[]),
    UiCode::new("dependency.detail.pinnedWillBeInstalled", &[]),
    UiCode::new("dependency.detail.requirementsUnreadable", &[]),
    UiCode::new(
        "dependency.detail.pinnedNotPrepared",
        &[("file", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.item.mismatch",
        &[
            ("name", ParamKind::Text),
            ("pinned", ParamKind::Text),
            ("installed", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "dependency.item.notComparable",
        &[
            ("name", ParamKind::Text),
            ("installed", ParamKind::Text),
            ("pinned", ParamKind::Text),
        ],
    ),
    UiCode::new("dependency.item.unpinned", &[("name", ParamKind::Text)]),
    UiCode::new(
        "dependency.item.unpinnedPresent",
        &[("name", ParamKind::Text), ("installed", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.partPresentUnverified",
        &[("items", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.detail.partNotVerifiable",
        &[("items", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.detail.notVerifiable",
        &[("parts", ParamKind::UiTextList), ("file", ParamKind::Text)],
    ),
    UiCode::new("dependency.detail.noPackages", &[("file", ParamKind::Text)]),
    UiCode::new(
        "dependency.detail.pinnedPresent",
        &[("count", ParamKind::Int), ("file", ParamKind::Text)],
    ),
    UiCode::new("dependency.detail.osUnknown", &[]),
    UiCode::new(
        "dependency.detail.otherOs",
        &[("os", ParamKind::Text), ("machine", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.item.library",
        &[("file", ParamKind::Text), ("directory", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.detail.librariesFound",
        &[("items", ParamKind::UiTextList)],
    ),
    UiCode::new(
        "dependency.note.skipped",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.note.notChecked",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new("dependency.note.notAFile", &[("path", ParamKind::Text)]),
    UiCode::new(
        "dependency.note.tooLarge",
        &[("path", ParamKind::Text), ("limit", ParamKind::Int)],
    ),
    UiCode::new(
        "dependency.note.notRead",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.note.directorySkipped",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.note.directoryMissing",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.note.directoryNotRead",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.note.directoryCapped",
        &[("path", ParamKind::Text), ("limit", ParamKind::Int)],
    ),
    UiCode::new("dependency.note.reparsePoint", &[("path", ParamKind::Text)]),
    UiCode::new(
        "dependency.note.tooOld",
        &[
            ("path", ParamKind::Text),
            ("version", ParamKind::Text),
            ("minimum", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "dependency.note.pyvenvNotRead",
        &[("venv", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.note.sitePackagesMissing",
        &[("venv", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.note.sitePackagesSkipped",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.note.sitePackagesNotRead",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "dependency.note.sitePackagesCapped",
        &[("path", ParamKind::Text), ("limit", ParamKind::Int)],
    ),
    UiCode::new("dependency.error.tooMany", &[("limit", ParamKind::Int)]),
    UiCode::new("dependency.error.failed", &[("error", ParamKind::Text)]),
    UiCode::new("dependency.note.emptyPath", &[]),
    UiCode::new(
        "dependency.note.outsideScope",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "dependency.note.unknownExecutable",
        &[("name", ParamKind::Text)],
    ),
    UiCode::new("dependency.note.noManifest", &[("engine", ParamKind::Text)]),
    UiCode::new(
        "dependency.note.invalidManifest",
        &[("engine", ParamKind::Text), ("error", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::manifest::{Arch, Os};
    use crate::engines::system_facts::{PythonBaseCandidate, PythonBaseSource, SystemFacts};
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Directorio temporal aislado por prueba (mismo patrón que discovery y
    /// paths): los árboles de prueba son FICTICIOS, nunca del equipo real.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-engdeps-{tag}-{:x}-{n}", std::process::id()));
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

    /// Manifiesto sintético con las cuatro comprobaciones del catálogo
    /// cerrado (motor de prueba; ningún motor real).
    fn dep_manifest() -> EngineManifest {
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
                { "id": "cuda-windows", "kind": "runtimeDependency",
                  "name": "CUDA 13: bibliotecas de runtime",
                  "scope": { "os": "windows" },
                  "check": { "type": "sharedLibrary", "os": "windows",
                             "patterns": ["cudart64_13*.dll", "cublas64_13*.dll"] },
                  "provision": "userAction",
                  "evidence": { "source": "docs", "verifiedAt": "2026-12-09" } },
                { "id": "cuda-linux", "kind": "runtimeDependency",
                  "name": "CUDA 13: bibliotecas de runtime (linux)",
                  "scope": { "os": "linux" },
                  "check": { "type": "sharedLibrary", "os": "linux",
                             "patterns": ["libcudart.so.13*"] },
                  "provision": "userAction",
                  "evidence": { "source": "docs", "verifiedAt": "2026-12-09" } },
                { "id": "python-base", "kind": "runtimeDependency",
                  "name": "Python 3.12+ base",
                  "check": { "type": "pythonBase", "minVersion": "3.12" },
                  "provision": "userAction",
                  "evidence": { "source": "docs", "verifiedAt": "2026-12-09" } },
                { "id": "python-venv", "kind": "runtimeDependency",
                  "name": "Python 3.12+ en la .venv",
                  "check": { "type": "pythonVenv", "dir": ".venv", "minVersion": "3.12" },
                  "provision": "appManaged",
                  "evidence": { "source": "docs", "verifiedAt": "2026-12-09" } },
                { "id": "python-reqs", "kind": "runtimeDependency",
                  "name": "Requisitos fijados",
                  "check": { "type": "pythonRequirements", "file": "requirements.txt",
                             "venvDir": ".venv" },
                  "provision": "appManaged",
                  "evidence": { "source": "docs", "verifiedAt": "2026-12-09" } },
                { "id": "glibc", "kind": "runtimeDependency",
                  "name": "glibc 2.38", "scope": { "os": "linux" },
                  "evidence": { "source": "docs", "verifiedAt": "2026-12-09" } }
            ]
        }"#,
        )
        .expect("manifiesto sintético válido")
    }

    /// Hechos de una máquina Windows x64 con Python base 3.12 sonreado.
    fn facts_con_python() -> SystemFacts {
        let mut facts = SystemFacts {
            os: Some(Os::Windows),
            arch: Some(Arch::X64),
            ..crate::engines::system_facts::current()
        };
        facts.python_base = vec![PythonBaseCandidate {
            exe_path: "C:\\ficticio\\Python312\\python.exe".to_string(),
            source: PythonBaseSource::KnownDirectory,
            version: Some("3.12".to_string()),
            version_evidence: Some(UiText::new("probe.python.dll").int("minor", 12)),
        }];
        facts.library_search_directories = vec!["C:\\ficticio\\bin".to_string()];
        facts
    }

    fn hit(pattern: &str, file: &str, directory: &str) -> LibraryHit {
        LibraryHit {
            pattern: pattern.to_string(),
            file_name: file.to_string(),
            directory: directory.to_string(),
        }
    }

    fn cudart_hits() -> Vec<LibraryHit> {
        vec![
            hit(
                "cudart64_13*.dll",
                "cudart64_13.dll",
                "C:\\ficticio\\cuda\\bin\\x64",
            ),
            hit(
                "cublas64_13*.dll",
                "cublas64_13.dll",
                "C:\\ficticio\\cuda\\bin",
            ),
        ]
    }

    fn by_id<'a>(checks: &'a [DependencyCheckResult], id: &str) -> &'a DependencyCheckResult {
        checks
            .iter()
            .find(|check| check.requirement_id == id)
            .unwrap_or_else(|| panic!("comprobación «{id}» presente"))
    }

    // -----------------------------------------------------------------------
    // Normalización PEP 503 y parseo de requirements.txt
    // -----------------------------------------------------------------------

    #[test]
    fn la_normalizacion_pep503_colapsa_separadores_y_minúsculas() {
        assert_eq!(normalize_package_name("PyYAML"), "pyyaml");
        assert_eq!(
            normalize_package_name("typing_extensions"),
            "typing-extensions"
        );
        assert_eq!(normalize_package_name("zope.interface"), "zope-interface");
        assert_eq!(normalize_package_name("Foo__Bar"), "foo-bar");
        assert_eq!(normalize_package_name("numpy"), "numpy");
    }

    #[test]
    fn el_parseo_de_requirements_reconoce_fijados_y_declara_lo_no_comprobable() {
        let text = "\
# comentario de línea completa
numpy==2.5.3
PyYAML == 6.0.3
jinja2>=3.0
-r other.txt
https://example.invalid/paquete.tar.gz
pillow[imagemagick]==12.3.0
";
        let lines = parse_requirements_text(text);
        assert_eq!(lines.len(), 6, "el comentario no es requisito");
        // Fijados reconocidos (nombre normalizado + versión).
        assert_eq!(lines[0].normalized_name.as_deref(), Some("numpy"));
        assert_eq!(lines[0].pinned_version.as_deref(), Some("2.5.3"));
        assert!(!lines[0].not_verifiable);
        assert_eq!(lines[1].normalized_name.as_deref(), Some("pyyaml"));
        assert_eq!(lines[1].pinned_version.as_deref(), Some("6.0.3"));
        // El resto: no comprobables, NUNCA «cumplido».
        for line in &lines[2..] {
            assert!(
                line.not_verifiable,
                "«{}» debe ser no comprobable",
                line.raw
            );
            assert_eq!(line.normalized_name, None);
        }
    }

    #[test]
    fn los_dist_info_se_suman_con_su_version() {
        let dist = split_dist_info("pyyaml-6.0.3").expect("separa nombre y versión");
        assert_eq!(dist.0, "pyyaml");
        assert_eq!(dist.1, "6.0.3");
        // Nombre con `-` normalizado: la versión empieza por dígito.
        let dist = split_dist_info("typing-extensions-4.12.2").expect("separa");
        assert_eq!(dist.0, "typing-extensions");
        assert_eq!(dist.1, "4.12.2");
        // Sin versión plausible: no es un dist-info reconocible.
        assert_eq!(split_dist_info("solo-nombre"), None);
    }

    // -----------------------------------------------------------------------
    // Evaluación pura (contexto de catálogo: paquete NO instalado)
    // -----------------------------------------------------------------------

    #[test]
    fn el_paquete_no_instalado_evalúa_el_equipo_y_declara_provisionable_la_instalación() {
        let manifest = dep_manifest();
        let facts = facts_con_python();
        let checks = evaluate_dependencies(&manifest, &facts, &cudart_hits(), None);
        // El alcance linux no aplica a este equipo Windows: se omite de la
        // lista (glibc y cuda-linux quedan fuera; son visibles en la lista de
        // requisitos como no aplicables).
        assert_eq!(checks.len(), 4);
        assert!(checks.iter().all(|check| check.requirement_id != "glibc"));
        assert!(
            checks
                .iter()
                .all(|check| check.requirement_id != "cuda-linux")
        );
        // Python base del equipo: satisfecho con su evidencia.
        let base = by_id(&checks, "python-base");
        assert_eq!(base.status, DependencyStatus::Satisfied);
        assert_eq!(
            base.found_paths,
            vec!["C:\\ficticio\\Python312\\python.exe"]
        );
        // CUDA del equipo: satisfecha informando DÓNDE se encontró.
        let cuda = by_id(&checks, "cuda-windows");
        assert_eq!(cuda.status, DependencyStatus::Satisfied);
        assert!(
            cuda.found_paths
                .contains(&"C:\\ficticio\\cuda\\bin\\x64".to_string())
        );
        // Dependencias de instalación (paquete NO instalado): provisionable.
        assert_eq!(
            by_id(&checks, "python-venv").status,
            DependencyStatus::Provisionable
        );
        assert_eq!(
            by_id(&checks, "python-reqs").status,
            DependencyStatus::Provisionable
        );
        // Ninguna bloquea: el paquete podría ser compatible.
        assert!(checks.iter().all(|check| !check.status.blocks()));
    }

    #[test]
    fn sin_python_base_el_paquete_no_es_compatible() {
        let manifest = dep_manifest();
        let mut facts = facts_con_python();
        facts.python_base = Vec::new();
        let checks = evaluate_dependencies(&manifest, &facts, &cudart_hits(), None);
        let base = by_id(&checks, "python-base");
        assert_eq!(base.status, DependencyStatus::Missing);
        assert!(base.status.blocks(), "missing bloquea el veredicto");
        // userAction: orientación accionable SIN enlaces.
        // T3b 4b-4 (D6 A): la frase está en el diccionario; que no lleve
        // enlaces lo comprueba la prueba del diccionario (backend.test.ts).
        let guidance = base.guidance.as_ref().expect("orientación userAction");
        assert_eq!(guidance.code, "dependency.guidance.python");
        assert_eq!(guidance.param("minimum"), "3.12");
    }

    #[test]
    fn un_desconocido_nunca_es_compatible() {
        let manifest = dep_manifest();
        let mut facts = facts_con_python();
        // Python base SIN evidencia de archivo: versión desconocida.
        facts.python_base = vec![PythonBaseCandidate {
            exe_path: "C:\\ficticio\\raro\\python.exe".to_string(),
            source: PythonBaseSource::Path,
            version: None,
            version_evidence: None,
        }];
        let checks = evaluate_dependencies(&manifest, &facts, &cudart_hits(), None);
        assert_eq!(
            by_id(&checks, "python-base").status,
            DependencyStatus::Unknown
        );
        // CUDA sin encontrar: missing (no unknown: la búsqueda se hizo).
        let sin_cuda = evaluate_dependencies(&manifest, &facts, &[], None);
        assert_eq!(
            by_id(&sin_cuda, "cuda-windows").status,
            DependencyStatus::Missing
        );
        let cuda = by_id(&sin_cuda, "cuda-windows");
        assert!(
            cuda.detail.param("searched").contains("C:\\ficticio\\bin"),
            "declara dónde buscó: {}",
            cuda.detail
        );
    }

    // -----------------------------------------------------------------------
    // Evaluación pura (contexto de instalación existente)
    // -----------------------------------------------------------------------

    fn installation_sin_venv(expected: &str) -> InstallationFacts {
        InstallationFacts {
            expected_venv_dir: expected.to_string(),
            expected_venv_python: format!("{expected}\\Scripts\\python.exe"),
            ..Default::default()
        }
    }

    #[test]
    fn una_instalación_sin_venv_es_provisionable() {
        let manifest = dep_manifest();
        let installation = installation_sin_venv("C:\\ficticio\\instalacion\\.venv");
        let checks = evaluate_dependencies(
            &manifest,
            &facts_con_python(),
            &cudart_hits(),
            Some(&installation),
        );
        let venv = by_id(&checks, "python-venv");
        assert_eq!(venv.status, DependencyStatus::Provisionable);
        assert_eq!(
            venv.detail.code, "dependency.detail.venvMissingPreparable",
            "{}",
            venv.detail
        );
    }

    #[test]
    fn una_venv_con_python_anterior_queda_rechazada_con_motivo_claro() {
        let manifest = dep_manifest();
        let installation = InstallationFacts {
            venv_dir: Some("C:\\ficticio\\instalacion\\.venv".to_string()),
            expected_venv_dir: "C:\\ficticio\\instalacion\\.venv".to_string(),
            expected_venv_python: "C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe"
                .to_string(),
            venv_python: Some("C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe".to_string()),
            pyvenv_version: Some("3.11.9".to_string()),
            ..Default::default()
        };
        let checks = evaluate_dependencies(
            &manifest,
            &facts_con_python(),
            &cudart_hits(),
            Some(&installation),
        );
        let venv = by_id(&checks, "python-venv");
        assert_eq!(venv.status, DependencyStatus::Missing);
        assert!(
            venv.detail.param("version") == "3.11.9" && venv.detail.param("minimum") == "3.12",
            "motivo claro con ambas versiones: {}",
            venv.detail
        );
    }

    #[test]
    fn una_instalación_completa_queda_satisfecha() {
        let manifest = dep_manifest();
        let installation = InstallationFacts {
            venv_dir: Some("C:\\ficticio\\instalacion\\.venv".to_string()),
            expected_venv_dir: "C:\\ficticio\\instalacion\\.venv".to_string(),
            expected_venv_python: "C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe"
                .to_string(),
            venv_python: Some("C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe".to_string()),
            pyvenv_version: Some("3.12.10".to_string()),
            requirements_file: Some("C:\\ficticio\\instalacion\\requirements.txt".to_string()),
            requirement_lines: vec![
                RequirementLine {
                    raw: "numpy==2.5.3".to_string(),
                    normalized_name: Some("numpy".to_string()),
                    pinned_version: Some("2.5.3".to_string()),
                    not_verifiable: false,
                },
                RequirementLine {
                    raw: "pyyaml==6.0.3".to_string(),
                    normalized_name: Some("pyyaml".to_string()),
                    pinned_version: Some("6.0.3".to_string()),
                    not_verifiable: false,
                },
            ],
            site_packages: Some("C:\\ficticio\\instalacion\\.venv\\Lib\\site-packages".to_string()),
            dist_infos: vec![
                DistInfo {
                    name: "numpy".to_string(),
                    version: "2.5.3".to_string(),
                },
                DistInfo {
                    name: "pyyaml".to_string(),
                    version: "6.0.3".to_string(),
                },
            ],
            ..Default::default()
        };
        let checks = evaluate_dependencies(
            &manifest,
            &facts_con_python(),
            &cudart_hits(),
            Some(&installation),
        );
        assert_eq!(
            by_id(&checks, "python-venv").status,
            DependencyStatus::Satisfied
        );
        let reqs = by_id(&checks, "python-reqs");
        assert_eq!(reqs.status, DependencyStatus::Satisfied);
        assert!(
            reqs.detail.param("count") == "2",
            "cuenta las dependencias: {}",
            reqs.detail
        );
        assert!(checks.iter().all(|check| !check.status.blocks()));
    }

    #[test]
    fn un_paquete_fijado_con_otra_version_no_es_satisfecho() {
        let manifest = dep_manifest();
        let installation = InstallationFacts {
            venv_dir: Some("C:\\ficticio\\instalacion\\.venv".to_string()),
            expected_venv_dir: "C:\\ficticio\\instalacion\\.venv".to_string(),
            expected_venv_python: "C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe"
                .to_string(),
            venv_python: Some("C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe".to_string()),
            pyvenv_version: Some("3.12.10".to_string()),
            requirements_file: Some("C:\\ficticio\\instalacion\\requirements.txt".to_string()),
            requirement_lines: vec![RequirementLine {
                raw: "numpy==2.5.3".to_string(),
                normalized_name: Some("numpy".to_string()),
                pinned_version: Some("2.5.3".to_string()),
                not_verifiable: false,
            }],
            site_packages: Some("C:\\ficticio\\instalacion\\.venv\\Lib\\site-packages".to_string()),
            dist_infos: vec![DistInfo {
                name: "numpy".to_string(),
                version: "2.4.0".to_string(),
            }],
            ..Default::default()
        };
        let checks = evaluate_dependencies(
            &manifest,
            &facts_con_python(),
            &cudart_hits(),
            Some(&installation),
        );
        let reqs = by_id(&checks, "python-reqs");
        assert_ne!(reqs.status, DependencyStatus::Satisfied);
        assert_eq!(reqs.status, DependencyStatus::Missing);
        assert!(
            reqs.detail.has("dependency.item.mismatch")
                && reqs.detail.to_string().contains("2.5.3")
                && reqs.detail.to_string().contains("2.4.0"),
            "declara ambas versiones: {}",
            reqs.detail
        );
    }

    #[test]
    fn las_líneas_raras_de_requirements_son_no_comprobables() {
        let manifest = dep_manifest();
        let installation = InstallationFacts {
            venv_dir: Some("C:\\ficticio\\instalacion\\.venv".to_string()),
            expected_venv_dir: "C:\\ficticio\\instalacion\\.venv".to_string(),
            expected_venv_python: "C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe"
                .to_string(),
            venv_python: Some("C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe".to_string()),
            pyvenv_version: Some("3.12.10".to_string()),
            requirements_file: Some("C:\\ficticio\\instalacion\\requirements.txt".to_string()),
            requirement_lines: vec![RequirementLine {
                raw: "-r extra.txt".to_string(),
                normalized_name: None,
                pinned_version: None,
                not_verifiable: true,
            }],
            site_packages: Some("C:\\ficticio\\instalacion\\.venv\\Lib\\site-packages".to_string()),
            ..Default::default()
        };
        let checks = evaluate_dependencies(
            &manifest,
            &facts_con_python(),
            &cudart_hits(),
            Some(&installation),
        );
        let reqs = by_id(&checks, "python-reqs");
        assert_eq!(reqs.status, DependencyStatus::Unknown);
        assert!(
            reqs.detail.has("dependency.detail.notVerifiable")
                && reqs.detail.has("dependency.detail.partNotVerifiable"),
            "declara lo no comprobable: {}",
            reqs.detail
        );
    }

    #[test]
    fn las_bibliotecas_de_la_instalación_cuentan_además_de_las_del_equipo() {
        let manifest = dep_manifest();
        let installation = InstallationFacts {
            installation_libraries: vec![hit(
                "cudart64_13*.dll",
                "cudart64_13.dll",
                "C:\\ficticio\\instalacion\\.venv\\Lib\\site-packages\\nvidia\\cuda_runtime\\bin",
            )],
            ..Default::default()
        };
        // El equipo solo tiene cuBLAS; la instalación aporta cudart.
        let equipo = vec![hit(
            "cublas64_13*.dll",
            "cublas64_13.dll",
            "C:\\ficticio\\cuda\\bin",
        )];
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &equipo, Some(&installation));
        let cuda = by_id(&checks, "cuda-windows");
        assert_eq!(cuda.status, DependencyStatus::Satisfied);
        assert!(
            cuda.found_paths.iter().any(|p| p.contains("nvidia")),
            "informa la ruta de la instalación: {:?}",
            cuda.found_paths
        );
    }

    #[test]
    fn las_etiquetas_sencillas_no_llevan_jerga() {
        let manifest = dep_manifest();
        let checks = evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), None);
        for check in &checks {
            // T3b 4b-4 (D6 A): las etiquetas salen del grupo
            // `dependency.label`, y que ninguna lleve jerga («venv»,
            // «dist-info», «cudart», «runtime») lo comprueba la prueba del
            // diccionario en los dos idiomas (backend.test.ts).
            assert!(
                check.simple_label.code.starts_with("dependency.label."),
                "{}",
                check.simple_label
            );
        }
        assert_eq!(
            by_id(&checks, "python-base").simple_label,
            UiText::new("dependency.label.pythonBase").text("minimum", "3.12")
        );
        assert_eq!(
            by_id(&checks, "cuda-windows").simple_label,
            UiText::new("dependency.label.cudaVersion").text("major", "13")
        );
    }

    // -----------------------------------------------------------------------
    // E/S con árboles FICTICIOS en carpetas temporales (nada del equipo real)
    // -----------------------------------------------------------------------

    /// Montaje de instalación ficticia: `<raíz>/bin/basalt.exe` + `.venv`
    /// completo (pyvenv.cfg, intérprete, site-packages con dist-info) +
    /// `requirements.txt` fijado. Devuelve la ruta del exe.
    #[cfg(windows)]
    fn montaje_instalacion_completa(raiz: &Path, venv_python: Option<u8>) -> PathBuf {
        let bin = raiz.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("basalt.exe");
        fs::write(&exe, b"MZ ficticio").unwrap();
        fs::write(
            raiz.join("requirements.txt"),
            "# dependencias fijadas\nnumpy==2.5.3\npyyaml==6.0.3\n",
        )
        .unwrap();
        let venv = raiz.join(".venv");
        let scripts = venv.join("Scripts");
        fs::create_dir_all(&scripts).unwrap();
        let mut pyvenv = String::from("home = C:\\ficticio\nversion = 3.12.10\n");
        if let Some(minor) = venv_python {
            pyvenv = format!("home = C:\\ficticio\nversion = 3.{minor}.10\n");
            fs::write(scripts.join("python.exe"), b"py ficticio").unwrap();
        }
        fs::write(venv.join("pyvenv.cfg"), pyvenv).unwrap();
        let site = venv.join("Lib").join("site-packages");
        fs::create_dir_all(site.join("numpy-2.5.3.dist-info")).unwrap();
        fs::create_dir_all(site.join("pyyaml-6.0.3.dist-info")).unwrap();
        exe
    }

    #[test]
    #[cfg(windows)]
    fn una_instalacion_completa_en_disco_se_verifica_de_verdad() {
        let tmp = TempDir::new("completa");
        let raiz = tmp.path().join("basalt-v0.7.0-windows-x64");
        let exe = montaje_instalacion_completa(&raiz, Some(12));
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert!(notes.is_empty(), "sin avisos: {notes:?}");
        assert_eq!(
            facts.venv_dir.as_deref(),
            Some(raiz.join(".venv").to_string_lossy().as_ref())
        );
        assert_eq!(facts.pyvenv_version.as_deref(), Some("3.12.10"));
        assert!(facts.venv_python.is_some(), "intérprete de la venv existe");
        assert!(facts.requirements_file.is_some());
        assert_eq!(facts.requirement_lines.len(), 2);
        assert_eq!(facts.dist_infos.len(), 2);
        // Evaluación completa: TODO satisfecho.
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        for check in &checks {
            assert_eq!(
                check.status,
                DependencyStatus::Satisfied,
                "«{}»: {}",
                check.requirement_id,
                check.detail
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn una_instalacion_sin_venv_en_disco_se_declara() {
        let tmp = TempDir::new("sin-venv");
        let raiz = tmp.path().join("instalacion");
        let bin = raiz.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("basalt.exe");
        fs::write(&exe, b"MZ ficticio").unwrap();
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert_eq!(facts.venv_dir, None);
        assert_eq!(
            facts.expected_venv_dir,
            raiz.join(".venv").to_string_lossy()
        );
        // Contexto de instalación: provisionable (appManaged), con la ruta
        // esperada declarada.
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        assert_eq!(
            by_id(&checks, "python-venv").status,
            DependencyStatus::Provisionable
        );
    }

    #[test]
    #[cfg(windows)]
    fn una_venv_de_python_anterior_en_disco_queda_rechazada() {
        let tmp = TempDir::new("venv-311");
        let raiz = tmp.path().join("instalacion");
        let exe = montaje_instalacion_completa(&raiz, Some(11));
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert_eq!(facts.pyvenv_version.as_deref(), Some("3.11.10"));
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        let venv = by_id(&checks, "python-venv");
        assert_eq!(venv.status, DependencyStatus::Missing);
        assert!(
            venv.detail.param("version").starts_with("3.11"),
            "{}",
            venv.detail
        );
    }

    #[test]
    #[cfg(windows)]
    fn un_dist_info_con_otra_version_no_satisface_requisitos() {
        let tmp = TempDir::new("version-distinta");
        let raiz = tmp.path().join("instalacion");
        let exe = montaje_instalacion_completa(&raiz, Some(12));
        // Sustituir el dist-info de numpy por otra versión.
        let site = raiz.join(".venv").join("Lib").join("site-packages");
        fs::remove_dir_all(site.join("numpy-2.5.3.dist-info")).unwrap();
        fs::create_dir_all(site.join("numpy-2.4.0.dist-info")).unwrap();
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        let reqs = by_id(&checks, "python-reqs");
        assert_ne!(reqs.status, DependencyStatus::Satisfied);
        assert!(
            reqs.detail.has("dependency.item.mismatch")
                && reqs.detail.to_string().contains("2.5.3")
                && reqs.detail.to_string().contains("2.4.0"),
            "{}",
            reqs.detail
        );
    }

    #[test]
    #[cfg(windows)]
    fn las_lineas_raras_de_un_requirements_real_son_no_comprobables() {
        let tmp = TempDir::new("lineas-raras");
        let raiz = tmp.path().join("instalacion");
        let exe = montaje_instalacion_completa(&raiz, Some(12));
        fs::write(
            raiz.join("requirements.txt"),
            "numpy==2.5.3\n-r extra.txt\nhttps://example.invalid/x.tar.gz\n",
        )
        .unwrap();
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert_eq!(facts.requirement_lines.len(), 3);
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        // numpy fija coincide, pero las líneas raras impiden «cumplido».
        assert_eq!(
            by_id(&checks, "python-reqs").status,
            DependencyStatus::Unknown
        );
    }

    #[test]
    #[cfg(windows)]
    fn un_requirements_demasiado_grande_no_se_lee() {
        let tmp = TempDir::new("grande");
        let raiz = tmp.path().join("instalacion");
        let exe = montaje_instalacion_completa(&raiz, Some(12));
        let grande = "x".repeat((MAX_TEXT_FILE_BYTES + 1) as usize);
        fs::write(raiz.join("requirements.txt"), grande).unwrap();
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert_eq!(facts.requirements_file, None);
        assert!(
            notes
                .iter()
                .any(|note| note.code == "dependency.note.tooLarge"),
            "declara el límite: {notes:?}"
        );
    }

    /// Como System32: miles de archivos delante por orden alfabético, y el
    /// nombre en mayúsculas (Windows no las distingue).
    #[test]
    #[cfg(windows)]
    fn una_biblioteca_se_encuentra_en_una_carpeta_con_miles_de_archivos() {
        let tmp = TempDir::new("carpeta-enorme");
        for index in 0..MAX_DIR_ENTRIES + 10 {
            fs::write(tmp.path().join(format!("a{index:05}.dll")), b"").unwrap();
        }
        fs::write(tmp.path().join("MSVCP140.dll"), b"dll ficticia").unwrap();
        let mut notes = Vec::new();
        let hits = find_shared_libraries(
            &["msvcp140.dll".to_string()],
            &[tmp.path().to_string_lossy().into_owned()],
            &mut notes,
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file_name, "MSVCP140.dll");
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    #[cfg(windows)]
    fn las_bibliotecas_cuda_se_buscan_por_patrón_en_los_directorios() {
        let tmp = TempDir::new("cuda");
        let dir = tmp.path().join("cuda-bin");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("cudart64_13.dll"), b"dll ficticia").unwrap();
        fs::write(dir.join("cublas64_13.dll"), b"dll ficticia").unwrap();
        // Ruido: otros archivos que NO casan.
        fs::write(dir.join("cudart64_12.dll"), b"dll ficticia").unwrap();
        fs::write(dir.join("notes.txt"), b"txt").unwrap();
        let patterns = vec![
            "cudart64_13*.dll".to_string(),
            "cublas64_13*.dll".to_string(),
        ];
        let mut notes = Vec::new();
        let hits =
            find_shared_libraries(&patterns, &[dir.to_string_lossy().into_owned()], &mut notes);
        assert!(notes.is_empty(), "sin avisos: {notes:?}");
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|h| h.file_name == "cudart64_13.dll"));
        assert!(hits.iter().all(|h| h.directory == dir.to_string_lossy()));
        // Ausente: sin hits (la evaluación lo declarará missing).
        let vacio = tmp.path().join("vacio");
        fs::create_dir_all(&vacio).unwrap();
        let hits = find_shared_libraries(
            &patterns,
            &[vacio.to_string_lossy().into_owned()],
            &mut Vec::new(),
        );
        assert!(hits.is_empty());
    }

    #[test]
    #[cfg(windows)]
    fn las_bibliotecas_dentro_de_la_instalación_se_encontraron() {
        let tmp = TempDir::new("cuda-instalacion");
        let raiz = tmp.path().join("instalacion");
        let exe = montaje_instalacion_completa(&raiz, Some(12));
        // CUDA dentro de la instalación: nvidia del site-packages.
        let nvidia_bin = raiz
            .join(".venv")
            .join("Lib")
            .join("site-packages")
            .join("nvidia")
            .join("cuda_runtime")
            .join("bin");
        fs::create_dir_all(&nvidia_bin).unwrap();
        fs::write(nvidia_bin.join("cudart64_13.dll"), b"dll ficticia").unwrap();
        // Y también junto al exe (bin\ del motor).
        fs::write(raiz.join("bin").join("cublas64_13.dll"), b"dll ficticia").unwrap();
        let patterns = vec![
            "cudart64_13*.dll".to_string(),
            "cublas64_13*.dll".to_string(),
        ];
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &patterns, &mut notes);
        assert_eq!(facts.installation_libraries.len(), 2);
        let manifest = dep_manifest();
        let checks = evaluate_dependencies(
            &manifest,
            &facts_con_python(),
            &[], // el equipo NO las tiene: las aporta la instalación
            Some(&facts),
        );
        assert_eq!(
            by_id(&checks, "cuda-windows").status,
            DependencyStatus::Satisfied
        );
    }

    // -----------------------------------------------------------------------
    // T1.5B (fix 2): recibo de la app + marcador de preparación en disco
    // -----------------------------------------------------------------------

    /// Escribe el recibo de la app en la raíz de una instalación ficticia
    /// (solo importa su PRESENCIA para la comprobación de dependencias).
    fn escribir_recibo(raiz: &Path) {
        fs::write(raiz.join(crate::engines::install::RECEIPT_FILE_NAME), b"{}").unwrap();
    }

    /// Escribe un marcador de preparación VÁLIDO en la `.venv` (esquema 1,
    /// `pipCheck` «passed» y hash `sha256:` con 64 hex).
    fn escribir_marcador_valido(venv: &Path) {
        let marker = r#"{"schemaVersion":1,"pythonVersion":"3.12.10","provisionedAtMs":1,"pipCheck":"passed","requirementsSha256":"sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}"#;
        fs::write(venv.join(crate::engines::prepare::MARKER_FILE_NAME), marker).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn una_instalacion_de_la_app_con_marcador_valido_queda_satisfecha() {
        let tmp = TempDir::new("app-marcada");
        let raiz = tmp.path().join("instalacion");
        let exe = montaje_instalacion_completa(&raiz, Some(12));
        escribir_recibo(&raiz);
        escribir_marcador_valido(&raiz.join(".venv"));
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert!(facts.app_managed, "la raíz lleva recibo de la app");
        assert!(facts.venv_provisioned, "la venv lleva marcador válido");
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        for check in &checks {
            assert_eq!(
                check.status,
                DependencyStatus::Satisfied,
                "«{}»: {}",
                check.requirement_id,
                check.detail
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn una_instalacion_de_la_app_sin_marcador_se_declara_incompleta() {
        let tmp = TempDir::new("app-sin-marcador");
        let raiz = tmp.path().join("instalacion");
        let exe = montaje_instalacion_completa(&raiz, Some(12));
        escribir_recibo(&raiz);
        // La venv existe y sus paquetes coinciden, PERO no hay marcador:
        // preparación incompleta (la app la borra y la rehace al preparar).
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert!(facts.app_managed);
        assert!(!facts.venv_provisioned);
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        let venv = by_id(&checks, "python-venv");
        assert_eq!(
            venv.status,
            DependencyStatus::Provisionable,
            "marcador ausente = preparación incompleta: {}",
            venv.detail
        );
        assert!(
            venv.detail.code == "dependency.detail.venvIncomplete",
            "{}",
            venv.detail
        );
        // Fix 2: los requisitos fijados también quedan «falta preparar»
        // (provisionable), no «falta» en rojo.
        let reqs = by_id(&checks, "python-reqs");
        assert_eq!(
            reqs.status,
            DependencyStatus::Provisionable,
            "fix 2: requisitos sin preparar = provisionable: {}",
            reqs.detail
        );
        // Ninguna comprobación bloquea: el veredicto no es rojo.
        assert!(checks.iter().all(|check| !check.status.blocks()));
    }

    #[test]
    #[cfg(windows)]
    fn una_instalacion_de_la_app_sin_venv_declara_falta_preparar() {
        let tmp = TempDir::new("app-sin-venv");
        let raiz = tmp.path().join("instalacion");
        let bin = raiz.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("basalt.exe");
        fs::write(&exe, b"MZ ficticio").unwrap();
        fs::write(raiz.join("requirements.txt"), b"numpy==2.5.3\n").unwrap();
        escribir_recibo(&raiz);
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert!(facts.app_managed);
        assert_eq!(facts.venv_dir, None);
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        // Fix 2: SIN .venv, la venv y los requisitos fijados son
        // PROVISIONABLES («falta preparar»), nunca «falta» en rojo.
        assert_eq!(
            by_id(&checks, "python-venv").status,
            DependencyStatus::Provisionable
        );
        let reqs = by_id(&checks, "python-reqs");
        assert_eq!(
            reqs.status,
            DependencyStatus::Provisionable,
            "fix 2: sin venv los requisitos son provisionable: {}",
            reqs.detail
        );
        assert!(checks.iter().all(|check| !check.status.blocks()));
    }

    #[test]
    #[cfg(windows)]
    fn una_instalacion_detectada_sin_recibo_conserva_los_criterios_clasicos() {
        let tmp = TempDir::new("detectada-sin-recibo");
        let raiz = tmp.path().join("instalacion");
        let exe = montaje_instalacion_completa(&raiz, Some(12));
        // SIN recibo: instalación detectada (perfiles, PATH, carpetas del
        // usuario). La venv existe y coincide, pero NO hay marcador y la app
        // no la tocaría nunca: los criterios clásicos la declaran SATISFECHA.
        let mut notes = Vec::new();
        let facts = collect_installation_facts(&exe, &[], &mut notes);
        assert!(!facts.app_managed, "sin recibo no es de la app");
        let manifest = dep_manifest();
        let checks =
            evaluate_dependencies(&manifest, &facts_con_python(), &cudart_hits(), Some(&facts));
        for check in &checks {
            assert_eq!(
                check.status,
                DependencyStatus::Satisfied,
                "criterios clásicos intactos para «{}»: {}",
                check.requirement_id,
                check.detail
            );
        }
    }

    #[test]
    fn la_version_inferida_toma_el_componente_final_del_directorio() {
        // Derivación pura (T1.5B, fix 3): el ejecutable documentado vive en
        // `bin/` dentro de la instalación; la versión es el componente final
        // de su raíz. Sin niveles suficientes no se afirma nada.
        assert_eq!(
            inferred_version(Path::new(
                "C:\\ficticio\\engines\\basalt\\0.7.2\\bin\\basalt.exe"
            ))
            .as_deref(),
            Some("0.7.2")
        );
        assert_eq!(
            inferred_version(Path::new("C:\\ficticio\\basalt.exe")).as_deref(),
            None,
            "un nivel no basta: no se afirma versión"
        );
        assert_eq!(inferred_version(Path::new("basalt.exe")).as_deref(), None);
    }

    // -----------------------------------------------------------------------
    // Regla «sin ejecutar nada» (revisión estática de los módulos nuevos)
    // -----------------------------------------------------------------------

    #[test]
    fn los_modulos_de_dependencias_no_lanzan_programas() {
        // Revisión estática: los módulos nuevos de T1.4C no contienen llamadas
        // de lanzamiento de programas. Las agujas se ensamblan desde
        // fragmentos para que el fuente de ESTA prueba no las contenga de
        // forma literal (si las contuviera, la propia revisión fallaría).
        let process = "process";
        let command = "Command";
        let new = "new";
        let process_command = [process, command].join("::");
        let command_new = [command, "::", new].join("");
        for (name, source) in [
            ("engines/dependencies.rs", include_str!("dependencies.rs")),
            (
                "system/dependencies.rs",
                include_str!("../system/dependencies.rs"),
            ),
        ] {
            assert!(
                !source.contains(&process_command),
                "{name} contiene un lanzamiento de programas ({process_command})"
            );
            assert!(
                !source.contains(&command_new),
                "{name} contiene un lanzamiento de programas ({command_new})"
            );
        }
    }

    // -----------------------------------------------------------------------
    // Golden file del contrato IPC `engine_installation_dependencies` (T1.4C)
    // -----------------------------------------------------------------------

    /// Hechos del EQUIPO Windows x64 para el golden: candidato de Python base
    /// con o sin evidencia de versión.
    fn facts_equipo_golden(python_version: Option<&str>) -> SystemFacts {
        let mut facts = SystemFacts {
            os: Some(Os::Windows),
            arch: Some(Arch::X64),
            ..crate::engines::system_facts::current()
        };
        facts.python_base = vec![PythonBaseCandidate {
            exe_path: "C:\\ficticio\\Python312\\python.exe".to_string(),
            source: PythonBaseSource::KnownDirectory,
            version: python_version.map(str::to_string),
            version_evidence: python_version
                .map(|_| UiText::new("probe.python.dll").int("minor", 12)),
        }];
        facts.library_search_directories = vec!["C:\\ficticio\\cuda\\bin".to_string()];
        facts
    }

    /// Hechos de instalación con `.venv` en el estado pedido. `venv` =
    /// `Some(minor)` simula una venv de Python 3.{minor}.10 con intérprete;
    /// `None` simula «sin .venv». `weird` añade una línea no comprobable al
    /// `requirements.txt` (en vez del fijado que coincide). T1.5B: `app_managed`
    /// simula la presencia del recibo de la app y `venv_provisioned` el
    /// marcador de preparación válido de la `.venv`.
    fn hechos_instalacion_golden(
        venv: Option<u8>,
        weird: bool,
        app_managed: bool,
        venv_provisioned: bool,
    ) -> InstallationFacts {
        let venv_dir = venv.map(|_| "C:\\ficticio\\instalacion\\.venv".to_string());
        InstallationFacts {
            venv_dir: venv_dir.clone(),
            expected_venv_dir: "C:\\ficticio\\instalacion\\.venv".to_string(),
            expected_venv_python: "C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe"
                .to_string(),
            venv_python: venv
                .map(|_| "C:\\ficticio\\instalacion\\.venv\\Scripts\\python.exe".to_string()),
            pyvenv_version: venv.map(|minor| format!("3.{minor}.10")),
            requirements_file: Some("C:\\ficticio\\instalacion\\requirements.txt".to_string()),
            requirement_lines: if weird {
                vec![RequirementLine {
                    raw: "-r extra.txt".to_string(),
                    normalized_name: None,
                    pinned_version: None,
                    not_verifiable: true,
                }]
            } else {
                vec![RequirementLine {
                    raw: "numpy==2.5.3".to_string(),
                    normalized_name: Some("numpy".to_string()),
                    pinned_version: Some("2.5.3".to_string()),
                    not_verifiable: false,
                }]
            },
            site_packages: Some("C:\\ficticio\\instalacion\\.venv\\Lib\\site-packages".to_string()),
            // Con venv presente y requirements fijado, el dist-info coincide;
            // sin venv o con línea rara no hay coincidencia que afirmar.
            dist_infos: if venv.is_some() && !weird {
                vec![DistInfo {
                    name: "numpy".to_string(),
                    version: "2.5.3".to_string(),
                }]
            } else {
                Vec::new()
            },
            installation_libraries: Vec::new(),
            app_managed,
            venv_provisioned,
            notes: Vec::new(),
        }
    }

    /// Informe de una instalación: evalúa el manifiesto REAL de Basalt contra
    /// los hechos ficticios y arma el informe como lo hace `evaluate_installation`
    /// (misma derivación de versión inferida y de presencia del recibo).
    fn reporte_golden(
        exe_path: &str,
        facts: &SystemFacts,
        machine_libraries: &[LibraryHit],
        installation: InstallationFacts,
    ) -> InstallationDependencyReport {
        let manifest = crate::engines::manifest::load_builtin("basalt")
            .expect("la carga no falla")
            .expect("Basalt tiene manifiesto");
        let checks =
            evaluate_dependencies(&manifest, facts, machine_libraries, Some(&installation));
        let ready = checks
            .iter()
            .all(|check| check.status == DependencyStatus::Satisfied);
        let pending_count = checks.iter().filter(|check| check.status.blocks()).count();
        let version = inferred_version(Path::new(exe_path));
        let app_managed = installation.app_managed;
        InstallationDependencyReport {
            exe_path: exe_path.to_string(),
            engine_id: Some("basalt".to_string()),
            version,
            app_managed,
            ready,
            pending_count,
            checks,
            notes: installation.notes,
        }
    }

    #[test]
    fn engine_installation_dependencies_deja_un_golden_para_el_contrato_ipc() {
        // El JSON REAL que consume `LocalInstallations.tsx`: la MISMA
        // serialización que produce el comando IPC
        // `engine_installation_dependencies` (`InstallationDependenciesCheck`).
        // La regresión TypeScript
        // (`src/lib/__tests__/engineCompatibility.test.ts`) lee este golden
        // para comprobar la aceptación del JSON realmente serializado. La
        // prueba COMPARA contra el golden (regeneración deliberada solo con
        // LAWA_UPDATE_GOLDEN=1).
        //
        // Cuatro informes cubren los CUATRO estados de dependencia en la unión
        // Y el contraste T1.5B (recibo + marcador):
        // - R1 (instalación de la app COMPLETA y CON marcador): `satisfied`.
        // - R2 (de la app, SIN .venv + CUDA ausente): `provisionable` (la app
        //   prepara la venv y los requisitos fijados —fix 2—) y `missing`
        //   (userAction: el usuario debe resolver CUDA).
        // - R3 (instalación DETECTADA —sin recibo—, venv anterior + Python base
        //   sin evidencia + línea rara): criterios CLÁSICOS: `missing` y
        //   `unknown`.
        // - R4 (de la app con .venv SIN marcador): «preparación incompleta»
        //   `provisionable` (la app la borra y la rehace al preparar).
        let hits = cudart_hits();

        // R1: instalación de la app completa y con marcador → todo satisfecho.
        let r1 = reporte_golden(
            "C:\\ficticio\\instalaciones\\engines\\basalt\\0.7.2\\bin\\basalt.exe",
            &facts_equipo_golden(Some("3.12")),
            &hits,
            hechos_instalacion_golden(Some(12), false, true, true),
        );
        assert!(r1.ready, "R1 debe estar lista: {:?}", r1.pending_count);
        assert_eq!(r1.version.as_deref(), Some("0.7.2"));
        assert!(r1.app_managed, "R1 lleva recibo de la app");

        // R2: de la app sin .venv + CUDA ausente (userAction).
        let r2 = reporte_golden(
            "C:\\ficticio\\instalaciones\\engines\\basalt\\0.7.3\\bin\\basalt.exe",
            &facts_equipo_golden(Some("3.12")),
            &[],
            hechos_instalacion_golden(None, false, true, false),
        );
        assert!(!r2.ready);
        // Fix 2: sin .venv, los requisitos fijados son PROVISIONABLES (la app
        // los prepara), no «falta» en rojo.
        assert_eq!(
            by_id(&r2.checks, "python-requirements").status,
            DependencyStatus::Provisionable,
            "fix 2: requisitos sin preparar = provisionable"
        );
        assert_eq!(r2.version.as_deref(), Some("0.7.3"));

        // R3: instalación DETECTADA (sin recibo): venv de Python anterior +
        // Python base sin evidencia + línea rara (criterios clásicos).
        let r3 = reporte_golden(
            "C:\\ficticio\\carpeta-usuario\\bin\\basalt.exe",
            &facts_equipo_golden(None),
            &hits,
            hechos_instalacion_golden(Some(11), true, false, false),
        );
        assert!(!r3.ready);
        assert!(!r3.app_managed, "R3 es una instalación detectada");
        assert_eq!(
            by_id(&r3.checks, "python-venv").status,
            DependencyStatus::Missing,
            "criterios clásicos: venv anterior = falta"
        );

        // R4: de la app con .venv SIN marcador → preparación incompleta.
        let r4 = reporte_golden(
            "C:\\ficticio\\instalaciones\\engines\\basalt\\0.7.4\\bin\\basalt.exe",
            &facts_equipo_golden(Some("3.12")),
            &hits,
            hechos_instalacion_golden(Some(12), false, true, false),
        );
        assert!(!r4.ready);
        let venv_r4 = by_id(&r4.checks, "python-venv");
        assert_eq!(
            venv_r4.status,
            DependencyStatus::Provisionable,
            "marcador ausente = preparación incompleta (provisionable)"
        );
        assert!(
            venv_r4.detail.code == "dependency.detail.venvIncomplete",
            "declara la preparación incompleta: {}",
            venv_r4.detail
        );

        // Los cuatro estados aparecen en la unión de los informes.
        let estados: std::collections::BTreeSet<String> = [&r1, &r2, &r3, &r4]
            .iter()
            .flat_map(|reporte| &reporte.checks)
            .map(|check| format!("{:?}", check.status))
            .collect();
        for esperado in ["Satisfied", "Provisionable", "Missing", "Unknown"] {
            assert!(
                estados.contains(esperado),
                "el golden debe cubrir el estado {esperado}: {estados:?}"
            );
        }

        // Los avisos de búsqueda dependen del EQUIPO (no de cada instalación):
        // viajan en `searchNotes`, una sola vez por lote. Un directorio del
        // PATH que no existe es informativo (no fallo).
        let check = InstallationDependenciesCheck {
            reports: vec![r1, r2, r3, r4],
            search_notes: vec![
                UiText::new("dependency.note.directoryMissing")
                    .text("path", "C:\\ficticio\\no-existe"),
                UiText::new("dependency.note.directoryCapped")
                    .text("path", "C:\\WINDOWS\\system32")
                    .int("limit", 1024),
            ],
        };

        // Golden file consumido por la regresión TypeScript del contrato IPC:
        // comparación con regeneración deliberada (LAWA_UPDATE_GOLDEN=1).
        crate::engines::golden::assert_golden("engine_installation_dependencies", &check);
    }

    // -----------------------------------------------------------------------
    // Identificación por nombre de entrypoint del manifiesto (T1.7A)
    // -----------------------------------------------------------------------

    #[test]
    fn los_lanzadores_declarados_por_manifiesto_aportan_nombres_nuevos() {
        // T1.7A: la convención `<id>.exe` no cubre el lanzador del Terminal
        // de Strata (`bin/strata.cmd`). Strata aporta su nombre declarado;
        // Basalt no aporta nada nuevo (su entrypoint `bin/basalt.exe`
        // coincide con la convención genérica).
        let registry = super::super::registry::EngineRegistry::builtin();
        let names = functional_launcher_names(&registry);
        let strata_names = names
            .iter()
            .find(|(id, _)| id == "strata")
            .map(|(_, names)| names.clone())
            .expect("Strata aporta su lanzador declarado");
        assert_eq!(strata_names, vec!["strata.cmd".to_string()]);
        let basalt_names = names
            .iter()
            .find(|(id, _)| id == "basalt")
            .map(|(_, names)| names.clone())
            .unwrap_or_default();
        assert_eq!(basalt_names, vec!["basalt.exe".to_string()]);
    }

    #[test]
    fn una_ruta_de_strata_se_resuelve_a_su_motor_y_a_su_manifiesto() {
        // Una ruta de instalación de Strata (exe = `bin\strata.cmd` bajo la
        // raíz de instalación): CON los nombres de manifiesto el motor se
        // identifica y el manifiesto se carga; SIN ellos (solo la convención
        // genérica) el nombre no casaría —la identificación depende del
        // conocimiento declarado, no de un caso especial por motor—.
        let dir = TempDir::new("strata-resuelve");
        let exe = dir
            .path()
            .join("engines")
            .join("strata")
            .join("0.2.29")
            .join("bin")
            .join("strata.cmd");
        let exe_path = exe.to_string_lossy().into_owned();
        let registry = super::super::registry::EngineRegistry::builtin();
        let launcher_names = functional_launcher_names(&registry);
        let mut manifests: std::collections::HashMap<String, Option<EngineManifest>> =
            std::collections::HashMap::new();
        let mut engine_notes: std::collections::HashMap<String, UiText> =
            std::collections::HashMap::new();
        let resolution = resolve_path(
            &exe_path,
            &launcher_names,
            &mut manifests,
            &mut engine_notes,
        );
        assert_eq!(resolution.engine_id.as_deref(), Some("strata"));
        assert!(
            resolution.manifest.is_some(),
            "el manifiesto de Strata se carga"
        );
        // Sin nombres de manifiesto: la convención genérica no cubre `.cmd`.
        let mut manifests_vacio: std::collections::HashMap<String, Option<EngineManifest>> =
            std::collections::HashMap::new();
        let mut notes_vacio: std::collections::HashMap<String, UiText> =
            std::collections::HashMap::new();
        let resolution_vacio = resolve_path(&exe_path, &[], &mut manifests_vacio, &mut notes_vacio);
        assert_eq!(resolution_vacio.engine_id, None);
    }
}

// ---------------------------------------------------------------------------
// E/S: requirements.txt, búsqueda de bibliotecas, hechos de instalación
// ---------------------------------------------------------------------------

/// Analiza el texto de `requirements.txt` (T1.4C). Reconoce las líneas
/// `nombre==versión` (nombre normalizado según PEP 503); cualquier otra cosa
/// (URLs, `-r`, opciones, otros especificadores, marcadores de entorno) es
/// «no comprobable» y NUNCA «cumplido». Las líneas vacías y los comentarios
/// de línea completa se ignoran (no son requisitos). Los comentarios en línea
/// NO se desprenden (una línea con comentario queda «no comprobable»:
/// acotamiento declarado, sin interpretar más de lo verificable).
pub fn parse_requirements_text(text: &str) -> Vec<RequirementLine> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        match parse_requirement_line(trimmed) {
            Some((name, pinned)) => lines.push(RequirementLine {
                raw: trimmed.to_string(),
                normalized_name: Some(normalize_package_name(name)),
                pinned_version: Some(pinned.to_string()),
                not_verifiable: false,
            }),
            None => lines.push(RequirementLine {
                raw: trimmed.to_string(),
                normalized_name: None,
                pinned_version: None,
                not_verifiable: true,
            }),
        }
    }
    lines
}

/// Reconoce `NOMBRE==VERSIÓN` (la única forma contrastable contra los
/// dist-info). Cualquier otra cosa: `None` (no comprobable).
fn parse_requirement_line(line: &str) -> Option<(&str, &str)> {
    // Opciones, referencias a otros archivos, URLs, extras y marcadores de
    // entorno: no comprobables.
    if line.starts_with('-') || line.contains("://") || line.contains(';') || line.contains('[') {
        return None;
    }
    let (name, rest) = line.split_once("==")?;
    let name = name.trim();
    let version = rest.trim();
    if name.is_empty() || version.is_empty() {
        return None;
    }
    // Otros especificadores o varias versiones en la misma línea: no
    // comprobables (el comparador del catálogo no los interpreta).
    if version
        .chars()
        .any(|c| matches!(c, '>' | '<' | '!' | '~' | '=' | ',' | ' '))
    {
        return None;
    }
    // Nombre de paquete plausible (PEP 508 simplificado): alfanumérico con
    // `-`, `_` o `.`, empezando y acabando en alfanumérico.
    let plausible_name = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
    if !plausible_name
        || !name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        || !name
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some((name, version))
}

/// Versión leída de `pyvenv.cfg` (clave `version`); `None` si no está.
/// `pub(crate)`: la reutiliza la preparación del entorno Python (T1.5B) con
/// el MISMO parseo que la comprobación de dependencias (sin duplicar lógica).
pub(crate) fn pyvenv_version(text: &str) -> Option<String> {
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if key.trim().eq_ignore_ascii_case("version") {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

/// Lee un archivo de texto acotado (≤ [`MAX_TEXT_FILE_BYTES`]) con el ámbito
/// endurecido de T1.2 antes de tocarlo. `NotFound` NO es un aviso (la
/// ausencia es un hecho que declara quien llama); cualquier otro fallo sí.
fn read_text_file(path: &Path, notes: &mut Vec<UiText>) -> Option<String> {
    let text = path.to_string_lossy().into_owned();
    if let Some(block) = crate::engines::scope::scope_block(path, false) {
        notes.push(
            UiText::new("dependency.note.skipped")
                .text("path", text.to_string())
                .ui("reason", block.ui_reason()),
        );
        return None;
    }
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            notes.push(
                UiText::new("dependency.note.notChecked")
                    .text("path", text.to_string())
                    .text("error", error.to_string()),
            );
            return None;
        }
    };
    if !metadata.is_file() {
        notes.push(UiText::new("dependency.note.notAFile").text("path", text.to_string()));
        return None;
    }
    if metadata.len() > MAX_TEXT_FILE_BYTES {
        notes.push(
            UiText::new("dependency.note.tooLarge")
                .text("path", text.to_string())
                .int("limit", MAX_TEXT_FILE_BYTES),
        );
        return None;
    }
    match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(error) => {
            notes.push(
                UiText::new("dependency.note.notRead")
                    .text("path", text.to_string())
                    .text("error", error.to_string()),
            );
            None
        }
    }
}

/// ¿Casa el nombre? En Windows, sin distinguir mayúsculas.
fn library_matches(pattern: &str, name: &str) -> bool {
    glob_matches(pattern, name)
        || (cfg!(windows) && glob_matches(&pattern.to_lowercase(), &name.to_lowercase()))
}

/// Busca bibliotecas compartidas por patrón glob acotado (T1.4A) en los
/// directorios dados (E/S acotada con el ámbito endurecido de T1.2: los
/// directorios omitidos se DECLARAN). Determinismo: las entradas se ordenan
/// por nombre.
pub fn find_shared_libraries(
    patterns: &[String],
    directories: &[String],
    notes: &mut Vec<UiText>,
) -> Vec<LibraryHit> {
    let mut hits = Vec::new();
    for directory in directories {
        let path = PathBuf::from(directory);
        if let Some(block) = crate::engines::scope::scope_block(&path, true) {
            notes.push(
                UiText::new("dependency.note.directorySkipped")
                    .text("path", directory.to_string())
                    .ui("reason", block.ui_reason()),
            );
            continue;
        }
        let entries = match std::fs::read_dir(&path) {
            Ok(entries) => entries,
            // Un directorio del PATH que no existe es HABITUAL (el PATH
            // acumula entradas obsoletas) y NO es un problema: aviso
            // informativo, no fallo (no se llama «no se pudo leer»).
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                notes.push(
                    UiText::new("dependency.note.directoryMissing")
                        .text("path", directory.to_string()),
                );
                continue;
            }
            Err(error) => {
                notes.push(
                    UiText::new("dependency.note.directoryNotRead")
                        .text("path", directory.to_string())
                        .text("error", error.to_string()),
                );
                continue;
            }
        };
        // El límite cuenta solo lo que casa: System32 pasa de 4000 archivos y,
        // recortada por orden alfabético, daba por ausente lo que sí tiene.
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| patterns.iter().any(|p| library_matches(p, name)))
            .collect();
        names.sort();
        if names.len() > MAX_DIR_ENTRIES {
            notes.push(
                UiText::new("dependency.note.directoryCapped")
                    .text("path", directory.to_string())
                    .int("limit", MAX_DIR_ENTRIES),
            );
            names.truncate(MAX_DIR_ENTRIES);
        }
        for name in &names {
            for pattern in patterns {
                if !library_matches(pattern, name) {
                    continue;
                }
                // Un archivo que sea punto de reanálisis se omite y se
                // declara (ámbito endurecido de T1.2).
                let candidate = path.join(name);
                if std::fs::symlink_metadata(&candidate)
                    .is_ok_and(|metadata| crate::engines::scope::is_reparse_point(&metadata))
                {
                    notes.push(
                        UiText::new("dependency.note.reparsePoint")
                            .text("path", candidate.to_string_lossy().to_string()),
                    );
                    continue;
                }
                hits.push(LibraryHit {
                    pattern: pattern.clone(),
                    file_name: name.clone(),
                    directory: directory.clone(),
                });
            }
        }
    }
    hits
}

/// De lo encontrado en el equipo, lo que le sirve a un motor (T16): con unas bibliotecas de Visual C++
/// demasiado viejas llama.cpp no arranca. `own`: lo instala ForJalAI, y valen las que él trae.
#[cfg(windows)]
pub(crate) fn usable_libraries(
    patterns: &[String],
    own: bool,
    mut hits: Vec<LibraryHit>,
    notes: &mut Vec<UiText>,
) -> Vec<LibraryHit> {
    let [oldest_major, oldest_minor, ..] = super::vc_runtime::OLDEST;
    for (file, [major, minor, ..]) in super::vc_runtime::review(patterns, own, &mut hits) {
        notes.push(
            UiText::new("dependency.note.tooOld")
                .text("path", file.to_string_lossy().to_string())
                .text("version", format!("{major}.{minor}"))
                .text("minimum", format!("{oldest_major}.{oldest_minor}")),
        );
    }
    hits
}

/// Recolecta los hechos de archivo de UNA instalación existente (T1.4C): la
/// venv (derivación COMPARTIDA con la autodetección de los perfiles:
/// [`config::venv_dirs`]), su `pyvenv.cfg`, su intérprete, el
/// `site-packages` con sus dist-info, el `requirements.txt` de la raíz y las
/// bibliotecas dentro de la instalación (`bin\` del motor y `nvidia` del
/// `site-packages`). Todo con el ámbito endurecido de T1.2 y límites
/// acotados; NADA se ejecuta.
pub fn collect_installation_facts(
    exe_path: &Path,
    patterns: &[String],
    notes: &mut Vec<UiText>,
) -> InstallationFacts {
    let mut facts = InstallationFacts::default();
    // 1. Venv: candidatos compartidos (diseño documentado primero).
    let candidates = config::venv_dirs(exe_path);
    let python_rel = config::venv_python_rel();
    if let Some(expected) = candidates.first() {
        facts.expected_venv_dir = expected.to_string_lossy().into_owned();
        facts.expected_venv_python = expected.join(&python_rel).to_string_lossy().into_owned();
    }
    facts.venv_dir = candidates
        .iter()
        .find(|candidate| candidate.is_dir())
        .map(|candidate| candidate.to_string_lossy().into_owned());
    // 2. Hechos de la venv que existe.
    if let Some(venv) = &facts.venv_dir {
        let venv_path = PathBuf::from(venv);
        let python = venv_path.join(&python_rel);
        if std::fs::metadata(&python).is_ok_and(|metadata| metadata.is_file()) {
            facts.venv_python = Some(python.to_string_lossy().into_owned());
        }
        match read_text_file(&venv_path.join("pyvenv.cfg"), notes) {
            Some(text) => facts.pyvenv_version = pyvenv_version(&text),
            None => notes
                .push(UiText::new("dependency.note.pyvenvNotRead").text("venv", venv.to_string())),
        }
        facts.site_packages =
            find_site_packages(&venv_path, facts.pyvenv_version.as_deref(), notes);
        if facts.site_packages.is_none() {
            notes.push(
                UiText::new("dependency.note.sitePackagesMissing").text("venv", venv.to_string()),
            );
        }
        if let Some(site_packages) = &facts.site_packages {
            facts.dist_infos = list_dist_infos(Path::new(site_packages), notes);
        }
        // 2b. Marcador de preparación de la venv (T1.5B): en instalaciones de
        //     la app, una `.venv` SIN marcador válido es INCOMPLETA (la
        //     comprobación la declara y «Preparar» la rehace).
        facts.venv_provisioned = super::prepare::venv_provisioned(Path::new(venv));
    }
    // 2c. ¿Hecha por la app? (T1.5B): la raíz de la instalación (el padre del
    //     `.venv` documentado) lleva su recibo. La PRESENCIA del archivo es el
    //     hecho que declara la comprobación (quien actúa sobre la instalación
    //     valida su contenido estructuralmente antes de tocarla).
    if let Some(root) = candidates.first().and_then(|expected| expected.parent()) {
        facts.app_managed = receipt_present(root);
    }
    // 3. requirements.txt en la raíz de la instalación (el `.venv` esperado
    //    vive en la raíz: su padre es la raíz).
    if let Some(root) = candidates.first().and_then(|expected| expected.parent()) {
        let requirements = root.join("requirements.txt");
        if let Some(text) = read_text_file(&requirements, notes) {
            facts.requirements_file = Some(requirements.to_string_lossy().into_owned());
            facts.requirement_lines = parse_requirements_text(&text);
        }
    }
    // 4. Bibliotecas DENTRO de la instalación: `bin\` del motor y el
    //    `nvidia` del site-packages (Windows: `nvidia\*\bin`; Unix:
    //    `nvidia\*\lib`).
    if !patterns.is_empty() {
        let mut install_directories: Vec<String> = Vec::new();
        if let Some(bin) = exe_path.parent() {
            install_directories.push(bin.to_string_lossy().into_owned());
        }
        if let Some(site_packages) = &facts.site_packages {
            let nvidia = Path::new(site_packages).join("nvidia");
            if nvidia.is_dir() {
                let mut subdirectories: Vec<PathBuf> = std::fs::read_dir(&nvidia)
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.ok())
                    .filter(|entry| entry.path().is_dir())
                    .map(|entry| entry.path())
                    .collect();
                subdirectories.sort();
                for subdirectory in subdirectories {
                    #[cfg(windows)]
                    install_directories
                        .push(subdirectory.join("bin").to_string_lossy().into_owned());
                    #[cfg(unix)]
                    install_directories
                        .push(subdirectory.join("lib").to_string_lossy().into_owned());
                }
            }
        }
        facts.installation_libraries = find_shared_libraries(patterns, &install_directories, notes);
    }
    facts
}

/// ¿Existe el recibo de la app en la raíz de la instalación (T1.5B)? La
/// PRESENCIA del archivo es el hecho que declara la comprobación de
/// dependencias (el contenido lo valida estructuralmente quien va a actuar
/// sobre la instalación: preparar, desinstalar).
fn receipt_present(root: &Path) -> bool {
    std::fs::metadata(root.join(super::install::RECEIPT_FILE_NAME))
        .is_ok_and(|metadata| metadata.is_file())
}

/// Versión INFERIDA de una instalación (T1.5B): el componente final de su
/// directorio de instalación (`…\basalt\0.7.2\bin\basalt.exe` → «0.7.2»). El
/// ejecutable documentado vive en `bin/` dentro de la instalación: la raíz es
/// el abuelo de la ruta del exe. Sin niveles suficientes no se afirma nada
/// (`None`): la versión inferida de un nombre de carpeta es SIEMPRE
/// candidata, nunca un hecho verificado.
fn inferred_version(exe_path: &Path) -> Option<String> {
    exe_path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
}

/// `site-packages` de una venv: Windows `Lib\site-packages`; Unix
/// `lib/pythonX.Y/site-packages` (la versión se deriva del `pyvenv.cfg` si
/// está; si no, se explora `lib` de forma acotada).
fn find_site_packages(
    venv: &Path,
    pyvenv_version: Option<&str>,
    notes: &mut Vec<UiText>,
) -> Option<String> {
    #[cfg(windows)]
    {
        let candidate = venv.join("Lib").join("site-packages");
        if candidate.is_dir() {
            return Some(candidate.to_string_lossy().into_owned());
        }
        let _ = (pyvenv_version, notes);
        None
    }
    #[cfg(unix)]
    {
        let lib = venv.join("lib");
        if let Some(version) = pyvenv_version {
            if let Some((major, minor)) = version.split_once('.') {
                let candidate = lib
                    .join(format!("python{major}.{minor}"))
                    .join("site-packages");
                if candidate.is_dir() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
        // Sin versión legible: exploración acotada de `lib` (los nombres
        // `python*` son pocos y acotados).
        if let Ok(entries) = std::fs::read_dir(&lib) {
            for entry in entries.filter_map(|entry| entry.ok()) {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("python") && entry.path().is_dir() {
                    let candidate = entry.path().join("site-packages");
                    if candidate.is_dir() {
                        return Some(candidate.to_string_lossy().into_owned());
                    }
                }
            }
        }
        let _ = notes;
        None
    }
}

/// Lista los `<nombre>-<versión>.dist-info` presentes en el
/// `site-packages` (T1.4C): nombres normalizados según PEP 503 y versiones
/// tal cual las declara el directorio. La separación nombre/versiones toma
/// el ÚLTIMO separador `-` cuya parte siguiente empieza por dígito (la
/// convención de los dist-info; un nombre con `-` normalizado no confunde
/// porque las versiones empiezan por dígito).
fn list_dist_infos(site_packages: &Path, notes: &mut Vec<UiText>) -> Vec<DistInfo> {
    if let Some(block) = crate::engines::scope::scope_block(site_packages, true) {
        notes.push(
            UiText::new("dependency.note.sitePackagesSkipped")
                .text("path", site_packages.to_string_lossy().to_string())
                .ui("reason", block.ui_reason()),
        );
        return Vec::new();
    }
    let entries = match std::fs::read_dir(site_packages) {
        Ok(entries) => entries,
        Err(error) => {
            notes.push(
                UiText::new("dependency.note.sitePackagesNotRead")
                    .text("path", site_packages.to_string_lossy().to_string())
                    .text("error", error.to_string()),
            );
            return Vec::new();
        }
    };
    let mut dist_infos = Vec::new();
    let mut visited = 0usize;
    for entry in entries.filter_map(|entry| entry.ok()) {
        visited += 1;
        if visited > MAX_DIR_ENTRIES {
            notes.push(
                UiText::new("dependency.note.sitePackagesCapped")
                    .text("path", site_packages.to_string_lossy().to_string())
                    .int("limit", MAX_DIR_ENTRIES),
            );
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".dist-info") else {
            continue;
        };
        if !entry.path().is_dir() {
            continue;
        }
        if let Some((package, version)) = split_dist_info(stem) {
            dist_infos.push(DistInfo {
                name: normalize_package_name(package),
                version: version.to_string(),
            });
        }
    }
    dist_infos.sort_by(|a, b| a.name.cmp(&b.name));
    dist_infos
}

/// Separa `<nombre>-<versión>` de un dist-info: el separador es el último `-`
/// cuya parte siguiente empieza por dígito ASCII (las versiones empiezan por
/// dígito; los nombres normalizados pueden contener `-`).
fn split_dist_info(stem: &str) -> Option<(&str, &str)> {
    let bytes = stem.as_bytes();
    let mut index = bytes.len();
    while index > 0 {
        index -= 1;
        if bytes[index] != b'-' {
            continue;
        }
        let version = &stem[index + 1..];
        if version.starts_with(|c: char| c.is_ascii_digit()) {
            let name = &stem[..index];
            if !name.is_empty() {
                return Some((name, version));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Comando IPC
// ---------------------------------------------------------------------------

/// Comando IPC: comprobación de dependencias de instalaciones EXISTENTES
/// (T1.4C). Solo lectura de archivos y del entorno: NO se ejecuta ningún
/// programa (la regla la fija una prueba estática de este módulo).
///
/// Una entrada por ruta solicitada (en el orden pedido): los problemas
/// acotados (ámbito, nombre no reconocido, manifiesto ausente/inválido,
/// lecturas fallidas) se DECLARAN en los avisos y nunca descartan el resto.
/// La búsqueda de bibliotecas en el EQUIPO corre UNA sola vez por lote (sus
/// avisos dependen del PATH del equipo, no de cada instalación) y sus avisos
/// viajan en [`InstallationDependenciesCheck::search_notes`], separados de
/// los avisos propios de cada instalación. La comprobación completa corre en
/// el bloqueador de tareas (lecturas de disco): el hilo del runtime de Tauri
/// nunca se bloquea.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_installation_dependencies(
    app: tauri::AppHandle,
    facts_cache: State<'_, crate::system::cache::SystemFactsCache>,
    exe_paths: Vec<String>,
) -> Result<InstallationDependenciesCheck, UiText> {
    if exe_paths.len() > MAX_INSTALLATION_CHECKS {
        return Err(UiText::new("dependency.error.tooMany").int("limit", MAX_INSTALLATION_CHECKS));
    }
    // Hechos del equipo con la misma política de bajo demanda que
    // `engine_compatibility` (vale lo leído hace un momento).
    let facts = crate::system::ipc::resolve_system_facts(&app, &facts_cache, false)
        .await?
        .facts;
    // Las lecturas de disco corren fuera del hilo del runtime.
    tauri::async_runtime::spawn_blocking(move || check_batch(&facts, exe_paths))
        .await
        .map_err(|error| UiText::new("dependency.error.failed").text("error", error.to_string()))
}

/// Resolvedora de UNA ruta solicitada: qué se necesita para evaluarla
/// (motor + manifiesto + patrones) o por qué no puede evaluarse (avisos
/// PROPIOS de esa ruta: ámbito, nombre no reconocido, manifiesto
/// ausente/inválido). Sin E/S de contenido: solo el nombre del ejecutable y
/// el manifiesto cacheado.
struct PathResolution {
    exe_path: String,
    /// Avisos propios de esta ruta (van a SU informe, nunca a los de búsqueda).
    notes: Vec<UiText>,
    engine_id: Option<String>,
    manifest: Option<EngineManifest>,
    /// Patrones glob de bibliotecas declarados por SU manifiesto
    /// (deduplicados, en orden declarativo).
    patterns: Vec<String>,
}

/// Sistema operativo de la plataforma actual en el catálogo de manifiestos
/// (`None` = plataforma sin catálogo: no se aporta ningún nombre).
fn current_manifest_os() -> Option<super::manifest::Os> {
    match std::env::consts::OS {
        "windows" => Some(super::manifest::Os::Windows),
        "linux" => Some(super::manifest::Os::Linux),
        "macos" => Some(super::manifest::Os::MacOS),
        _ => None,
    }
}

/// Nombres de lanzador declarados por los manifiestos de los motores
/// funcionales (T1.7A): la convención `<id>.exe` no cubre lanzadores con otra
/// extensión (Strata: `bin/strata.cmd` — el Terminal de Windows se lanza con
/// un lote). Solo paquetes de la plataforma actual (un entrypoint de otra
/// plataforma no es un candidato local). Se calcula UNA vez por lote (cada
/// manifiesto se carga una vez por motor). Fail-closed: un motor sin
/// manifiesto válido no aporta nombres (los errores de manifiesto se
/// declaran en el arranque —`validate_builtins`— y en el flujo de
/// compatibilidad, no aquí).
///
/// `pub(crate)`: lo reutiliza el descubrimiento (targets del escaneo).
pub(crate) fn functional_launcher_names(
    registry: &super::registry::EngineRegistry,
) -> Vec<(String, Vec<String>)> {
    let Some(current_os) = current_manifest_os() else {
        return Vec::new();
    };
    registry
        .functional()
        .filter_map(|definition| {
            let manifest = super::manifest::load_builtin(definition.id.as_str())
                .ok()
                .flatten()?;
            let mut names: Vec<String> = Vec::new();
            for package in &manifest.packages {
                if package.os != current_os {
                    continue;
                }
                if let Some(name) = Path::new(&package.entrypoint)
                    .file_name()
                    .and_then(|name| name.to_str())
                {
                    if !names
                        .iter()
                        .any(|existing: &String| existing.eq_ignore_ascii_case(name))
                    {
                        names.push(name.to_string());
                    }
                }
            }
            (!names.is_empty()).then(|| (definition.id.as_str().to_string(), names))
        })
        .collect()
}

/// Resuelve una ruta solicitada (paso 1 del lote). Cada fallo acotado se
/// DECLARA en los avisos de la propia ruta. `launcher_names`: nombres de
/// lanzador declarados por manifiestos (T1.7A, precalculados por el lote).
fn resolve_path(
    exe_path: &str,
    launcher_names: &[(String, Vec<String>)],
    manifests: &mut std::collections::HashMap<String, Option<EngineManifest>>,
    engine_notes: &mut std::collections::HashMap<String, UiText>,
) -> PathResolution {
    let mut notes: Vec<UiText> = Vec::new();
    if exe_path.trim().is_empty() {
        notes.push(UiText::new("dependency.note.emptyPath"));
        return PathResolution {
            exe_path: exe_path.to_string(),
            notes,
            engine_id: None,
            manifest: None,
            patterns: Vec::new(),
        };
    }
    let path = PathBuf::from(exe_path);
    // Ámbito endurecido de T1.2 antes de cualquier lectura.
    if let Some(block) = crate::engines::scope::scope_block(&path, false) {
        notes.push(
            UiText::new("dependency.note.outsideScope")
                .text("path", exe_path.to_string())
                .ui("reason", block.ui_reason()),
        );
        return PathResolution {
            exe_path: exe_path.to_string(),
            notes,
            engine_id: None,
            manifest: None,
            patterns: Vec::new(),
        };
    }
    // Motor derivado del nombre del ejecutable (solo funcionales del
    // registro: los planificados no se anuncian). T1.7A: además de la
    // convención `<id>.exe`/`<id>`, los nombres de lanzador declarados por
    // los manifiestos (Strata: `strata.cmd`).
    let registry = super::registry::EngineRegistry::builtin();
    let exe_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let engine_id = registry
        .functional()
        .find(|definition| {
            let with_exe = format!("{}.exe", definition.id.as_str());
            exe_name.eq_ignore_ascii_case(&with_exe)
                || exe_name.eq_ignore_ascii_case(definition.id.as_str())
                || launcher_names.iter().any(|(id, names)| {
                    id == definition.id.as_str()
                        && names.iter().any(|name| exe_name.eq_ignore_ascii_case(name))
                })
        })
        .map(|definition| definition.id.to_string());
    let Some(engine_id) = engine_id else {
        notes.push(
            UiText::new("dependency.note.unknownExecutable").text("name", exe_name.to_string()),
        );
        return PathResolution {
            exe_path: exe_path.to_string(),
            notes,
            engine_id: None,
            manifest: None,
            patterns: Vec::new(),
        };
    };
    // Manifiesto del motor (cacheado por motor entre rutas del mismo lote;
    // el motivo de no tenerlo se declara una vez por motor y se re-emite en
    // cada informe de ese motor).
    let manifest = match manifests.entry(engine_id.clone()) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
        std::collections::hash_map::Entry::Vacant(entry) => {
            let manifest = match super::manifest::load_builtin(&engine_id) {
                Ok(Some(manifest)) => Some(manifest),
                Ok(None) => {
                    engine_notes.insert(
                        engine_id.clone(),
                        UiText::new("dependency.note.noManifest")
                            .text("engine", engine_id.to_string()),
                    );
                    None
                }
                Err(error) => {
                    engine_notes.insert(
                        engine_id.clone(),
                        UiText::new("dependency.note.invalidManifest")
                            .text("engine", engine_id.to_string())
                            .text("error", error.to_string()),
                    );
                    None
                }
            };
            entry.insert(manifest.clone());
            manifest
        }
    };
    if manifest.is_none() {
        if let Some(note) = engine_notes.get(&engine_id) {
            notes.push(note.clone());
        }
    }
    let patterns = manifest
        .as_ref()
        .map(shared_library_patterns)
        .unwrap_or_default();
    PathResolution {
        exe_path: exe_path.to_string(),
        notes,
        engine_id: Some(engine_id),
        manifest,
        patterns,
    }
}

/// Patrones glob de las comprobaciones `sharedLibrary` del manifiesto
/// (deduplicados, en orden declarativo): lo que se busca en las rutas de
/// bibliotecas.
fn shared_library_patterns(manifest: &EngineManifest) -> Vec<String> {
    let mut patterns: Vec<String> = Vec::new();
    for requirement in &manifest.requirements {
        if requirement.kind != super::manifest::RequirementKind::RuntimeDependency {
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

/// Comprueba el lote COMPLETO (síncrono: corre en el bloqueador de tareas).
/// Tres pasos: (1) resolver cada ruta (motor + manifiesto, sin E/S de
/// contenido); (2) buscar las bibliotecas en el equipo UNA sola vez con la
/// UNIÓN de los patrones del lote (sus avisos dependen del equipo, no de cada
/// instalación); (3) evaluar cada instalación con los hits filtrados por sus
/// patrones (el filtrado conserva el orden determinista de la búsqueda).
///
/// `pub(crate)`: lo reutiliza la preparación del entorno Python (T1.5B) para
/// la VERIFICACIÓN FINAL con una sola ruta (la instalación preparada): el
/// MISMO chequeo T1.4C que ve la interfaz, sin duplicar lógica.
pub(crate) fn check_batch(
    facts: &SystemFacts,
    exe_paths: Vec<String>,
) -> InstallationDependenciesCheck {
    let mut manifests: std::collections::HashMap<String, Option<EngineManifest>> =
        std::collections::HashMap::new();
    let mut engine_notes: std::collections::HashMap<String, UiText> =
        std::collections::HashMap::new();
    // Nombres de lanzador declarados por manifiestos (T1.7A): UNA vez por
    // lote (cada manifiesto se carga una vez por motor).
    let launcher_names = functional_launcher_names(&super::registry::EngineRegistry::builtin());
    // Paso 1: resolución de todas las rutas del lote.
    let resolutions: Vec<PathResolution> = exe_paths
        .iter()
        .map(|exe_path| resolve_path(exe_path, &launcher_names, &mut manifests, &mut engine_notes))
        .collect();
    // Paso 2: búsqueda de bibliotecas del equipo UNA sola vez (unión de
    // patrones). Determinismo: un hit casa por (nombre, patrón), así que
    // filtrar por los patrones de un motor produce exactamente lo que una
    // búsqueda con solo esos patrones habría producido.
    let mut union_patterns: Vec<String> = Vec::new();
    for resolution in &resolutions {
        for pattern in &resolution.patterns {
            if !union_patterns.contains(pattern) {
                union_patterns.push(pattern.clone());
            }
        }
    }
    let mut search_notes: Vec<UiText> = Vec::new();
    let machine_libraries = find_shared_libraries(
        &union_patterns,
        &facts.library_search_directories,
        &mut search_notes,
    );
    // Paso 3: evaluación de cada instalación con sus hits filtrados.
    let reports = resolutions
        .into_iter()
        .map(|resolution| {
            let machine_hits: Vec<LibraryHit> = machine_libraries
                .iter()
                .filter(|hit| resolution.patterns.contains(&hit.pattern))
                .cloned()
                .collect();
            evaluate_installation(resolution, facts, &machine_hits)
        })
        .collect();
    InstallationDependenciesCheck {
        reports,
        search_notes,
    }
}

/// Evalúa UNA instalación existente ya resuelta (paso 3 del lote). Los
/// avisos PROPIOS de la instalación (lecturas de su carpeta, límites) van a
/// SU informe; los de la búsqueda del equipo ya vienen separados.
fn evaluate_installation(
    resolution: PathResolution,
    facts: &SystemFacts,
    machine_libraries: &[LibraryHit],
) -> InstallationDependencyReport {
    let PathResolution {
        exe_path,
        mut notes,
        engine_id,
        manifest,
        patterns,
    } = resolution;
    // Datos de la instalación derivados de su ruta (T1.5B, fix 3): la versión
    // inferida del directorio y la presencia del recibo. Se derivan TAMBIÉN
    // en los informes sin evaluaciones (la fila se identifica igual).
    let exe = PathBuf::from(&exe_path);
    let version = inferred_version(&exe);
    let app_managed = exe
        .parent()
        .and_then(Path::parent)
        .is_some_and(receipt_present);
    // Sin motor o sin manifiesto no hay comprobaciones que dar: el informe
    // declara el motivo (los avisos ya lo contienen) y no evalúa nada.
    let Some(engine_id) = engine_id else {
        return InstallationDependencyReport {
            exe_path,
            engine_id: None,
            version,
            app_managed,
            ready: false,
            pending_count: 0,
            checks: Vec::new(),
            notes,
        };
    };
    let Some(manifest) = manifest else {
        return InstallationDependencyReport {
            exe_path,
            engine_id: None,
            version,
            app_managed,
            ready: false,
            pending_count: 0,
            checks: Vec::new(),
            notes,
        };
    };
    // Hechos de la INSTALACIÓN (su carpeta) + evaluación con las
    // bibliotecas del equipo (ya buscadas) y las de la instalación.
    let installation = collect_installation_facts(&exe, &patterns, &mut notes);
    // Las que trae ForJalAI, solo para los que instaló él: en la carpeta de otro no pone nada (T16).
    #[cfg(windows)]
    let machine_libraries = &usable_libraries(
        &patterns,
        exe.parent().is_some_and(receipt_present),
        machine_libraries.to_vec(),
        &mut notes,
    );
    // La comprobación evalúa la presencia del recibo desde la raíz derivada
    // de la venv documentada (misma raíz para el informe).
    let app_managed = installation.app_managed;
    let checks = evaluate_dependencies(&manifest, facts, machine_libraries, Some(&installation));
    let ready = checks
        .iter()
        .all(|check| check.status == DependencyStatus::Satisfied);
    let pending_count = checks.iter().filter(|check| check.status.blocks()).count();
    notes.extend(installation.notes);
    InstallationDependencyReport {
        exe_path,
        engine_id: Some(engine_id),
        version,
        app_managed,
        ready,
        pending_count,
        checks,
        notes,
    }
}
