//! Núcleo del gestor modular de motores (T1.1): registro de motores y modelo
//! de dominio.
//!
//! # Qué contiene
//!
//! - [`EngineDefinition`]: identidad estable de una familia de motores
//!   (plataformas verificadas, formatos de modelo compatibles verificados,
//!   capacidades conocidas, estado de integración y evidencia por versión).
//! - [`EngineInstallation`]: instalación concreta de un motor (versión,
//!   ubicación, plataforma, verificación de solo lectura, procedencia del
//!   descubrimiento y base de la versión). Un motor puede tener varias
//!   instalaciones. T1.2 ([`super::discovery`]) consume este contrato para el
//!   descubrimiento de instalaciones existentes.
//! - [`ModelArtifact`]: artefacto local de un modelo (ruta y formato). No
//!   depende de ninguna instalación concreta.
//! - [`EngineRegistry`]: registro tipado y extensible. [`EngineRegistry::builtin`]
//!   registra **Basalt, Strata y llama.cpp como motores funcionales**.
//! - El comando IPC [`engines_list`]: lectura del registro para la interfaz.
//!
//! # Modelo de dominio: qué se reutiliza y qué se declara
//!
//! El contrato genérico **`InferenceProfile`** (configuración que relaciona un
//! motor, una instalación, un modelo y sus parámetros de ejecución) está
//! representado hoy por [`super::config::EngineProfile`] + [`super::store::StoredProfile`]:
//! todo perfil guardado apunta a un ejecutable, un modelo y parámetros, y
//! pertenece al único motor funcional (Basalt). Se conserva íntegramente su
//! esquema persistido: **no hay migraciones de perfiles en T1.1**. Un
//! discriminador de motor en el esquema de perfiles solo tiene sentido cuando
//! exista un segundo motor funcional; ese día se migrará con procedimiento
//! propio, nunca antes (evitar entidades duplicadas).
//!
//! # Principio de capacidades: tri-estado con evidencia
//!
//! Cada capacidad es [`CapabilitySupport`]: `Supported` exige evidencia
//! verificada; `NotSupported` exige evidencia POSITIVA de rechazo o ausencia
//! declarada por el motor; todo lo demás es `Unknown`. Nunca se inventa una
//! capacidad. Consecuencias en este registro:
//!
//! - Basalt declara `NotSupported` solo en la confirmación remota de
//!   cancelaciones (limitación declarada del motor desde T0.I6-C).
//! - Un formato o plataforma sin evidencia en ninguna dirección es `Unknown`,
//!   jamás `NotSupported`.
//! - Los motores `Planned` declaran TODO como `Unknown`: no hay evidencia.
//!
//! Existir en el registro NO convierte un motor en instalado ni disponible:
//! la instalación es [`EngineInstallation`] (entidad aparte) y la disponibilidad
//! la verifica el servicio real (adaptador), nunca el registro.
#![cfg_attr(not(test), allow(dead_code))] // Contrato del gestor modular: varias entidades del modelo de dominio son
// contrato deliberado para fases futuras y solo las consumen las pruebas:
// `ModelArtifact` y la extensión del registro (`register`/`get`, métodos de
// formato/plataforma) esperan a Model Studio (Fase 2.2) y a futuros adaptadores
// de motor; `VersionBasis::Known` queda reservado a verificación real (imposible
// sin ejecutar el motor). T1.2 ([`super::discovery`]) ya consume las entidades
// de instalación. El allow se limita a la compilación sin pruebas para no
// ocultar código muerto futuro: se retirará por partes cuando cada entidad
// tenga su consumidor de producción real.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::adapter::{BasaltAdapter, EngineAdapter, LlamaAdapter, StrataAdapter};
use super::basalt;
use super::strata;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Política de identificadores estables: la misma del almacén de perfiles
/// (ASCII 1..=64, sin separadores de ruta ni nombres reservados de Windows).
/// Se reutiliza para no duplicar políticas de identificadores.
fn is_stable_id(id: &str) -> bool {
    super::store::is_valid_id(id)
}

/// Error del registro de motores, con código estable para la interfaz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    /// El identificador no cumple la política de identificadores estables.
    InvalidId(String),
    /// El registro ya contiene un motor con ese identificador.
    DuplicateId(String),
    /// El registro no conoce ese motor.
    UnknownEngine(String),
    /// El motor existe en el registro pero no tiene implementación
    /// disponible (p. ej. una integración planificada).
    EngineNotImplemented(String),
    /// Se registró un motor [`EngineIntegration::Functional`] sin
    /// adaptador: la definición declara comportamiento real verificado, pero
    /// no hay implementación que la respalde.
    MissingAdapter(String),
    /// Se registró una integración [`EngineIntegration::Planned`] con
    /// adaptador: las integraciones futuras no tienen implementación
    /// disponible que adjuntar.
    UnexpectedAdapter(String),
    /// El identificador del adaptador no coincide con el de la definición
    /// registrada: el adaptador atiende otro motor.
    AdapterIdMismatch {
        engine_id: String,
        adapter_id: String,
    },
}

impl RegistryError {
    /// Código estable (camelCase) para que la interfaz diferencie el fallo.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidId(_) => "invalidId",
            Self::DuplicateId(_) => "duplicateId",
            Self::UnknownEngine(_) => "unknownEngine",
            Self::EngineNotImplemented(_) => "engineNotImplemented",
            Self::MissingAdapter(_) => "missingAdapter",
            Self::UnexpectedAdapter(_) => "unexpectedAdapter",
            Self::AdapterIdMismatch { .. } => "adapterIdMismatch",
        }
    }
}

impl RegistryError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::InvalidId(id) => {
                UiText::new("registry.error.invalidId").text("id", id.to_string())
            }
            Self::DuplicateId(id) => {
                UiText::new("registry.error.duplicateId").text("id", id.to_string())
            }
            Self::UnknownEngine(id) => {
                UiText::new("registry.error.unknownEngine").text("id", id.to_string())
            }
            Self::EngineNotImplemented(id) => {
                UiText::new("registry.error.notImplemented").text("id", id.to_string())
            }
            Self::MissingAdapter(id) => {
                UiText::new("registry.error.missingAdapter").text("id", id.to_string())
            }
            Self::UnexpectedAdapter(id) => {
                UiText::new("registry.error.unexpectedAdapter").text("id", id.to_string())
            }
            Self::AdapterIdMismatch {
                engine_id,
                adapter_id,
            } => UiText::new("registry.error.adapterMismatch")
                .text("engine", engine_id.to_string())
                .text("adapter", adapter_id.to_string()),
        }
    }
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for RegistryError {}

/// Identificador estable de una familia de motores (p. ej. `basalt`).
///
/// Los identificadores persistentes no cambian: se validan con la misma
/// política que los identificadores de perfil ([`is_stable_id`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct EngineId(String);

impl EngineId {
    /// Valida y construye un identificador de motor.
    pub fn parse(raw: &str) -> Result<Self, RegistryError> {
        if is_stable_id(raw) {
            Ok(Self(raw.to_string()))
        } else {
            Err(RegistryError::InvalidId(raw.to_string()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EngineId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Identificador estable del motor Basalt (la constante que ya usa el
/// adaptador). La cadena es un literal validado; un fallo aquí sería un error
/// de programación detectable por las pruebas de este módulo.
pub fn basalt_id() -> EngineId {
    EngineId::parse(basalt::ENGINE_ID)
        .expect("el identificador integrado «basalt» cumple la política de identificadores")
}

/// Identificador estable del motor Strata (T1.7A: el segundo motor
/// funcional). La cadena es un literal validado; un fallo aquí sería un error
/// de programación detectable por las pruebas de este módulo.
pub fn strata_id() -> EngineId {
    EngineId::parse(strata::ENGINE_ID)
        .expect("el identificador integrado «strata» cumple la política de identificadores")
}

/// Identificador estable de llama.cpp (T7, fase 2a).
pub fn llama_id() -> EngineId {
    EngineId::parse(super::llama::ENGINE_ID)
        .expect("el identificador integrado «llama-cpp» cumple la política de identificadores")
}

/// Plataforma verificada de un motor. Catálogo cerrado: solo se añaden
/// plataformas con evidencia real.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Windows,
}

/// Formatos de modelo conocidos por la aplicación. El formato de un artefacto
/// se deriva de su extensión y no se interpreta más allá de ella.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "value")]
pub enum ModelFormat {
    /// Archivo `.basalt` (formato verificado de Basalt).
    Basalt,
    /// GGUF (formato de otros motores; la compatibilidad con Basalt no está
    /// verificada: se consulta como `Unknown`).
    Gguf,
    /// Formato fuera del catálogo: la extensión cruda se conserva tal cual
    /// (cadena vacía si el archivo no tiene extensión).
    Other(String),
}

impl ModelFormat {
    /// Deriva el formato de la extensión del archivo (sin abrirlo ni ejecutar
    /// nada). Ningún otro hecho se afirma a partir de la extensión.
    pub fn from_path(path: &Path) -> Self {
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("basalt") => Self::Basalt,
            Some("gguf") => Self::Gguf,
            Some(other) => Self::Other(other.to_string()),
            None => Self::Other(String::new()),
        }
    }
}

/// Estado de una capacidad de un motor: tri-estado con evidencia
/// (ver el principio del cabecero del módulo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CapabilitySupport {
    /// Verificado con evidencia real.
    Supported,
    /// Rechazo o ausencia positivo y documentado.
    NotSupported,
    /// Sin evidencia en ninguna dirección.
    Unknown,
}

/// Capacidades conocidas de un motor. Las capacidades que la evidencia no
/// cubre son `Unknown`: nunca se rellenan con suposiciones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineCapabilities {
    /// Listado de modelos vía API (`GET /v1/models` en Basalt).
    pub model_listing: CapabilitySupport,
    /// Verificación de identidad del servicio (`/health` con `service` en
    /// Basalt).
    pub service_identity: CapabilitySupport,
    /// Inferencia de chat (`POST /v1/chat/completions`).
    pub chat_inference: CapabilitySupport,
    /// Flujo incremental de la respuesta (SSE).
    pub streaming: CapabilitySupport,
    /// Confirmación REMOTA de cancelaciones por el motor.
    pub remote_cancel_confirmation: CapabilitySupport,
    /// Carga/descarga de modelos en caliente vía API (sin reiniciar el
    /// servicio).
    pub runtime_model_loading: CapabilitySupport,
}

impl EngineCapabilities {
    /// Todas las capacidades `Unknown`: el estado honesto de un motor sin
    /// ninguna evidencia verificada (integraciones planificadas).
    pub fn unknown() -> Self {
        Self {
            model_listing: CapabilitySupport::Unknown,
            service_identity: CapabilitySupport::Unknown,
            chat_inference: CapabilitySupport::Unknown,
            streaming: CapabilitySupport::Unknown,
            remote_cancel_confirmation: CapabilitySupport::Unknown,
            runtime_model_loading: CapabilitySupport::Unknown,
        }
    }
}

/// Capacidades declaradas de Basalt, cada una respaldada por evidencia
/// verificada (ver [`VersionEvidence`] de la definición integrada):
/// - `model_listing` y `service_identity`: API de solo lectura verificada
///   desde la Fase 2.0 (`engines/basalt.rs`).
/// - `chat_inference` y `streaming`: inferencia real verificada con Basalt
///   0.6.2 y 0.7.0 (T0; AI Workspace y persistencia de conversaciones).
/// - `remote_cancel_confirmation`: `NotSupported` con evidencia positiva —
///   limitación declarada del motor desde T0.I6-C: la cancelación es local y
///   el motor no confirma las cancelaciones que acepta.
/// - `runtime_model_loading`: `Unknown` — Basalt recibe el modelo al arrancar
///   (argumento de línea de órdenes); no hay API de carga en caliente
///   verificada.
pub fn basalt_capabilities() -> EngineCapabilities {
    EngineCapabilities {
        model_listing: CapabilitySupport::Supported,
        service_identity: CapabilitySupport::Supported,
        chat_inference: CapabilitySupport::Supported,
        streaming: CapabilitySupport::Supported,
        remote_cancel_confirmation: CapabilitySupport::NotSupported,
        runtime_model_loading: CapabilitySupport::Unknown,
    }
}

/// Estado de integración de un motor en la aplicación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineIntegration {
    /// Integrado con comportamiento real verificado (se puede ejecutar y
    /// gestionar a través del ciclo de vida existente).
    Functional,
    /// Integración futura documentada. NO disponible para ejecutar ni
    /// instalar: la interfaz no puede anunciarla como opción.
    Planned,
}

/// Evidencia verificada de una versión concreta de un motor: qué versión y
/// qué se verificó en ella. La compatibilidad depende de la versión solo
/// cuando existe esta evidencia; sin ella, nada se afirma.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionEvidence {
    /// Versión verificada (cadena tal como la reporta el motor o la
    /// documentación oficial; no se interpreta).
    pub version: String,
    /// Qué se verificó en esa versión (fuente y alcance, sin promesas).
    pub what_was_verified: UiText,
}

/// Fuente OFICIAL del catálogo remoto de un motor (T1.3): asociación
/// tipada y declarativa dentro de la definición del motor. El catálogo la
/// consume para construir sus consultas SIN aceptar URLs de la interfaz.
///
/// Catálogo cerrado: cada variante es una fuente real y verificada. Las
/// variantes futuras (fuentes distintas de GitHub) se añadirán aquí cuando
/// exista una fuente real que respaldar —no se implementan proveedores
/// ficticios—; el contrato ya las admite porque [`EngineDefinition`]
/// referencia este enum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum EngineSource {
    /// Releases publicadas en un repositorio de GitHub. La URL de consulta
    /// la construye [`super::catalog`] a partir de estos dos campos
    /// (nunca del frontend); solo se acepta `https://api.github.com`.
    #[serde(rename = "githubReleases")]
    GitHubReleases {
        /// Propietario verificado del repositorio oficial.
        owner: String,
        /// Repositorio verificado del motor.
        repo: String,
        /// Fuentes cuyas versiones estables no llevan paquetes dentro, sino un
        /// archivo que nombra la compilación que los lleva (llama.cpp:
        /// `nightly-tag.txt`). Aquí va el nombre de ese archivo; `None` = los
        /// paquetes están en la propia release. No sale en el contrato IPC.
        #[serde(skip)]
        build_pointer: Option<&'static str>,
    },
}

/// Valida los segmentos de una fuente GitHub (propietario y repositorio):
/// política conservadora de GitHub (`[A-Za-z0-9.-]`, sin vacío). Una fuente
/// con segmentos inválidos no puede construir una URL autorizada.
pub fn is_github_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 100
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_')
}

/// Identidad estable de una familia de motores.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineDefinition {
    /// Identificador estable (no cambia entre versiones de la app).
    pub id: EngineId,
    /// Nombre visible.
    pub display_name: String,
    /// Estado de integración (funcional o planificada).
    pub integration: EngineIntegration,
    /// Plataformas verificadas. `None` = ninguna plataforma verificada
    /// (desconocidas, nunca «no soportadas»).
    pub platforms: Option<Vec<Platform>>,
    /// Formatos de modelo compatibles VERIFICADOS para este motor.
    pub model_formats: Vec<ModelFormat>,
    /// Capacidades conocidas (tri-estado con evidencia).
    pub capabilities: EngineCapabilities,
    /// Evidencia por versión cuando existe.
    pub verified_versions: Vec<VersionEvidence>,
    /// Fuente OFICIAL del catálogo remoto (T1.3). `None` = sin fuente
    /// verificada: el motor no anuncia catálogo (integraciones planificadas
    /// y motores cuya fuente oficial no se ha verificado).
    ///
    /// Nombre PÚBLICO del campo: `catalogSource` (rename explícito). El
    /// campo interno se llama `source` (breve en Rust), pero el contrato IPC
    /// lo publica como `catalogSource` —es lo que consume el frontend
    /// (`src/lib/engineRegistry.ts`) y lo que fija la regresión del golden
    /// file generado por las pruebas de este módulo—. Cambiar este rename
    /// rompe el contrato con la interfaz: no hacerlo sin regenerar el golden
    /// y actualizar las guardas TS.
    #[serde(rename = "catalogSource")]
    pub source: Option<EngineSource>,
}

impl EngineDefinition {
    /// `true` solo para motores con integración [`EngineIntegration::Functional`].
    pub fn is_functional(&self) -> bool {
        self.integration == EngineIntegration::Functional
    }

    /// Compatibilidad de un formato de modelo con este motor.
    ///
    /// Solo devuelve `Supported` (formato en la lista verificada) o `Unknown`
    /// (sin evidencia). `NotSupported` exigiría evidencia positiva de rechazo
    /// del motor; hoy no existe para ningún formato y no se inventa.
    pub fn format_support(&self, format: &ModelFormat) -> CapabilitySupport {
        if self.model_formats.contains(format) {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unknown
        }
    }

    /// Compatibilidad de una plataforma con este motor, con la misma
    /// disciplina de evidencia: fuera de la lista verificada hay `Unknown`
    /// (sin evidencia), nunca `NotSupported` inventado.
    pub fn platform_support(&self, platform: Platform) -> CapabilitySupport {
        match &self.platforms {
            None => CapabilitySupport::Unknown,
            Some(verified) if verified.contains(&platform) => CapabilitySupport::Supported,
            Some(_) => CapabilitySupport::Unknown,
        }
    }
}

/// Definición integrada de Basalt: el único motor funcional.
fn basalt_definition() -> EngineDefinition {
    EngineDefinition {
        id: basalt_id(),
        display_name: "Basalt".to_string(),
        integration: EngineIntegration::Functional,
        // Única plataforma con evidencia real del proyecto (Windows 11,
        // máquina de referencia); el resto queda sin verificar.
        platforms: Some(vec![Platform::Windows]),
        // Formato verificado de Basalt: `.basalt` (docs/BASALT_CAPABILITIES.md:
        // el archivo contiene pesos, tokenizador, plantilla de chat, drafter y
        // muestreo). Otros formatos (p. ej. GGUF) no están verificados.
        model_formats: vec![ModelFormat::Basalt],
        capabilities: basalt_capabilities(),
        verified_versions: vec![
            VersionEvidence {
                version: "0.5.7".to_string(),
                what_was_verified: UiText::new("registry.verified.startupFlags"),
            },
            VersionEvidence {
                version: "0.6.2".to_string(),
                what_was_verified: UiText::new("registry.verified.realInference"),
            },
            VersionEvidence {
                version: "0.7.0".to_string(),
                what_was_verified: UiText::new("registry.verified.realInference"),
            },
        ],
        // Fuente oficial del catálogo remoto (T1.3), verificada por dos vías
        // independientes antes de codificarla:
        // 1. Documentación fiable del propio motor: el README empaquetado con
        //    el paquete oficial `basalt-v0.7.0-windows-x64` enlaza
        //    `https://github.com/jesdga95/basalt` (clonación y releases) y su
        //    `docs/platforms.md` documenta los archives publicados por
        //    release (`basalt-vX.Y.Z-windows-x64.zip` y equivalentes).
        // 2. Consulta de solo lectura a la GitHub API el 2026-12-08: el
        //    repositorio `jesdga95/basalt` existe y publica releases reales
        //    (p. ej. `v0.7.1`, `v0.7.0`) con assets cuyo nombre sigue la
        //    convención documentada.
        source: Some(EngineSource::GitHubReleases {
            owner: "jesdga95".to_string(),
            repo: "basalt".to_string(),
            build_pointer: None,
        }),
    }
}

/// Definición integrada de Strata (T1.7A): el segundo motor funcional —
/// instalable y preparable desde el catálogo (Terminal verificado + motor por
/// el comando documentado)—. LANZARLO desde la app llega en T1.7B: el
/// asistente «Configurar y arrancar» aún no lo ofrece y [`StrataAdapter`]
/// declara ese límite con honestidad (sin mecanismos verificados de
/// validación/arranque no se fabrica ninguno).
fn strata_definition() -> EngineDefinition {
    EngineDefinition {
        id: strata_id(),
        display_name: "Strata".to_string(),
        integration: EngineIntegration::Functional,
        // Única plataforma con evidencia real del proyecto (Windows,
        // máquina de referencia; el instalador documentado `install.ps1` y
        // la disposición de carpetas verificada de solo lectura). El
        // manifiesto declara paquetes Linux/macOS (documentados), pero no se
        // validan de verdad en esta tarea (docs/ARCHITECTURE.md): las
        // plataformas sin verificar no se anuncian aquí.
        platforms: Some(vec![Platform::Windows]),
        // Formatos de modelo documentados de Strata: GGUF (los packs de
        // modelos del feed y de la app son `.gguf`; docs/TERMINAL_LAUNCH.md:
        // «one `.gguf` or numbered parts», «Use model files you already
        // have»). El formato `.basalt` NO es de Strata.
        model_formats: vec![ModelFormat::Gguf],
        // Capacidades: TODAS `Unknown` (ver [`strata::strata_capabilities`]:
        // Strata sirve una API compatible con OpenAI —documentado—, pero la
        // app no ha verificado ningún comportamiento de Strata en T1.7A: no
        // lo lanza. Sin verificación no se afirma capacidad alguna).
        capabilities: strata::strata_capabilities(),
        verified_versions: vec![VersionEvidence {
            version: "0.2.29".to_string(),
            what_was_verified: UiText::new("registry.verified.strataRelease"),
        }],
        // Fuente oficial del catálogo remoto (T1.3), verificada por dos vías
        // independientes antes de codificarla:
        // 1. Documentación del propio motor: el install.ps1 de la release y
        //    los docs publicados enlazan el feed y los paquetes del Terminal
        //    a las releases del repositorio `Niko1221/Strata`.
        // 2. Consulta de solo lectura a la GitHub API el 2026-12-12: el
        //    repositorio `Niko1221/Strata` existe y publica releases reales
        //    (p. ej. `v0.2.29`) con assets cuyo nombre sigue la convención
        //    documentada (`strata-control-*`, `strata-feed.json`).
        source: Some(EngineSource::GitHubReleases {
            owner: "Niko1221".to_string(),
            repo: "Strata".to_string(),
            build_pointer: None,
        }),
    }
}

/// Definición integrada de llama.cpp (T7, fases 2a y 2b): se instala desde su
/// repositorio oficial o se usa con un `llama-server.exe` que el usuario ya
/// tiene.
///
/// Fuente verificada el 2026-12-22 (GitHub API): `ggml-org/llama.cpp` publica
/// sus versiones estables (`v1.2.0`) con un único archivo, `nightly-tag.txt`,
/// que nombra la compilación (`b13368`) donde están los paquetes.
///
/// Las dos se probaron de verdad (instalar, cargar un modelo, conversar y parar):
/// la 1.2.0 ese día con una RTX 3060 (`llama::live_tests`), y la 1.3.0 el
/// 2026-12-31 con una RX 6650 XT, desde la app. Las capacidades siguen sin
/// afirmarse: esa prueba no las cubre. La última es la que se ofrece si no se
/// entiende la más nueva.
fn llama_definition() -> EngineDefinition {
    EngineDefinition {
        id: llama_id(),
        display_name: "llama.cpp".to_string(),
        integration: EngineIntegration::Functional,
        platforms: Some(vec![Platform::Windows]),
        model_formats: vec![ModelFormat::Gguf],
        capabilities: EngineCapabilities::unknown(),
        verified_versions: ["1.2.0", "1.3.0"]
            .map(|version| VersionEvidence {
                version: version.to_string(),
                what_was_verified: UiText::new("registry.verified.realInference"),
            })
            .to_vec(),
        source: Some(EngineSource::GitHubReleases {
            owner: "ggml-org".to_string(),
            repo: "llama.cpp".to_string(),
            build_pointer: Some("nightly-tag.txt"),
        }),
    }
}

/// Definición de una integración futura documentada (hoy no queda ninguna en
/// el registro: llama.cpp dejó de serlo en T7): sin evidencia alguna, todo
/// `Unknown`, no funcional y sin instalabilidad ni ejecutabilidad anunciadas.
/// Sin fuente oficial de catálogo verificada (T1.3): no se anuncian
/// repositorios inventados.
#[cfg(test)]
fn planned_definition(id: &str, display_name: &str) -> EngineDefinition {
    EngineDefinition {
        id: EngineId::parse(id)
            .expect("los identificadores de integraciones planificadas son literales válidos"),
        display_name: display_name.to_string(),
        integration: EngineIntegration::Planned,
        platforms: None,
        model_formats: Vec::new(),
        capabilities: EngineCapabilities::unknown(),
        verified_versions: Vec::new(),
        source: None,
    }
}

/// Estado de verificación de una instalación de motor.
///
/// La verificación de T1.1 es de **solo lectura**: comprueba metadatos del
/// ejecutable en disco, nunca lo ejecuta. La verificación en tiempo de
/// ejecución (identidad del servicio) pertenece al ciclo de vida del
/// supervisor, no a este registro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallationVerification {
    /// Nada comprobado todavía.
    NotChecked,
    /// El ejecutable existe y es un archivo (verificado por metadatos).
    ExeExists,
    /// La ruta no existe en este equipo.
    ExeMissing,
    /// La ruta existe pero no es un archivo.
    NotAFile,
    /// No se pudo comprobar (fallo del sistema de archivos): fail-closed,
    /// ni «existe» ni «no existe» sin evidencia fiable.
    ExeUnreadable,
}

/// Instalación concreta de un motor: versión, ubicación, plataforma y estado
/// de verificación.
///
/// Un motor puede tener varias instalaciones (rutas y versiones distintas);
/// la instalación referencia al motor por [`EngineId`] y nunca al revés: las
/// definiciones del registro no dependen de instalaciones. Los identificadores
/// son estables y cumplen la misma política que los de perfil.
///
/// El descubrimiento de instalaciones ya existentes en la máquina es T1.2
/// ([`super::discovery`]): este contrato aporta la entidad (identidad,
/// verificación de solo lectura del ejecutable, procedencia y base de la
/// versión) que el descubrimiento rellena y serializa. La verificación en
/// tiempo de ejecución (identidad del servicio) sigue perteneciendo al ciclo
/// de vida del supervisor, no a este registro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInstallation {
    /// Identificador estable de la instalación (lo asigna quien la registra;
    /// el descubrimiento lo deriva de la identidad canónica de la ruta, de
    /// modo que una ubicación que no cambia conserva su identificador).
    pub id: String,
    /// Motor al que pertenece esta instalación.
    pub engine_id: EngineId,
    /// Ruta al ejecutable de la instalación.
    pub exe_path: PathBuf,
    /// Versión declarada. `None` = sin candidato alguno (ver
    /// [`version_basis`]); no se afirma versión ninguna sin ella.
    pub version: Option<String>,
    /// Base de la versión declarada: verificada, candidata inferida o
    /// desconocida. Una versión inferida NUNCA es prueba definitiva.
    pub version_basis: VersionBasis,
    /// Plataforma donde reside la instalación. `None` = desconocida.
    pub platform: Option<Platform>,
    /// Estado de verificación (solo lectura del ejecutable).
    pub verification: InstallationVerification,
    /// Compatibilidad de la instalación con la aplicación. La verificación de
    /// compatibilidad exigiría ejecutar el motor (prohibido en el
    /// descubrimiento): sin evidencia real es [`CapabilitySupport::Unknown`].
    pub compatibility: CapabilitySupport,
    /// Procedencia: fuente del descubrimiento que localizó esta instalación.
    pub source: DiscoverySource,
}

/// Procedencia de una instalación: fuente que la localizó (T1.2).
///
/// Catálogo cerrado: cada variante corresponde a una de las fuentes de
/// descubrimiento. El descubrimiento es de solo lectura: ninguna variante
/// implica haber modificado, registrado o adoptado nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiscoverySource {
    /// La ruta de ejecutable proviene de un perfil guardado.
    Profile,
    /// Localizada en un directorio conocido de instalación (lista acotada
    /// derivada del entorno; ninguna ruta concreta del equipo es requisito).
    KnownDirectory,
    /// Localizada en un directorio del PATH del sistema.
    SystemPath,
    /// Localizada en un directorio elegido por el usuario mediante el
    /// diálogo seguro de selección.
    UserDirectory,
    /// Instalación creada por la propia aplicación (T1.5A): el instalador
    /// dejó su recibo en la carpeta de datos local (`<local data
    /// dir>/engines/<motor>/<versión>`). Se reporta con la versión verificada
    /// en la instalación (paquete con digest sha256 verificado: verificación
    /// real del instalador, no inferencia) y con el identificador del recibo
    /// (es la que consume la desinstalación).
    AppInstallation,
}

/// Base de la versión declarada de una instalación (T1.2).
///
/// El descubrimiento NUNCA ejecuta binarios: la única fuente de versiones es
/// un candidato inferido del nombre del directorio (`Inferred`), que nunca se
/// considera prueba definitiva. [`VersionBasis::Known`] queda reservado para
/// versiones verificadas por medios reales (el propio motor o un manifiesto
/// verificado): en T1.2 no existe ninguna. Sin candidato, `Unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VersionBasis {
    /// Versión respaldada por verificación real (aún no existe en T1.2).
    Known,
    /// Versión candidata inferida del nombre de un directorio; nunca prueba
    /// definitiva.
    Inferred,
    /// Sin candidato de versión: se desconoce.
    Unknown,
}

impl EngineInstallation {
    /// Valida y construye una instalación en estado
    /// [`InstallationVerification::NotChecked`], con la procedencia que la
    /// localizó. La versión y su base quedan desconocidas hasta que quien
    /// registre la instalación aporte evidencia.
    pub fn new(
        id: &str,
        engine_id: EngineId,
        exe_path: PathBuf,
        source: DiscoverySource,
    ) -> Result<Self, RegistryError> {
        if !is_stable_id(id) {
            return Err(RegistryError::InvalidId(id.to_string()));
        }
        Ok(Self {
            id: id.to_string(),
            engine_id,
            exe_path,
            version: None,
            version_basis: VersionBasis::Unknown,
            platform: None,
            verification: InstallationVerification::NotChecked,
            compatibility: CapabilitySupport::Unknown,
            source,
        })
    }

    /// Verificación de solo lectura del ejecutable: únicamente metadatos de la
    /// ruta (nunca se ejecuta nada ni se recorre el disco, misma política que
    /// [`super::paths`]). Los fallos del sistema son `ExeUnreadable`
    /// (fail-closed), nunca «no existe».
    pub fn verify(&self) -> InstallationVerification {
        match std::fs::metadata(&self.exe_path) {
            Ok(metadata) if metadata.is_file() => InstallationVerification::ExeExists,
            Ok(_) => InstallationVerification::NotAFile,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                InstallationVerification::ExeMissing
            }
            Err(_) => InstallationVerification::ExeUnreadable,
        }
    }
}

/// Artefacto local de un modelo: ruta en disco y formato derivado de la
/// extensión.
///
/// La identidad del artefacto es hoy su ruta (la única identidad estable que
/// existe sin inventario); los identificadores persistentes del inventario
/// llegarán con Model Studio (Fase 2.2). Un modelo NO depende de una
/// instalación concreta: el formato se consulta contra la definición del
/// motor ([`EngineDefinition::format_support`]), jamás contra una instalación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelArtifact {
    /// Ruta del archivo del modelo en disco.
    pub path: PathBuf,
    /// Formato derivado de la extensión (no se interpreta más allá).
    pub format: ModelFormat,
}

impl ModelArtifact {
    /// Construye el artefacto a partir de su ruta (sin abrir ni ejecutar
    /// nada).
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let format = ModelFormat::from_path(&path);
        Self { path, format }
    }

    /// Compatibilidad del formato de este artefacto con un motor.
    pub fn format_support(&self, engine: &EngineDefinition) -> CapabilitySupport {
        engine.format_support(&self.format)
    }
}

/// Entrada del registro: definición + adaptador (si existe implementación).
struct EngineEntry {
    definition: EngineDefinition,
    adapter: Option<Arc<dyn EngineAdapter>>,
}

/// Registro tipado y extensible de motores.
///
/// - [`EngineRegistry::builtin`]: Basalt, Strata y llama.cpp como motores
///   funcionales, cada uno con su adaptador. llama.cpp aún no tiene fuente de
///   catálogo: instalarlo se rechaza explícitamente.
/// - [`EngineRegistry::register`]: extensión del registro; rechaza
///   identificadores duplicados y registros incoherentes (un funcional sin
///   adaptador, una planificada con adaptador o un adaptador cuyo
///   identificador no coincide con la definición). Todos los rechazos se
///   producen ANTES de modificar el registro.
///
/// Existir en el registro NO significa estar instalado ni disponible: eso lo
/// deciden las instalaciones ([`EngineInstallation`]) y la verificación real
/// del servicio.
pub struct EngineRegistry {
    entries: Vec<EngineEntry>,
}

impl EngineRegistry {
    /// Registro integrado con las definiciones conocidas de la aplicación.
    pub fn builtin() -> Self {
        let mut registry = Self {
            entries: Vec::new(),
        };
        // Basalt: motor funcional; su adaptador implementa el contrato común
        // sobre el comportamiento verificado existente.
        registry.entries.push(EngineEntry {
            definition: basalt_definition(),
            adapter: Some(Arc::new(BasaltAdapter)),
        });
        // Strata (T1.7A): segundo motor funcional —instalable y preparable
        // desde el catálogo (paquete Terminal verificado + motor por el
        // comando documentado)—. Su adaptador declara con honestidad el
        // límite de T1.7A (no hay validación/arranque verificado todavía:
        // llega en T1.7B).
        registry.entries.push(EngineEntry {
            definition: strata_definition(),
            adapter: Some(Arc::new(StrataAdapter)),
        });
        registry.entries.push(EngineEntry {
            definition: llama_definition(),
            adapter: Some(Arc::new(LlamaAdapter)),
        });
        registry
    }

    /// Definiciones del registro, en orden de inscripción.
    pub fn list(&self) -> impl Iterator<Item = &EngineDefinition> {
        self.entries.iter().map(|entry| &entry.definition)
    }

    /// Definición de un motor por identificador; `None` si no se conoce.
    pub fn get(&self, id: &EngineId) -> Option<&EngineDefinition> {
        self.entries
            .iter()
            .map(|entry| &entry.definition)
            .find(|definition| definition.id == *id)
    }

    /// Motores funcionales (los únicos que la interfaz puede anunciar como
    /// disponibles para ejecutar).
    pub fn functional(&self) -> impl Iterator<Item = &EngineDefinition> {
        self.list().filter(|definition| definition.is_functional())
    }

    /// Registra una definición adicional. Rechaza identificadores duplicados
    /// y registros incoherentes; el identificador ya viene validado por
    /// [`EngineId::parse`]:
    /// - Un motor [`EngineIntegration::Functional`] EXIGE adaptador: la
    ///   definición declara comportamiento real verificado y debe haber una
    ///   implementación que la respalde.
    /// - Una integración [`EngineIntegration::Planned`] NO admite adaptador:
    ///   las integraciones futuras no tienen implementación disponible.
    /// - El adaptador debe identificarse con el identificador de la
    ///   definición registrada (atiende a ese motor, no a otro).
    ///
    /// Todos los rechazos se producen ANTES de modificar el registro: un
    /// rechazo nunca deja el registro a medias.
    pub fn register(
        &mut self,
        definition: EngineDefinition,
        adapter: Option<Arc<dyn EngineAdapter>>,
    ) -> Result<(), RegistryError> {
        if self
            .entries
            .iter()
            .any(|entry| entry.definition.id == definition.id)
        {
            return Err(RegistryError::DuplicateId(definition.id.to_string()));
        }
        match (&definition.integration, &adapter) {
            (EngineIntegration::Functional, None) => {
                return Err(RegistryError::MissingAdapter(definition.id.to_string()));
            }
            (EngineIntegration::Planned, Some(_)) => {
                return Err(RegistryError::UnexpectedAdapter(definition.id.to_string()));
            }
            (EngineIntegration::Functional, Some(candidate)) => {
                if candidate.engine_id() != definition.id {
                    return Err(RegistryError::AdapterIdMismatch {
                        engine_id: definition.id.to_string(),
                        adapter_id: candidate.engine_id().to_string(),
                    });
                }
            }
            (EngineIntegration::Planned, None) => {}
        }
        self.entries.push(EngineEntry {
            definition,
            adapter,
        });
        Ok(())
    }

    /// Selecciona el adaptador de un motor registrado.
    ///
    /// Rechazo explícito (nunca selección silenciosa): motor desconocido →
    /// [`RegistryError::UnknownEngine`]; motor sin implementación disponible
    /// (integración planificada) → [`RegistryError::EngineNotImplemented`].
    pub fn adapter_for(&self, id: &EngineId) -> Result<Arc<dyn EngineAdapter>, RegistryError> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.definition.id == *id)
            .ok_or_else(|| RegistryError::UnknownEngine(id.to_string()))?;
        entry
            .adapter
            .clone()
            .ok_or_else(|| RegistryError::EngineNotImplemented(id.to_string()))
    }
}

impl EngineEntry {
    fn new_without_adapter(definition: EngineDefinition) -> Self {
        Self {
            definition,
            adapter: None,
        }
    }
}

/// Comando IPC: lista del registro de motores (solo lectura).
///
/// Devuelve las definiciones con su estado de integración real: la interfaz
/// solo puede anunciar como disponibles los motores `functional`; los
/// `planned` se muestran (si se muestran) como integraciones futuras no
/// disponibles, nunca como opciones de ejecución o instalación.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn engines_list() -> Vec<EngineDefinition> {
    EngineRegistry::builtin().list().cloned().collect()
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("registry.error.invalidId", &[("id", ParamKind::Text)]),
    UiCode::new("registry.error.duplicateId", &[("id", ParamKind::Text)]),
    UiCode::new("registry.error.unknownEngine", &[("id", ParamKind::Text)]),
    UiCode::new("registry.error.notImplemented", &[("id", ParamKind::Text)]),
    UiCode::new("registry.error.missingAdapter", &[("id", ParamKind::Text)]),
    UiCode::new(
        "registry.error.unexpectedAdapter",
        &[("id", ParamKind::Text)],
    ),
    UiCode::new(
        "registry.error.adapterMismatch",
        &[("engine", ParamKind::Text), ("adapter", ParamKind::Text)],
    ),
    UiCode::new("registry.verified.startupFlags", &[]),
    UiCode::new("registry.verified.realInference", &[]),
    UiCode::new("registry.verified.strataRelease", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Directorio temporal aislado por prueba (mismo patrón que el store).
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-registry-{tag}-{:x}-{n}", std::process::id()));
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

    #[test]
    fn el_registro_inscrito_contiene_basalt_intacto_como_motor_funcional() {
        // T1.7A: la definición de Basalt NO cambia (su contrato íntegro se
        // conserva: plataformas, formatos, capacidades y evidencia por
        // versión). Lo único que cambia en el registro es que Strata pasa de
        // planificada a funcional (prueba propia más abajo).
        let registry = EngineRegistry::builtin();
        let basalt = registry
            .get(&basalt_id())
            .expect("Basalt debe estar registrado");
        assert!(basalt.is_functional());
        assert_eq!(basalt.display_name, "Basalt");
        assert_eq!(basalt.platforms, Some(vec![Platform::Windows]));
        assert_eq!(basalt.model_formats, vec![ModelFormat::Basalt]);
        assert_eq!(basalt.capabilities, basalt_capabilities());
        // Evidencia por versión: sin ella no se afirma compatibilidad.
        let versions: Vec<&str> = basalt
            .verified_versions
            .iter()
            .map(|e| e.version.as_str())
            .collect();
        assert_eq!(versions, vec!["0.5.7", "0.6.2", "0.7.0"]);
        let functional: Vec<&str> = registry.functional().map(|d| d.id.as_str()).collect();
        assert_eq!(
            functional,
            vec!["basalt", "strata", "llama-cpp"],
            "los tres motores son funcionales (llama.cpp desde T7)"
        );
    }

    #[test]
    fn strata_queda_funcional_con_su_evidencia_verificada() {
        // T1.7A: Strata es el segundo motor funcional —instalable y
        // preparable desde el catálogo— con su fuente oficial verificada.
        let registry = EngineRegistry::builtin();
        let engine_id = strata_id();
        let definition = registry.get(&engine_id).expect("debe estar registrada");
        assert_eq!(definition.integration, EngineIntegration::Functional);
        assert!(definition.is_functional());
        assert_eq!(definition.display_name, "Strata");
        // Única plataforma con evidencia real del proyecto (Windows); el
        // manifiesto declara Linux/macOS pero no se validan en esta tarea.
        assert_eq!(definition.platforms, Some(vec![Platform::Windows]));
        // Formato documentado de Strata: GGUF.
        assert_eq!(definition.model_formats, vec![ModelFormat::Gguf]);
        // Capacidades: TODO desconocido (la app no ha verificado ningún
        // comportamiento de Strata: lanzar llega en T1.7B).
        assert_eq!(definition.capabilities, EngineCapabilities::unknown());
        // Evidencia por versión: la estructura de la release v0.2.29
        // verificada de solo lectura (nunca «verificada en ejecución»).
        assert_eq!(definition.verified_versions.len(), 1);
        assert_eq!(definition.verified_versions[0].version, "0.2.29");
    }

    #[test]
    fn llamacpp_es_funcional_con_su_fuente_oficial_y_sin_evidencia_inventada() {
        let registry = EngineRegistry::builtin();
        let engine_id = EngineId::parse("llama-cpp").expect("identificador válido");
        let definition = registry.get(&engine_id).expect("debe estar registrada");
        assert_eq!(definition.integration, EngineIntegration::Functional);
        assert_eq!(definition.model_formats, vec![ModelFormat::Gguf]);
        assert_eq!(definition.platforms, Some(vec![Platform::Windows]));
        // Nada que no se haya comprobado de verdad: solo las versiones probadas. La
        // última es la que se ofrece si no se entiende la más nueva.
        assert_eq!(definition.capabilities, EngineCapabilities::unknown());
        let tested = definition.verified_versions.iter();
        let tested: Vec<&str> = tested.map(|it| it.version.as_str()).collect();
        assert_eq!(tested, ["1.2.0", "1.3.0"]);
        // T7 (2b): se instala desde su repositorio; el nombre del archivo que
        // apunta a la compilación no sale en el contrato.
        assert_eq!(
            serde_json::to_value(&definition.source).expect("serializa"),
            serde_json::json!({
                "kind": "githubReleases", "owner": "ggml-org", "repo": "llama.cpp"
            })
        );
    }

    #[test]
    fn la_fuente_oficial_de_cataloga_de_basalt_es_la_verificada() {
        // Basalt es el único motor con fuente oficial de catálogo (T1.3):
        // `jesdga95/basalt`, verificada contra el README empaquetado con el
        // paquete oficial 0.7.0 y contra la GitHub API (consulta de solo
        // lectura del 2026-12-08). Los segmentos cumplen la política.
        let registry = EngineRegistry::builtin();
        let basalt = registry.get(&basalt_id()).expect("Basalt registrado");
        assert_eq!(
            basalt.source,
            Some(EngineSource::GitHubReleases {
                owner: "jesdga95".to_string(),
                repo: "basalt".to_string(),
                build_pointer: None,
            })
        );
        // La serialización fija la forma que consume el frontend.
        let json = serde_json::to_value(&basalt.source).unwrap();
        assert_eq!(json["kind"], serde_json::json!("githubReleases"));
        assert_eq!(json["owner"], serde_json::json!("jesdga95"));
        assert_eq!(json["repo"], serde_json::json!("basalt"));
    }

    #[test]
    fn la_politica_de_segmentos_github_rechaza_formas_peligrosas() {
        for valid in ["jesdga95", "basalt", "my.repo-1_x"] {
            assert!(is_github_segment(valid), "«{valid}» debe aceptarse");
        }
        for invalid in [
            "",
            "a/b",
            "a\\b",
            "a b",
            "a#b",
            "a?b",
            "a:b",
            "árbol",
            &"a".repeat(101),
        ] {
            assert!(!is_github_segment(invalid), "«{invalid}» debe rechazarse");
        }
    }

    #[test]
    fn engines_list_publica_catalogsource_y_deja_un_golden_para_el_contrato_ipc() {
        // El JSON REAL que consume el frontend: la misma serialización que
        // produce el comando IPC `engines_list` (misma llamada, mismo
        // resultado). Esta prueba fija el contrato público y lo COMPARA
        // contra el golden file que la regresión TypeScript
        // (`src/lib/__tests__/engineRegistry.test.ts`) lee para comprobar la
        // aceptación del JSON realmente serializado —no un fixture escrito a
        // mano—. Si difiere, la prueba FALLA (la regeneración es un acto
        // deliberado: `LAWA_UPDATE_GOLDEN=1`).
        let json = serde_json::to_value(engines_list())
            .expect("el registro debe serializar hacia el frontend");
        let array = json
            .as_array()
            .expect("engines_list devuelve una matriz de definiciones");
        assert_eq!(array.len(), 3, "Basalt + Strata + llama.cpp");

        let basalt = array
            .iter()
            .find(|definition| definition["id"] == serde_json::json!("basalt"))
            .expect("Basalt debe estar en la lista");
        // El nombre PÚBLICO del campo es `catalogSource` (rename explícito):
        // la forma `source` NO es parte del contrato IPC.
        assert!(
            basalt.get("source").is_none(),
            "el campo público no debe serializarse como `source`"
        );
        // Discriminador de la fuente: `githubReleases` (rename de variante).
        assert_eq!(
            basalt["catalogSource"]["kind"],
            serde_json::json!("githubReleases")
        );
        assert_eq!(
            basalt["catalogSource"]["owner"],
            serde_json::json!("jesdga95")
        );
        assert_eq!(basalt["catalogSource"]["repo"], serde_json::json!("basalt"));
        // Strata (T1.7A): motor funcional CON fuente oficial verificada —la
        // misma forma que Basalt (`githubReleases` + owner + repo)—.
        let strata = array
            .iter()
            .find(|entry| entry["id"] == serde_json::json!("strata"))
            .expect("Strata debe estar en la lista");
        assert_eq!(strata["integration"], serde_json::json!("functional"));
        assert_eq!(
            strata["catalogSource"]["kind"],
            serde_json::json!("githubReleases")
        );
        assert_eq!(
            strata["catalogSource"]["owner"],
            serde_json::json!("Niko1221")
        );
        assert_eq!(strata["catalogSource"]["repo"], serde_json::json!("Strata"));
        // llama.cpp (T7, 2b): misma forma; el archivo que apunta a la
        // compilación es cosa del catálogo y no sale en el contrato.
        let llama = array
            .iter()
            .find(|entry| entry["id"] == serde_json::json!("llama-cpp"))
            .expect("llama.cpp presente");
        assert_eq!(llama["integration"], serde_json::json!("functional"));
        assert_eq!(
            llama["catalogSource"],
            serde_json::json!({
                "kind": "githubReleases", "owner": "ggml-org", "repo": "llama.cpp"
            })
        );

        // Golden file consumido por la regresión TypeScript del contrato IPC:
        // la prueba COMPARA la serialización real contra el golden y falla si
        // difiere (regeneración deliberada solo con LAWA_UPDATE_GOLDEN=1).
        crate::engines::golden::assert_golden("engines_list", &json);
    }

    #[test]
    fn identificadores_invalidos_se_rechazan() {
        let too_long = "a".repeat(65);
        let invalid_ids: Vec<&str> = vec![
            "",
            "aa..",
            "con",
            "CON",
            "-basalt",
            "basalt ",
            "ba salt",
            "árbol",
            too_long.as_str(),
        ];
        for invalid in invalid_ids {
            assert!(
                EngineId::parse(invalid).is_err(),
                "«{invalid}» debe rechazarse"
            );
        }
        for valid in ["basalt", "strata", "llama-cpp", "engine-2"] {
            assert!(EngineId::parse(valid).is_ok(), "«{valid}» debe aceptarse");
        }
        // La instalación aplica la misma política de identificadores.
        let engine_id = basalt_id();
        assert!(
            EngineInstallation::new(
                "inst-1",
                engine_id.clone(),
                "x.exe".into(),
                DiscoverySource::Profile
            )
            .is_ok()
        );
        assert!(matches!(
            EngineInstallation::new(
                "inst/1",
                engine_id.clone(),
                "x.exe".into(),
                DiscoverySource::Profile
            ),
            Err(RegistryError::InvalidId(_))
        ));
        assert!(matches!(
            EngineInstallation::new("", engine_id, "x.exe".into(), DiscoverySource::Profile),
            Err(RegistryError::InvalidId(_))
        ));
    }

    #[test]
    fn identificadores_duplicados_se_rechazan() {
        let mut registry = EngineRegistry::builtin();
        // Basalt ya está inscrito: repetirlo es un duplicado.
        let duplicate = basalt_definition();
        assert!(matches!(
            registry.register(duplicate, None),
            Err(RegistryError::DuplicateId(id)) if id == "basalt"
        ));
        // Un motor nuevo con id distinto se registra.
        let extra = planned_definition("motor-nuevo", "Motor Nuevo");
        assert!(registry.register(extra, None).is_ok());
        assert!(
            registry
                .get(&EngineId::parse("motor-nuevo").unwrap())
                .is_some()
        );
    }

    /// Adaptador de prueba declarado: los tests de registro solo verifican
    /// identidad y coherencia, nunca comprueban un servicio ni construyen
    /// argumentos, así que sus métodos nunca se invocan.
    struct TestAdapter(EngineId);

    impl EngineAdapter for TestAdapter {
        fn engine_id(&self) -> EngineId {
            self.0.clone()
        }

        fn capabilities(&self) -> super::EngineCapabilities {
            super::EngineCapabilities::unknown()
        }

        fn validate_config(
            &self,
            _profile: &crate::engines::config::EngineProfile,
        ) -> crate::engines::config::ValidationReport {
            unreachable!("el adaptador de pruebas nunca valida un perfil")
        }

        fn build_launch_args(
            &self,
            _profile: &crate::engines::config::EngineProfile,
        ) -> Result<Vec<String>, crate::engines::config::BuildArgsError> {
            unreachable!("el adaptador de pruebas nunca construye argumentos")
        }

        fn check_service<'a>(
            &'a self,
            _port: u16,
        ) -> crate::engines::adapter::BoxFuture<'a, crate::engines::types::EngineCheckResult>
        {
            unreachable!("el adaptador de pruebas nunca comprueba un servicio")
        }
    }

    /// Definición funcional sintética: los tests de coherencia construyen la
    /// definición que quieras comprobar, no usan motores reales.
    fn functional_definition(id: &str) -> EngineDefinition {
        EngineDefinition {
            id: EngineId::parse(id).expect("identificador de prueba válido"),
            display_name: format!("Motor {id}"),
            integration: EngineIntegration::Functional,
            platforms: None,
            model_formats: Vec::new(),
            capabilities: EngineCapabilities::unknown(),
            verified_versions: Vec::new(),
            source: None,
        }
    }

    #[test]
    fn register_exige_adaptador_a_los_motores_funcionales() {
        let mut registry = EngineRegistry::builtin();
        let count_before = registry.list().count();
        let definition = functional_definition("motor-falso");
        let error = match registry.register(definition, None) {
            Ok(_) => panic!("un motor funcional sin adaptador debe rechazarse"),
            Err(error) => error,
        };
        assert!(matches!(
            error,
            RegistryError::MissingAdapter(ref id) if id == "motor-falso"
        ));
        assert_eq!(error.code(), "missingAdapter");
        // El rechazo se produce ANTES de modificar el registro: el registro
        // queda intacto y el motor rechazado no existe.
        assert_eq!(registry.list().count(), count_before);
        assert!(
            registry
                .get(&EngineId::parse("motor-falso").unwrap())
                .is_none()
        );
    }

    #[test]
    fn register_prohibe_adaptadores_en_integraciones_planificadas() {
        let mut registry = EngineRegistry::builtin();
        let count_before = registry.list().count();
        let definition = planned_definition("motor-plan", "Motor Plan");
        // Un adaptador de cualquier identificador: lo que se rechaza es que
        // una integración futura tenga implementación adjunta.
        let adapter = Arc::new(TestAdapter(EngineId::parse("otro-motor").unwrap()));
        let error = match registry.register(definition, Some(adapter)) {
            Ok(_) => panic!("una integración planificada con adaptador debe rechazarse"),
            Err(error) => error,
        };
        assert!(matches!(
            error,
            RegistryError::UnexpectedAdapter(ref id) if id == "motor-plan"
        ));
        assert_eq!(error.code(), "unexpectedAdapter");
        assert_eq!(registry.list().count(), count_before);
        assert!(
            registry
                .get(&EngineId::parse("motor-plan").unwrap())
                .is_none()
        );
    }

    #[test]
    fn register_exige_coherencia_de_identidad_del_adaptador() {
        let mut registry = EngineRegistry::builtin();
        let count_before = registry.list().count();
        // Un adaptador que se identifica con OTRO motor.
        let definition = functional_definition("motor-test");
        let adapter = Arc::new(TestAdapter(EngineId::parse("otro-motor").unwrap()));
        let error = match registry.register(definition, Some(adapter)) {
            Ok(_) => panic!("un adaptador con identificador ajeno debe rechazarse"),
            Err(error) => error,
        };
        assert!(matches!(
            error,
            RegistryError::AdapterIdMismatch {
                ref engine_id,
                ref adapter_id
            } if engine_id == "motor-test" && adapter_id == "otro-motor"
        ));
        assert_eq!(error.code(), "adapterIdMismatch");
        // El rechazo no modifica el registro.
        assert_eq!(registry.list().count(), count_before);
        // Un registro coherente SÍ se acepta y su adaptador se selecciona.
        let coherent = functional_definition("motor-coherente");
        let coherent_adapter = Arc::new(TestAdapter(EngineId::parse("motor-coherente").unwrap()));
        assert!(registry.register(coherent, Some(coherent_adapter)).is_ok());
        assert_eq!(registry.list().count(), count_before + 1);
        let id = EngineId::parse("motor-coherente").unwrap();
        assert!(registry.adapter_for(&id).is_ok());
    }

    #[test]
    fn motor_desconocido_no_existe_y_se_rechaza_explicitamente() {
        let registry = EngineRegistry::builtin();
        let unknown = EngineId::parse("no-existe").unwrap();
        assert!(registry.get(&unknown).is_none());
        let error = match registry.adapter_for(&unknown) {
            Ok(_) => panic!("un motor desconocido debe rechazarse"),
            Err(error) => error,
        };
        assert!(matches!(error, RegistryError::UnknownEngine(ref id) if id == "no-existe"));
        assert_eq!(error.code(), "unknownEngine");
    }

    #[test]
    fn motor_planificado_se_rechaza_como_no_implementado() {
        // El registro integrado ya no tiene ninguna planificada (llama.cpp
        // pasó a funcional en T7): se registra una para probar la regla.
        let mut registry = EngineRegistry::builtin();
        registry
            .register(planned_definition("motor-plan", "Motor Plan"), None)
            .expect("una planificada sin adaptador se admite");
        let planned = EngineId::parse("motor-plan").unwrap();
        // Existe en el registro (definición), pero no hay implementación.
        assert!(registry.get(&planned).is_some());
        let error = match registry.adapter_for(&planned) {
            Ok(_) => panic!("una integración planificada debe rechazarse"),
            Err(error) => error,
        };
        assert!(matches!(error, RegistryError::EngineNotImplemented(ref id) if id == "motor-plan"));
        assert_eq!(error.code(), "engineNotImplemented");
        // El mensaje declara que no puede ejecutarse ni instalarse.
        let message = error.to_string();
        assert!(message.contains("registry.error.notImplemented"));
        // Strata (T1.7A): motor funcional CON adaptador.
        let strata = strata_id();
        let adapter = registry
            .adapter_for(&strata)
            .expect("Strata tiene implementación (T1.7A)");
        assert_eq!(adapter.engine_id(), strata);
    }

    #[test]
    fn motor_e_instalacion_son_entidades_distintas() {
        let engine_id = basalt_id();
        // Un motor puede tener varias instalaciones (rutas y versiones).
        let first = EngineInstallation::new(
            "inst-primera",
            engine_id.clone(),
            "C:\\Basalt\\bin\\basalt.exe".into(),
            DiscoverySource::Profile,
        )
        .unwrap();
        let second = EngineInstallation::new(
            "inst-segunda",
            engine_id.clone(),
            "D:\\Otro\\basalt.exe".into(),
            DiscoverySource::SystemPath,
        )
        .unwrap();
        assert_ne!(first.id, second.id);
        assert_ne!(first.exe_path, second.exe_path);
        // Ambas apuntan al MISMO motor: la instalación no crea identidades.
        assert_eq!(first.engine_id, second.engine_id);
        // Sin evidencia, versión y plataforma se desconocen (no se inventan).
        assert_eq!(first.version, None);
        assert_eq!(first.version_basis, VersionBasis::Unknown);
        assert_eq!(first.platform, None);
        assert_eq!(first.verification, InstallationVerification::NotChecked);
        // La compatibilidad sin evidencia es desconocida, nunca afirmada.
        assert_eq!(first.compatibility, CapabilitySupport::Unknown);
        // La procedencia viaja con la instalación: cada una sabe de dónde salió.
        assert_eq!(first.source, DiscoverySource::Profile);
        assert_eq!(second.source, DiscoverySource::SystemPath);
        // La definición del motor sigue siendo independiente de las
        // instalaciones: el registro no las contiene.
        let registry = EngineRegistry::builtin();
        assert_eq!(registry.list().count(), 3);
    }

    #[test]
    fn verificacion_de_instalacion_es_de_solo_lectura() {
        let dir = TempDir::new("verify");
        let exe = dir.path.join("basalt.exe");
        fs::write(&exe, b"contenido de prueba").unwrap();
        let engine_id = basalt_id();

        let existing = EngineInstallation::new(
            "inst-exe",
            engine_id.clone(),
            exe.clone(),
            DiscoverySource::KnownDirectory,
        )
        .unwrap();
        assert_eq!(existing.verify(), InstallationVerification::ExeExists);

        let missing = EngineInstallation::new(
            "inst-missing",
            engine_id.clone(),
            dir.path.join("no-existe.exe").into(),
            DiscoverySource::KnownDirectory,
        )
        .unwrap();
        assert_eq!(missing.verify(), InstallationVerification::ExeMissing);

        let not_file = EngineInstallation::new(
            "inst-dir",
            engine_id.clone(),
            dir.path.clone(),
            DiscoverySource::KnownDirectory,
        )
        .unwrap();
        assert_eq!(not_file.verify(), InstallationVerification::NotAFile);
        // verify() no modifica el estado declarado de la instalación.
        assert_eq!(not_file.verification, InstallationVerification::NotChecked);
    }

    #[test]
    fn la_instalacion_serializa_en_camelcase_estable() {
        // Fija la forma que consume el frontend
        // (`src/lib/engineInstallations.ts`): camelCase con códigos cerrados.
        let installation = EngineInstallation::new(
            "det-basalt-0123456789abcdef",
            basalt_id(),
            "C:\\IA-Local\\Engines\\basalt-v0.5.7-windows-x64\\bin\\basalt.exe".into(),
            DiscoverySource::KnownDirectory,
        )
        .unwrap();
        let json = serde_json::to_value(&installation).unwrap();
        assert_eq!(json["id"], serde_json::json!("det-basalt-0123456789abcdef"));
        assert_eq!(json["engineId"], serde_json::json!("basalt"));
        assert_eq!(
            json["exePath"],
            serde_json::json!("C:\\IA-Local\\Engines\\basalt-v0.5.7-windows-x64\\bin\\basalt.exe")
        );
        assert_eq!(json["version"], serde_json::json!(null));
        assert_eq!(json["versionBasis"], serde_json::json!("unknown"));
        assert_eq!(json["platform"], serde_json::json!(null));
        assert_eq!(json["verification"], serde_json::json!("notChecked"));
        assert_eq!(json["compatibility"], serde_json::json!("unknown"));
        assert_eq!(json["source"], serde_json::json!("knownDirectory"));
    }

    #[test]
    fn compatibilidad_de_formatos_con_disciplina_de_evidencia() {
        let registry = EngineRegistry::builtin();
        let basalt = registry.get(&basalt_id()).unwrap();
        // Formato verificado de Basalt: soportado.
        assert_eq!(
            basalt.format_support(&ModelFormat::Basalt),
            CapabilitySupport::Supported
        );
        // GGUF sin evidencia en ninguna dirección: desconocido, JAMÁS
        // «no soportado» inventado.
        assert_eq!(
            basalt.format_support(&ModelFormat::Gguf),
            CapabilitySupport::Unknown
        );
        // El formato se deriva de la extensión sin abrir el archivo.
        assert_eq!(
            ModelFormat::from_path(Path::new("modelo.basalt")),
            ModelFormat::Basalt
        );
        assert_eq!(
            ModelFormat::from_path(Path::new("MODELO.BASALT")),
            ModelFormat::Basalt
        );
        assert_eq!(
            ModelFormat::from_path(Path::new("modelo.gguf")),
            ModelFormat::Gguf
        );
        assert_eq!(
            ModelFormat::from_path(Path::new("modelo.bin")),
            ModelFormat::Other("bin".into())
        );
        assert_eq!(
            ModelFormat::from_path(Path::new("sin-extension")),
            ModelFormat::Other(String::new())
        );
        // El artefacto no depende de ninguna instalación: su compatibilidad
        // se consulta contra la definición del motor.
        let artifact = ModelArtifact::from_path("C:\\modelos\\qwen.basalt");
        assert_eq!(
            artifact.format_support(basalt),
            CapabilitySupport::Supported
        );
        let gguf = ModelArtifact::from_path("C:\\modelos\\qwen.gguf");
        assert_eq!(gguf.format_support(basalt), CapabilitySupport::Unknown);
    }

    #[test]
    fn capacidades_desconocidas_no_se_inventan() {
        let registry = EngineRegistry::builtin();
        let basalt = registry.get(&basalt_id()).unwrap();
        // La única «no soportada» de Basalt tiene evidencia positiva: la
        // limitación de cancelación declarada desde T0.I6-C.
        assert_eq!(
            basalt.capabilities.remote_cancel_confirmation,
            CapabilitySupport::NotSupported
        );
        // Lo demás con evidencia es soportado; lo que no, desconocido.
        assert_eq!(
            basalt.capabilities.chat_inference,
            CapabilitySupport::Supported
        );
        assert_eq!(
            basalt.capabilities.runtime_model_loading,
            CapabilitySupport::Unknown
        );
        // Plataformas: Windows verificado; fuera de la lista verificada hay
        // «desconocido», nunca «no soportado».
        assert_eq!(
            basalt.platform_support(Platform::Windows),
            CapabilitySupport::Supported
        );
        let unknown_platforms = planned_definition("x", "X");
        assert_eq!(
            unknown_platforms.platform_support(Platform::Windows),
            CapabilitySupport::Unknown
        );
    }

    #[test]
    fn el_dto_serializa_en_camelcase_estable() {
        // Fija la forma que consume el frontend (`src/lib/engineRegistry.ts`):
        // camelCase, estados como códigos cerrados y formato etiquetado.
        let definition = EngineRegistry::builtin()
            .list()
            .find(|d| d.id == basalt_id())
            .cloned()
            .expect("Basalt registrado");
        let json = serde_json::to_value(&definition).unwrap();
        assert_eq!(json["id"], serde_json::json!("basalt"));
        assert_eq!(json["displayName"], serde_json::json!("Basalt"));
        assert_eq!(json["integration"], serde_json::json!("functional"));
        assert_eq!(json["platforms"][0], serde_json::json!("windows"));
        assert_eq!(
            json["modelFormats"][0],
            serde_json::json!({"kind": "basalt"})
        );
        assert_eq!(
            json["capabilities"]["modelListing"],
            serde_json::json!("supported")
        );
        assert_eq!(
            json["capabilities"]["remoteCancelConfirmation"],
            serde_json::json!("notSupported")
        );
        assert_eq!(
            json["verifiedVersions"][0]["version"],
            serde_json::json!("0.5.7")
        );
        // T3b 4b-3 (D6 A): texto con código, ya no una frase.
        assert!(json["verifiedVersions"][0]["whatWasVerified"]["code"].is_string());
        // Una capacidad desconocida viaja como «unknown».
        assert_eq!(
            json["capabilities"]["runtimeModelLoading"],
            serde_json::json!("unknown")
        );
    }

    #[test]
    fn el_comando_engines_list_devuelve_el_registro_completo() {
        let listed = engines_list();
        let ids: Vec<&str> = listed.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec!["basalt", "strata", "llama-cpp"]);
        // La lista entera es serializable (contrato IPC).
        let json = serde_json::to_value(&listed).unwrap();
        assert!(json.is_array() && json.as_array().unwrap().len() == 3);
    }
}
