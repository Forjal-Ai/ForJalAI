//! Preparación del entorno de Python de los motores (T1.5B).
//!
//! # Qué es
//!
//! La preparación de las dependencias `appManaged` del manifiesto de una
//! instalación HECHA POR LA APP (con recibo válido): crear la `.venv` con el
//! Python base detectado del equipo, instalar `requirements.txt` en ella y
//! verificar. Es la primera capa de la app que ejecuta programas que no son
//! el motor (el Python del equipo y el pip de la venv), por lo que se hace
//! con el máximo control:
//!
//! - **Solo instalaciones de la app**: se localiza por recibo
//!   (`.forjalai-install.json`) y su ruta se valida
//!   ESTRUCTURALMENTE (`<raíz>/<motor>/<versión>`). Las instalaciones del
//!   usuario (p. ej. `C:\IA-Local\Engines`) NUNCA se tocan (`notAppManaged`).
//! - **Python base del sondeo de T1.4C**: ruta absoluta con evidencia de
//!   archivo y versión ≥ mínimo del manifiesto. Nunca el alias de la
//!   Microsoft Store (ya excluido por el sondeo), nunca `py` sin ruta, nunca
//!   un intérprete que no esté en los hechos del sistema. Si no hay Python
//!   base válido, NO se ejecuta nada: la preparación se rechaza con
//!   `pythonBaseMissing` y la orientación «Instala Python … o posterior
//!   desde su página oficial».
//! - **Ejecución SIEMPRE por la capa de procesos** (`crate::processes`): Job
//!   Object con kill-on-close, captura de stdout/stderr, sin shell y con los
//!   argumentos como vector separado. La capa «de tarea»
//!   ([`crate::processes::task`]) añade plazos (total e INACTIVIDAD),
//!   cancelación colaborativa, tope de salida conservada y observador de
//!   salida en flujo sobre la MISMA creación nativa.
//! - **Entorno del hijo SANEADO por lista permitida**: solo se conservan las
//!   variables del equipo necesarias para Python/pip (`SYSTEMROOT`, `PATH`,
//!   `TEMP`, … + proxies de red si existen) y se fija `PYTHONNOUSERSITE=1`;
//!   las entradas heredadas con nombre inválido (vacío, NUL o `=` —las
//!   ocultas `=C:` de Windows—) se omiten y se declaran por nombre (ver
//!   [`sanitized_environment`]).
//! - **Comprobación de uso**: si el supervisor ejecuta un motor de la carpeta
//!   o un perfil guardado apunta a ella, se rechaza con `inUse` (la MISMA
//!   política que la desinstalación de T1.5A).
//! - **UNA sola operación de motor a la vez**: instalación (T1.5A) o
//!   preparación (T1.5B), con la plaza compartida [`super::operation`].
//!
//! # Los comandos exactos (todas las rutas absolutas, construidas por Rust)
//!
//! 1. `<python_base> -m venv <instalación>\.venv`
//! 2. `<instalación>\.venv\Scripts\python.exe -m pip install --isolated
//!    --no-input --disable-pip-version-check --only-binary=:all:
//!    --index-url https://pypi.org/simple --timeout 60 -r
//!    <instalación>\requirements.txt`
//! 3. `<instalación>\.venv\Scripts\python.exe -m pip check`
//!
//! Justificación de cada opción de pip (en especial):
//! - `--only-binary=:all:`: evita compilar paquetes desde código fuente.
//!   Compilar ejecutaría código arbitrario (setup.py de cualquier paquete) y
//!   exigiría compiladores en el equipo: con wheels precompiladas de la
//!   fuente oficial de paquetes no se ejecuta código de terceros más allá del
//!   propio intérprete y sus dependencias instaladas binariamente.
//! - `--isolated`: ignora la configuración de pip del usuario (variables
//!   `PIP_*`/`PYTHON*` y archivos de configuración): la instalación es
//!   reproducible y no depende de la configuración personal del equipo.
//! - `--no-input`: pip nunca pregunta (falla en vez de colgarse esperando una
//!   respuesta que nadie va a dar).
//! - `--disable-pip-version-check`: evita la comprobación de versión de pip
//!   (ruido de red sin valor para la preparación).
//! - `--index-url https://pypi.org/simple`: índice oficial fijado por la app
//!   (no se usa ningún índice configurado por el usuario). La red de pip
//!   habla DIRECTAMENTE con PyPI (fuera del cliente HTTP propio de la app:
//!   declarado en la decisión de arquitectura).
//! - `--timeout 60`: tope de red de pip por operación socket (PROVISIONAL y
//!   DECLARADO: el por defecto de pip son 15 s; 60 da margen a redes lentas
//!   sin colgar indefinidamente).
//! - NO se actualiza pip (`--upgrade pip` cambiaría la versión de la venv de
//!   forma no reproducible): la venv nace con el pip que trae el Python base.
//!   Si la instalación falla por un pip demasiado antiguo, se DECLARA con un
//!   mensaje claro (la app no lo actualiza: reproducibilidad).
//!
//! # Fases, marcador, integridad y verificación final
//!
//! 1. `creatingEnvironment`: la `.venv` se crea DIRECTAMENTE en su destino
//!    final (las venvs NO se pueden mover: guardan rutas absolutas). Si ya
//!    existe y es VÁLIDA (T1.4C: `pyvenv.cfg` con versión ≥ mínimo +
//!    intérprete presente) Y LLEVA EL MARCADOR de la app
//!    (`.venv/.workbench-provisioned.json`) se CONSERVA; si existe pero no
//!    es válida o le falta el marcador (preparación incompleta) se retira —
//!    contenido `appManaged` de la instalación, sin seguir nunca enlaces y
//!    con los reintentos transitorios de T1.5A— y se crea una nueva.
//! 2. `installingPackages`: `pip install` de `requirements.txt` en la venv
//!    (SIN tope total: su duración legítima depende de la red; CON tope de
//!    INACTIVIDAD —5 min sin ninguna salida— y `--timeout` de red de pip).
//!    El conteo de paquetes «X de Y» sale de la salida REAL de pip
//!    (líneas «Collecting …») contrastado con los requisitos fijados del
//!    `requirements.txt`; si no se puede contar, no se inventan números.
//! 3. `verifyingEnvironment`: `pip check` en la venv + se escribe el MARCADOR
//!    `.venv/.workbench-provisioned.json` (versión del Python base, fecha,
//!    resultado de `pip check`, hash SHA-256 de `requirements.txt`) + se REPITE
//!    la comprobación de dependencias de T1.4C contra la instalación (el MISMO
//!    chequeo que ve la interfaz; es de solo lectura y necesita VER el
//!    marcador para declarar la preparación completa). Si la repetición
//!    fallara, la venv —marcador incluido— se retira con el fallo.
//!    Solo si TODO pasa, la instalación queda «Lista para usarse» (`ready`);
//!    si faltan componentes `userAction` (p. ej. las bibliotecas CUDA), se
//!    declara cuánto falta (nunca se afirma «lista» sobre lo que no se
//!    verificó).
//!
//! # Integridad ante fallos y cancelación
//!
//! Si algo falla o se cancela DESPUÉS de que esta ejecución creó o modificó
//! la `.venv`: se termina el árbol de procesos (Job Object), se BORRA la
//! `.venv` entera (sin seguir enlaces, con los reintentos transitorios de
//! T1.5A) y la instalación queda «Falta preparar N componentes». NUNCA
//! queda una venv a medias que parezca válida. Un fallo ANTES de tocar la
//! `.venv` (Python base, espacio, uso, manifiesto) no toca nada.
//!
//! # Plataformas
//!
//! Implementación real en Windows (la capa de procesos solo tiene
//! implementación allí). En Linux/macOS: error declarado `unsupportedPlatform`
//! (sin implementaciones a medias); los comandos y las rutas `bin/` de Unix
//! quedan modelados en el código ([`super::config::venv_python_rel`]) para el
//! futuro, pero sin ejecutarse.
//!
//! # Flujo continuo
//!
//! Al terminar la instalación de T1.5A, la preparación empieza sola como
//! fases más de la misma operación (mismo token de cancelación y mismo canal
//! de progreso: `creatingEnvironment`/`installingPackages`/
//! `verifyingEnvironment`). El botón «Preparar» de la interfaz
//! (`engine_prepare`) repite la preparación para instalaciones de la app que
//! quedaron a medias (fallo o cancelación) o incompletas (`.venv` sin
//! marcador).
//!
//! # Límites declarados (provisionales)
//!
//! - Plazos por fase ([`PrepareTimeouts`]): la creación de la venv y
//!   `pip check` son locales (tope total de 3 min); `pip install` NO tiene
//!   tope total pero sí inactividad (5 min sin salida). El `--timeout` de
//!   red de pip son 60 s por operación. Se revisarán con las ejecuciones
//!   reales.
//! - Espacio: antes de empezar se compara el disco libre del volumen con una
//!   estimación DECLARADA provisional (2 GiB para la venv y sus paquetes) →
//!   `insufficientSpace`. Espacio desconocido NO bloquea (misma política que
//!   T1.5A).
//! - La salida conservada de cada ejecución está acotada
//!   (`processes::task`): lo excedente se declara truncado, nunca se oculta.
//! - Los hechos del sistema (Python base) son los del resolvedor compartido
//!   (mismo criterio que la instalación de T1.5A).
//! - La preparación de una instalación YA preparada (marcador válido) vuelve
//!   a ejecutar pip (rápido: «Requirement already satisfied») y re-verifica;
//!   la `.venv` válida no se destruye salvo que la ejecución falle después.
//! - El conteo de paquetes es best-effort sobre la salida de pip (solo se
//!   cuentan los requisitos DIRECTOS fijados que pip reporta «Collecting»):
//!   si pip no los reporta, no se muestran números (nunca se inventan).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::State;

use super::config;
use super::dependencies::{self, InstallationDependencyReport};
use super::install::{self, InstallError};
use super::manifest::{DependencyCheck, EngineManifest, ProvisionKind, RequirementKind};
use super::operation::{OperationGate, OperationKind};
use super::system_facts::{PythonBaseCandidate, SystemFacts};
use crate::processes::error::ProcessError;
use crate::processes::{SpawnOptions, TaskRequest, TaskResult, run_task_process};
use crate::system::cache::SystemFactsCache;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Epoch ms actual (mismo criterio que el instalador de T1.5A).
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Fases, progreso y observador
// ---------------------------------------------------------------------------

/// Fase de la preparación del entorno Python (lo que ve la interfaz).
/// Códigos estables (camelCase): `creatingEnvironment`, `installingPackages`,
/// `verifyingEnvironment` —y desde T1.7A, `updatingEngine` (la preparación
/// del motor de Strata: una sola fase, el comando documentado bajo
/// supervisor)—.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreparePhase {
    /// Creación (o conservación de la completa) de la `.venv` con el Python
    /// base detectado.
    CreatingEnvironment,
    /// Instalación de `requirements.txt` en la venv (`pip install`).
    InstallingPackages,
    /// Verificación final: `pip check` en la venv + repetición de la
    /// comprobación de dependencias de T1.4C + marcador.
    VerifyingEnvironment,
    /// Strata (T1.7A): actualización del motor (`strata update`, comando
    /// documentado bajo supervisor): descarga el motor para la GPU de este
    /// equipo, lo verifica y cambia al nuevo —NUNCA arranca un modelo—. Es
    /// la ÚNICA fase de la preparación de Strata (el Terminal trae su propio
    /// runtime: no hay venv ni requirements que preparar).
    UpdatingEngine,
}

/// Actualización de progreso de una preparación en curso (DTO del
/// `tauri::ipc::Channel` de `engine_prepare` y de la instantánea de
/// `engine_prepare_status`). La fase siempre viaja; el conteo de paquetes
/// («X de Y») SOLO cuando la salida REAL de pip permite contarlo (requisitos
/// directos fijados ya reportados «Collecting» por pip): `None` = sin
/// números (jamás se inventan).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareProgressDto {
    pub phase: PreparePhase,
    /// Paquetes directos fijados ya recogidos por pip (`None` = sin dato).
    pub packages_collected: Option<u32>,
    /// Total de paquetes directos fijados en `requirements.txt`
    /// (`None` = sin dato o cero).
    pub packages_total: Option<u32>,
}

/// Quién recibe el progreso de la preparación (frontera inyectable: el flujo
/// continuo lo mapifica a las fases de la instalación de T1.5A; el comando
/// independiente lo envía por su canal).
pub trait PrepareObserver: Send + Sync {
    fn progress(&self, progress: PrepareProgressDto);
}

// ---------------------------------------------------------------------------
// Errores de la preparación
// ---------------------------------------------------------------------------

/// Error de la preparación, con código estable y mensaje legible en español.
/// La preparación NUNCA deja a la instalación en un estado que la interfaz
/// pueda leer como «lista» sin verificación: todo fallo se declara.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrepareError {
    /// La instalación NO es hecha por la app (sin recibo válido): las
    /// instalaciones del usuario no se tocan nunca.
    NotAppManaged(String),
    /// No hay Python base válido en el equipo (ruta absoluta con evidencia de
    /// archivo y versión ≥ mínimo del manifiesto): NO se ejecuta nada. El
    /// mensaje orienta sin enlaces («Instala Python … o posterior desde su
    /// página oficial»).
    PythonBaseMissing(UiText),
    /// La instalación está EN USO (el supervisor ejecuta un motor de esa
    /// carpeta o un perfil guardado apunta a ella): modificar su `.venv` con
    /// un motor en ejecución no es seguro. El mensaje detalla qué la usa.
    InUse(UiText),
    /// La instalación queda fuera del ámbito autorizado.
    OutsideScope(UiText),
    /// La preparación fue cancelada (token colaborativo activado).
    Cancelled,
    /// Ya hay OTRA operación de motor en curso (instalación o preparación):
    /// esta app hace UNA sola operación a la vez (plaza compartida
    /// [`super::operation`]; no se encolan ni se sustituyen). El parámetro
    /// describe honestamente qué ocupa la plaza.
    OperationInProgress(UiText),
    /// La creación de la `.venv` falló: el Python base no pudo crearla o la
    /// venv resultante no tiene la forma esperada. `detail` lleva el código de
    /// salida y la salida acotada de la ejecución.
    VenvCreationFailed { detail: UiText },
    /// La instalación de `requirements.txt` falló (`pip install`). `detail`
    /// lleva el código de salida y la salida acotada (el mensaje de pip).
    PackageInstallFailed { detail: UiText },
    /// El índice oficial no publica wheels precompiladas para las
    /// dependencias fijadas (detectado en la salida de pip: «no matching
    /// distribution»): la app NO compila paquetes desde código fuente.
    NoBinaryWheel { detail: UiText },
    /// No hay conexión disponible para descargar desde el índice oficial
    /// (detectado en la salida de pip; best-effort declarado).
    NetworkUnavailable { detail: UiText },
    /// Una fase agotó su plazo de INACTIVIDAD (sin salida durante su plazo) y
    /// la capa de tarea terminó al proceso.
    InactivityTimeout { phase: PreparePhase },
    /// Una fase agotó su plazo TOTAL (creación de la venv / `pip check`) y la
    /// capa de tarea terminó al proceso.
    Timeout { phase: PreparePhase },
    /// El espacio libre del volumen de destino no alcanza para la estimación
    /// DECLARADA provisional (2 GiB para la venv y sus paquetes): la
    /// preparación no procede (no se ejecuta nada).
    InsufficientSpace(UiText),
    /// La plataforma no tiene implementación de la capa de procesos (T1.5B:
    /// solo Windows): error declarado, sin implementaciones a medias.
    UnsupportedPlatform(UiText),
    /// La verificación de la venv falló (`pip check`: dependencias rotas o
    /// en conflicto). `detail` lleva el código de salida y la salida acotada.
    PipCheckFailed { detail: UiText },
    /// El proceso no pudo lanzarse (error de la capa nativa de procesos).
    SpawnFailed(UiText),
    /// Fallo de almacenamiento/lectura de la preparación (archivos, venv
    /// anterior, marcador, recibo…).
    Storage(UiText),
    /// El manifiesto del motor no declara la preparación esperada
    /// (dependencias `appManaged` de Python con un esquema incompleto): se
    /// declara, nunca se improvisa.
    ManifestIncomplete(UiText),
    /// Strata (T1.7A): la actualización del motor (`strata update`, comando
    /// documentado bajo supervisor) terminó con un código de salida de
    /// rechazo o fallo. `exit_code` es el código del actualizador (0 hecho,
    /// 5 rechazado, 6 fallido, 7 hay un motor sirviendo, 130 detenido —
    /// UPDATES.md—) y `detail` lleva la salida acotada (el mensaje llano lo
    /// compone [`super::strata::update_exit_failure`]: el código documentado
    /// nunca se traduce a jerga).
    StrataUpdateFailed { exit_code: u32, detail: UiText },
    /// Strata (T1.7A): la instalación NO trae el runtime incluido del
    /// Terminal (`python\python.exe` + `strata.py`, disposición documentada
    /// del paquete): NO se ejecuta nada. El mensaje orienta a reinstalar el
    /// paquete desde el catálogo (sin enlaces).
    BundledRuntimeMissing(UiText),
    /// Fallo interno no clasificable.
    Internal(UiText),
}

impl PrepareError {
    /// Código estable (camelCase) para que la interfaz diferencie el fallo.
    pub fn code(&self) -> String {
        match self {
            Self::NotAppManaged(_) => "notAppManaged".to_string(),
            Self::PythonBaseMissing(_) => "pythonBaseMissing".to_string(),
            Self::InUse(_) => "inUse".to_string(),
            Self::OutsideScope(_) => "outsideScope".to_string(),
            Self::Cancelled => "cancelled".to_string(),
            Self::OperationInProgress(_) => "operationInProgress".to_string(),
            Self::VenvCreationFailed { .. } => "venvCreationFailed".to_string(),
            Self::PackageInstallFailed { .. } => "packageInstallFailed".to_string(),
            Self::NoBinaryWheel { .. } => "noBinaryWheel".to_string(),
            Self::NetworkUnavailable { .. } => "networkUnavailable".to_string(),
            Self::InactivityTimeout { .. } => "inactivityTimeout".to_string(),
            Self::Timeout { .. } => "timeout".to_string(),
            Self::InsufficientSpace(_) => "insufficientSpace".to_string(),
            Self::UnsupportedPlatform(_) => "unsupportedPlatform".to_string(),
            Self::PipCheckFailed { .. } => "pipCheckFailed".to_string(),
            Self::SpawnFailed(_) => "spawnFailed".to_string(),
            Self::Storage(_) => "storageError".to_string(),
            Self::ManifestIncomplete(_) => "manifestIncomplete".to_string(),
            Self::StrataUpdateFailed { .. } => "updateFailed".to_string(),
            Self::BundledRuntimeMissing(_) => "bundledRuntimeMissing".to_string(),
            Self::Internal(_) => "internalError".to_string(),
        }
    }
}

impl PrepareError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::NotAppManaged(id) => {
                UiText::new("prepare.error.notAppManaged").text("id", id.to_string())
            }
            Self::PythonBaseMissing(guidance) => guidance.clone(),
            Self::InUse(detail) => UiText::new("prepare.error.inUse").ui("detail", detail.clone()),
            Self::OutsideScope(reason) => {
                UiText::new("prepare.error.outsideScope").ui("reason", reason.clone())
            }
            Self::Cancelled => UiText::new("prepare.error.cancelled"),
            Self::OperationInProgress(occupant) => {
                UiText::new("prepare.error.inProgress").ui("occupant", occupant.clone())
            }
            Self::VenvCreationFailed { detail } => {
                UiText::new("prepare.error.venvCreation").ui("detail", detail.clone())
            }
            Self::PackageInstallFailed { detail } => {
                UiText::new("prepare.error.packageInstall").ui("detail", detail.clone())
            }
            Self::NoBinaryWheel { detail } => {
                UiText::new("prepare.error.noBinaryWheel").ui("detail", detail.clone())
            }
            Self::NetworkUnavailable { detail } => {
                UiText::new("prepare.error.network").ui("detail", detail.clone())
            }
            Self::InactivityTimeout { phase } => {
                UiText::new("prepare.error.inactivity").ui("phase", phase_label(*phase))
            }
            Self::Timeout { phase } => {
                UiText::new("prepare.error.timeout").ui("phase", phase_label(*phase))
            }
            Self::InsufficientSpace(detail) => {
                UiText::new("prepare.error.insufficientSpace").ui("detail", detail.clone())
            }
            Self::UnsupportedPlatform(reason) => {
                UiText::new("prepare.error.unsupportedPlatform").ui("reason", reason.clone())
            }
            Self::PipCheckFailed { detail } => {
                UiText::new("prepare.error.pipCheck").ui("detail", detail.clone())
            }
            Self::SpawnFailed(reason) => {
                UiText::new("prepare.error.spawn").ui("reason", reason.clone())
            }
            Self::Storage(reason) => {
                UiText::new("prepare.error.storage").ui("reason", reason.clone())
            }
            Self::ManifestIncomplete(reason) => {
                UiText::new("prepare.error.manifestIncomplete").ui("reason", reason.clone())
            }
            // Strata (T1.7A): el mensaje llano lo compone el conocimiento
            // documentado (códigos de UPDATES.md); el detalle técnico (la
            // salida acotada del actualizador) viaja en `detail`, nunca en
            // la frase llana del modo Sencillo.
            Self::StrataUpdateFailed { exit_code, detail } => {
                let phrase = super::strata::update_exit_failure(*exit_code)
                    // Código fuera del mapa documentado: se declara el código
                    // (nunca se inventa un diagnóstico).
                    .unwrap_or_else(|| UiText::new("strata.update.unexpected"));
                UiText::new("prepare.error.strataUpdate")
                    .ui("phrase", phrase)
                    .ui("detail", detail.clone())
            }
            Self::BundledRuntimeMissing(guidance) => guidance.clone(),
            Self::Internal(reason) => {
                UiText::new("prepare.error.internal").ui("reason", reason.clone())
            }
        }
    }
}

impl std::fmt::Display for PrepareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for PrepareError {}

/// Conversión desde los errores del instalador de T1.5A (la preparación
/// localiza la instalación con `locate_installation`, que los produce): una
/// instalación no localizada es «no hecha por la app» (`notAppManaged`); los
/// errores de almacenamiento se conservan y el resto se declara como fallo
/// interno con su mensaje (nunca se inventa un diagnóstico).
impl From<InstallError> for PrepareError {
    fn from(error: InstallError) -> Self {
        match error {
            InstallError::InstallationNotFound(id) => PrepareError::NotAppManaged(id),
            InstallError::Storage(reason) => PrepareError::Storage(reason),
            other => PrepareError::Internal(other.text()),
        }
    }
}

/// Etiqueta legible de una fase (para mensajes: no se muestra el código).
fn phase_label(phase: PreparePhase) -> UiText {
    match phase {
        PreparePhase::CreatingEnvironment => UiText::new("prepare.phase.creatingEnvironment"),
        PreparePhase::InstallingPackages => UiText::new("prepare.phase.installingPackages"),
        PreparePhase::VerifyingEnvironment => UiText::new("prepare.phase.verifyingEnvironment"),
        PreparePhase::UpdatingEngine => UiText::new("prepare.phase.updatingEngine"),
    }
}

// ---------------------------------------------------------------------------
// Informe, plazos y frontera de ejecución
// ---------------------------------------------------------------------------

/// Informe de una preparación completada (lo que ve la interfaz).
///
/// «Lista para usarse» (`ready`) exige TODO: las tres fases completas
/// (incluido `pip check`) Y la repetición de la comprobación de dependencias
/// de T1.4C con todas sus comprobaciones `satisfied`. Si faltan componentes
/// `userAction` (p. ej. las bibliotecas CUDA que el usuario debe tener en la
/// ruta de bibliotecas), la preparación de lo suyo está hecha pero NO se
/// afirma «lista»: se declara cuántos componentes faltan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareReport {
    /// Identificador de la instalación preparada (el del recibo).
    pub installation_id: String,
    /// Motor de la instalación.
    pub engine_id: String,
    /// Versión de la instalación.
    pub version: String,
    /// Ruta de la instalación (`<raíz>/<motor>/<versión>`).
    pub install_dir: String,
    /// Fases completadas (en orden: `creatingEnvironment`, `installingPackages`,
    /// `verifyingEnvironment`).
    pub phases_completed: Vec<PreparePhase>,
    /// T1.5B — Paquetes directos fijados que pip reportó «Collecting» durante
    /// `installingPackages` (SALIDA REAL: jamás se inventan; `None` = pip no
    /// reportó conteo contable).
    pub packages_collected: Option<u32>,
    /// T1.5B — Total de paquetes directos fijados en `requirements.txt`
    /// (`None` = sin total reconocible: nunca se inventan números).
    pub packages_total: Option<u32>,
    /// T1.5B — Comprobación de espacio del destino contra la estimación
    /// DECLARADA provisional (2 GiB): texto declarado de lo comprobado.
    /// `None` = el hecho de T1.4B no declaraba espacio libre (se Proceedó sin
    /// dato: la duda se declara en el progreso, nunca se oculta).
    pub space_check: Option<UiText>,
    /// ¿La preparación dejó la instalación «Lista para usarse»? (todas las
    /// comprobaciones de T1.4C `satisfied`; ver [`PrepareReport::dependencies`]).
    pub ready: bool,
    /// Repetición de la comprobación de dependencias de T1.4C contra la
    /// instalación ya preparada (el MISMO chequeo que ve la interfaz en
    /// «Instalaciones locales»).
    pub dependencies: InstallationDependencyReport,
    /// Epoch ms del cierre de la preparación.
    pub finished_at_ms: u64,
}

/// Plazos por fase de la preparación (PROVISIONALES Y DECLARADOS: se
/// revisarán con las ejecuciones reales; toda ejecución queda acotada).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrepareTimeouts {
    /// `<python_base> -m venv <instalación>\.venv`: plazo TOTAL (local:
    /// minutos; tope de 3 min declarado).
    pub venv: Duration,
    /// `pip install -r requirements.txt`: plazo de INACTIVIDAD (sin salida en
    /// ningún conducto durante este plazo → se aborta). SIN tope total: la
    /// duración legítima depende de la red y de las dependencias fijadas.
    pub requirements_inactivity: Duration,
    /// `pip check` en la venv: plazo TOTAL (local: minutos).
    pub verify: Duration,
}

impl Default for PrepareTimeouts {
    fn default() -> Self {
        Self {
            venv: Duration::from_secs(180),
            requirements_inactivity: Duration::from_secs(300),
            verify: Duration::from_secs(180),
        }
    }
}

/// Tope de red de pip por operación socket (`--timeout`, segundos;
/// PROVISIONAL y DECLARADO: el por defecto de pip son 15 s; 60 da margen a
/// redes lentas sin colgar indefinidamente).
pub const PIP_NETWORK_TIMEOUT_SECS: u64 = 60;

/// Estimación DECLARADA (provisional) del espacio libre necesario en el
/// volumen de destino para preparar el entorno Python (la `.venv` + las
/// wheels + su expansión): 2 GiB. Se compara con el hecho de T1.4B
/// `disk_free_bytes` ANTES de ejecutar nada; espacio desconocido NO bloquea
/// (misma política que la instalación de T1.5A).
pub const VENV_SPACE_ESTIMATE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Frontera de ejecución de tareas (inyectable para pruebas —mismo patrón que
/// `AssetDownloadTransport` (T1.5A) y `FinalStageFs`—): producción usa
/// [`RealTaskRunner`] (la capa nativa de procesos); los dobles de prueba
/// guionizan resultados SIN ejecutar nada (las pruebas nunca lanzan Python ni
/// pip reales) y registran el lanzamiento EXACTO (programa, argumentos,
/// entorno, directorio de trabajo y plazos) para verificar los contratos.
pub trait TaskRunner: Send + Sync {
    fn run(&self, request: TaskRequest) -> Result<TaskResult, ProcessError>;
}

/// Ejecutor de producción: la capa «de tarea» de procesos (Job Object con
/// kill-on-close + captura de stdout/stderr + plazos acotados).
pub struct RealTaskRunner;

impl TaskRunner for RealTaskRunner {
    fn run(&self, request: TaskRequest) -> Result<TaskResult, ProcessError> {
        run_task_process(request)
    }
}

// ---------------------------------------------------------------------------
// Qué declara el manifiesto (qué se prepara y con qué mínimos)
// ---------------------------------------------------------------------------

/// Lo que la preparación necesita del manifiesto del motor (todo derivado de
/// sus comprobaciones declaradas: sin duplicar conocimiento).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparationSpec {
    /// Versión mínima del Python base (comprobación `pythonBase`).
    pub python_min: String,
    /// Directorio de la venv relativo a la raíz de instalación
    /// (comprobación `pythonVenv.dir`).
    pub venv_rel: String,
    /// Archivo de requisitos relativo a la raíz de instalación
    /// (comprobación `pythonRequirements.file`).
    pub requirements_rel: String,
}

/// Especificación de preparación que declara el manifiesto de un motor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreparationDeclaration {
    /// El motor no declara dependencias `appManaged` de Python: no hay nada
    /// que preparar (la preparación se omite, declarado).
    Nothing,
    /// El motor declara las comprobaciones `pythonVenv` + `pythonRequirements`
    /// (`appManaged`) y el mínimo `pythonBase`: esto es lo que se prepara.
    Needed(PreparationSpec),
    /// El motor declara dependencias `appManaged` de Python pero el esquema
    /// es incompleto (falta una comprobación o su dato): fail-closed, se
    /// declara el motivo, nunca se improvisa.
    Incomplete(UiText),
}

/// Lee del manifiesto qué debe preparar la app para este motor.
///
/// Reglas (fail-closed): solo cuentan las comprobaciones `pythonVenv`/
/// `pythonRequirements` con `provision: appManaged`; el mínimo del Python
/// base sale de la comprobación `pythonBase` (cualquier `provision`: el
/// Python base lo resuelve el usuario y la app lo usa tal cual). Esquemas
/// incoherentes se declaran (`Incomplete`), nunca se rellenan a ciegas.
pub fn preparation_declaration(manifest: &EngineManifest) -> PreparationDeclaration {
    let mut venv_rel: Option<&str> = None;
    let mut requirements_rel: Option<&str> = None;
    let mut app_managed_python = false;
    for requirement in &manifest.requirements {
        if requirement.kind != RequirementKind::RuntimeDependency {
            continue;
        }
        match requirement.check.as_ref() {
            Some(DependencyCheck::PythonVenv { dir, .. }) => {
                venv_rel = Some(dir.as_str());
                if requirement.provision == Some(ProvisionKind::AppManaged) {
                    app_managed_python = true;
                }
            }
            Some(DependencyCheck::PythonRequirements { file, .. }) => {
                requirements_rel = Some(file.as_str());
                if requirement.provision == Some(ProvisionKind::AppManaged) {
                    app_managed_python = true;
                }
            }
            _ => {}
        }
    }
    if !app_managed_python {
        return PreparationDeclaration::Nothing;
    }
    let python_min = manifest
        .requirements
        .iter()
        .filter(|requirement| requirement.kind == RequirementKind::RuntimeDependency)
        .find_map(|requirement| match requirement.check.as_ref() {
            Some(DependencyCheck::PythonBase { min_version }) => Some(min_version.clone()),
            _ => None,
        });
    match (venv_rel, requirements_rel, python_min) {
        (Some(venv), Some(requirements), Some(python_min)) => {
            PreparationDeclaration::Needed(PreparationSpec {
                python_min,
                venv_rel: venv.to_string(),
                requirements_rel: requirements.to_string(),
            })
        }
        _ => PreparationDeclaration::Incomplete(UiText::new("prepare.reason.checkMissing")),
    }
}

// ---------------------------------------------------------------------------
// Python base: selección entre los hechos del sistema (T1.4C)
// ---------------------------------------------------------------------------

/// Selecciona el Python base ELEGIBLE de los hechos del sistema (T1.4C).
///
/// Elegible = ruta absoluta + versión con evidencia de archivo ≥ mínimo del
/// manifiesto. El sondeo de T1.4C ya excluye los alias de la Microsoft Store
/// (componente `WindowsApps`), los puntos de reanálisis y los archivos de 0
/// bytes; aquí solo se filtran los que no alcanzan el mínimo o no tienen
/// evidencia de versión (NUNCA se ejecuta el intérprete para averiguarla).
/// Determinismo: el PRIMERO elegible en el orden del sondeo (los directorios
/// de instalación conocidos antes que el PATH). `None` = ninguno elegible:
/// la preparación no ejecuta nada.
pub fn select_python_base(facts: &SystemFacts, min_version: &str) -> Option<PythonBaseCandidate> {
    facts
        .python_base
        .iter()
        .filter(|candidate| Path::new(&candidate.exe_path).is_absolute())
        .filter(|candidate| {
            candidate
                .version
                .as_deref()
                .and_then(|version| dependencies::version_meets(version, min_version))
                .unwrap_or(false)
        })
        .cloned()
        .next()
}

/// Orientación «Python base falta» (la MISMA que genera T1.4C para
/// `userAction`: accionable, SIN enlaces —la app no abre URLs—).
/// `pub(crate)`: la reutiliza el flujo continuo de instalación (T1.5B) para
/// declarar el mismo mensaje cuando la preparación no puede ejecutarse.
pub(crate) fn python_base_guidance(min_version: &str) -> UiText {
    UiText::new("dependency.guidance.python").text("minimum", min_version.to_string())
}

// ---------------------------------------------------------------------------
// La .venv: validez con evidencia de archivo (T1.4C), rutas derivadas y
// marcador de preparación completa
// ---------------------------------------------------------------------------

/// Ruta del intérprete de la venv (derivado compartido con los perfiles y la
/// comprobación de dependencias: `Scripts\python.exe` en Windows, `bin/python`
/// en Unix —modelado para el futuro, sin ejecutarse: la capa de procesos solo
/// tiene implementación en Windows—).
fn venv_python_path(venv_dir: &Path) -> PathBuf {
    venv_dir.join(config::venv_python_rel())
}

/// ¿La `.venv` existente es VÁLIDA para reutilizarla? Criterio de archivo
/// (el MISMO de la comprobación `pythonVenv` de T1.4C, sin ejecutar nada):
/// `pyvenv.cfg` legible con versión ≥ mínimo + intérprete presente.
/// Cualquier duda (sin cfg, versión ilegible o por debajo, intérprete
/// ausente) = no válida: la preparación la retira y crea una nueva.
fn venv_is_valid(venv_dir: &Path, min_version: &str) -> bool {
    let Some(text) = read_small_text(&venv_dir.join("pyvenv.cfg")) else {
        return false;
    };
    let Some(version) = dependencies::pyvenv_version(&text) else {
        return false;
    };
    match dependencies::version_meets(&version, min_version) {
        Some(true) => {}
        _ => return false,
    }
    let python = venv_python_path(venv_dir);
    std::fs::symlink_metadata(&python).is_ok_and(|metadata| metadata.is_file())
}

/// Lectura acotada de un archivo de texto pequeño (mismo criterio de tamaño
/// que T1.4C: `requirements.txt`/`pyvenv.cfg` ≤ 64 KiB). `None` si no existe,
/// no es archivo o excede el tope (la preparación trata todo como «no
/// verificable»: nunca se afirma validez sobre lo no legible).
fn read_small_text(path: &Path) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > dependencies::MAX_TEXT_FILE_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Marcador de preparación COMPLETA (T1.5B): `.venv/.workbench-provisioned.json`.
/// Lo escribe la app tras `pip check` y ANTES de la repetición de T1.4C (esta
/// última es de solo lectura y —desde el fix 2— la comprobación de
/// dependencias declara «preparación incompleta» las `.venv` de la app SIN
/// marcador: la preparación verificada necesita que el marcador exista para
/// que el informe final la declare completa; si la repetición fallara, la
/// venv —marcador incluido— se retira con el fallo). En instalaciones de la
/// app, una `.venv` SIN marcador (o con marcador inválido) se considera
/// INCOMPLETA: la comprobación de dependencias lo declara y «Preparar» la
/// borra y la rehace.
pub const MARKER_FILE_NAME: &str = ".workbench-provisioned.json";
/// Versión de esquema del marcador (versionado como el resto de contratos).
pub const MARKER_SCHEMA_VERSION: u32 = 1;

/// Contenido del marcador (esquema versionado, camelCase,
/// `deny_unknown_fields`: un marcador de otra forma es «no marcado»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProvisionMarker {
    /// Versión de esquema (debe ser [`MARKER_SCHEMA_VERSION`]).
    pub schema_version: u32,
    /// Versión del Python base usada (evidencia de archivo de T1.4C).
    pub python_version: String,
    /// Epoch ms de la preparación completada (fecha).
    pub provisioned_at_ms: u64,
    /// Resultado de `pip check` en la venv (solo se escribe «passed»: el
    /// marcador solo se escribe si la verificación pasó).
    pub pip_check: String,
    /// Hash SHA-256 de `requirements.txt` (`sha256:<64 hex>`): detecta si el
    /// archivo de requisitos cambió después de preparar.
    pub requirements_sha256: String,
}

impl ProvisionMarker {
    /// Ruta del marcador dentro de la venv.
    fn path(venv_dir: &Path) -> PathBuf {
        venv_dir.join(MARKER_FILE_NAME)
    }
}

/// ¿La venv tiene un marcador de preparación VÁLIDO (preparación completa)?
/// `pub(crate)`: lo consume la comprobación de dependencias (T1.5B, fix 2)
/// para declarar «preparación incompleta» las instalaciones de la app con una
/// `.venv` sin marcador (la app la rehace al preparar).
pub(crate) fn venv_provisioned(venv_dir: &Path) -> bool {
    read_marker(venv_dir).is_some()
}

/// Lee y VALIDA el marcador de la venv. `None` = sin marcador o marcador
/// inválido (esquema desconocido, campos vacíos o hash mal formado): una venv
/// de instalación de la app sin marcador válido es INCOMPLETA (se rehace).
fn read_marker(venv_dir: &Path) -> Option<ProvisionMarker> {
    let text = read_small_text(&ProvisionMarker::path(venv_dir))?;
    let marker: ProvisionMarker = serde_json::from_str(&text).ok()?;
    if marker.schema_version != MARKER_SCHEMA_VERSION {
        return None;
    }
    if marker.python_version.trim().is_empty() || marker.pip_check != "passed" {
        return None;
    }
    let Some(hex) = marker.requirements_sha256.strip_prefix("sha256:") else {
        return None;
    };
    if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(marker)
}

/// Escribe el marcador de preparación completa (al final de TODO con éxito).
fn write_marker(
    venv_dir: &Path,
    python_version: &str,
    requirements_sha256: &str,
) -> Result<(), PrepareError> {
    let marker = ProvisionMarker {
        schema_version: MARKER_SCHEMA_VERSION,
        python_version: python_version.to_string(),
        provisioned_at_ms: now_ms(),
        pip_check: "passed".to_string(),
        requirements_sha256: requirements_sha256.to_string(),
    };
    let text = serde_json::to_string_pretty(&marker).map_err(|error| {
        PrepareError::Storage(
            UiText::new("prepare.reason.markerNotSerialized").text("error", error.to_string()),
        )
    })?;
    std::fs::write(ProvisionMarker::path(venv_dir), text).map_err(|error| {
        PrepareError::Storage(
            UiText::new("prepare.reason.markerNotWritten").text("error", error.to_string()),
        )
    })
}

/// Hash SHA-256 de `requirements.txt` en la forma del contrato (`sha256:<64
/// hex>`). El archivo debe existir y ser legible (la fase de paquetes ya lo
/// comprobó): un fallo aquí es de almacenamiento (se declara).
fn requirements_sha256(requirements_path: &Path) -> Result<String, PrepareError> {
    let bytes = std::fs::read(requirements_path).map_err(|error| {
        PrepareError::Storage(
            UiText::new("prepare.reason.hashNotRead")
                .text("path", requirements_path.to_string_lossy().to_string())
                .text("error", error.to_string()),
        )
    })?;
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("sha256:{hex}"))
}

// ---------------------------------------------------------------------------
// Los comandos exactos (argumentos como vector separado; nunca shell)
// ---------------------------------------------------------------------------

/// Argumentos de `<python_base> -m venv <venv_dir>` (la ruta de destino es
/// absoluta; el directorio de trabajo lo fija la llamada).
fn venv_args(venv_dir: &Path) -> Vec<String> {
    vec![
        "-m".to_string(),
        "venv".to_string(),
        venv_dir.to_string_lossy().into_owned(),
    ]
}

/// Índice oficial de paquetes fijado por la app (no se usa ninguno
/// configurado por el usuario: `--isolated` + `--index-url` explícito).
const PYPI_INDEX_URL: &str = "https://pypi.org/simple";

/// Argumentos de `<venv_python> -m pip install …` (el `requirements.txt` es
/// una ruta absoluta construida por Rust). Justificación de cada opción en la
/// cabecera del módulo.
fn pip_install_args(requirements_path: &Path) -> Vec<String> {
    vec![
        "-m".to_string(),
        "pip".to_string(),
        "install".to_string(),
        // Ignora la configuración de pip del usuario (reproducible).
        "--isolated".to_string(),
        // Nunca pregunta: falla en vez de colgarse esperando respuesta.
        "--no-input".to_string(),
        // Sin comprobación de versión de pip (ruido de red sin valor).
        "--disable-pip-version-check".to_string(),
        // Solo wheels precompiladas: nunca compilar código fuente de
        // terceros (ejecutaría código arbitrario y exigiría compiladores).
        "--only-binary=:all:".to_string(),
        // Índice oficial fijado por la app.
        "--index-url".to_string(),
        PYPI_INDEX_URL.to_string(),
        // Tope de red de pip por operación socket (declarado provisional).
        "--timeout".to_string(),
        PIP_NETWORK_TIMEOUT_SECS.to_string(),
        "-r".to_string(),
        requirements_path.to_string_lossy().into_owned(),
    ]
}

/// Argumentos de `<venv_python> -m pip check` (verificación de la venv).
fn pip_check_args() -> Vec<String> {
    vec!["-m".to_string(), "pip".to_string(), "check".to_string()]
}

/// Detalle legible del resultado de una ejecución fallida (código de salida +
/// salida acotada de stderr/stdout; lo truncado se DECLARA, nunca se oculta).
fn execution_detail(result: &TaskResult) -> UiText {
    let mut parts = vec![exit_code_part(result.exit_code)];
    for (label, text, truncated) in [
        ("stderr", result.stderr.trim(), result.stderr_truncated),
        ("stdout", result.stdout.trim(), result.stdout_truncated),
    ] {
        if text.is_empty() {
            continue;
        }
        let part = if truncated {
            UiText::new("task.output.streamTruncated")
        } else {
            UiText::new("task.output.stream")
        };
        parts.push(part.text("label", label).text("text", text));
    }
    UiText::new("task.output.detail").list("parts", parts)
}

/// Código de salida de una ejecución (lo comparte la descarga de Strata).
pub(super) fn exit_code_part(exit_code: Option<u32>) -> UiText {
    match exit_code {
        Some(code) => UiText::new("task.output.exitCode").int("code", code),
        None => UiText::new("task.output.noExitCode"),
    }
}

// ---------------------------------------------------------------------------
// Clasificación del fallo de `pip install` y conteo de paquetes
// ---------------------------------------------------------------------------

/// Clasificación best-effort del fallo de `pip install` a partir de su salida
/// (DECLARADO: patrones reconocibles de los mensajes de pip; si nada casa, se
/// declara el fallo genérico con la salida real).
enum PipFailureKind {
    /// El índice oficial no publica wheels para las dependencias fijadas
    /// («no matching distribution» / «could not find a version»).
    NoBinaryWheel,
    /// Sin conexión disponible (mensajes de red reconocibles de pip/urllib3).
    NetworkUnavailable,
    /// El pip de la instalación es demasiado antiguo (la app NO lo actualiza:
    /// reproducibilidad): mensaje claro declarándolo.
    PipTooOld,
    /// Fallo no clasificable: se declara genérico con la salida real.
    Generic,
}

fn classify_pip_failure(output: &str) -> PipFailureKind {
    let lower = output.to_ascii_lowercase();
    const NETWORK_PATTERNS: &[&str] = &[
        // Cada reintento, sea cual sea el motivo.
        "after connection broken by",
        "failed to connect to",
        "didn't respond within",
        "could not fetch url",
        "max retries exceeded",
        "failed to establish a new connection",
        "readtimeouterror",
        "connectionerror",
        "name or service not known",
        "network is unreachable",
        "connection reset",
        "connection aborted",
        "certificate verification failed",
        "getaddrinfo",
        "timed out",
    ];
    let network = NETWORK_PATTERNS
        .iter()
        .any(|pattern| lower.contains(pattern));
    // Sin Internet, pip también acaba con «no matching distribution»: no vio
    // ninguna versión. Si vio alguna, el índice contestó, aunque a la segunda.
    let unseen = network && lower.contains("(from versions: none)");
    if !unseen
        && (lower.contains("no matching distribution")
            || lower.contains("could not find a version that satisfies"))
    {
        return PipFailureKind::NoBinaryWheel;
    }
    if network {
        return PipFailureKind::NetworkUnavailable;
    }
    if lower.contains("too old")
        || lower.contains("upgrade pip")
        || lower.contains("newer version of pip")
        || lower.contains("you are using pip version")
    {
        return PipFailureKind::PipTooOld;
    }
    PipFailureKind::Generic
}

/// Contador de paquetes sobre la salida EN FLUJO de `pip install` (T1.5B):
/// cuenta los requisitos DIRECTOS fijados en `requirements.txt` que pip
/// reporta «Collecting <nombre>…» (las dependencias TRANSITIVAS no cuentan:
/// el total son los requisitos fijados del archivo, un hecho REAL y
/// declarado). El total es el número de requisitos reconocibles del
/// `requirements.txt` (0 = sin números: nunca se inventan).
struct PipPackageCounter {
    /// Nombres normalizados (PEP 503) de los requisitos directos fijados.
    wanted: HashSet<String>,
    /// Los que pip ya reportó «Collecting».
    collected: HashSet<String>,
    /// Fragmento de línea pendiente (los bytes pueden partir líneas/UTF-8).
    buffer: Vec<u8>,
}

impl PipPackageCounter {
    fn new(requirements_text: Option<&str>) -> Self {
        let wanted: HashSet<String> = match requirements_text {
            Some(text) => dependencies::parse_requirements_text(text)
                .into_iter()
                .filter_map(|line| line.normalized_name)
                .collect(),
            None => HashSet::new(),
        };
        Self {
            wanted,
            collected: HashSet::new(),
            buffer: Vec::new(),
        }
    }

    /// ¿Hay total declarable (requisitos directos reconocibles)?
    fn has_total(&self) -> bool {
        !self.wanted.is_empty()
    }

    /// Alimenta un trozo de bytes CRUDOS (puede partir líneas o UTF-8).
    /// Devuelve el estado actual `(recogidos, total)`; el llamante solo
    /// notifica al observador cuando cambia.
    fn push(&mut self, bytes: &[u8]) -> (u32, u32) {
        self.buffer.extend_from_slice(bytes);
        // Líneas completas (LF o CRLF): se procesan; el fragmento pendiente
        // se conserva para el siguiente trozo.
        while let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let mut line: Vec<u8> = self.buffer.drain(..=position).collect();
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            self.process_line(&String::from_utf8_lossy(&line));
        }
        // Válvula de seguridad: una línea que nunca termina no puede crecer
        // sin cota (best-effort declarado: el fragmento se descarta).
        if self.buffer.len() > dependencies::MAX_TEXT_FILE_BYTES as usize {
            self.buffer.clear();
        }
        (self.collected.len() as u32, self.wanted.len() as u32)
    }

    /// Procesa una línea de pip. Dos formas cuentan como paquete resuelto
    /// (T1.6: al repetir una preparación, pip no vuelve a decir «Collecting»
    /// de lo ya instalado y el contador se quedaba en «0 de N» aunque todo
    /// esté instalado):
    /// - «Collecting <nombre>…» — el paquete se está descargando/preparando;
    /// - «Requirement already satisfied: <nombre>…» — el requisito ya está
    ///   cumplido (paquete resuelto).
    /// El nombre es el token inicial hasta un separador de especificador
    /// (`=<>!~[(`) o espacio; solo cuentan los nombres que están en los
    /// requisitos fijados (`wanted`).
    fn process_line(&mut self, line: &str) {
        let spec = if let Some(spec) = line.strip_prefix("Collecting ") {
            spec
        } else if let Some(spec) = line.strip_prefix("Requirement already satisfied: ") {
            spec
        } else {
            return;
        };
        let name = spec
            .split(|c: char| matches!(c, '=' | '<' | '>' | '!' | '~' | '[' | '(' | ' '))
            .next()
            .unwrap_or_default()
            .trim();
        if name.is_empty() {
            return;
        }
        let normalized = dependencies::normalize_package_name(name);
        if self.wanted.contains(&normalized) {
            self.collected.insert(normalized);
        }
    }
}

// ---------------------------------------------------------------------------
// Entorno del hijo SANEADO (T1.5B)
// ---------------------------------------------------------------------------

/// Lista PERMITIDA de variables del entorno heredado que el hijo PUEDE
/// recibir (T1.5B — corrección del fallo real de la validación manual): en
/// vez de heredar TODO el entorno del progenitor y excluir unos pocos, solo
/// se conservan las necesarias para que Python/pip funcionen. El enfoque
/// anterior (heredar + excluir `PYTHONHOME`/`PYTHONPATH`/`PYTHONSTARTUP`/
/// `PIP_*`/`VIRTUAL_ENV`) DEJABA COLARSE cualquier otra entrada heredada,
/// incluidas las de nombre INVÁLIDO para el bloque de `CreateProcessW` —las
/// variables ocultas de Windows cuyo nombre contiene `=` (p. ej. `=C:` o
/// `=ExitCode`, que cmd.exe crea)—; `processes::windows::to_env_block` las
/// rechaza y el lanzamiento abortaba con `spawnFailed` (aunque la preparación
/// no las necesitara). Con la lista permitida la clase entera de fallo
/// desaparece: solo se conserva lo listado y todo lo demás se omite.
///
/// Se conserva (comparación insensible a mayúsculas: Windows no distingue en
/// los nombres de variable):
/// - Sistema base: `SYSTEMROOT`, `WINDIR`, `COMSPEC`, `PATHEXT`, `PATH`,
///   `TEMP`, `TMP`, `USERPROFILE`, `HOMEDRIVE`, `HOMEPATH`, `APPDATA`,
///   `LOCALAPPDATA`, `PROGRAMDATA`, `NUMBER_OF_PROCESSORS`,
///   `PROCESSOR_ARCHITECTURE`, `OS`, `USERNAME` (el intérprete y pip los
///   necesitan para el sistema, los archivos temporales, la caché y la
///   arquitectura del equipo).
/// - Proxies de red (SOLO si existen): `HTTP_PROXY`, `HTTPS_PROXY`,
///   `NO_PROXY` (la descarga de pip respeta el proxy del equipo).
/// - `PYTHONNOUSERSITE=1` se FIJA siempre (la venv no ve los paquetes del
///   usuario).
///
/// Las entradas heredadas con nombre INVÁLIDO (vacío, con NUL o con `=`
/// interior —las ocultas de Windows—) se OMITEN y se DECLARAN por nombre en
/// stderr (nunca por valor): lo hace [`run_preparation`] una vez por
/// preparación.
///
/// `PYTHONDONTWRITEBYTECODE` NO se fija (decisión DECLARADA): la caché de
/// bytecode (`.pyc`) es el comportamiento estándar de CPython, queda dentro
/// de la venv gestionada por la app y ACELERA las importaciones posteriores
/// (el motor importa esas bibliotecas en tiempo de ejecución); fijarla
/// ralentizaría cada importación sin beneficio para la preparación.
const ENV_ALLOWLIST: &[&str] = &[
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "PATH",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "OS",
    "USERNAME",
];

/// Variables de proxy de red (pip): se conservan SOLO si existen en el
/// entorno heredado (la descarga de pip respeta el proxy del equipo).
const ENV_PROXY_ALLOWLIST: &[&str] = &["HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY"];

/// ¿Nombre de entorno válido para el bloque del hijo? (mismos criterios que
/// `processes::windows::to_env_block`: no vacío, sin NUL y sin `=` interior —
/// el formato de par `NOMBRE=valor\0` quedaría sin ambigüedad—).
fn is_valid_env_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('\0') && !name.contains('=')
}

/// ¿Nombre en la lista permitida? Comparación insensible a mayúsculas
/// (Windows no distingue en los nombres de variable).
fn is_allowed_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ENV_ALLOWLIST.contains(&upper.as_str()) || ENV_PROXY_ALLOWLIST.contains(&upper.as_str())
}

/// Sanitización por lista permitida (PURE y testeable): desde el entorno
/// heredado (`source`) produce `(el entorno del hijo, los nombres de las
/// entradas inválidas omitidas)`. El entorno del hijo contiene SOLO las
/// variables de la lista permitida (sistema base + proxies si existen) y el
/// `PYTHONNOUSERSITE=1` fijado; las entradas heredadas con nombre inválido se
/// omiten y sus nombres se declaran (nunca sus valores).
fn sanitized_environment_from(
    source: impl IntoIterator<Item = (String, String)>,
) -> (Vec<(String, String)>, Vec<String>) {
    let mut kept = Vec::new();
    let mut omitted_invalid = Vec::new();
    for (name, value) in source {
        if !is_valid_env_name(&name) {
            // Entrada inválida: se omite y se declara por nombre (nunca valor).
            omitted_invalid.push(name);
            continue;
        }
        if is_allowed_env_name(&name) {
            kept.push((name, value));
        }
        // Válida pero NO permitida: se omite (ese es el papel de la lista).
    }
    kept.push(("PYTHONNOUSERSITE".to_string(), "1".to_string()));
    (kept, omitted_invalid)
}

/// Entorno del hijo SANEADO por lista permitida (T1.5B): solo las variables
/// de [`ENV_ALLOWLIST`] (+ proxies de red si existen) y el
/// `PYTHONNOUSERSITE=1` fijado. Las entradas heredadas con nombre inválido se
/// omiten; sus nombres se declaran UNA vez por preparación en
/// [`run_preparation`] (esta función se invoca por cada lanzamiento).
///
/// `pub(crate)` (T1.7A): lo reutiliza la verificación post-extracción de
/// Strata en `install` (mismo entorno saneado + el `PYTHONUTF8=1` del
/// lanzador documentado: una sola fuente de verdad del entorno del hijo).
pub(crate) fn sanitized_environment() -> Vec<(String, String)> {
    sanitized_environment_from(std::env::vars()).0
}

// ---------------------------------------------------------------------------
// Núcleo de la preparación (independiente de Tauri para poder probarse)
// ---------------------------------------------------------------------------

/// Plan de preparación YA resuelto y con propiedad propia: todo lo que la
/// fase bloqueante necesita (mismo patrón que `InstallPlan` de T1.5A). Lo
/// construyen el comando independiente y el flujo continuo; el núcleo solo lo
/// consume (no vuelve a resolver nada).
pub struct PreparePlan {
    /// Identificador de la instalación (el del recibo).
    pub installation_id: String,
    /// Motor de la instalación.
    pub engine_id: String,
    /// Versión de la instalación.
    pub version: String,
    /// Raíz `<raíz>/<motor>/<versión>` (ámbito ya validado por el llamante).
    pub install_dir: PathBuf,
    /// Ruta del ejecutable de la instalación (entrypoint del recibo): la
    /// consume la repetición de la comprobación de T1.4C.
    pub exe_path: PathBuf,
    /// Especificación declarada por el manifiesto (mínimos + rutas relativas).
    pub spec: PreparationSpec,
    /// Python base elegido (ruta absoluta de los hechos del sistema).
    pub python_base: PathBuf,
    /// Versión del Python base elegida (evidencia de archivo de T1.4C): la
    /// registra el marcador de preparación completa.
    pub python_version: String,
    /// Hechos del sistema para la repetición de la comprobación de T1.4C.
    pub facts: SystemFacts,
    /// Observador de progreso (flujo continuo o canal independiente).
    pub observer: Option<Arc<dyn PrepareObserver>>,
    /// Token de cancelación colaborativa (`None` = no cancelable).
    pub cancel: Option<Arc<AtomicBool>>,
    /// Plazos por fase (provisionales; inyectables para pruebas).
    pub timeouts: PrepareTimeouts,
}

impl PreparePlan {
    /// Directorio de la venv (`<instalación>\<venv_rel>`).
    fn venv_dir(&self) -> PathBuf {
        self.install_dir.join(&self.spec.venv_rel)
    }

    /// Ruta del `requirements.txt` (`<instalación>\<requirements_rel>`).
    fn requirements_path(&self) -> PathBuf {
        self.install_dir.join(&self.spec.requirements_rel)
    }

    /// Ruta del intérprete de la venv.
    fn venv_python(&self) -> PathBuf {
        venv_python_path(&self.venv_dir())
    }

    fn observe(&self, phase: PreparePhase) {
        self.notify(PrepareProgressDto {
            phase,
            packages_collected: None,
            packages_total: None,
        });
    }

    fn notify(&self, progress: PrepareProgressDto) {
        if let Some(observer) = &self.observer {
            observer.progress(progress);
        }
    }

    fn check_cancelled(&self) -> Result<(), PrepareError> {
        if self
            .cancel
            .as_deref()
            .is_some_and(|token| token.load(Ordering::SeqCst))
        {
            return Err(PrepareError::Cancelled);
        }
        Ok(())
    }

    /// Lanzamiento de una tarea de la preparación (rutas absolutas, ventana
    /// oculta, directorio de trabajo = la instalación, ENTORNO SANEADO,
    /// plazos y cancelación compartida).
    fn task(
        &self,
        program: PathBuf,
        args: Vec<String>,
        timeout: Option<Duration>,
        inactivity_timeout: Option<Duration>,
    ) -> TaskRequest {
        let mut request = TaskRequest::new(SpawnOptions {
            program,
            args,
            working_dir: Some(self.install_dir.clone()),
            hide_window: true,
            env: Some(sanitized_environment()),
        });
        request.timeout = timeout;
        request.inactivity_timeout = inactivity_timeout;
        request.cancel = self.cancel.clone();
        request
    }
}

/// Estado de una ejecución de la preparación (BLOQUEANTE: corre en el pool
/// de bloqueo). `venv_touched`: ¿esta ejecución CREÓ o MODIFICÓ la `.venv`?
/// Si algo falla o se cancela después, la `.venv` que esta ejecución creó o
/// modificó se BORRA EN TEA (nunca queda una venv a medias que parezca
/// válida); un fallo ANTES de tocarla no modifica nada.
struct PreparationRun<'a> {
    plan: &'a PreparePlan,
    runner: &'a dyn TaskRunner,
    /// ¿Esta ejecución CREÓ o MODIFICÓ la `.venv`? Si algo falla o se
    /// cancela después, la `.venv` que esta ejecución creó o modificó se
    /// BORRA EN TEA (nunca queda una venv a medias que parezca válida); un
    /// fallo ANTES de tocarla no modifica nada. Una venv VÁLIDA + MARCADA
    /// previa se CONSERVA (no se crea ni modifica en esta ejecución): un
    /// fallo posterior NO la borra (no es de esta ejecución).
    venv_touched: bool,
    /// T1.5B — Estado compartido del conteo «X de Y» de la ejecución (lo
    /// alimenta el observador de salida de `pip install` desde el hilo de la
    /// tarea; el informe final lo lee tras la fase).
    counter: Option<Arc<Mutex<PackageCountSink>>>,
}

/// Ejecuta la preparación completa (BLOQUEANTE: corre en el pool de
/// bloqueo). Fases: `creatingEnvironment` → `installingPackages` →
/// `verifyingEnvironment`. Cualquier fallo se declara con su código; la
/// cancelación se recoge entre fases y las tareas la recogen entre sondeos.
/// La instalación NO se modifica más allá de su `.venv` y lo que pip escriba
/// en ella.
pub fn run_preparation(
    plan: &PreparePlan,
    runner: &dyn TaskRunner,
) -> Result<PrepareReport, PrepareError> {
    // Puerta de plataforma (T1.5B): la capa de procesos solo tiene
    // implementación en Windows. En Linux/macOS: error DECLARADO, sin
    // ejecuciones a medias (las rutas `bin/` de Unix quedan modeladas en el
    // código para el futuro, sin ejecutarse).
    if !cfg!(windows) {
        return Err(PrepareError::UnsupportedPlatform(UiText::new(
            "prepare.reason.windowsOnly",
        )));
    }
    // Declaración de las entradas del entorno heredado que la lista permitida
    // omite por tener nombre inválido (T1.5B corrección): por NOMBRE (nunca
    // por valor), visible en `tauri dev`. Se declara UNA vez por preparación
    // (`sanitized_environment` se invoca por cada lanzamiento y es pura).
    for name in sanitized_environment_from(std::env::vars()).1 {
        eprintln!(
            "[prepare] variable heredada con nombre inválido omitida del entorno del hijo: «{name}»"
        );
    }
    let mut run = PreparationRun {
        plan,
        runner,
        venv_touched: false,
        counter: None,
    };
    match run.run() {
        Ok(report) => Ok(report),
        Err(error) => {
            // Fallo o cancelación DESPUÉS de crear/modificar la venv: se
            // borra entera (sin seguir enlaces, con reintentos transitorios).
            // Un fallo de la limpieza se DECLARA junto al error original
            // (fail-visible: nunca se oculta).
            if run.venv_touched {
                if let Err(cleanup_error) = cleanup_failed_venv(plan) {
                    return Err(PrepareError::Storage(
                        UiText::new("prepare.reason.cleanupFailed")
                            .ui("error", error.text())
                            .ui("cleanup", cleanup_error.text()),
                    ));
                }
            }
            Err(error)
        }
    }
}

// ---------------------------------------------------------------------------
// Strata (T1.7A): preparación del motor (comando documentado bajo supervisor)
// ---------------------------------------------------------------------------

/// Plan de la preparación del motor de Strata (T1.7A): el mismo patrón que
/// [`PreparePlan`], solo con lo que el comando documentado necesita. El
/// Terminal de Strata trae su propio runtime incluido (`python\python.exe` +
/// `strata.py`, disposición documentada del paquete): no hay especificación
/// Python, Python base ni `.venv` —el manifiesto no declara dependencias
/// `appManaged` de Python—.
struct StrataPrepPlan {
    /// Identificador de la instalación (el del recibo).
    installation_id: String,
    /// Versión de la instalación.
    version: String,
    /// Raíz `<raíz>/<motor>/<versión>` (ámbito ya validado por el llamante).
    install_dir: PathBuf,
    /// Ruta del ejecutable de la instalación (entrypoint del recibo): la
    /// consume la repetición de la comprobación de T1.4C.
    exe_path: PathBuf,
    /// Hechos del sistema para la repetición de la comprobación de T1.4C.
    facts: SystemFacts,
    /// El motor que falta para la tarjeta de este equipo, si el que hay es de
    /// otra: sin pedirlo, Strata no cambia de fabricante («never cross GPU
    /// makes»). `None` = lo elige él.
    backend: Option<&'static str>,
    /// Observador de progreso (canal independiente del comando).
    observer: Option<Arc<dyn PrepareObserver>>,
    /// Token de cancelación colaborativa (`None` = no cancelable).
    cancel: Option<Arc<AtomicBool>>,
}

/// Los usos de una instalación que impiden prepararla.
fn blocking_uses(
    engine_id: &str,
    mut uses: Vec<install::UsageBlocker>,
) -> Vec<install::UsageBlocker> {
    if engine_id == super::strata::ENGINE_ID {
        uses.retain(|one| one.kind == "supervisor");
    }
    uses
}

impl StrataPrepPlan {
    fn observe(&self, phase: PreparePhase) {
        if let Some(observer) = &self.observer {
            observer.progress(PrepareProgressDto {
                phase,
                packages_collected: None,
                packages_total: None,
            });
        }
    }

    fn check_cancelled(&self) -> Result<(), PrepareError> {
        if self
            .cancel
            .as_deref()
            .is_some_and(|token| token.load(Ordering::SeqCst))
        {
            return Err(PrepareError::Cancelled);
        }
        Ok(())
    }
}

/// Núcleo de la preparación del motor de Strata (BLOQUEANTE: corre en el
/// pool de bloqueo). Fase única `updatingEngine`: el comando documentado
/// (`strata update` — descargas el motor para la GPU de este equipo, lo
/// verifica, lo arranca de prueba y cambia al nuevo; NUNCA arranca un
/// modelo—) por la capa de procesos (Job Object kill-on-close, entorno
/// saneado, inactividad acotada SIN plazo total —la descarga depende de la
/// red—, cancelación colaborativa).
///
/// Éxito: marcador de preparación al final (solo se escribe si todo pasó) +
/// repetición de la comprobación de dependencias de T1.4C (el MISMO chequeo
/// que ve la interfaz). Un fallo o una cancelación NO dejan marcador: la
/// instalación sigue existiendo pero NO se declara «lista para usarse».
fn run_strata_update(
    plan: &StrataPrepPlan,
    runner: &dyn TaskRunner,
) -> Result<PrepareReport, PrepareError> {
    // Puerta de plataforma (la misma de run_preparation: la capa de procesos
    // solo tiene implementación en Windows).
    if !cfg!(windows) {
        return Err(PrepareError::UnsupportedPlatform(UiText::new(
            "prepare.reason.windowsOnly",
        )));
    }
    plan.check_cancelled()?;
    plan.observe(PreparePhase::UpdatingEngine);
    // Runtime incluido documentado: intérprete + script de entrada presentes
    // (comprobación de solo lectura de metadatos; sin él NO se ejecuta nada —
    // el propio lanzador documentado lo declara: el archive trae su runtime).
    let (python, script) = super::strata::runtime_paths(&plan.install_dir);
    if !(std::fs::metadata(&python).is_ok_and(|m| m.is_file())
        && std::fs::metadata(&script).is_ok_and(|m| m.is_file()))
    {
        return Err(PrepareError::BundledRuntimeMissing(UiText::new(
            "prepare.error.noBundledRuntime",
        )));
    }
    // Lanzamiento: el comando documentado con el runtime incluido (la capa de
    // procesos prohíbe `cmd /c`: el lanzador `strata.cmd` en su ruta del
    // runtime incluido hace exactamente este lanzamiento —ver
    // [`super::strata`]—). Entorno de lanzamiento de Strata: saneado + UTF-8
    // del lanzador + las variables de sistema que NVML necesita (ver
    // [`super::strata::launch_environment`]).
    let env = super::strata::launch_environment();
    let mut args = vec![script.to_string_lossy().into_owned()];
    args.extend(super::strata::update_args());
    if let Some(backend) = plan.backend {
        args.extend(["--backend".to_string(), backend.to_string()]);
    }
    let mut request = TaskRequest::new(SpawnOptions {
        program: python,
        args,
        working_dir: Some(plan.install_dir.clone()),
        hide_window: true,
        env: Some(env),
    });
    // SIN plazo total (la descarga legítima del motor depende de la red y de
    // su tamaño —mismo criterio que `pip install` en T1.5B—); la inactividad
    // queda acotada (la descarga reporta progreso y reinicia el plazo).
    request.timeout = None;
    request.inactivity_timeout = Some(Duration::from_secs(super::strata::UPDATE_INACTIVITY_SECS));
    request.cancel = plan.cancel.clone();
    let result = runner
        .run(request)
        .map_err(|error| PrepareError::SpawnFailed(UiText::literal(error.to_string())))?;
    if result.timed_out {
        return Err(PrepareError::Timeout {
            phase: PreparePhase::UpdatingEngine,
        });
    }
    if result.inactivity_timed_out {
        return Err(PrepareError::InactivityTimeout {
            phase: PreparePhase::UpdatingEngine,
        });
    }
    if result.cancelled {
        return Err(PrepareError::Cancelled);
    }
    let exit_code = result.exit_code.ok_or_else(|| {
        PrepareError::Internal(
            UiText::new("prepare.reason.updateNoExitCode").ui("detail", execution_detail(&result)),
        )
    })?;
    if exit_code != 0 {
        // El mensaje llano lo compone el conocimiento documentado (los
        // códigos de UPDATES.md); la salida acotada viaja en `detail`.
        return Err(PrepareError::StrataUpdateFailed {
            exit_code,
            detail: execution_detail(&result),
        });
    }
    // Éxito: marcador AL FINAL (solo se escribe si todo pasó) + repetición
    // de la comprobación de dependencias (el MISMO chequeo T1.4C que ve la
    // interfaz en «Instalaciones locales»: `check_batch` con una sola ruta).
    super::strata::write_marker(&plan.install_dir, super::strata::now_ms()).map_err(|error| {
        PrepareError::Storage(
            UiText::new("prepare.reason.markerNotWritten").text("error", error.to_string()),
        )
    })?;
    let exe_path = plan.exe_path.to_string_lossy().into_owned();
    let check = dependencies::check_batch(&plan.facts, vec![exe_path]);
    let dependency_report =
        check.reports.into_iter().next().ok_or_else(|| {
            PrepareError::Internal(UiText::new("prepare.reason.noDependencyReport"))
        })?;
    Ok(PrepareReport {
        installation_id: plan.installation_id.clone(),
        engine_id: super::strata::ENGINE_ID.to_string(),
        version: plan.version.clone(),
        install_dir: plan.install_dir.to_string_lossy().into_owned(),
        phases_completed: vec![PreparePhase::UpdatingEngine],
        // Sin conteo de paquetes: la salida del actualizador de Strata no es
        // el flujo «Collecting X de Y» de pip (nunca se inventan números).
        packages_collected: None,
        packages_total: None,
        // Sin comprobación de espacio: los bytes del motor se descargan a las
        // carpetas de DATOS de Strata (fuera de la raíz de instalación) y su
        // actualizador gestiona su propio disco (decisión de T1.7A en
        // docs/ARCHITECTURE.md).
        space_check: None,
        // «Lista para usarse»: el motor quedó instalado por el actualizador
        // documentado + las comprobaciones de T1.4C (el manifiesto de Strata
        // no declara ninguna con verificación de archivos: en vacío,
        // declarado).
        ready: dependency_report.ready,
        dependencies: dependency_report,
        finished_at_ms: super::strata::now_ms(),
    })
}

/// Borra la `.venv` de una preparación fallida/cancelada (contenido
/// `appManaged` de la instalación: sin seguir nunca enlaces y con los
/// reintentos transitorios de T1.5A). `NotFound` = ya no existe (nada que
/// limpiar: éxito).
fn cleanup_failed_venv(plan: &PreparePlan) -> Result<(), PrepareError> {
    let venv_dir = plan.venv_dir();
    match std::fs::symlink_metadata(&venv_dir) {
        Err(_) => Ok(()),
        Ok(_) => install::remove_path_no_follow_with_retries(
            &venv_dir,
            &install::FsRetryPolicy::default(),
        )
        .map_err(|error| {
            PrepareError::Storage(
                UiText::new("prepare.reason.incompleteVenvNotRemoved")
                    .text("path", venv_dir.to_string_lossy().to_string())
                    .text("error", error.to_string()),
            )
        }),
    }
}

/// Espacio libre del volumen de destino contra la estimación DECLARADA
/// provisional ([`VENV_SPACE_ESTIMATE_BYTES`]: 2 GiB para la venv y sus
/// paquetes). Hecho de T1.4B `disk_free_bytes`: si el sondeo NO lo determined
/// la comprobación no puede hacerse y NO bloquea (misma política que la
/// instalación de T1.5A: solo se rechaza cuando SE SABE que no cabe).
fn check_space(plan: &PreparePlan) -> Result<(), PrepareError> {
    let Some(free) = plan.facts.disk_free_bytes else {
        return Ok(());
    };
    if free < VENV_SPACE_ESTIMATE_BYTES {
        return Err(PrepareError::InsufficientSpace(
            UiText::new("prepare.reason.spaceEstimate")
                .ui(
                    "needed",
                    install::format_bytes_hint(VENV_SPACE_ESTIMATE_BYTES),
                )
                .ui("free", install::format_bytes_hint(free)),
        ));
    }
    Ok(())
}

/// Texto DECLARADO de la comprobación de espacio para el informe final
/// (honestidad: se afirma lo comprobado; si el hecho de T1.4B no declaraba
/// espacio libre se declara la duda —nunca se afirma «espacio suficiente»
/// sobre lo desconocido).
fn describe_space_check(plan: &PreparePlan) -> Option<UiText> {
    let free = plan.facts.disk_free_bytes?;
    Some(
        UiText::new("prepare.space.checked")
            .ui(
                "needed",
                install::format_bytes_hint(VENV_SPACE_ESTIMATE_BYTES),
            )
            .ui("free", install::format_bytes_hint(free)),
    )
}

impl PreparationRun<'_> {
    fn run(&mut self) -> Result<PrepareReport, PrepareError> {
        let plan = self.plan;
        // 0. Espacio DECLARADO antes de ejecutar nada (hecho de T1.4B;
        //    desconocido no bloquea: misma política que T1.5A). El resultado
        //    de la comprobación se DECLARA en el informe.
        let space_note = describe_space_check(plan);
        check_space(plan)?;
        let mut phases_completed: Vec<PreparePhase> = Vec::new();

        // Fase 1: la .venv (conservar la completa; retirar la no válida o la
        // incompleta; crear).
        plan.observe(PreparePhase::CreatingEnvironment);
        plan.check_cancelled()?;
        self.ensure_venv()?;
        phases_completed.push(PreparePhase::CreatingEnvironment);

        // Fase 2: instalar los requisitos fijados en la venv (el contador
        // «X de Y» nace aquí: lo alimenta la salida REAL de pip).
        plan.observe(PreparePhase::InstallingPackages);
        plan.check_cancelled()?;
        self.install_requirements()?;
        phases_completed.push(PreparePhase::InstallingPackages);

        // Fase 3: verificación final (pip check + marcador de preparación
        // completa + repetición de T1.4C).
        plan.observe(PreparePhase::VerifyingEnvironment);
        plan.check_cancelled()?;
        self.run_pip_check()?;
        // El marcador se escribe ANTES de la repetición de T1.4C: desde
        // T1.5B (fix 2) la comprobación de dependencias declara
        // «preparación incompleta» las instalaciones de la app con una .venv
        // SIN marcador; esta preparación YA verificada (pip check pasado)
        // necesita que el marcador exista para que el informe final la
        // declare completa. La repetición es de solo lectura; si fallara, el
        // fallo limpia la venv entera (marcador incluido).
        self.write_marker()?;
        let dependencies_report = self.recheck_dependencies()?;
        phases_completed.push(PreparePhase::VerifyingEnvironment);

        // Conteo final REAL (solo si hubo total declarable: nunca se
        // inventan números).
        let (packages_collected, packages_total) = match &self.counter {
            Some(sink) => {
                let guard = sink.lock().expect("mutex del contador");
                if guard.has_total {
                    let (collected, total) = guard.state();
                    (Some(collected), Some(total))
                } else {
                    (None, None)
                }
            }
            None => (None, None),
        };
        let ready = dependencies_report.ready;
        Ok(PrepareReport {
            installation_id: plan.installation_id.clone(),
            engine_id: plan.engine_id.clone(),
            version: plan.version.clone(),
            install_dir: plan.install_dir.to_string_lossy().into_owned(),
            phases_completed,
            packages_collected,
            packages_total,
            space_check: space_note,
            ready,
            dependencies: dependencies_report,
            finished_at_ms: now_ms(),
        })
    }

    /// Fase `creatingEnvironment`: conserva la `.venv` existente si es VÁLIDA
    /// (T1.4C) Y LLEVA EL MARCADOR (preparación completa); si existe pero no
    /// es válida o le falta el marcador (preparación incompleta), la retira
    /// (contenido `appManaged`, sin seguir nunca enlaces, con reintentos
    /// transitorios) y crea una nueva con el Python base detectado; si no
    /// existe, la crea. Tras crear, exige la forma esperada (intérprete
    /// presente): una venv que «creó» sin intérprete está rota y se declara.
    fn ensure_venv(&mut self) -> Result<(), PrepareError> {
        let plan = self.plan;
        let venv_dir = plan.venv_dir();
        // 1. Estado actual de la ruta (distinguir «no existe» de «no se pudo
        //    comprobar»: la lección del fallo INTERMITENTE de T1.5A).
        match std::fs::symlink_metadata(&venv_dir) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // No existe: se creará.
            }
            Err(error) => {
                return Err(PrepareError::Storage(
                    UiText::new("prepare.reason.venvNotChecked")
                        .text("path", venv_dir.to_string_lossy().to_string())
                        .text("error", error.to_string()),
                ));
            }
            Ok(metadata) => {
                if metadata.is_dir() && venv_is_valid(&venv_dir, &plan.spec.python_min) {
                    if read_marker(&venv_dir).is_some() {
                        // .venv VÁLIDA + marcador: preparación completa previa
                        // → se CONSERVA (re-preparar es rápido y no
                        // destructivo: pip volverá a ejecutar y se
                        // re-verificará). NO se marca como tocada: esta
                        // ejecución no la creó ni la modificó estructuralmente
                        // (un fallo posterior NO la borra: no es de esta
                        // ejecución).
                        return Ok(());
                    }
                    // Instalación de la app: .venv válida SIN marcador =
                    // preparación INCOMPLETA → se retira y se rehace.
                    self.remove_venv(&venv_dir, UiText::new("prepare.venv.incomplete"))?;
                } else if metadata.is_dir() {
                    // .venv existente NO válida (a medias, rota o de otra
                    // versión): contenido appManaged → se retira y se crea
                    // una nueva (determinismo).
                    self.remove_venv(&venv_dir, UiText::new("prepare.venv.invalid"))?;
                } else {
                    return Err(PrepareError::Storage(
                        UiText::new("prepare.reason.venvNotDirectory")
                            .text("path", venv_dir.to_string_lossy().to_string()),
                    ));
                }
            }
        }
        // 2. Creación: <python_base> -m venv <venv_dir> (plazo TOTAL).
        self.venv_touched = true;
        let result = self
            .runner
            .run(plan.task(
                plan.python_base.clone(),
                venv_args(&venv_dir),
                Some(plan.timeouts.venv),
                None,
            ))
            .map_err(|error| PrepareError::SpawnFailed(UiText::literal(error.to_string())))?;
        match self.task_outcome(result, PreparePhase::CreatingEnvironment) {
            Ok(_) => {}
            // La CREACIÓN falló (código de salida ≠ 0): se declara con
            // `venvCreationFailed` y su detalle REAL (la salida de la
            // ejecución viaja: nunca se oculta el motivo).
            Err(PrepareError::Internal(detail)) => {
                return Err(PrepareError::VenvCreationFailed { detail });
            }
            Err(other) => return Err(other),
        }
        // 3. Forma esperada tras crear: el intérprete debe existir (archivo).
        let python = venv_python_path(&venv_dir);
        match std::fs::symlink_metadata(&python) {
            Ok(metadata) if metadata.is_file() => Ok(()),
            Ok(_) => Err(PrepareError::VenvCreationFailed {
                detail: UiText::new("prepare.reason.pythonNotFile")
                    .text("path", python.to_string_lossy().to_string()),
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(PrepareError::VenvCreationFailed {
                    detail: UiText::new("prepare.reason.pythonNotFound")
                        .text("path", python.to_string_lossy().to_string()),
                })
            }
            Err(error) => Err(PrepareError::VenvCreationFailed {
                detail: UiText::new("prepare.reason.pythonNotChecked")
                    .text("path", python.to_string_lossy().to_string())
                    .text("error", error.to_string()),
            }),
        }
    }

    /// Retira la `.venv` (contenido `appManaged`: sin seguir nunca enlaces y
    /// con los reintentos transitorios de T1.5A). `reason` describe el motivo
    /// en el mensaje de error (incompleta / no válida).
    fn remove_venv(&self, venv_dir: &Path, reason: UiText) -> Result<(), PrepareError> {
        install::remove_path_no_follow_with_retries(venv_dir, &install::FsRetryPolicy::default())
            .map_err(|error| {
                PrepareError::Storage(
                    UiText::new("prepare.reason.previousVenvNotRemoved")
                        .ui("reason", reason.clone())
                        .text("path", venv_dir.to_string_lossy().to_string())
                        .text("error", error.to_string()),
                )
            })
    }

    /// Fase `installingPackages`: `pip install` de `requirements.txt` en la
    /// venv (SIN tope total; con tope de INACTIVIDAD y `--timeout` de red de
    /// pip). El archivo debe existir (el paquete oficial lo contiene: su
    /// ausencia es un hecho que se declara, nunca se improvisa). El conteo de
    /// paquetes viaja por el observador EN FLUJO (solo con números REALES de
    /// la salida de pip contrastados con los requisitos fijados).
    fn install_requirements(&mut self) -> Result<(), PrepareError> {
        let plan = self.plan;
        let requirements = plan.requirements_path();
        let requirements_text = match std::fs::symlink_metadata(&requirements) {
            Ok(metadata) if metadata.is_file() => {
                read_small_text(&requirements).ok_or_else(|| {
                    PrepareError::Storage(
                        UiText::new("prepare.reason.requirementsNotRead")
                            .text("path", requirements.to_string_lossy().to_string()),
                    )
                })?
            }
            Ok(_) => {
                return Err(PrepareError::Storage(
                    UiText::new("prepare.reason.requirementsNotFile")
                        .text("path", requirements.to_string_lossy().to_string()),
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(PrepareError::Storage(
                    UiText::new("prepare.reason.requirementsNotFound")
                        .text("path", requirements.to_string_lossy().to_string()),
                ));
            }
            Err(error) => {
                return Err(PrepareError::Storage(
                    UiText::new("prepare.reason.requirementsNotChecked")
                        .text("path", requirements.to_string_lossy().to_string())
                        .text("error", error.to_string()),
                ));
            }
        };
        // Contador de paquetes EN FLUJO (solo requisitos directos fijados;
        // sin total declarable no se muestran números: nunca se inventan).
        // UN único estado compartido: lo alimenta el observador de salida
        // (hilo de la tarea) Y lo lee el informe final (hilo de la ejecución)
        // tras la fase.
        let sink = Arc::new(Mutex::new(PackageCountSink::new(
            Some(&requirements_text),
            plan.observer.clone(),
        )));
        sink.lock()
            .expect("mutex del contador")
            .notify_current(PreparePhase::InstallingPackages);
        let sink_for_output = Arc::clone(&sink);
        let on_output: Arc<dyn Fn(&[u8]) + Send + Sync> = Arc::new(move |bytes| {
            sink_for_output
                .lock()
                .expect("mutex del contador")
                .feed(bytes);
        });
        let mut request = plan.task(
            plan.venv_python(),
            pip_install_args(&requirements),
            // SIN tope total: la duración legítima depende de la red.
            None,
            // CON tope de inactividad: sin salida durante su plazo → aborta.
            Some(plan.timeouts.requirements_inactivity),
        );
        request.on_output = Some(on_output);
        // pip install MODIFICA la venv (escribe paquetes): si esta ejecución
        // conservó una venv previa y el pip falla, la venv quedó MODIFICADA
        // por ESTA ejecución → se marca como tocada (el fallo la retirará).
        self.venv_touched = true;
        let result = self.runner.run(request);
        // El contador queda registrado en la ejecución (el informe final lo
        // lee; un fallo de lanzamiento no borra el conteo parcial).
        self.counter = Some(sink);
        let result = result
            .map_err(|error| PrepareError::SpawnFailed(UiText::literal(error.to_string())))?;
        match self.task_outcome(result.clone(), PreparePhase::InstallingPackages) {
            Ok(_) => Ok(()),
            Err(PrepareError::Internal(_)) => {
                // Fallo de pip: se clasifica con su salida REAL (best-effort
                // declarado); el detalle viaja siempre.
                let detail = execution_detail(&result);
                let output = format!("{}\n{}", result.stdout, result.stderr);
                match classify_pip_failure(&output) {
                    PipFailureKind::NoBinaryWheel => Err(PrepareError::NoBinaryWheel { detail }),
                    PipFailureKind::NetworkUnavailable => {
                        Err(PrepareError::NetworkUnavailable { detail })
                    }
                    PipFailureKind::PipTooOld => Err(PrepareError::PackageInstallFailed {
                        detail: UiText::new("prepare.reason.pipTooOld").ui("detail", detail),
                    }),
                    PipFailureKind::Generic => Err(PrepareError::PackageInstallFailed { detail }),
                }
            }
            Err(other) => Err(other),
        }
    }

    /// Fase `verifyingEnvironment` (parte ejecutable): `pip check` en la venv
    /// (plazo TOTAL). Código 0 = la venv es coherente; cualquier otro código
    /// es un fallo declarado con la salida de pip (dependencias rotas o en
    /// conflicto). `pip check` NO modifica la venv (solo la comprueba): no
    /// marca `venv_touched` por sí solo —la modificación la causa el pip
    /// install anterior (si lo hubo)—.
    fn run_pip_check(&mut self) -> Result<(), PrepareError> {
        let plan = self.plan;
        let result = self
            .runner
            .run(plan.task(
                plan.venv_python(),
                pip_check_args(),
                Some(plan.timeouts.verify),
                None,
            ))
            .map_err(|error| PrepareError::SpawnFailed(UiText::literal(error.to_string())))?;
        match self.task_outcome(result, PreparePhase::VerifyingEnvironment) {
            Ok(_) => Ok(()),
            Err(PrepareError::Internal(detail)) => Err(PrepareError::PipCheckFailed { detail }),
            Err(other) => Err(other),
        }
    }

    /// Fase `verifyingEnvironment` (parte de comprobación): repite la
    /// comprobación de dependencias de T1.4C contra la instalación ya
    /// preparada (el MISMO chequeo que ve la interfaz en «Instalaciones
    /// locales»: `check_batch` con una sola ruta). No se ejecuta nada: es
    /// lectura de archivos.
    fn recheck_dependencies(&self) -> Result<InstallationDependencyReport, PrepareError> {
        let plan = self.plan;
        let exe_path = plan.exe_path.to_string_lossy().into_owned();
        let check = dependencies::check_batch(&plan.facts, vec![exe_path]);
        check
            .reports
            .into_iter()
            .next()
            .ok_or_else(|| PrepareError::Internal(UiText::new("prepare.reason.noDependencyReport")))
    }

    /// Escribe el marcador de preparación completa (AL FINAL de todo con
    /// éxito): versión del Python base, fecha, resultado de `pip check` y
    /// hash SHA-256 de `requirements.txt`.
    fn write_marker(&self) -> Result<(), PrepareError> {
        let plan = self.plan;
        let hash = requirements_sha256(&plan.requirements_path())?;
        write_marker(&plan.venv_dir(), &plan.python_version, &hash)
    }

    /// Traduce el resultado de una tarea en éxito o error de fase (plazos
    /// total/inactividad, cancelación, código de salida o ejecución fallida
    /// con su detalle).
    fn task_outcome(
        &self,
        result: TaskResult,
        phase: PreparePhase,
    ) -> Result<TaskResult, PrepareError> {
        if result.timed_out {
            return Err(PrepareError::Timeout { phase });
        }
        if result.inactivity_timed_out {
            return Err(PrepareError::InactivityTimeout { phase });
        }
        if result.cancelled {
            return Err(PrepareError::Cancelled);
        }
        if !result.succeeded() {
            return Err(PrepareError::Internal(
                UiText::new("prepare.reason.phaseEnded")
                    .ui("phase", phase_label(phase))
                    .ui("detail", execution_detail(&result)),
            ));
        }
        Ok(result)
    }
}

/// Estado compartido del conteo «X de Y» de paquetes en flujo (T1.5B): lo
/// toca el observador de salida de `pip install` desde el hilo de la tarea y
/// lo lee el informe final desde el hilo de la ejecución (el mutex serializa
/// ambos; nunca se retiene durante trabajo lento).
struct PackageCountSink {
    counter: PipPackageCounter,
    last: Option<(u32, u32)>,
    observer: Option<Arc<dyn PrepareObserver>>,
    has_total: bool,
}

impl PackageCountSink {
    fn new(requirements_text: Option<&str>, observer: Option<Arc<dyn PrepareObserver>>) -> Self {
        let counter = PipPackageCounter::new(requirements_text);
        let has_total = counter.has_total();
        Self {
            counter,
            last: None,
            observer,
            has_total,
        }
    }

    /// Estado del contador `(recogidos, total)` (para el informe final).
    fn state(&self) -> (u32, u32) {
        (
            self.counter.collected.len() as u32,
            self.counter.wanted.len() as u32,
        )
    }

    /// Alimenta un trozo de bytes CRUDOS de la salida de pip (llamado por el
    /// observador de salida desde el hilo de la tarea).
    fn feed(&mut self, bytes: &[u8]) {
        let (collected, total) = self.counter.push(bytes);
        if self.has_total && self.last != Some((collected, total)) {
            self.last = Some((collected, total));
            if let Some(observer) = &self.observer {
                observer.progress(PrepareProgressDto {
                    phase: PreparePhase::InstallingPackages,
                    packages_collected: Some(collected),
                    packages_total: Some(total),
                });
            }
        }
    }

    /// Notifica el estado ACTUAL del contador (cambio de fase con conteo:
    /// «0 de N» al empezar la fase de paquetes).
    fn notify_current(&mut self, phase: PreparePhase) {
        if !self.has_total {
            return;
        }
        let (collected, total) = self.state();
        self.last = Some((collected, total));
        if let Some(observer) = &self.observer {
            observer.progress(PrepareProgressDto {
                phase,
                packages_collected: Some(collected),
                packages_total: Some(total),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Gestor de la preparación en curso (mismo patrón que InstallManager)
// ---------------------------------------------------------------------------

/// Estado de una preparación en curso.
#[derive(Debug)]
struct ActivePrepareJob {
    installation_id: String,
    started_at_ms: u64,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<PrepareProgressDto>>>,
}

/// Estado interno del manager (se serializa con el mutex exterior).
#[derive(Debug, Default)]
struct PrepareManagerState {
    job: Option<ActivePrepareJob>,
}

/// Gestor de la preparación en curso (T1.5B): garantiza UNA sola preparación
/// a la vez Y la exclusión mutua con las instalaciones (plaza compartida
/// [`super::operation`]: una sola operación de motor —instalación o
/// preparación— a la vez; la segunda concurrente se rechaza con
/// `operationInProgress`, no se encolan ni se sustituyen), expone su estado
/// para el remontaje de la interfaz ([`PrepareManager::status`] →
/// `engine_prepare_status`) y porta el token de cancelación
/// ([`PrepareManager::cancel`] → `engine_prepare_cancel`). Vive en el estado
/// gestionado de Tauri (instancia única por app). Sus operaciones se
/// serializan con un mutex interno; NUNCA se retiene el mutex durante la
/// preparación en sí (la plaza son solo datos). Orden de bloqueo: estado
/// propio → plaza compartida (ninguna ruta las toma al revés).
#[derive(Debug)]
pub struct PrepareManager {
    state: Mutex<PrepareManagerState>,
    gate: Arc<OperationGate>,
}

impl PrepareManager {
    /// Manager sobre la plaza compartida de operaciones de motor.
    pub fn new(gate: Arc<OperationGate>) -> Self {
        Self {
            state: Mutex::new(PrepareManagerState::default()),
            gate,
        }
    }

    /// Intenta reservar la plaza de preparación en curso. `Err(operationInProgress)`
    /// si ya hay OTRA operación de motor en curso (instalación u otra
    /// preparación: no se encolan ni se sustituyen; el mensaje declara qué
    /// ocupa la plaza). Si procede, devuelve el guard que libera la plaza al
    /// terminar la tarea (aunque termine por pánico).
    pub fn begin(
        &self,
        installation_id: &str,
        started_at_ms: u64,
    ) -> Result<PrepareJobGuard<'_>, PrepareError> {
        let mut state = self.lock_state();
        if state.job.is_some() {
            return Err(PrepareError::OperationInProgress(UiText::new(
                "operation.label.otherPrepare",
            )));
        }
        match self.gate.try_acquire(OperationKind::Prepare) {
            Ok(()) => {}
            Err(occupant) => {
                return Err(PrepareError::OperationInProgress(occupant.label()));
            }
        }
        let job = ActivePrepareJob {
            installation_id: installation_id.to_string(),
            started_at_ms,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(None)),
        };
        let handle = PrepareJobHandle {
            cancel: Arc::clone(&job.cancel),
            progress: Arc::clone(&job.progress),
        };
        state.job = Some(job);
        Ok(PrepareJobGuard {
            manager: self,
            handle,
        })
    }

    /// Pide la cancelación de la preparación en curso (señal colaborativa: la
    /// tarea la recoge entre fases y las tareas de proceso entre sondeos).
    /// `false` si no había preparación en curso.
    pub fn cancel(&self) -> bool {
        let state = self.lock_state();
        match &state.job {
            Some(job) => {
                job.cancel.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// Estado actual (lo que devuelve `engine_prepare_status`).
    pub fn status(&self) -> PrepareStatusDto {
        let state = self.lock_state();
        match &state.job {
            None => PrepareStatusDto {
                in_progress: false,
                installation_id: None,
                started_at_ms: None,
                progress: None,
            },
            Some(job) => PrepareStatusDto {
                in_progress: true,
                installation_id: Some(job.installation_id.clone()),
                started_at_ms: Some(job.started_at_ms),
                progress: job
                    .progress
                    .lock()
                    .ok()
                    .and_then(|snapshot| snapshot.clone()),
            },
        }
    }

    /// Libera la plaza propia Y la compartida (la llama el `Drop` de
    /// [`PrepareJobGuard`]; no se usa directamente).
    fn finish(&self) {
        self.lock_state().job = None;
        self.gate.release();
    }

    /// Bloquea el estado recuperándose de un mutex envenenado (un pánico
    /// dentro del manager no debe dejar la plaza inutilizable para siempre).
    fn lock_state(&self) -> std::sync::MutexGuard<'_, PrepareManagerState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Plaza reservada de una preparación en curso (lo recibe la tarea): token de
/// cancelación + instantánea de progreso compartida. La libera el `Drop` del
/// guard (aunque la tarea muera por pánico: la plaza nunca queda ocupada de
/// más).
#[derive(Debug)]
pub struct PrepareJobGuard<'a> {
    manager: &'a PrepareManager,
    /// Plaza reservada (la consume la tarea de preparación).
    pub handle: PrepareJobHandle,
}

/// Plaza de una preparación en curso (identidad + cancelación + progreso).
#[derive(Debug)]
pub struct PrepareJobHandle {
    /// Token de cancelación colaborativa.
    pub cancel: Arc<AtomicBool>,
    /// Instantánea compartida de progreso (la registra el observador; la lee
    /// [`PrepareManager::status`]).
    pub progress: Arc<Mutex<Option<PrepareProgressDto>>>,
}

impl std::ops::Deref for PrepareJobGuard<'_> {
    type Target = PrepareJobHandle;
    fn deref(&self) -> &Self::Target {
        &self.handle
    }
}

impl Drop for PrepareJobGuard<'_> {
    fn drop(&mut self) {
        self.manager.finish();
    }
}

/// Estado de la preparación en curso (lo que devuelve
/// `engine_prepare_status`): la interfaz lo usa en el MONTAJE para recuperar
/// el estado (qué instalación se está preparando + último progreso conocido)
/// y para ofrecer la cancelación.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareStatusDto {
    /// Hay una preparación en curso.
    pub in_progress: bool,
    /// Instalación que se está preparando.
    pub installation_id: Option<String>,
    /// Inicio de la preparación en curso (epoch ms).
    pub started_at_ms: Option<u64>,
    /// Último progreso conocido (fase + conteo de paquetes si lo hay): permite
    /// recuperar el estado sin esperar al siguiente evento del canal.
    pub progress: Option<PrepareProgressDto>,
}

/// Error devuelto a la interfaz por los comandos de preparación: código
/// estable (camelCase, [`PrepareError::code`]) + mensaje legible en español.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareCommandError {
    pub code: String,
    pub message: UiText,
}

impl From<PrepareError> for PrepareCommandError {
    fn from(error: PrepareError) -> Self {
        Self {
            code: error.code(),
            message: error.text(),
        }
    }
}

// ---------------------------------------------------------------------------
// Comandos IPC (la interfaz solo envía el identificador de instalación)
// ---------------------------------------------------------------------------

/// Observador del comando independiente: registra el progreso en la
/// instantánea compartida del [`PrepareManager`] (remontaje) y lo envía por el
/// canal de la invocación. Un canal muerto NO es un error que detenga la
/// preparación (la interfaz ya no escucha: un remontaje recupera el estado).
struct ChannelObserver {
    channel: Option<tauri::ipc::Channel<PrepareProgressDto>>,
    snapshot: Arc<Mutex<Option<PrepareProgressDto>>>,
}

impl PrepareObserver for ChannelObserver {
    fn progress(&self, progress: PrepareProgressDto) {
        if let Ok(mut snapshot) = self.snapshot.lock() {
            *snapshot = Some(progress.clone());
        }
        if let Some(channel) = &self.channel {
            let _ = channel.send(progress);
        }
    }
}

/// Comando IPC: prepara el entorno Python de una instalación hecha por la app
/// (T1.5B). La interfaz solo envía el identificador de instalación: la ruta,
/// el Python base, los comandos, el entorno y los plazos los resuelve Rust
/// desde el recibo, el manifiesto, los hechos del sistema y la capa de
/// procesos.
///
/// Solo alcanza instalaciones CON recibo de la app (las instalaciones del
/// usuario no se tocan nunca: `notAppManaged`). Ejecuta el Python base y el
/// pip de la venv SIEMPRE por la capa de procesos (Job Object kill-on-close,
/// captura, sin shell, entorno saneado): es la única parte de la app que
/// ejecuta programas que no son el motor.
///
/// Rechaza con `pythonBaseMissing` (sin ejecutar nada) si no hay Python base
/// válido, con `inUse` si la instalación está en uso, con `insufficientSpace`
/// si el espacio declarado no cabe y con `cancelled` si se cancela. UNA sola
/// operación de motor a la vez (instalación o preparación:
/// `operationInProgress`).
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_prepare(
    app: tauri::AppHandle,
    facts_cache: State<'_, SystemFactsCache>,
    manager: State<'_, PrepareManager>,
    installation_id: String,
    on_progress: tauri::ipc::Channel<PrepareProgressDto>,
) -> Result<PrepareReport, PrepareCommandError> {
    // Plaza de preparación en curso + exclusión con instalaciones (plaza
    // compartida): una segunda concurrente se rechaza con `operationInProgress`
    // (no se encolan ni se sustituyen).
    let guard = manager
        .begin(&installation_id, now_ms())
        .map_err(PrepareCommandError::from)?;
    let observer = Arc::new(ChannelObserver {
        channel: Some(on_progress),
        snapshot: Arc::clone(&guard.progress),
    });
    let result = run_prepare_job(
        &app,
        &facts_cache,
        &installation_id,
        &guard.cancel,
        observer,
    )
    .await;
    // El guard libera las plazas al caer (éxito, error o unwind).
    drop(guard);
    result.map_err(PrepareCommandError::from)
}

/// Comando IPC: cancela la preparación en curso (colaborativa: la tarea la
/// recoge entre fases y las tareas de proceso entre sondeos). Devuelve `true`
/// si había preparación que cancelar; `false` si no había ninguna en curso.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn engine_prepare_cancel(manager: State<'_, PrepareManager>) -> bool {
    manager.cancel()
}

/// Comando IPC: estado de la preparación en curso (remontaje de la interfaz:
/// qué instalación se está preparando + último progreso conocido). Solo
/// lectura del manager.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn engine_prepare_status(manager: State<'_, PrepareManager>) -> PrepareStatusDto {
    manager.status()
}

/// Cuerpo del comando independiente (separado del wrapper IPC para que el
/// error tipado viaje sin anotaciones repetidas): localización del recibo,
/// comprobación de uso, hechos del sistema, manifiesto, Python base y
/// ejecución del núcleo en el pool de bloqueo.
async fn run_prepare_job(
    app: &tauri::AppHandle,
    facts_cache: &SystemFactsCache,
    installation_id: &str,
    cancel: &Arc<AtomicBool>,
    observer: Arc<ChannelObserver>,
) -> Result<PrepareReport, PrepareError> {
    // 1. Raíz de instalaciones de la app (ámbito autorizado comprobado; la
    //    MISMA raíz que instalación y desinstalación).
    let base = install::resolve_install_base(app)
        .map_err(|error| PrepareError::Storage(UiText::literal(error.to_string())))?;
    let root = install::engines_root(&base);
    if let Some(block) = crate::engines::scope::scope_block(&root, true) {
        return Err(PrepareError::OutsideScope(block.ui_reason()));
    }
    // 2. Recibo + validación estructural de la ruta (E/S: pool de bloqueo).
    //    Sin recibo de la app: `notAppManaged` (las instalaciones del usuario
    //    no se tocan nunca).
    let receipt = tauri::async_runtime::spawn_blocking({
        let root = root.clone();
        let installation_id = installation_id.to_string();
        move || install::locate_installation(&root, &installation_id)
    })
    .await
    .map_err(|error| {
        PrepareError::Storage(
            UiText::new("prepare.reason.taskFailed").text("error", error.to_string()),
        )
    })?
    .map_err(PrepareError::from)?;
    // 3. Comprobación de uso (supervisor + perfiles guardados): modificar la
    //    .venv con un motor en ejecución no es seguro (misma política que la
    //    desinstalación de T1.5A). A Strata solo le estorba estar en marcha:
    //    `strata update` escribe en su carpeta de datos, no en la instalación
    //    (T11).
    let install_dir = PathBuf::from(&receipt.install_dir);
    let blockers = install::collect_usage_blockers(app, &install_dir)
        .map_err(|error| PrepareError::Storage(UiText::literal(error.to_string())))?;
    let blockers = blocking_uses(&receipt.engine_id, blockers);
    if !blockers.is_empty() {
        return Err(PrepareError::InUse(install::in_use_message(&blockers)));
    }
    // 4. Hechos del sistema (misma política de bajo demanda que la
    //    instalación de T1.5A: vale lo leído hace un momento).
    let facts = crate::system::ipc::resolve_system_facts(app, facts_cache, false)
        .await
        .map_err(PrepareError::Internal)?
        .facts;
    // 5. Manifiesto del motor (sin él no se prepara nada).
    let manifest = match super::manifest::load_builtin(&receipt.engine_id) {
        Ok(Some(manifest)) => manifest,
        Ok(None) => {
            return Err(PrepareError::ManifestIncomplete(
                UiText::new("prepare.reason.engineNoManifest")
                    .text("engine", receipt.engine_id.to_string()),
            ));
        }
        Err(error) => {
            return Err(PrepareError::ManifestIncomplete(
                UiText::new("install.reason.engineInvalidManifest")
                    .text("engine", receipt.engine_id.to_string())
                    .text("error", error.to_string()),
            ));
        }
    };
    // 5b. Strata (T1.7A): la preparación del motor es OTRO comando
    // documentado (`strata update` bajo supervisor): sin especificación
    // Python, sin Python base y sin `.venv` —el Terminal trae su propio
    // runtime incluido—. Se conservan las mismas plazas (cancelación +
    // exclusión mutua de operaciones), el mismo contrato de informe y la
    // misma comprobación de uso del paso 3.
    if receipt.engine_id == super::strata::ENGINE_ID {
        let exe_path = receipt.exe_path().ok_or_else(|| {
            PrepareError::Storage(UiText::new("prepare.reason.receiptEntrypoint"))
        })?;
        let strata_plan = StrataPrepPlan {
            installation_id: receipt.installation_id.clone(),
            version: receipt.version.clone(),
            install_dir: install_dir.clone(),
            exe_path,
            facts: facts.clone(),
            backend: super::strata_engines::missing_here(None, &facts)
                .map(|missing| missing.backend),
            observer: Some(observer),
            cancel: Some(Arc::clone(cancel)),
        };
        return tauri::async_runtime::spawn_blocking(move || {
            run_strata_update(&strata_plan, &RealTaskRunner)
        })
        .await
        .map_err(|error| {
            PrepareError::Storage(
                UiText::new("prepare.reason.taskFailed").text("error", error.to_string()),
            )
        })?;
    }
    // 6. Qué declara el manifiesto (qué se prepara y con qué mínimos).
    let spec = match preparation_declaration(&manifest) {
        PreparationDeclaration::Needed(spec) => spec,
        PreparationDeclaration::Nothing => {
            return Err(PrepareError::ManifestIncomplete(UiText::new(
                "prepare.reason.nothingToPrepare",
            )));
        }
        PreparationDeclaration::Incomplete(reason) => {
            return Err(PrepareError::ManifestIncomplete(reason));
        }
    };
    // 7. Python base ELEGIBLE de los hechos del sistema (ruta absoluta +
    //    evidencia de archivo + versión ≥ mínimo). Sin él NO se ejecuta
    //    nada: se orienta al usuario (userAction, SIN enlaces).
    let python_base = select_python_base(&facts, &spec.python_min)
        .ok_or_else(|| PrepareError::PythonBaseMissing(python_base_guidance(&spec.python_min)))?;
    // 8. Ejecutable de la instalación (entrypoint del recibo) para la
    //    repetición de la comprobación de T1.4C.
    let exe_path = receipt
        .exe_path()
        .ok_or_else(|| PrepareError::Storage(UiText::new("prepare.reason.receiptEntrypoint")))?;
    // 9. Núcleo de la preparación en el pool de bloqueo (lanza procesos y
    //    lee archivos: el hilo del runtime de Tauri nunca se bloquea).
    let plan = PreparePlan {
        installation_id: receipt.installation_id.clone(),
        engine_id: receipt.engine_id.clone(),
        version: receipt.version.clone(),
        install_dir: install_dir.clone(),
        exe_path,
        spec,
        python_base: PathBuf::from(&python_base.exe_path),
        python_version: python_base
            .version
            .clone()
            .unwrap_or_else(|| "desconocida".to_string()),
        facts,
        observer: Some(observer),
        cancel: Some(Arc::clone(cancel)),
        timeouts: PrepareTimeouts::default(),
    };
    tauri::async_runtime::spawn_blocking(move || run_preparation(&plan, &RealTaskRunner))
        .await
        .map_err(|error| {
            PrepareError::Storage(
                UiText::new("prepare.reason.taskFailed").text("error", error.to_string()),
            )
        })?
}

// ---------------------------------------------------------------------------
// Pruebas (fixtures aislados; NINGUNA prueba ejecuta Python, pip ni procesos
// reales: el doble de la frontera `TaskRunner` guioniza los resultados y el
// único proceso REAL del módulo es el auxiliar del binario de pruebas en las
// pruebas de la capa `processes::task`)
// ---------------------------------------------------------------------------

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("task.output.detail", &[("parts", ParamKind::UiTextList)]),
    UiCode::new("task.output.exitCode", &[("code", ParamKind::Int)]),
    UiCode::new("task.output.noExitCode", &[]),
    UiCode::new(
        "task.output.stream",
        &[("label", ParamKind::Text), ("text", ParamKind::Text)],
    ),
    UiCode::new(
        "task.output.streamTruncated",
        &[("label", ParamKind::Text), ("text", ParamKind::Text)],
    ),
    UiCode::new(
        "task.output.streamCut",
        &[("label", ParamKind::Text), ("text", ParamKind::Text)],
    ),
    UiCode::new(
        "task.output.streamCutTruncated",
        &[("label", ParamKind::Text), ("text", ParamKind::Text)],
    ),
    UiCode::new("strata.update.unexpected", &[]),
    UiCode::new("prepare.venv.incomplete", &[]),
    UiCode::new("prepare.venv.invalid", &[]),
    UiCode::new("prepare.error.notAppManaged", &[("id", ParamKind::Text)]),
    UiCode::new("prepare.error.inUse", &[("detail", ParamKind::UiText)]),
    UiCode::new(
        "prepare.error.outsideScope",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("prepare.error.cancelled", &[]),
    UiCode::new(
        "prepare.error.inProgress",
        &[("occupant", ParamKind::UiText)],
    ),
    UiCode::new(
        "prepare.error.venvCreation",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new(
        "prepare.error.packageInstall",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new(
        "prepare.error.noBinaryWheel",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new("prepare.error.network", &[("detail", ParamKind::UiText)]),
    UiCode::new("prepare.error.inactivity", &[("phase", ParamKind::UiText)]),
    UiCode::new("prepare.error.timeout", &[("phase", ParamKind::UiText)]),
    UiCode::new(
        "prepare.error.insufficientSpace",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new(
        "prepare.error.unsupportedPlatform",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("prepare.error.pipCheck", &[("detail", ParamKind::UiText)]),
    UiCode::new("prepare.error.spawn", &[("reason", ParamKind::UiText)]),
    UiCode::new("prepare.error.storage", &[("reason", ParamKind::UiText)]),
    UiCode::new(
        "prepare.error.manifestIncomplete",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "prepare.error.strataUpdate",
        &[("phrase", ParamKind::UiText), ("detail", ParamKind::UiText)],
    ),
    UiCode::new("prepare.error.internal", &[("reason", ParamKind::UiText)]),
    UiCode::new("prepare.phase.creatingEnvironment", &[]),
    UiCode::new("prepare.phase.installingPackages", &[]),
    UiCode::new("prepare.phase.verifyingEnvironment", &[]),
    UiCode::new("prepare.phase.updatingEngine", &[]),
    UiCode::new("prepare.reason.checkMissing", &[]),
    UiCode::new(
        "prepare.reason.markerNotSerialized",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.markerNotWritten",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.hashNotRead",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new("prepare.reason.windowsOnly", &[]),
    UiCode::new(
        "prepare.reason.cleanupFailed",
        &[("error", ParamKind::UiText), ("cleanup", ParamKind::UiText)],
    ),
    UiCode::new("prepare.error.noBundledRuntime", &[]),
    UiCode::new(
        "prepare.reason.updateNoExitCode",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new("prepare.reason.noDependencyReport", &[]),
    UiCode::new(
        "prepare.reason.incompleteVenvNotRemoved",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.spaceEstimate",
        &[("needed", ParamKind::UiText), ("free", ParamKind::UiText)],
    ),
    UiCode::new(
        "prepare.space.checked",
        &[("needed", ParamKind::UiText), ("free", ParamKind::UiText)],
    ),
    UiCode::new(
        "prepare.reason.venvNotChecked",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.venvNotDirectory",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new("prepare.reason.pythonNotFile", &[("path", ParamKind::Text)]),
    UiCode::new(
        "prepare.reason.pythonNotFound",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.pythonNotChecked",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.previousVenvNotRemoved",
        &[
            ("reason", ParamKind::UiText),
            ("path", ParamKind::Text),
            ("error", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "prepare.reason.requirementsNotRead",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.requirementsNotFile",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.requirementsNotFound",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "prepare.reason.requirementsNotChecked",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new("prepare.reason.pipTooOld", &[("detail", ParamKind::UiText)]),
    UiCode::new(
        "prepare.reason.phaseEnded",
        &[("phase", ParamKind::UiText), ("detail", ParamKind::UiText)],
    ),
    UiCode::new("operation.label.otherPrepare", &[]),
    UiCode::new(
        "prepare.reason.engineNoManifest",
        &[("engine", ParamKind::Text)],
    ),
    UiCode::new("prepare.reason.receiptEntrypoint", &[]),
    UiCode::new("prepare.reason.nothingToPrepare", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Directorio temporal aislado por prueba (mismo patrón que el resto de
    /// módulos: fixtures FICTICIOS en carpetas temporales del sistema, nunca
    /// del equipo real).
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-prepare-{tag}-{:x}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// Resultado de tarea de éxito (código 0, sin salida).
    fn ok_result() -> TaskResult {
        TaskResult {
            exit_code: Some(0),
            timed_out: false,
            inactivity_timed_out: false,
            cancelled: false,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    /// Resultado de tarea fallida con código y salida guionizados.
    fn fail_result(exit_code: u32, stdout: &str, stderr: &str) -> TaskResult {
        TaskResult {
            exit_code: Some(exit_code),
            timed_out: false,
            inactivity_timed_out: false,
            cancelled: false,
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    /// Resultado de tarea terminada por la capa por plazo TOTAL.
    fn timed_out_result() -> TaskResult {
        TaskResult {
            exit_code: None,
            timed_out: true,
            inactivity_timed_out: false,
            cancelled: false,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    /// Resultado de tarea terminada por la capa por INACTIVIDAD (T1.5B).
    fn inactivity_result() -> TaskResult {
        TaskResult {
            exit_code: None,
            timed_out: false,
            inactivity_timed_out: true,
            cancelled: false,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    /// Resultado de tarea terminada por la capa por CANCELACIÓN.
    fn cancelled_result() -> TaskResult {
        TaskResult {
            exit_code: None,
            timed_out: false,
            inactivity_timed_out: false,
            cancelled: true,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    /// Manifiesto con las comprobaciones que declara la preparación
    /// (pythonBase mínimo + pythonVenv/pythonRequirements appManaged): el
    /// MISMO esquema que el manifiesto real de Basalt para esas tres
    /// dependencias.
    fn prepare_manifest() -> EngineManifest {
        serde_json::from_str(
            r#"{
            "schemaVersion": 1,
            "engineId": "basalt",
            "appliesTo": {},
            "packages": [],
            "requirements": [
                { "id": "python-base", "kind": "runtimeDependency", "name": "Python base",
                  "check": { "type": "pythonBase", "minVersion": "3.12" },
                  "provision": "userAction",
                  "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } },
                { "id": "python-venv", "kind": "runtimeDependency", "name": ".venv",
                  "check": { "type": "pythonVenv", "dir": ".venv", "minVersion": "3.12" },
                  "provision": "appManaged",
                  "evidence": { "source": "docs/platforms.md", "verifiedAt": "2026-12-09" } },
                { "id": "python-requirements", "kind": "runtimeDependency", "name": "requirements",
                  "check": { "type": "pythonRequirements", "file": "requirements.txt", "venvDir": ".venv" },
                  "provision": "appManaged",
                  "evidence": { "source": "requirements.txt", "verifiedAt": "2026-12-09" } }
            ]
        }"#,
        )
        .expect("manifiesto de prueba válido")
    }

    /// Candidato de Python base con evidencia de archivo (3.12).
    fn python_candidate(exe_path: &str) -> PythonBaseCandidate {
        PythonBaseCandidate {
            exe_path: exe_path.to_string(),
            source: super::super::system_facts::PythonBaseSource::KnownDirectory,
            version: Some("3.12".to_string()),
            version_evidence: Some(UiText::new("probe.python.dll").int("minor", 12)),
        }
    }

    /// Hechos Windows x64 con Python base 3.12 y directorio de búsqueda de
    /// bibliotecas vacío (las comprobaciones de CUDA quedarán `missing`:
    /// honestidad —sin bibliotecas no se afirma cumplimiento—).
    fn facts_windows_with_python() -> SystemFacts {
        SystemFacts {
            os: Some(super::super::manifest::Os::Windows),
            arch: Some(super::super::manifest::Arch::X64),
            python_base: vec![python_candidate(r"C:\ficticio\Python312\python.exe")],
            ..crate::engines::system_facts::current()
        }
    }

    /// Lanzamiento registrado por el doble de la frontera de ejecución: el
    /// contrato EXACTO (programa, argumentos, entorno, directorio de trabajo
    /// y plazos) sin ejecutar nada.
    #[derive(Debug, Clone)]
    struct RecordedCall {
        program: String,
        args: Vec<String>,
        env: Option<Vec<(String, String)>>,
        working_dir: Option<String>,
        timeout: Option<Duration>,
        inactivity_timeout: Option<Duration>,
    }

    /// Doble de la frontera de ejecución: guioniza resultados SIN ejecutar
    /// nada (mismo patrón que `FixtureTransport` de T1.5A) y registra el
    /// lanzamiento EXACTO. Cuando la fase de la venv sale con éxito, simula
    /// su efecto observable (crea la estructura mínima de la venv:
    /// `pyvenv.cfg` + intérprete).
    struct FakeTaskRunner {
        /// Resultados guionizados en orden de llamada (agotados: éxito).
        scripted: Mutex<std::collections::VecDeque<TaskResult>>,
        /// Lanzamientos registrados en orden.
        calls: Mutex<Vec<RecordedCall>>,
        /// ¿Simular el efecto de la creación de la venv? (falso para
        /// ejercitar «la venv se creó sin intérprete»).
        create_venv_structure: bool,
    }

    impl FakeTaskRunner {
        fn new() -> Self {
            Self {
                scripted: Mutex::new(std::collections::VecDeque::new()),
                calls: Mutex::new(Vec::new()),
                create_venv_structure: true,
            }
        }

        /// Doble SIN efecto de la creación de la venv: la fase «crea» con
        /// éxito pero NO deja estructura (ejercita «la venv se creó sin
        /// intérprete está rota y se declara»).
        fn without_venv_structure() -> Self {
            Self {
                create_venv_structure: false,
                ..Self::new()
            }
        }

        fn script(&self, results: Vec<TaskResult>) {
            self.scripted.lock().expect("mutex").extend(results);
        }

        fn calls(&self) -> Vec<RecordedCall> {
            self.calls.lock().expect("mutex").clone()
        }

        /// Argumentos de la llamada número `index` (0 = primera).
        fn call_args(&self, index: usize) -> Vec<String> {
            self.calls()
                .get(index)
                .unwrap_or_else(|| panic!("hay al menos {} llamadas", index + 1))
                .args
                .clone()
        }
    }

    impl TaskRunner for FakeTaskRunner {
        fn run(&self, request: TaskRequest) -> Result<TaskResult, ProcessError> {
            self.calls.lock().expect("mutex").push(RecordedCall {
                program: request.options.program.to_string_lossy().into_owned(),
                args: request.options.args.clone(),
                env: request.options.env.clone(),
                working_dir: request
                    .options
                    .working_dir
                    .map(|dir| dir.to_string_lossy().into_owned()),
                timeout: request.timeout,
                inactivity_timeout: request.inactivity_timeout,
            });
            // Resultado guionizado (agotado el guion: éxito con código 0).
            let result = self
                .scripted
                .lock()
                .expect("mutex")
                .pop_front()
                .unwrap_or_else(ok_result);
            // El observador de salida EN FLUJO recibe la salida guionizada
            // (igual que la capa real: trozos que pueden partir líneas).
            if let Some(observer) = &request.on_output {
                observer(result.stdout.as_bytes());
                observer(result.stderr.as_bytes());
            }
            // Efecto observable de la fase de la venv cuando sale con éxito.
            let args = request.options.args.clone();
            let is_venv_call = args.first().map(String::as_str) == Some("-m")
                && args.get(1).map(String::as_str) == Some("venv");
            if is_venv_call && self.create_venv_structure && result.exit_code == Some(0) {
                let target = PathBuf::from(args.get(2).cloned().unwrap_or_default());
                std::fs::create_dir_all(target.join("Scripts")).expect("crear Scripts de la venv");
                std::fs::write(target.join("pyvenv.cfg"), b"version = 3.12.10\n")
                    .expect("escribir pyvenv.cfg");
                std::fs::write(target.join("Scripts").join("python.exe"), b"ficticio")
                    .expect("escribir el intérprete ficticio");
            }
            // Efecto observable del pip install cuando sale con éxito: los
            // requisitos fijados quedan INSTALADOS (dist-info en el
            // site-packages de la venv). El doble simula el efecto de pip,
            // nunca lo ejecuta. La ruta del requirements viaja como último
            // argumento (después de `-r`): su carpeta padre es la instalación
            // (la venv cuelga de ella).
            let is_pip_install_call = args.first().map(String::as_str) == Some("-m")
                && args.get(1).map(String::as_str) == Some("pip")
                && args.get(2).map(String::as_str) == Some("install");
            if is_pip_install_call && result.exit_code == Some(0) {
                if let Some(requirements) = args.last() {
                    let requirements = PathBuf::from(requirements);
                    let install_dir = requirements
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_default();
                    let venv_dir = install_dir.join(".venv");
                    if let Ok(text) = std::fs::read_to_string(&requirements) {
                        let site_packages = venv_dir.join("Lib").join("site-packages");
                        std::fs::create_dir_all(&site_packages).expect("crear site-packages");
                        for line in text.lines() {
                            // Solo requisitos fijados reconocibles (el doble
                            // simula pip: nunca ejecuta nada real). La versión
                            // del dist-info es la FIJADA (el doble simula el
                            // efecto de pip: instala la versión fijada).
                            let (name, version) = match line.split_once("==") {
                                Some((name, version)) => (name.trim(), version.trim()),
                                None => continue,
                            };
                            if name.is_empty() || name.starts_with('#') || name.starts_with('-') {
                                continue;
                            }
                            let dir_name = format!("{name}-{version}.dist-info");
                            std::fs::create_dir_all(site_packages.join(dir_name))
                                .expect("crear dist-info");
                        }
                    }
                }
            }
            Ok(result)
        }
    }

    /// Instalación de la app SIN `.venv` (lo que trae un paquete recién
    /// extraído): `bin/basalt.exe` ficticio + `requirements.txt` con un
    /// paquete fijado. Devuelve la ruta del ejecutable.
    fn build_bare_installation(dir: &Path) -> PathBuf {
        let install = dir.join("basalt").join("1.0.0");
        std::fs::create_dir_all(install.join("bin")).expect("crear bin");
        std::fs::write(install.join("bin").join("basalt.exe"), b"ficticio")
            .expect("escribir el ejecutable ficticio");
        std::fs::write(install.join("requirements.txt"), b"mockpkg==1.0.0\n")
            .expect("requirements.txt");
        install.join("bin").join("basalt.exe")
    }

    /// Escribe un marcador de preparación COMPLETA válido en la venv.
    fn write_valid_marker(venv_dir: &Path) {
        let hash = format!("sha256:{}", "a".repeat(64));
        write_marker(venv_dir, "3.12.10", &hash).expect("marcador válido")
    }

    /// Instalación de la app YA COMPLETA según T1.4C + marcador:
    /// `bin/basalt.exe`, `.venv` válida (pyvenv.cfg 3.12 + intérprete) CON
    /// marcador, `requirements.txt` con un paquete fijado y su dist-info en
    /// el site-packages. Devuelve la ruta del ejecutable.
    fn build_ready_installation(dir: &Path) -> PathBuf {
        let exe_path = build_bare_installation(dir);
        let install = exe_path.parent().and_then(Path::parent).expect("raíz");
        let venv = install.join(".venv");
        std::fs::create_dir_all(venv.join("Scripts")).expect("crear Scripts");
        std::fs::create_dir_all(
            venv.join("Lib")
                .join("site-packages")
                .join("mockpkg-1.0.0.dist-info"),
        )
        .expect("crear dist-info");
        std::fs::write(venv.join("pyvenv.cfg"), b"version = 3.12.10\n").expect("pyvenv.cfg");
        std::fs::write(venv.join("Scripts").join("python.exe"), b"ficticio")
            .expect("intérprete ficticio");
        write_valid_marker(&venv);
        exe_path
    }

    /// Plan de preparación sobre una instalación YA construida.
    fn plan_for(install_dir: &Path, exe_path: &Path, facts: SystemFacts) -> PreparePlan {
        PreparePlan {
            installation_id: "app-basalt-0123456789abcdef".to_string(),
            engine_id: "basalt".to_string(),
            version: "1.0.0".to_string(),
            install_dir: install_dir.to_path_buf(),
            exe_path: exe_path.to_path_buf(),
            spec: PreparationSpec {
                python_min: "3.12".to_string(),
                venv_rel: ".venv".to_string(),
                requirements_rel: "requirements.txt".to_string(),
            },
            python_base: PathBuf::from(r"C:\ficticio\Python312\python.exe"),
            python_version: "3.12.10".to_string(),
            facts,
            observer: None,
            cancel: None,
            timeouts: PrepareTimeouts::default(),
        }
    }

    /// Raíz de instalación a partir del ejecutable ficticio.
    fn install_root(exe_path: &Path) -> PathBuf {
        exe_path
            .parent()
            .and_then(Path::parent)
            .expect("raíz")
            .to_path_buf()
    }

    // -----------------------------------------------------------------------
    // Pruebas puras: declaración del manifiesto, Python base, comandos exactos
    // -----------------------------------------------------------------------

    #[test]
    fn el_manifiesto_declara_qué_se_prepara() {
        // El esquema de Basalt (pythonBase + pythonVenv/pythonRequirements
        // appManaged) se declara completo.
        let manifest = prepare_manifest();
        match preparation_declaration(&manifest) {
            PreparationDeclaration::Needed(spec) => {
                assert_eq!(spec.python_min, "3.12");
                assert_eq!(spec.venv_rel, ".venv");
                assert_eq!(spec.requirements_rel, "requirements.txt");
            }
            other => panic!("el manifiesto de prueba se declara completo: {other:?}"),
        }
        // Un manifiesto SIN dependencias appManaged de Python: nada que
        // preparar (declarado, nunca simulado).
        let sin_app_managed: EngineManifest = serde_json::from_str(
            r#"{
            "schemaVersion": 1,
            "engineId": "basalt",
            "appliesTo": {},
            "packages": [],
            "requirements": [
                { "id": "cuda", "kind": "runtimeDependency", "name": "CUDA",
                  "check": { "type": "sharedLibrary", "os": "windows", "patterns": ["cudart64_13*.dll"] },
                  "provision": "userAction",
                  "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
            ]
        }"#,
        )
        .expect("manifiesto sin appManaged válido");
        assert_eq!(
            preparation_declaration(&sin_app_managed),
            PreparationDeclaration::Nothing
        );
        // Esquema incompleto (appManaged declarado pero falta pythonBase):
        // fail-closed, se declara el motivo.
        let incompleto: EngineManifest = serde_json::from_str(
            r#"{
            "schemaVersion": 1,
            "engineId": "basalt",
            "appliesTo": {},
            "packages": [],
            "requirements": [
                { "id": "python-venv", "kind": "runtimeDependency", "name": ".venv",
                  "check": { "type": "pythonVenv", "dir": ".venv", "minVersion": "3.12" },
                  "provision": "appManaged",
                  "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
            ]
        }"#,
        )
        .expect("manifiesto incompleto válido");
        match preparation_declaration(&incompleto) {
            PreparationDeclaration::Incomplete(reason) => {
                assert!(!reason.code.is_empty(), "el motivo se declara");
            }
            other => panic!("el esquema incompleto se declara: {other:?}"),
        }
    }

    #[test]
    fn se_selecciona_el_primer_python_base_elegible() {
        // Elegible = ruta absoluta + versión con evidencia ≥ mínimo. El orden
        // del sondeo manda (determinismo).
        let facts = SystemFacts {
            python_base: vec![
                // Por debajo del mínimo (3.9 < 3.12): no elegible.
                PythonBaseCandidate {
                    version: Some("3.9".to_string()),
                    ..python_candidate(r"C:\ficticio\Python39\python.exe")
                },
                // Sin evidencia de versión: no elegible (nunca se ejecuta el
                // intérprete para averiguarla).
                PythonBaseCandidate {
                    exe_path: r"C:\ficticio\raro\python.exe".to_string(),
                    source: super::super::system_facts::PythonBaseSource::Path,
                    version: None,
                    version_evidence: None,
                },
                // Ruta relativa: fuera (defensa en profundidad).
                PythonBaseCandidate {
                    exe_path: r"relativo\python.exe".to_string(),
                    source: super::super::system_facts::PythonBaseSource::Path,
                    version: Some("3.13".to_string()),
                    version_evidence: Some("ficticio".into()),
                },
                // Elegible (3.13 ≥ 3.12).
                PythonBaseCandidate {
                    exe_path: r"C:\ficticio\Python313\python.exe".to_string(),
                    source: super::super::system_facts::PythonBaseSource::Path,
                    version: Some("3.13".to_string()),
                    version_evidence: Some(UiText::new("probe.python.dll").int("minor", 13)),
                },
            ],
            ..crate::engines::system_facts::current()
        };
        let elegible = select_python_base(&facts, "3.12").expect("hay un elegible");
        assert_eq!(elegible.exe_path, r"C:\ficticio\Python313\python.exe");
        // Ningún elegible (todos por debajo del mínimo): `None` — la
        // preparación NO ejecuta nada y orienta al usuario.
        let bajos = SystemFacts {
            python_base: vec![PythonBaseCandidate {
                version: Some("3.9".to_string()),
                ..python_candidate(r"C:\ficticio\Python39\python.exe")
            }],
            ..crate::engines::system_facts::current()
        };
        assert!(select_python_base(&bajos, "3.12").is_none());
        // La orientación lleva la frase declarada. T3b 4b-4 (D6 A): la frase
        // está en el diccionario; que no lleve enlaces lo comprueba
        // backend.test.ts en los dos idiomas.
        assert_eq!(
            python_base_guidance("3.12"),
            UiText::new("dependency.guidance.python").text("minimum", "3.12")
        );
    }

    #[test]
    fn los_comandos_exactos_llevan_los_argumentos_declarados() {
        // 1. <python_base> -m venv <instalación>\.venv
        assert_eq!(
            venv_args(Path::new(r"C:\instalación\.venv")),
            vec!["-m", "venv", r"C:\instalación\.venv"]
        );
        // 2. <venv_python> -m pip install … (todas las opciones justificadas,
        //    incluido el tope de red `--timeout`).
        let install_args = pip_install_args(Path::new(r"C:\instalación\requirements.txt"));
        assert_eq!(
            install_args,
            vec![
                "-m",
                "pip",
                "install",
                "--isolated",
                "--no-input",
                "--disable-pip-version-check",
                "--only-binary=:all:",
                "--index-url",
                "https://pypi.org/simple",
                "--timeout",
                "60",
                "-r",
                r"C:\instalación\requirements.txt",
            ]
        );
        // NO se actualiza pip: la venv nace con el pip del Python base.
        assert!(!install_args.iter().any(|arg| arg.contains("upgrade")));
        // 3. <venv_python> -m pip check
        assert_eq!(pip_check_args(), vec!["-m", "pip", "check"]);
    }

    #[test]
    fn la_venv_existente_solo_se_conserva_si_es_válida() {
        let dir = TempDir::new("venv-valida");
        let venv = dir.path().join(".venv");
        // Sin .venv: no válida (se creará).
        assert!(!venv_is_valid(&venv, "3.12"));
        // .venv válida (pyvenv.cfg 3.12 + intérprete).
        std::fs::create_dir_all(venv.join("Scripts")).expect("Scripts");
        std::fs::write(venv.join("pyvenv.cfg"), b"version = 3.12.10\n").expect("cfg");
        std::fs::write(venv.join("Scripts").join("python.exe"), b"ficticio").expect("python");
        assert!(venv_is_valid(&venv, "3.12"));
        // Versión por debajo del mínimo: NO válida (se retira y se crea nueva).
        assert!(!venv_is_valid(&venv, "3.13"));
        // Sin intérprete: NO válida (a medias).
        std::fs::remove_file(venv.join("Scripts").join("python.exe")).expect("quitar python");
        assert!(!venv_is_valid(&venv, "3.12"));
        // Sin pyvenv.cfg legible: NO válida (duda = se reconstruye).
        std::fs::write(venv.join("Scripts").join("python.exe"), b"ficticio").expect("python");
        std::fs::remove_file(venv.join("pyvenv.cfg")).expect("quitar cfg");
        assert!(!venv_is_valid(&venv, "3.12"));
    }

    #[test]
    fn el_marcador_se_escribe_y_se_valida_por_esquema() {
        let dir = TempDir::new("marcador");
        let venv = dir.path();
        // Sin marcador: no marcado (incompleto en instalación de la app).
        assert!(read_marker(venv).is_none());
        // Marcador válido: se lee íntegro (versión, fecha, pip check, hash).
        let hash = format!("sha256:{}", "b".repeat(64));
        write_marker(venv, "3.12.10", &hash).expect("marcador escrito");
        let marker = read_marker(venv).expect("marcado válido");
        assert_eq!(marker.schema_version, MARKER_SCHEMA_VERSION);
        assert_eq!(marker.python_version, "3.12.10");
        assert_eq!(marker.pip_check, "passed");
        assert_eq!(marker.requirements_sha256, hash);
        assert!(marker.provisioned_at_ms > 0);
        // JSON corrupto: no marcado (nunca se afirma sobre lo ilegible).
        std::fs::write(venv.join(MARKER_FILE_NAME), b"{no es json").expect("escribir");
        assert!(read_marker(venv).is_none());
        // Esquema desconocido (versión de esquema distinta): no marcado.
        let otro_esquema = format!(
            r#"{{"schemaVersion":99,"pythonVersion":"3.12.10","provisionedAtMs":1,"pipCheck":"passed","requirementsSha256":"{hash}"}}"#
        );
        std::fs::write(venv.join(MARKER_FILE_NAME), otro_esquema).expect("escribir");
        assert!(read_marker(venv).is_none());
        // Hash mal formado: no marcado.
        let hash_malo = r#"{"schemaVersion":1,"pythonVersion":"3.12.10","provisionedAtMs":1,"pipCheck":"passed","requirementsSha256":"sha256:xyz"}"#;
        std::fs::write(venv.join(MARKER_FILE_NAME), hash_malo).expect("escribir");
        assert!(read_marker(venv).is_none());
    }

    #[test]
    fn el_hash_de_requirements_es_sha256_en_la_forma_del_contrato() {
        let dir = TempDir::new("hash-requirements");
        let requirements = dir.path().join("requirements.txt");
        std::fs::write(&requirements, b"mockpkg==1.0.0\n").expect("escribir");
        let hash = requirements_sha256(&requirements).expect("hash calculado");
        assert!(hash.starts_with("sha256:"), "{hash}");
        let hex = hash.strip_prefix("sha256:").expect("prefijo");
        assert_eq!(hex.len(), 64);
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
        // Determinismo: el mismo contenido produce el mismo hash.
        let hash2 = requirements_sha256(&requirements).expect("hash repetido");
        assert_eq!(hash, hash2);
    }

    #[test]
    fn el_contador_de_paquetes_cuenta_solo_los_requisitos_fijados() {
        // Total = requisitos directos reconocibles del requirements.txt.
        let mut counter = PipPackageCounter::new(Some("numpy==1.26.0\npandas==2.2.0\n"));
        assert!(counter.has_total());
        // «Collecting numpy==1.26.0» → recogido 1 de 2.
        let (collected, total) = counter.push(b"Collecting numpy==1.26.0\n");
        assert_eq!((collected, total), (1, 2));
        // Dependencia TRANSITIVA («pytz (from pandas…)») NO cuenta; el
        // requisito fijado sí.
        let (collected, total) =
            counter.push(b"Collecting pytz (from pandas==2.2.0)\nCollecting pandas==2.2.0\n");
        assert_eq!((collected, total), (2, 2));
        // Repetir un «Collecting» ya contado no lo duplica.
        let (collected, total) = counter.push(b"Collecting numpy==1.26.0\n");
        assert_eq!((collected, total), (2, 2));
        // Líneas que no son «Collecting» no afectan.
        let (collected, total) = counter.push(b"Installing collected packages: numpy, pandas\n");
        assert_eq!((collected, total), (2, 2));
        // Sin requisitos reconocibles: sin total declarable (nunca se
        // inventan números).
        let mut sin_total = PipPackageCounter::new(Some("# solo comentarios\n"));
        assert!(!sin_total.has_total());
        let (collected, total) = sin_total.push(b"Collecting numpy==1.26.0\n");
        assert_eq!((collected, total), (0, 0));
    }

    #[test]
    fn el_contador_cuenta_los_requisitos_ya_satisfechos() {
        // T1.6 (arreglo menor): al repetir una preparación, pip NO vuelve a
        // decir «Collecting» de lo ya instalado — emite «Requirement already
        // satisfied: X» — y el contador se quedaba en «0 de N» aunque todo
        // esté instalado. Ambas formas cuentan como paquete resuelto.
        let mut counter = PipPackageCounter::new(Some("numpy==1.26.0\npandas==2.2.0\n"));
        assert!(counter.has_total());
        // «Requirement already satisfied: numpy==1.26.0 in …» → resuelto 1 de 2.
        let (collected, total) = counter.push(
            b"Requirement already satisfied: numpy==1.26.0 in C:\\venv\\Lib\\site-packages (from -r requirements.txt (line 1))\n",
        );
        assert_eq!((collected, total), (1, 2));
        // El requisito fijado también cuenta (y la transitoria NO).
        let (collected, total) = counter.push(
            b"Requirement already satisfied: pytz (from pandas==2.2.0)\nRequirement already satisfied: pandas==2.2.0\n",
        );
        assert_eq!((collected, total), (2, 2));
        // Repetir una línea ya contado no la duplica.
        let (collected, total) = counter.push(b"Requirement already satisfied: numpy==1.26.0\n");
        assert_eq!((collected, total), (2, 2));
        // Mezcla de ambas formas: numpy ya satisfecho + pandas en Collecting.
        let mut counter2 = PipPackageCounter::new(Some("a==1.0\nb==2.0\nc==3.0\n"));
        let (collected, total) = counter2.push(b"Requirement already satisfied: a==1.0\n");
        assert_eq!((collected, total), (1, 3));
        let (collected, total) = counter2.push(b"Collecting b==2.0\n");
        assert_eq!((collected, total), (2, 3));
        let (collected, total) = counter2.push(b"Collecting c==3.0\n");
        assert_eq!((collected, total), (3, 3));
        // Líneas que no son ninguna de las dos formas no afectan.
        let (collected, total) = counter2.push(b"Installing collected packages: b, c\n");
        assert_eq!((collected, total), (3, 3));
    }

    #[test]
    fn el_contador_de_repeticion_llega_al_total_con_todo_instalado() {
        // Escenario REAL de la repetición de una preparación: los N requisitos
        // directos fijados están ya instalados y pip solo emite líneas
        // «Requirement already satisfied». El contador debe llegar a «N de N»
        // (antes se quedaba en «0 de N»).
        let requirements = "numpy==1.26.0\npandas==2.2.0\nscipy==1.13.0\n";
        let mut counter = PipPackageCounter::new(Some(requirements));
        let output = "Requirement already satisfied: numpy==1.26.0 in C:\\venv\\Lib\\site-packages (from -r requirements.txt (line 1))\n\
                      Requirement already satisfied: pandas==2.2.0 in C:\\venv\\Lib\\site-packages (from -r requirements.txt (line 2))\n\
                      Requirement already satisfied: scipy==1.13.0 in C:\\venv\\Lib\\site-packages (from -r requirements.txt (line 3))\n\
                      WARNING: Package(s) not found: nothing\n";
        let (collected, total) = counter.push(output.as_bytes());
        assert_eq!(
            (collected, total),
            (3, 3),
            "repetición con todo instalado debe contar 3 de 3"
        );
    }

    #[test]
    fn el_contador_reensambla_líneas_partidas_entre_trozos() {
        // Los bytes llegan EN FLUJO y pueden partir líneas (o UTF-8): el
        // contador reensambla con su buffer pendiente.
        let mut counter = PipPackageCounter::new(Some("pkg==1.0\n"));
        let (collected, _) = counter.push(b"Collecting p");
        assert_eq!(collected, 0, "la línea aún no está completa");
        let (collected, total) = counter.push(b"kg==1.0\n");
        assert_eq!((collected, total), (1, 1));
        // CRLF también cierra línea.
        let mut counter2 = PipPackageCounter::new(Some("otro==2.0\r\n"));
        let (collected2, total2) = counter2.push(b"Collecting otro==2.0\r\n");
        assert_eq!((collected2, total2), (1, 1));
    }

    #[test]
    fn el_entorno_del_hijo_se_sanea_por_lista_permitida() {
        // T1.5B — corrección del fallo real de la validación manual: el
        // entorno heredado puede contener entradas con nombre INVÁLIDO para el
        // bloque del hijo —las variables ocultas de Windows cuyo nombre
        // contiene `=` (p. ej. `=C:` o `=ExitCode`, que cmd.exe crea)—. El
        // enfoque anterior (heredar + excluir unos pocos) las dejaba colar y
        // `processes::windows::to_env_block` las rechazaba, abortando el
        // lanzamiento con `spawnFailed`. La LISTA PERMITIDA las omite, las
        // declara por nombre y solo conserva lo listado.
        let source = vec![
            // Entradas INVÁLIDAS (nombre con `=`): se omiten y se declaran.
            ("=C:".to_string(), "C:\\".to_string()),
            ("=ExitCode".to_string(), "0".to_string()),
            ("MAL=nombre".to_string(), "valor".to_string()),
            // Válidas pero NO permitidas (ya no se heredan): las que el
            // enfoque anterior excluía a mano + cualquier otra no listada.
            ("PYTHONHOME".to_string(), "C:\\otro".to_string()),
            ("PYTHONPATH".to_string(), "C:\\libs".to_string()),
            ("PIP_INDEX_URL".to_string(), "http://no-oficial".to_string()),
            ("VIRTUAL_ENV".to_string(), "C:\\venv".to_string()),
            ("PYTHONUNBUFFERED".to_string(), "1".to_string()),
            // Permitidas: se conservan.
            ("PATH".to_string(), "C:\\Windows".to_string()),
            ("SYSTEMROOT".to_string(), "C:\\Windows".to_string()),
            ("TEMP".to_string(), "C:\\Temp".to_string()),
            ("HTTPS_PROXY".to_string(), "http://proxy:3128".to_string()),
        ];
        let (kept, omitted) = sanitized_environment_from(source);
        let names: Vec<String> = kept.iter().map(|(n, _)| n.clone()).collect();
        // NINGUNA entrada inválida se cuela en el entorno del hijo.
        assert!(
            !names.iter().any(|n| n.contains('=')),
            "un nombre con «=» se coló: {names:?}"
        );
        assert!(!names.contains(&"PYTHONHOME".to_string()));
        assert!(!names.contains(&"PIP_INDEX_URL".to_string()));
        assert!(!names.contains(&"VIRTUAL_ENV".to_string()));
        assert!(
            !names.contains(&"PYTHONUNBUFFERED".to_string()),
            "lo no permitido no se hereda: {names:?}"
        );
        // Las permitidas se conservan (el proxy si existe).
        assert!(names.contains(&"PATH".to_string()));
        assert!(names.contains(&"SYSTEMROOT".to_string()));
        assert!(names.contains(&"TEMP".to_string()));
        assert!(names.contains(&"HTTPS_PROXY".to_string()));
        // PYTHONNOUSERSITE=1 SIEMPRE fijado.
        assert!(kept.contains(&("PYTHONNOUSERSITE".to_string(), "1".to_string())));
        // Las inválidas se DECLARAN por nombre (nunca por valor).
        assert!(
            omitted.contains(&"=C:".to_string()),
            "declarada por nombre: {omitted:?}"
        );
        assert!(omitted.contains(&"=ExitCode".to_string()));
        assert!(omitted.contains(&"MAL=nombre".to_string()));
        // Toda variable conservada tiene nombre válido (la capa de procesos la
        // aceptaría: el bloqueo del fallo real queda eliminado).
        for (name, _) in &kept {
            assert!(is_valid_env_name(name), "nombre inválido se coló: {name}");
        }
        // PYTHONDONTWRITEBYTECODE NO se fija (decisión declarada en la
        // cabecera de `sanitized_environment`).
        assert!(
            !names
                .iter()
                .any(|n| n.eq_ignore_ascii_case("PYTHONDONTWRITEBYTECODE")),
            "PYTHONDONTWRITEBYTECODE no se fija (decisión declarada)"
        );
    }

    #[test]
    fn el_detalle_de_ejecución_declara_código_y_truncamiento() {
        let result = TaskResult {
            exit_code: Some(2),
            timed_out: false,
            inactivity_timed_out: false,
            cancelled: false,
            stdout: "salida normal".to_string(),
            stderr: "ERROR: algo falló".to_string(),
            stdout_truncated: false,
            stderr_truncated: true,
        };
        let detail = execution_detail(&result);
        assert!(detail.has("task.output.exitCode"), "{detail}");
        assert!(detail.carries("ERROR: algo falló"), "{detail}");
        // Lo truncado se DECLARA (nunca se oculta).
        assert!(detail.has("task.output.streamTruncated"), "{detail}");
    }

    #[test]
    fn los_códigos_de_error_son_estables() {
        assert_eq!(
            PrepareError::PythonBaseMissing("x".into()).code(),
            "pythonBaseMissing"
        );
        assert_eq!(
            PrepareError::NotAppManaged("x".into()).code(),
            "notAppManaged"
        );
        assert_eq!(PrepareError::InUse("x".into()).code(), "inUse");
        assert_eq!(PrepareError::Cancelled.code(), "cancelled");
        assert_eq!(
            PrepareError::OperationInProgress("x".into()).code(),
            "operationInProgress"
        );
        assert_eq!(
            PrepareError::VenvCreationFailed { detail: "x".into() }.code(),
            "venvCreationFailed"
        );
        assert_eq!(
            PrepareError::PackageInstallFailed { detail: "x".into() }.code(),
            "packageInstallFailed"
        );
        assert_eq!(
            PrepareError::NoBinaryWheel { detail: "x".into() }.code(),
            "noBinaryWheel"
        );
        assert_eq!(
            PrepareError::NetworkUnavailable { detail: "x".into() }.code(),
            "networkUnavailable"
        );
        assert_eq!(
            PrepareError::InactivityTimeout {
                phase: PreparePhase::InstallingPackages
            }
            .code(),
            "inactivityTimeout"
        );
        assert_eq!(
            PrepareError::Timeout {
                phase: PreparePhase::CreatingEnvironment
            }
            .code(),
            "timeout"
        );
        assert_eq!(
            PrepareError::InsufficientSpace("x".into()).code(),
            "insufficientSpace"
        );
        assert_eq!(
            PrepareError::UnsupportedPlatform("x".into()).code(),
            "unsupportedPlatform"
        );
        assert_eq!(
            PrepareError::PipCheckFailed { detail: "x".into() }.code(),
            "pipCheckFailed"
        );
        assert_eq!(PrepareError::SpawnFailed("x".into()).code(), "spawnFailed");
        assert_eq!(PrepareError::Storage("x".into()).code(), "storageError");
        assert_eq!(
            PrepareError::ManifestIncomplete("x".into()).code(),
            "manifestIncomplete"
        );
        assert_eq!(PrepareError::Internal("x".into()).code(), "internalError");
    }

    #[test]
    fn la_instalacion_no_de_la_app_se_declara_not_app_managed() {
        // La localización de una instalación SIN recibo de la app (instalación
        // del usuario) produce el rechazo declarado: las instalaciones del
        // usuario no se tocan nunca.
        let error = PrepareError::from(super::super::install::InstallError::InstallationNotFound(
            "det-basalt-abc".to_string(),
        ));
        assert_eq!(
            error,
            PrepareError::NotAppManaged("det-basalt-abc".to_string())
        );
        assert_eq!(error.code(), "notAppManaged");
        let message = error.to_string();
        assert!(message.contains("prepare.error.notAppManaged"), "{message}");
    }

    #[test]
    fn la_plataforma_no_soportada_se_declara_sin_ejecuciones() {
        // La puerta de plataforma (T1.5B): en una plataforma SIN implementación
        // de la capa de procesos, la preparación declara `unsupportedPlatform`
        // y NO ejecuta nada (el doble registra cero lanzamientos). En Windows
        // la puerta no se activa: se verifica el contrato del error y que el
        // núcleo en Windows NO lo declara por sí solo.
        let dir = TempDir::new("plataforma");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let result = run_preparation(&plan, &runner);
        if cfg!(windows) {
            // En Windows la preparación procede (la puerta no bloquea).
            assert!(
                result.is_ok(),
                "en Windows la preparación ejecuta: {result:?}"
            );
        } else {
            let error = result.expect_err("fuera de Windows se declara");
            assert_eq!(error.code(), "unsupportedPlatform");
            assert!(runner.calls().is_empty(), "sin ejecuciones a medias");
        }
        // El contrato del error es independiente de la plataforma actual.
        let declarado = PrepareError::UnsupportedPlatform("prueba".into());
        assert_eq!(declarado.code(), "unsupportedPlatform");
        assert!(
            declarado
                .to_string()
                .contains("prepare.error.unsupportedPlatform")
        );
    }

    #[test]
    fn solo_la_preparación_lanza_programas_en_engines() {
        // Revisión estática (T1.5B): el LANZAMIENTO DIRECTO de la capa de
        // procesos dentro de `engines/` es exclusivo del módulo de preparación
        // (las agujas se ensamblan desde fragmentos para que el fuente de
        // ESTA prueba no las contenga de forma literal).
        //
        // T1.7A — la regla se PRECISA (no se relaja): los TIPOS de la capa
        // (`TaskRequest`, `SpawnOptions`) los consume además `install.rs`,
        // pero SOLO a través de la frontera INYECTABLE (`TaskRunner`): la
        // verificación post-extracción de Strata recibe el ejecutor inyectado
        // y nunca lanza nada directamente (la prueba estática propia de
        // `install.rs` sigue vedando el lanzamiento directo de `Command`).
        // Ningún OTRO módulo referencia los tipos ni lanza.
        let run_task = ["run", "_task", "_process"].join("");
        let spawn_cap = ["spawn", "_captured"].join("");
        let task_req = ["Task", "Request"].join("");
        let spawn_opt = ["Spawn", "Options"].join("");
        let direct_needles = [run_task.clone(), spawn_cap.clone()];
        let type_needles = [task_req.clone(), spawn_opt.clone()];
        for (name, source) in [
            ("engines/adapter.rs", include_str!("adapter.rs")),
            ("engines/basalt.rs", include_str!("basalt.rs")),
            ("engines/catalog.rs", include_str!("catalog.rs")),
            ("engines/chat.rs", include_str!("chat.rs")),
            ("engines/chat_ipc.rs", include_str!("chat_ipc.rs")),
            ("engines/config.rs", include_str!("config.rs")),
            ("engines/dependencies.rs", include_str!("dependencies.rs")),
            ("engines/discovery.rs", include_str!("discovery.rs")),
            ("engines/download.rs", include_str!("download.rs")),
            ("engines/error.rs", include_str!("error.rs")),
            ("engines/extract.rs", include_str!("extract.rs")),
            ("engines/http.rs", include_str!("http.rs")),
            ("engines/install.rs", include_str!("install.rs")),
            ("engines/ipc.rs", include_str!("ipc.rs")),
            ("engines/manifest.rs", include_str!("manifest.rs")),
            ("engines/mod.rs", include_str!("mod.rs")),
            ("engines/operation.rs", include_str!("operation.rs")),
            ("engines/paths.rs", include_str!("paths.rs")),
            ("engines/probe.rs", include_str!("probe.rs")),
            ("engines/registry.rs", include_str!("registry.rs")),
            ("engines/requirements.rs", include_str!("requirements.rs")),
            ("engines/sse.rs", include_str!("sse.rs")),
            ("engines/store.rs", include_str!("store.rs")),
            ("engines/strata.rs", include_str!("strata.rs")),
            ("engines/system_facts.rs", include_str!("system_facts.rs")),
            ("engines/types.rs", include_str!("types.rs")),
        ] {
            // El lanzamiento DIRECTO: exclusivo de la preparación.
            for needle in &direct_needles {
                assert!(
                    !source.contains(needle),
                    "{name} lanza directamente ({needle}): solo la preparación puede"
                );
            }
            // Los tipos de la frontera inyectable: preparación e instalación
            // (T1.7A: la verificación post-extracción de Strata pasa por la
            // frontera `TaskRunner` inyectada, nunca por un lanzamiento
            // directo). El resto de módulos: ni los tipos.
            if name != "engines/install.rs" {
                for needle in &type_needles {
                    assert!(
                        !source.contains(needle),
                        "{name} referencia la capa de procesos ({needle}): solo la preparación \
                         y la instalación (frontera inyectable, T1.7A) pueden"
                    );
                }
            }
        }
        // cordura del escaneo: el módulo de preparación SÍ contiene las
        // agujas de la capa de procesos en su CÓDIGO DE PRODUCCIÓN (si el
        // escaneo degenerara en vacío, esto lo delata). `spawn_captured` NO
        // se exige a la preparación: ella lanza SIEMPRE a través de la capa
        // «de tarea» (`run_task_process`), nunca del lanzamiento nativo
        // directo. El texto de ESTA prueba se excluye: las agujas se
        // ensamblan desde fragmentos precisamente para no aparecer
        // literales en el fuente.
        let prepare_source = include_str!("prepare.rs");
        let prepare_production = prepare_source
            .split("// Pruebas (fixtures aislados")
            .next()
            .expect("el módulo separa producción y pruebas");
        for needle in [&run_task, &task_req, &spawn_opt] {
            assert!(
                prepare_production.contains(needle),
                "la preparación usa la capa de procesos ({needle})"
            );
        }
    }

    // -----------------------------------------------------------------------
    // Pruebas de integración: flujo completo, reanudación, reconstrucción
    // -----------------------------------------------------------------------

    #[test]
    fn la_preparación_completa_ejecuta_los_comandos_exactos_y_deja_marcador() {
        let dir = TempDir::new("completa");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        // Espacio libre DECLARADO en los hechos (100 GiB > 2 GiB de la
        // estimación): la comprobación previa procede y se declara.
        let facts = SystemFacts {
            disk_free_bytes: Some(100 * 1024 * 1024 * 1024),
            ..facts_windows_with_python()
        };
        let plan = plan_for(&install_dir, &exe_path, facts);

        let report = run_preparation(&plan, &runner).expect("preparación completa");

        // Fase final declarada.
        assert_eq!(report.phases_completed.len(), 3);
        // Tres lanzamientos: venv → pip install → pip check (orden exacto).
        let calls = runner.calls();
        assert_eq!(calls.len(), 3, "tres lanzamientos: {calls:?}");
        // 1. venv: el PYTHON BASE ejecuta `-m venv <inst>\.venv`.
        assert_eq!(
            calls[0].program, r"C:\ficticio\Python312\python.exe",
            "la venv se crea con el Python base"
        );
        assert_eq!(
            calls[0].args,
            vec![
                "-m",
                "venv",
                &format!("{}\\.venv", install_dir.to_string_lossy())
            ],
            "el destino de la venv es la ruta de instalación"
        );
        // 2. pip install: el intérprete de la VENV (nunca el base) con las
        //    opciones exactas y el requirements de la instalación.
        let venv_python = install_dir.join(".venv").join("Scripts").join("python.exe");
        assert_eq!(
            calls[1].program,
            venv_python.to_string_lossy(),
            "pip se ejecuta con el intérprete de la venv"
        );
        assert_eq!(
            calls[1].args,
            pip_install_args(&install_dir.join("requirements.txt")),
            "las opciones del pip install son las exactas"
        );
        // 3. pip check: el MISMO intérprete de la venv.
        assert_eq!(
            calls[2].program,
            venv_python.to_string_lossy(),
            "pip check usa el intérprete de la venv"
        );
        assert_eq!(calls[2].args, vec!["-m", "pip", "check"]);
        // Directorio de trabajo = carpeta de instalación en las tres fases.
        for call in &calls {
            assert_eq!(
                call.working_dir.as_deref(),
                Some(install_dir.to_string_lossy().as_ref()),
                "el directorio de trabajo es la instalación"
            );
        }
        // Entorno saneado en las tres fases (PYTHONNOUSERSITE fijado).
        for call in &calls {
            let env = call.env.as_deref().expect("entorno saneado");
            assert!(
                env.contains(&("PYTHONNOUSERSITE".to_string(), "1".to_string())),
                "PYTHONNOUSERSITE fijado"
            );
        }
        // Plazos declarados: venv total, install SIN tope total + inactividad,
        // verify total.
        assert_eq!(calls[0].timeout, Some(Duration::from_secs(180)));
        assert_eq!(calls[0].inactivity_timeout, None);
        assert_eq!(calls[1].timeout, None, "pip install SIN tope total");
        assert_eq!(calls[1].inactivity_timeout, Some(Duration::from_secs(300)));
        assert_eq!(calls[2].timeout, Some(Duration::from_secs(180)));
        // Marcador completo al final (pip check pasó).
        let marker = read_marker(&install_dir.join(".venv")).expect("marcador completo");
        assert_eq!(marker.pip_check, "passed");
        assert!(!marker.python_version.is_empty());
        assert_eq!(
            marker.requirements_sha256,
            requirements_sha256(&install_dir.join("requirements.txt")).expect("hash"),
            "el hash del marcador es el del requirements REAL"
        );
        // La comprobación repetida queda completa (la venv + requirements ya
        // están; solo queda CUDA —declara honestamente—).
        let recheck = &report.dependencies;
        let satisfied_ids: Vec<&str> = recheck
            .checks
            .iter()
            .filter(|row| row.status == super::super::dependencies::DependencyStatus::Satisfied)
            .map(|row| row.requirement_id.as_str())
            .collect();
        assert!(
            satisfied_ids.contains(&"python-venv")
                && satisfied_ids.contains(&"python-requirements"),
            "la venv y los requirements quedan satisfechos tras preparar: {recheck:?}"
        );
        // Espacio: el hecho de prueba declara espacio libre suficiente → la
        // comprobación se DECLARA en el informe.
        assert!(
            report.space_check.is_some(),
            "la comprobación de espacio se declara: {:?}",
            report.space_check
        );
    }

    #[test]
    fn la_preparación_conserva_la_venv_valida_marcada() {
        // Instalación YA completa con marcador: NO se re-ejecuta nada (la venv
        // válida + marcador se conserva: no se destruye trabajo válido).
        let dir = TempDir::new("conserva");
        let exe_path = build_ready_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());

        let report = run_preparation(&plan, &runner).expect("preparación");
        assert_eq!(report.phases_completed.len(), 3);
        assert_eq!(
            runner.calls().len(),
            2,
            "solo pip install + pip check (la venv válida con marcador se conserva): {:?}",
            runner.calls()
        );
        assert_eq!(
            runner.call_args(0),
            pip_install_args(&install_dir.join("requirements.txt"))
        );
        assert_eq!(runner.call_args(1), pip_check_args());
    }

    #[test]
    fn la_venv_sin_marcador_o_inválida_se_reconstruye_por_completo() {
        // Caso clave de la reanudación (T1.5B): una venv QUE EXISTE pero SIN
        // marcador completo (creación interrumpida, pip caído a medias) es
        // INCOMPLETA: se RETIRA Y SE REHACE (no se conserva ni se reutiliza).
        let dir = TempDir::new("rehacer");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        // Venv a medias: válida estructuralmente pero SIN marcador (pip no
        // terminó: no hay dist-info).
        let venv = install_dir.join(".venv");
        std::fs::create_dir_all(venv.join("Scripts")).expect("Scripts");
        std::fs::write(venv.join("pyvenv.cfg"), b"version = 3.12.10\n").expect("cfg");
        std::fs::write(venv.join("Scripts").join("python.exe"), b"ficticio").expect("intérprete");
        // Señal de «a medias»: la venv trae un archivo que la venv nueva NO
        // puede tener (demuestra que se RETIRÓ la vieja).
        std::fs::write(venv.join("MARCA-DE-LO-VIEJO"), b"viejo").expect("marca vieja");

        let runner = FakeTaskRunner::new();
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let report = run_preparation(&plan, &runner).expect("preparación tras rehacer");
        assert_eq!(report.phases_completed.len(), 3);
        // TRES llamadas: la venv SE RECREÓ (la incompleta se retiró primero).
        assert_eq!(runner.calls().len(), 3, "{:?}", runner.calls());
        assert_eq!(
            runner.call_args(0),
            vec![
                "-m",
                "venv",
                &format!("{}\\.venv", install_dir.to_string_lossy())
            ]
        );
        // La marca de la venv VIEJA desapareció (retirada entera).
        assert!(
            !venv.join("MARCA-DE-LO-VIEJO").exists(),
            "la venv vieja se retiró entera (no se reutilizó)"
        );
        // Marcador completo al final.
        assert!(read_marker(&venv).is_some());
    }

    #[test]
    fn el_fallo_de_los_paquetes_deja_la_instalación_sin_venv_a_medias() {
        // Fallo del pip install (código ≠ 0): se TERMINA el árbol y se retira
        // la venv COMPLETA (nunca queda una venv media válida).
        let dir = TempDir::new("fallo-pip");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        // venv OK → pip install FALLA (código 1).
        runner.script(vec![ok_result(), fail_result(1, "", "ERROR: algo falló")]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());

        let error = run_preparation(&plan, &runner).expect_err("el fallo se declara");
        assert_eq!(error.code(), "packageInstallFailed");
        // El mensaje declara el fallo con la salida REAL (el código estable
        // viaja por separado: el mensaje es legible en español).
        assert!(error.to_string().contains("ERROR: algo falló"), "{error}");
        // La venv se retiró POR COMPLETO (aunque la creación fue exitosa).
        assert!(
            !install_dir.join(".venv").exists(),
            "la venv media se retiró tras el fallo"
        );
        // La instalación sobrevive (solo se retira la venv).
        assert!(exe_path.exists(), "la instalación sobrevive al fallo");
    }

    #[test]
    fn el_fallo_de_creación_de_la_venv_no_deja_restos() {
        // La CREACIÓN de la venv falla (código ≠ 0): se declara el motivo con
        // la salida real; no hay venv que retirar (la creación falló antes de
        // tocar disco) y la instalación queda intacta.
        let dir = TempDir::new("fallo-venv");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        runner.script(vec![fail_result(1, "", "sin espacio")]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());

        let error = run_preparation(&plan, &runner).expect_err("el fallo se declara");
        assert_eq!(error.code(), "venvCreationFailed");
        assert!(
            error.to_string().contains("sin espacio"),
            "motivo real: {error}"
        );
        assert!(exe_path.exists(), "la instalación intacta");
        assert!(
            !install_dir.join(".venv").exists(),
            "sin restos de la creación fallida"
        );
    }

    #[test]
    fn la_cancelación_durante_pip_retira_la_venv() {
        // Cancelación COOPERATIVA: el token se comprueba entre fases y la
        // capa de procesos devuelve `cancelled`. Si la cancelación llega
        // DURANTE el pip install (la venv ya se creó), la venv se retira y el
        // error declarado es `cancelled`.
        let dir = TempDir::new("cancela-pip");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        // La venv se crea OK; el pip devuelve cancelado.
        runner.script(vec![ok_result(), cancelled_result()]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());

        let error = run_preparation(&plan, &runner).expect_err("la cancelación se declara");
        assert_eq!(error.code(), "cancelled");
        assert!(
            !install_dir.join(".venv").exists(),
            "la venv media se retiró al cancelar"
        );
    }

    #[test]
    fn la_cancelación_antes_de_tocar_la_venv_no_deja_nada() {
        // Cancelación ANTES de la creación de la venv (entre fases): se
        // declara `cancelled` y NO se ejecuta ningún comando (la preparación
        // no empezó: no hay nada que retirar).
        let dir = TempDir::new("cancela-temprano");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        let cancel = Arc::new(AtomicBool::new(true));
        let plan = PreparePlan {
            cancel: Some(cancel),
            ..plan_for(&install_dir, &exe_path, facts_windows_with_python())
        };
        let error = run_preparation(&plan, &runner).expect_err("la cancelación se declara");
        assert_eq!(error.code(), "cancelled");
        assert!(runner.calls().is_empty(), "sin ejecuciones canceladas");
        assert!(!install_dir.join(".venv").exists());
    }

    #[test]
    fn una_venv_creada_sin_intérprete_se_declara_rota() {
        // La fase de la venv «crea» con éxito pero NO deja la forma esperada
        // (sin intérprete): la venv resultante está ROTA y se DECLARA
        // (fail-closed: nunca se afirma una preparación sobre una venv sin
        // intérprete). No se ejecuta nada más.
        let dir = TempDir::new("venv-rota");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::without_venv_structure();
        runner.script(vec![ok_result()]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());

        let error = run_preparation(&plan, &runner).expect_err("la venv rota se declara");
        assert_eq!(error.code(), "venvCreationFailed", "{error}");
        assert!(
            runner.calls().len() == 1,
            "solo se lanzó la creación de la venv: {:?}",
            runner.calls()
        );
        // La venv rota (creada por la ejecución) se retiró: sin restos.
        assert!(
            !install_dir.join(".venv").exists(),
            "la venv rota se retiró tras el fallo"
        );
        assert!(exe_path.exists(), "la instalación sobrevive");
    }

    // -----------------------------------------------------------------------
    // Pruebas de plazos, espacio y clasificación de fallos
    // -----------------------------------------------------------------------

    #[test]
    fn los_plazos_de_cada_fase_se_declaran() {
        // venv: tope TOTAL; pip install: SIN tope total + tope de
        // INACTIVIDAD; pip check: tope total. Cada agotamiento declara su
        // código con la fase exacta.
        let dir = TempDir::new("plazos");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);

        // venv agota su tope total → `timeout` con la fase exacta (el
        // mensaje lleva la etiqueta legible de la fase, no el código).
        let runner = FakeTaskRunner::new();
        runner.script(vec![timed_out_result()]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let error = run_preparation(&plan, &runner).expect_err("tope declarado");
        assert_eq!(error.code(), "timeout");
        assert!(
            error
                .to_string()
                .contains("prepare.phase.creatingEnvironment"),
            "{error}"
        );
        assert!(!install_dir.join(".venv").exists());

        // pip install por INACTIVIDAD → `inactivityTimeout` con la fase de
        // instalación de paquetes (y la venv media se retira).
        let runner = FakeTaskRunner::new();
        runner.script(vec![ok_result(), inactivity_result()]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let error = run_preparation(&plan, &runner).expect_err("inactividad declarada");
        assert_eq!(error.code(), "inactivityTimeout");
        assert!(
            error
                .to_string()
                .contains("prepare.phase.installingPackages"),
            "{error}"
        );
        assert!(!install_dir.join(".venv").exists());

        // pip check agota su tope → `timeout` con la fase de verificación.
        let runner = FakeTaskRunner::new();
        runner.script(vec![ok_result(), ok_result(), timed_out_result()]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let error = run_preparation(&plan, &runner).expect_err("tope declarado");
        assert_eq!(error.code(), "timeout");
        assert!(
            error
                .to_string()
                .contains("prepare.phase.verifyingEnvironment"),
            "{error}"
        );
    }

    #[test]
    fn el_espacio_insuficiente_se_declara_antes_de_ejecutar() {
        // Estimación declarada (2 GiB) > espacio libre → `insufficientSpace`
        // SIN ejecutar nada (la comprobación es previa). Espacio DESCONOCIDO
        // (el equipo no lo declara) NO bloquea: se declara la duda y se
        // procede (fail-open honesto para el flujo principal).
        let dir = TempDir::new("espacio");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);

        // Espacio insuficiente declarado en los hechos.
        let facts = SystemFacts {
            disk_free_bytes: Some(500 * 1024 * 1024), // 500 MiB < 2 GiB
            ..facts_windows_with_python()
        };
        let runner = FakeTaskRunner::new();
        let plan = plan_for(&install_dir, &exe_path, facts);
        let error = run_preparation(&plan, &runner).expect_err("espacio declarado");
        assert_eq!(error.code(), "insufficientSpace");
        assert!(runner.calls().is_empty(), "sin ejecuciones sin espacio");

        // Espacio DESCONOCIDO: no bloquea (procede la preparación).
        let facts = SystemFacts {
            disk_free_bytes: None,
            ..facts_windows_with_python()
        };
        let runner = FakeTaskRunner::new();
        let plan = plan_for(&install_dir, &exe_path, facts);
        let report = run_preparation(&plan, &runner).expect("procede sin dato de espacio");
        assert_eq!(report.phases_completed.len(), 3);
        assert!(
            report.space_check.is_none(),
            "sin dato de espacio: nada que afirmar (la duda queda declarada en \
             la política: NO se afirma «espacio suficiente» sobre lo desconocido): {:?}",
            report.space_check
        );
    }

    /// Sin Internet, lo último que dice pip es «No matching distribution»,
    /// igual que cuando no hay paquete para el Python del equipo.
    #[test]
    fn sin_internet_no_se_culpa_al_python_del_equipo() {
        let kind = |parts: &[&str]| classify_pip_failure(&parts.concat());
        let retry = "WARNING: Retrying (Retry(total=0, connect=None, read=None, redirect=None, \
             status=None)) after connection broken by 'NameResolutionError(\"HTTPSConnection(\
             host='pypi.org', port=443): Failed to resolve 'pypi.org' ([Errno 11001] getaddrinfo \
             failed)\")': /simple/numpy/\n";
        let proxy = "WARNING: Retrying (Retry(total=0)) after connection broken by \
             'ProxyError('Cannot connect to proxy.', OSError(0))': /simple/numpy/\n";
        let saw = |versions: &str| {
            format!(
                "ERROR: Could not find a version that satisfies the requirement numpy==2.3.4 \
                 (from versions: {versions})\nERROR: No matching distribution found for \
                 numpy==2.3.4\n"
            )
        };
        let (none, some) = (saw("none"), saw("1.26.4, 2.0.0"));
        for trouble in [retry, proxy] {
            assert!(matches!(
                kind(&[trouble, &none]),
                PipFailureKind::NetworkUnavailable
            ));
        }
        // El índice contestó: a la primera, o después de insistir.
        for reached in [&[none.as_str()][..], &[&some], &[retry, &some]] {
            assert!(matches!(kind(reached), PipFailureKind::NoBinaryWheel));
        }
    }

    #[test]
    fn los_fallos_de_pip_se_clasifican_por_su_salida_real() {
        // Clasificación best-effort de la salida del pip (patrones
        // declarados): sin rueda binaria, red y pip demasiado antiguo.
        let dir = TempDir::new("clasificación");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);

        // «No matching distribution» → noBinaryWheel.
        let runner = FakeTaskRunner::new();
        runner.script(vec![
            ok_result(),
            fail_result(
                1,
                "",
                "ERROR: Could not find a version that satisfies the requirement mockpkg==1.0.0 (no matching distribution)",
            ),
        ]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let error = run_preparation(&plan, &runner).expect_err("clasificado");
        assert_eq!(error.code(), "noBinaryWheel", "{error}");

        // Errores de red → networkUnavailable.
        let runner = FakeTaskRunner::new();
        runner.script(vec![
            ok_result(),
            fail_result(
                1,
                "",
                "WARNING: Retrying (Retry(total=0)) … Failed to establish a new connection",
            ),
        ]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let error = run_preparation(&plan, &runner).expect_err("clasificado");
        assert_eq!(error.code(), "networkUnavailable", "{error}");

        // «you are using pip version X … consider upgrading» → fallo con
        // mensaje claro (pip demasiado antiguo: la venv nace con el pip del
        // base; la app NO lo actualiza —decisión declarada—).
        let runner = FakeTaskRunner::new();
        runner.script(vec![
            ok_result(),
            fail_result(
                1,
                "",
                "ERROR: You are using pip version 21.0; however, version 24.0 is available.",
            ),
        ]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let error = run_preparation(&plan, &runner).expect_err("clasificado");
        assert_eq!(error.code(), "packageInstallFailed", "{error}");
        assert!(
            error.to_string().contains("prepare.reason.pipTooOld"),
            "el mensaje menciona pip: {error}"
        );

        // Fallo genérico (patrón desconocido) → packageInstallFailed con la
        // salida REAL declarada.
        let runner = FakeTaskRunner::new();
        runner.script(vec![ok_result(), fail_result(1, "", "boom inesperado")]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());
        let error = run_preparation(&plan, &runner).expect_err("declarado");
        assert_eq!(error.code(), "packageInstallFailed");
        assert!(error.to_string().contains("boom inesperado"), "{error}");
    }

    #[test]
    fn el_fallo_del_pip_check_retira_la_venv() {
        // El `pip check` final FALLA (dependencias inconsistentes): la venv
        // NO queda marcada ni utilizable → se retira y se declara el fallo.
        let dir = TempDir::new("pip-check-falla");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        runner.script(vec![
            ok_result(),
            ok_result(),
            fail_result(1, "", "mockpkg 1.0.0 requires six, which is not installed."),
        ]);
        let plan = plan_for(&install_dir, &exe_path, facts_windows_with_python());

        let error = run_preparation(&plan, &runner).expect_err("el fallo se declara");
        assert_eq!(error.code(), "pipCheckFailed");
        assert!(
            !install_dir.join(".venv").exists(),
            "la venv sin verificar se retiró"
        );
    }

    #[test]
    fn la_venv_conservada_no_se_retira_si_el_fallo_es_antes_de_modificarla() {
        // La venv ya existía ANTES de esta preparación (válida + marcada) y
        // se CONSERVA. Un fallo ANTES de que pip la modifique (p. ej. la
        // cancelación entre fases, justo después de conservar la venv) NO la
        // retira: esta ejecución no la creó ni la modificó (la limpieza
        // está acotada a lo que ESTA ejecución tocó). El fallo se declara.
        let dir = TempDir::new("venv-ajena");
        let exe_path = build_ready_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        // venv conservada (marcada) → la cancelación llega ANTES del pip
        // install (entre fases): no se lanza nada más y la venv ajena queda.
        let cancel = Arc::new(AtomicBool::new(true));
        let plan = PreparePlan {
            cancel: Some(cancel),
            ..plan_for(&install_dir, &exe_path, facts_windows_with_python())
        };
        let error = run_preparation(&plan, &runner).expect_err("la cancelación se declara");
        assert_eq!(error.code(), "cancelled");
        assert!(
            runner.calls().is_empty(),
            "sin ejecuciones tras cancelar: {:?}",
            runner.calls()
        );
        assert!(
            install_dir.join(".venv").exists(),
            "la venv ajena conservada NO se retiró (esta ejecución no la tocó)"
        );
        assert!(exe_path.exists());
    }

    // -----------------------------------------------------------------------
    // Pruebas del manager + plaza compartida (una sola operación a la vez)
    // -----------------------------------------------------------------------

    /// Observador de prueba: registra cada progreso recibido.
    #[derive(Default)]
    struct RecordingObserver {
        progress: Mutex<Vec<PrepareProgressDto>>,
    }

    impl PrepareObserver for RecordingObserver {
        fn progress(&self, progress: PrepareProgressDto) {
            self.progress.lock().expect("mutex").push(progress);
        }
    }

    #[test]
    fn el_manager_solo_permita_una_preparación_a_la_vez() {
        let manager = PrepareManager::new(Arc::new(OperationGate::new()));
        // Sin preparación en curso: el estado lo declara.
        assert!(!manager.status().in_progress);
        assert!(!manager.cancel(), "sin preparación que cancelar");

        // Reserva OK: el estado pasa a «en curso» con identidad + progreso.
        let guard = manager
            .begin("det-basalt-0123456789abcdef", 1_000)
            .expect("primera reserva");
        let status = manager.status();
        assert!(status.in_progress);
        assert_eq!(
            status.installation_id.as_deref(),
            Some("det-basalt-0123456789abcdef")
        );
        assert_eq!(status.started_at_ms, Some(1_000));
        assert!(status.progress.is_none(), "sin progreso registrado aún");

        // Segunda preparación concurrente: rechazada (no se encola ni se
        // sustituye) con `operationInProgress`.
        let second = manager.begin("det-otro-0123456789abcdef", 2_000);
        assert_eq!(second.expect_err("rechazada").code(), "operationInProgress");

        // La cancelación llega a la preparación en curso.
        assert!(manager.cancel());
        assert!(guard.cancel.load(Ordering::SeqCst));

        // Al caer el guard la plaza queda LIBRE (y la propia también).
        drop(guard);
        assert!(!manager.status().in_progress);
        let third = manager
            .begin("det-basalt-0123456789abcdef", 3_000)
            .expect("tras liberar, nueva reserva");
        drop(third);
    }

    #[test]
    fn la_plaza_compartida_excluye_instalación_y_preparación() {
        // Una sola operación de motor a la vez: instalación XOR preparación.
        let gate = Arc::new(OperationGate::new());
        // La instalación ocupa la plaza (reserva directa de la plaza: la
        // liberación explícita la hace el test con `gate.release()`, igual
        // que el guard del manager al terminar su tarea).
        gate.try_acquire(OperationKind::Install)
            .expect("primera reserva");
        assert_eq!(gate.current(), Some(OperationKind::Install));
        // La preparación concurrente se rechaza (el mensaje nombra al
        // ocupante).
        let manager = PrepareManager::new(Arc::clone(&gate));
        let error = manager
            .begin("det-basalt-0123456789abcdef", 1_000)
            .expect_err("rechazada por la instalación");
        assert_eq!(error.code(), "operationInProgress");
        assert!(
            error.to_string().contains("operation.label.install"),
            "el mensaje nombra al ocupante: {error}"
        );
        // Al liberar la instalación, la preparación procede.
        gate.release();
        let prepare_guard = manager
            .begin("det-basalt-0123456789abcdef", 2_000)
            .expect("tras liberar la instalación");
        // Ahora la plaza la ocupa la preparación: otra instalación se
        // rechaza con el ocupante declarado.
        let occupant = gate
            .try_acquire(OperationKind::Install)
            .expect_err("rechazada por la preparación");
        assert!(
            occupant.label().has("operation.label.prepare"),
            "el mensaje nombra al ocupante: {}",
            occupant.label()
        );
        drop(prepare_guard);
        // Plaza libre de nuevo.
        assert!(gate.try_acquire(OperationKind::Install).is_ok());
    }

    #[test]
    fn el_guard_liber_aunque_el_trabajo_panie() {
        // Un pánico dentro de la tarea NO deja la plaza ocupada de más
        // (liberación garantizada por `Drop`, incluso en unwind).
        let gate = Arc::new(OperationGate::new());
        let manager = PrepareManager::new(Arc::clone(&gate));
        let result = std::panic::catch_unwind(|| {
            let _guard = manager.begin("det-x", 1_000).expect("reserva");
            panic!("pánico simulado dentro de la preparación");
        });
        assert!(result.is_err());
        assert!(!manager.status().in_progress, "el estado se liberó");
        assert_eq!(
            gate.current(),
            None,
            "la plaza compartida quedó LIBRE tras el pánico"
        );
        // Un manager NUEVO sobre la MISMA plaza puede reservarla.
        let manager2 = PrepareManager::new(Arc::clone(&gate));
        let _guard2 = manager2.begin("det-y", 2_000).expect("plaza libre");
    }

    #[test]
    fn el_progreso_lleva_fase_y_conteo_reales() {
        // El flujo completo notifica las tres fases en orden y el conteo de
        // paquetes SOLO sale de la salida real del pip (nada inventado).
        let dir = TempDir::new("progreso");
        let exe_path = build_bare_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        // venv OK → pip install con salida «Collecting» → pip check OK.
        runner.script(vec![
            ok_result(),
            TaskResult {
                exit_code: Some(0),
                timed_out: false,
                inactivity_timed_out: false,
                cancelled: false,
                stdout: "Collecting mockpkg==1.0.0\n  Using cached mockpkg.whl\nInstalling collected packages: mockpkg\nSuccessfully installed mockpkg-1.0.0\n".to_string(),
                stderr: String::new(),
                stdout_truncated: false,
                stderr_truncated: false,
            },
            ok_result(),
        ]);
        let observer = Arc::new(RecordingObserver::default());
        let plan = PreparePlan {
            observer: Some(observer.clone()),
            ..plan_for(&install_dir, &exe_path, facts_windows_with_python())
        };
        let report = run_preparation(&plan, &runner).expect("preparación completa");

        // Fases notificadas en orden (mínimo una notificación por fase).
        let seen = observer.progress.lock().expect("mutex");
        let phases: Vec<_> = seen.iter().map(|p| p.phase).collect();
        assert!(
            phases.contains(&PreparePhase::CreatingEnvironment),
            "{phases:?}"
        );
        assert!(
            phases.contains(&PreparePhase::InstallingPackages),
            "{phases:?}"
        );
        assert!(
            phases.contains(&PreparePhase::VerifyingEnvironment),
            "{phases:?}"
        );
        // El conteo «X de Y» sale de la salida real: 1 de 1 (solo el requisito
        // fijado; las líneas «Using cached»/«Installing» no cuentan).
        let counting: Vec<_> = seen
            .iter()
            .filter_map(|p| {
                p.packages_collected
                    .map(|c| (c, p.packages_total.unwrap_or(0)))
            })
            .filter(|(_, total)| *total > 0)
            .collect();
        assert!(
            counting.contains(&(1, 1)),
            "conteo real 1 de 1 en el progreso: {counting:?}"
        );
        // El informe final también lleva el conteo (1 de 1).
        assert_eq!(report.packages_collected, Some(1));
        assert_eq!(report.packages_total, Some(1));
    }

    #[test]
    fn el_conteo_sin_requisitos_reconocibles_no_se_inventa() {
        // requirements.txt SIN requisitos fijados reconocibles: el progreso
        // NO declara total (ni conteo inventado).
        let dir = TempDir::new("progreso-sin-total");
        let install = dir.path().join("basalt").join("1.0.0");
        std::fs::create_dir_all(install.join("bin")).expect("bin");
        std::fs::write(install.join("bin").join("basalt.exe"), b"ficticio").expect("exe");
        std::fs::write(install.join("requirements.txt"), b"# solo comentarios\n").expect("req");
        let runner = FakeTaskRunner::new();
        let plan = plan_for(
            &install,
            &install.join("bin").join("basalt.exe"),
            facts_windows_with_python(),
        );
        let report = run_preparation(&plan, &runner).expect("preparación");
        assert!(report.packages_total.is_none(), "sin total inventado");
        // Sin total reconocible NO se declaran números (ni siquiera «0»):
        // nunca se afirma un conteo sobre lo no contable.
        assert!(
            report.packages_collected.is_none(),
            "sin total no hay conteo que declarar: {:?}",
            report.packages_collected
        );
    }

    // -----------------------------------------------------------------------
    // Golden: contrato estable del informe de preparación
    // -----------------------------------------------------------------------

    #[test]
    fn el_informe_de_preparación_mantiene_su_contrato_estable() {
        // Golden del contrato DTO del informe (campos estables que consume la
        // interfaz). Los valores son deterministas (fixtures fijos): el
        // golden fija la FORMA del contrato (claves camelCase, tipos,
        // códigos estables), no valores de una máquina real. Actualizar con
        // LAWA_UPDATE_GOLDEN=1 SOLO cuando el contrato cambie
        // deliberadamente.
        let dependencies = InstallationDependencyReport {
            exe_path: r"C:\ficticio\instalaciones\engines\basalt\0.7.2\bin\basalt.exe".to_string(),
            engine_id: Some("basalt".to_string()),
            version: Some("0.7.2".to_string()),
            app_managed: true,
            ready: false,
            pending_count: 1,
            checks: vec![
                super::super::dependencies::DependencyCheckResult {
                    requirement_id: "python-venv".to_string(),
                    name: "Python 3.12+ en la .venv de la instalación".into(),
                    check_type: super::super::dependencies::DependencyCheckType::PythonVenv,
                    min_version: Some("3.12".to_string()),
                    status: super::super::dependencies::DependencyStatus::Satisfied,
                    provision: Some(super::super::manifest::ProvisionKind::AppManaged),
                    detail: "La .venv de la instalación usa Python 3.12.10.".into(),
                    found_paths: vec![
                        r"C:\ficticio\instalaciones\engines\basalt\0.7.2\.venv".to_string(),
                    ],
                    evidence_source: Some("docs/platforms.md".into()),
                    guidance: None,
                    simple_label: UiText::new("dependency.label.pythonVenv"),
                },
                super::super::dependencies::DependencyCheckResult {
                    requirement_id: "cuda-13-runtime-libraries-windows".to_string(),
                    name: "CUDA 13: bibliotecas de runtime".into(),
                    check_type: super::super::dependencies::DependencyCheckType::SharedLibrary,
                    min_version: None,
                    status: super::super::dependencies::DependencyStatus::Missing,
                    provision: Some(super::super::manifest::ProvisionKind::UserAction),
                    detail: "No se encontró(ron) las bibliotecas.".into(),
                    found_paths: vec![],
                    evidence_source: Some("README.md".into()),
                    guidance: Some("Deja disponibles las bibliotecas CUDA 13.".into()),
                    simple_label: UiText::new("dependency.label.cudaVersion").text("major", "13"),
                },
            ],
            notes: vec![],
        };
        let report = PrepareReport {
            installation_id: "app-basalt-0123456789abcdef".to_string(),
            engine_id: "basalt".to_string(),
            version: "0.7.2".to_string(),
            install_dir: r"C:\ficticio\instalaciones\engines\basalt\0.7.2".to_string(),
            phases_completed: vec![
                PreparePhase::CreatingEnvironment,
                PreparePhase::InstallingPackages,
                PreparePhase::VerifyingEnvironment,
            ],
            packages_collected: Some(9),
            packages_total: Some(9),
            space_check: Some(
                UiText::new("prepare.space.checked")
                    .ui("needed", UiText::literal("2 GiB"))
                    .ui("free", UiText::literal("100 GiB")),
            ),
            ready: false,
            dependencies,
            finished_at_ms: 1_700_000_000_000,
        };
        crate::engines::golden::assert_golden("engine_prepare_report", &report);
    }

    #[test]
    fn los_contratos_de_preparación_dejan_goldens_para_la_interfaz() {
        // T1.5B: los contratos de la preparación que consume la interfaz —
        // ERRORES (todo el espacio de códigos, con mensajes deterministas),
        // PROGRESO (una actualización por fase) y ESTADO (activa +
        // inactiva)— se serializan con la SERIALIZACIÓN REAL (la misma que
        // produce el IPC: `PrepareCommandError`/`PrepareProgressDto`/
        // `PrepareStatusDto`) y se COMPARAN contra sus golden files. La
        // regresión TS `engineInstaller.golden.test.ts` los valida con las
        // guardas TS. Regeneración deliberada solo con `LAWA_UPDATE_GOLDEN=1`.
        //
        // Los valores son deterministas (fixtures fijos): el golden fija la
        // FORMA del contrato (claves camelCase, tipos, códigos estables), no
        // valores de una máquina real.

        // 1. ERRORES: el ESPACIO COMPLETO de códigos de la preparación
        //    (espejo de `PrepareError::code()`): un rechazo por código con su
        //    mensaje determinista.
        let errors: Vec<PrepareCommandError> = vec![
            PrepareError::NotAppManaged("app-basalt-0123456789abcdef".to_string()),
            PrepareError::PythonBaseMissing(python_base_guidance("3.12")),
            PrepareError::InUse(
                "el perfil guardado «Mi motor» (id: perfil-1) apunta a esta carpeta.".into(),
            ),
            PrepareError::OutsideScope("queda fuera de la raíz autorizada".into()),
            PrepareError::Cancelled,
            PrepareError::OperationInProgress("instalación de Basalt 0.7.2".into()),
            PrepareError::VenvCreationFailed {
                detail: "código de salida 1 · stderr: ficticio".into(),
            },
            PrepareError::PackageInstallFailed {
                detail: "código de salida 1 · stderr: ficticio".into(),
            },
            PrepareError::NoBinaryWheel {
                detail: "código de salida 1 · stderr: ficticio".into(),
            },
            PrepareError::NetworkUnavailable {
                detail: "código de salida 1 · stderr: ficticio".into(),
            },
            PrepareError::InactivityTimeout {
                phase: PreparePhase::InstallingPackages,
            },
            PrepareError::Timeout {
                phase: PreparePhase::CreatingEnvironment,
            },
            PrepareError::InsufficientSpace(
                "la estimación declarada provisional es 2 GiB y el volumen declara 1 GiB libres"
                    .into(),
            ),
            PrepareError::UnsupportedPlatform(
                "la capa de procesos solo tiene implementación en Windows".into(),
            ),
            PrepareError::PipCheckFailed {
                detail: "código de salida 1 · stdout: ficticio".into(),
            },
            PrepareError::SpawnFailed("el proceso no pudo lanzarse".into()),
            PrepareError::Storage("fallo de lectura ficticio".into()),
            PrepareError::ManifestIncomplete("el manifiesto no declara el esquema esperado".into()),
            // T1.7A — códigos del segundo motor (Strata): la frase llana la
            // compone el conocimiento documentado (UPDATES.md); el detalle
            // técnico (salida acotada) viaja en el mensaje (modo avanzado).
            PrepareError::StrataUpdateFailed {
                exit_code: 5,
                detail: "código de salida 5 · stderr: ficticio".into(),
            },
            PrepareError::BundledRuntimeMissing(
                "la instalación no trae el runtime incluido (falta python\\python.exe o \
                 strata.py). Vuelve a instalar el paquete desde el catálogo: la app no lo \
                 descarga."
                    .into(),
            ),
            PrepareError::Internal("fallo interno ficticio".into()),
        ]
        .into_iter()
        .map(PrepareCommandError::from)
        .collect();
        crate::engines::golden::assert_golden("engine_prepare_error", &errors);

        // 2. PROGRESO: una actualización por fase. El conteo «X de Y» SOLO
        //    viaja cuando la salida REAL de pip lo permite (fixture
        //    determinista en la fase de paquetes); el resto viaja sin
        //    números (nunca se inventan).
        let progress = vec![
            PrepareProgressDto {
                phase: PreparePhase::CreatingEnvironment,
                packages_collected: None,
                packages_total: None,
            },
            PrepareProgressDto {
                phase: PreparePhase::InstallingPackages,
                packages_collected: Some(5),
                packages_total: Some(9),
            },
            PrepareProgressDto {
                phase: PreparePhase::VerifyingEnvironment,
                packages_collected: None,
                packages_total: None,
            },
            // T1.7A — la fase del segundo motor (Strata): el comando
            // documentado del paquete (sin conteo de paquetes: nunca se
            // inventa).
            PrepareProgressDto {
                phase: PreparePhase::UpdatingEngine,
                packages_collected: None,
                packages_total: None,
            },
        ];
        crate::engines::golden::assert_golden("engine_prepare_progress", &progress);

        // 3. ESTADO: preparación activa (con su último progreso) + inactiva.
        let statuses = vec![
            PrepareStatusDto {
                in_progress: true,
                installation_id: Some("app-basalt-0123456789abcdef".to_string()),
                started_at_ms: Some(1_700_000_000_000),
                progress: Some(progress[1].clone()),
            },
            PrepareStatusDto {
                in_progress: false,
                installation_id: None,
                started_at_ms: None,
                progress: None,
            },
        ];
        crate::engines::golden::assert_golden("engine_prepare_status", &statuses);
    }

    // -----------------------------------------------------------------------
    // Validación MANUAL REAL (T1.5B): el ciclo completo con red y equipo
    // reales (instalación → preparación → verificación → desinstalación).
    // -----------------------------------------------------------------------

    /// Observador que anota el progreso por stdout (prueba REAL: se lee con
    /// `--nocapture`).
    #[cfg(windows)]
    struct PrintObserver;

    #[cfg(windows)]
    impl PrepareObserver for PrintObserver {
        fn progress(&self, progress: PrepareProgressDto) {
            println!(
                "progreso: {:?} · paquetes recogidos: {:?}/{:?}",
                progress.phase, progress.packages_collected, progress.packages_total
            );
        }
    }

    /// Ciclo REAL completo de Basalt 0.7.2 (la API real, no la UI):
    /// instalación en una raíz temporal aislada (descarga REAL verificada
    /// con SHA-256 + extracción segura + recibo) → preparación REAL (la capa
    /// de procesos REAL: Python base del equipo, `.venv`, `pip install` de
    /// los requisitos fijados, `pip check`, marcador y verificación final de
    /// T1.4C) → verificación honesta (fases completas, conteo REAL de pip,
    /// marcador válido en disco, informe de dependencias) → desinstalación
    /// REAL (al terminar no queda nada). Anota duraciones (`println!`, leer
    /// con `--nocapture`).
    ///
    /// Diferencia DECLARADA con la app: la raíz de instalaciones es una
    /// carpeta temporal (la app usa la carpeta de datos local, que necesita
    /// el `AppHandle` de Tauri); nada más cambia. Requiere red (catálogo y
    /// descarga de GitHub, PyPI para `pip install`) y el equipo real (Python
    /// base ≥ mínimo del manifiesto; el informe declara lo que el equipo
    /// debe tener —p. ej. CUDA— sin afirmarlo de más).
    ///
    /// Ejecución manual documentada:
    /// ```text
    /// cargo test --lib engines::prepare -- --ignored --nocapture
    /// ```
    #[tokio::test]
    #[cfg(windows)]
    #[ignore = "validación manual REAL con red y equipo reales: instalar → preparar → verificar → desinstalar Basalt 0.7.2"]
    async fn ciclo_real_completo_basalt_072_instalar_preparar_verificar_desinstalar() {
        use crate::engines::dependencies::{DependencyCheckType, DependencyStatus};
        use crate::engines::install::{
            InstallContext, install_package, resolve_install_package, uninstall_receipt,
        };
        let total_start = std::time::Instant::now();
        const VERSION: &str = "0.7.2";

        // 1. Motor REAL + manifiesto REAL incorporado (la MISMA vía que
        //    `run_install_job` y `run_prepare_job`).
        let id = crate::engines::registry::basalt_id();
        let definition = crate::engines::registry::EngineRegistry::builtin()
            .get(&id)
            .cloned()
            .expect("el registro conoce Basalt");
        let source = definition
            .source
            .clone()
            .expect("Basalt tiene fuente oficial verificada");
        let manifest = crate::engines::manifest::load_builtin(id.as_str())
            .expect("el manifiesto de Basalt es válido")
            .expect("Basalt tiene manifiesto de paquetes");

        // 2. Catálogo REAL (GitHub): una sola consulta (límite de peticiones
        //    de la API pública).
        let cache = crate::engines::catalog::CatalogCache::default();
        let catalog_transport = crate::engines::catalog::GithubReleasesTransport::new();
        let catalog_report = crate::engines::catalog::refresh_engine(
            &cache,
            &catalog_transport,
            &definition,
            &[],
            None,
            now_ms(),
        )
        .await
        .expect("la consulta del catálogo se completa");
        assert!(
            catalog_report.error.is_none(),
            "la consulta real del catálogo debe tener éxito: {:?}",
            catalog_report.error
        );
        let releases = cache.cached_releases(id.as_str());
        assert!(
            releases
                .iter()
                .any(|release| release.version.as_deref() == Some(VERSION)),
            "el catálogo conservado tiene la versión {VERSION}"
        );

        // 3. Hechos REALES del equipo + contexto real de dependencias.
        let dir = TempDir::new("ciclo-real-basalt");
        let root = dir.path().join("engines");
        let facts = {
            use crate::system::probe::SystemProbe as _;
            let data_dir = dir.path().to_path_buf();
            tauri::async_runtime::spawn_blocking(move || {
                crate::system::real::RealSystemProbe.probe(Some(&data_dir))
            })
            .await
            .expect("el sondeo del equipo se completa")
        };
        let (dependencies, _dependency_notes) =
            crate::engines::requirements::machine_dependency_context(&manifest, &facts)
                .await
                .expect("el contexto de dependencias se completa");

        // 4. Resolución REAL del paquete (compatibilidad revalidada +
        //    digest + tamaño publicados).
        let resolution =
            resolve_install_package(&releases, &manifest, &facts, &dependencies, VERSION)
                .unwrap_or_else(|error| {
                    panic!(
                        "la resolución real de Basalt {VERSION} en este equipo debe proceder: {}",
                        error
                    )
                });

        // 5. Instalación REAL (descarga verificada + extracción + recibo).
        let context = InstallContext {
            engines_root: &root,
            engine_id: &id,
            source: &source,
            version: VERSION,
            release: resolution.release,
            asset: resolution.asset,
            package: resolution.package,
            digest: resolution.digest,
            download_max_bytes: resolution.download_max_bytes,
            companions: Vec::new(),
            libraries: Vec::new(),
            replace: false,
            progress: None,
            cancel: None,
            now_ms: now_ms(),
        };
        let install_start = std::time::Instant::now();
        let report = install_package(
            &crate::engines::download::GithubAssetDownloadTransport::new(),
            &context,
        )
        .await
        .unwrap_or_else(|error| {
            panic!(
                "la instalación real de Basalt {VERSION} debe proceder: {} ({})",
                error,
                error.code()
            )
        });
        println!(
            "instalado en {} en {:.1} s (recibo: {})",
            report.install_dir,
            install_start.elapsed().as_secs_f64(),
            report.installation_id
        );

        // 6. Plan de preparación REAL (la MISMA construcción que
        //    `run_prepare_job`, sin las comprobaciones de uso que necesitan
        //    el estado de Tauri).
        let spec = match preparation_declaration(&manifest) {
            PreparationDeclaration::Needed(spec) => spec,
            other => panic!("el manifiesto declara la preparación esperada: {other:?}"),
        };
        // El relativo de la venv se conserva PARA COMPROBAR EL MARCADOR en
        // disco (el `spec` viaja dentro del plan).
        let venv_rel = spec.venv_rel.clone();
        let python_base = select_python_base(&facts, &spec.python_min).unwrap_or_else(|| {
            panic!(
                "el equipo real tiene Python base ≥ {}: {}",
                spec.python_min,
                python_base_guidance(&spec.python_min)
            )
        });
        println!(
            "Python base elegido: {} (versión {})",
            python_base.exe_path,
            python_base.version.as_deref().unwrap_or("?")
        );
        let plan = PreparePlan {
            installation_id: report.installation_id.clone(),
            engine_id: report.engine_id.clone(),
            version: report.version.clone(),
            install_dir: PathBuf::from(&report.install_dir),
            exe_path: PathBuf::from(&report.exe_path),
            spec,
            python_base: PathBuf::from(&python_base.exe_path),
            python_version: python_base
                .version
                .clone()
                .unwrap_or_else(|| "desconocida".to_string()),
            facts,
            observer: Some(Arc::new(PrintObserver)),
            cancel: None,
            timeouts: PrepareTimeouts::default(),
        };

        // 7. Preparación REAL (procesos reales: Python base, venv, pip).
        let prepare_start = std::time::Instant::now();
        let prepared =
            tauri::async_runtime::spawn_blocking(move || run_preparation(&plan, &RealTaskRunner))
                .await
                .expect("la preparación no entra en pánico")
                .unwrap_or_else(|error| {
                    panic!(
                        "la preparación real de Basalt {VERSION} debe proceder: {} ({})",
                        error,
                        error.code()
                    )
                });
        println!(
            "preparación completada en {:.1} s",
            prepare_start.elapsed().as_secs_f64()
        );

        // 8. Verificación honesta del resultado.
        assert_eq!(
            prepared.phases_completed,
            vec![
                PreparePhase::CreatingEnvironment,
                PreparePhase::InstallingPackages,
                PreparePhase::VerifyingEnvironment,
            ],
            "las tres fases se completaron"
        );
        // Conteo REAL de pip: Basalt {VERSION} fija 9 requisitos (el
        // manifiesto lo declara con evidencia del requirements.txt real).
        assert_eq!(
            prepared.packages_total,
            Some(9),
            "el manifiesto fija 9 requisitos (salida real)"
        );
        assert_eq!(
            prepared.packages_collected,
            Some(9),
            "pip reportó «Collecting» para los 9 requisitos directos (salida real)"
        );
        println!(
            "conteo real de pip: {:?} de {:?}",
            prepared.packages_collected, prepared.packages_total
        );
        println!(
            "comprobación de espacio declarada: {}",
            prepared
                .space_check
                .as_ref()
                .map_or_else(|| "sin dato (no bloquea)".to_string(), UiText::to_string)
        );
        // Marcador de preparación completa: presente y VÁLIDO en disco.
        let venv_dir = PathBuf::from(&prepared.install_dir).join(&venv_rel);
        assert!(
            venv_provisioned(&venv_dir),
            "la .venv tiene marcador de preparación válido en {}",
            venv_dir.display()
        );
        // Informe de dependencias (la MISMA verificación T1.4C que ve la
        // interfaz): lo que la preparación garantiza (venv + requisitos
        // fijados) queda SATISFECHO; lo que debe tener el equipo (CUDA,
        // Python base) se declara honestamente.
        let deps = &prepared.dependencies;
        println!(
            "informe de dependencias: versión {} · hecha por la app: {}",
            deps.version.as_deref().unwrap_or("?"),
            deps.app_managed
        );
        assert_eq!(deps.version.as_deref(), Some(VERSION));
        assert!(deps.app_managed, "la instalación lleva recibo de la app");
        for check in &deps.checks {
            println!(
                "comprobación {}: {:?} — {}",
                check.requirement_id, check.status, check.detail
            );
        }
        let venv_check = deps
            .checks
            .iter()
            .find(|check| check.check_type == DependencyCheckType::PythonVenv)
            .expect("el informe incluye la comprobación de la venv");
        assert_eq!(
            venv_check.status,
            DependencyStatus::Satisfied,
            "la venv queda satisfecha: {}",
            venv_check.detail
        );
        let reqs_check = deps
            .checks
            .iter()
            .find(|check| check.check_type == DependencyCheckType::PythonRequirements)
            .expect("el informe incluye la comprobación de requisitos");
        assert_eq!(
            reqs_check.status,
            DependencyStatus::Satisfied,
            "los requisitos fijados quedan satisfechos: {}",
            reqs_check.detail
        );
        println!(
            "estado declarado: {}",
            if prepared.ready {
                "lista para usarse"
            } else {
                "el entorno Python está preparado; faltan componentes que tu equipo debe tener"
            }
        );

        // 9. Desinstalación REAL: al terminar no queda NADA.
        let removed = uninstall_receipt(&root, &report.installation_id, now_ms())
            .expect("la desinstalación procede");
        println!("desinstalado {}", removed.install_dir);
        assert!(
            !root.join(id.as_str()).join(VERSION).exists(),
            "al terminar no queda ninguna instalación"
        );
        println!(
            "ciclo real completo en {:.1} s (instalación + preparación + verificación + desinstalación)",
            total_start.elapsed().as_secs_f64()
        );
    }

    // -----------------------------------------------------------------------
    // Strata (T1.7A): preparación del motor (comando documentado bajo
    // supervisor). Las pruebas guionizan el resultado en la frontera
    // `TaskRunner`: NUNCA se lanza el Terminal real.
    // -----------------------------------------------------------------------

    /// Instalación de Strata con la disposición documentada del Terminal
    /// (`bin/strata.cmd` + runtime incluido + script de entrada). Devuelve la
    /// ruta del ejecutable (el entrypoint del recibo).
    fn build_strata_installation(dir: &Path) -> PathBuf {
        let install = dir.join("strata").join("0.2.29");
        std::fs::create_dir_all(install.join("bin")).expect("crear bin");
        std::fs::create_dir_all(install.join("python")).expect("crear python");
        std::fs::write(install.join("bin").join("strata.cmd"), b"@echo off\r\n")
            .expect("escribir el lanzador ficticio");
        std::fs::write(install.join("python").join("python.exe"), b"ficticio")
            .expect("escribir el runtime ficticio");
        std::fs::write(install.join("strata.py"), b"# ficticio").expect("escribir el script");
        install.join("bin").join("strata.cmd")
    }

    /// Plan de preparación de Strata sobre una instalación ya construida.
    fn strata_plan_for(
        install_dir: &Path,
        exe_path: &Path,
        facts: SystemFacts,
        cancel: Option<Arc<AtomicBool>>,
        observer: Option<Arc<dyn PrepareObserver>>,
    ) -> StrataPrepPlan {
        StrataPrepPlan {
            installation_id: "app-strata-0123456789abcdef".to_string(),
            version: "0.2.29".to_string(),
            install_dir: install_dir.to_path_buf(),
            exe_path: exe_path.to_path_buf(),
            facts,
            backend: None,
            observer,
            cancel,
        }
    }

    /// T11: con el motor de otra tarjeta, hay que pedirle a Strata el de esta. Y
    /// los perfiles guardados no lo impiden, porque no se toca la instalación.
    #[test]
    fn preparar_strata_cambia_de_tarjeta_aunque_haya_perfiles() {
        let dir = TempDir::new("strata-otra-tarjeta");
        let exe_path = build_strata_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        runner.script(vec![ok_result()]);
        let facts = facts_windows_with_python();
        let mut plan = strata_plan_for(&install_dir, &exe_path, facts, None, None);
        plan.backend = Some("hip");
        run_strata_update(&plan, &runner).expect("la preparación procede");
        assert_eq!(runner.calls()[0].args[1..], ["update", "--backend", "hip"]);

        let use_of = |kind| install::UsageBlocker {
            kind,
            detail: UiText::literal(kind),
        };
        let uses = || vec![use_of("supervisor"), use_of("profile")];
        let kinds = |uses: Vec<install::UsageBlocker>| -> Vec<&str> {
            uses.iter().map(|one| one.kind).collect()
        };
        assert_eq!(kinds(blocking_uses("strata", uses())), ["supervisor"]);
        assert_eq!(
            kinds(blocking_uses("basalt", uses())),
            ["supervisor", "profile"]
        );
    }

    #[test]
    fn la_preparación_de_strata_ejecuta_el_comando_documentado_y_deja_marcador() {
        let dir = TempDir::new("strata-prepara");
        let exe_path = build_strata_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        runner.script(vec![ok_result()]);
        let observer = Arc::new(RecordingObserver::default());
        let plan = strata_plan_for(
            &install_dir,
            &exe_path,
            facts_windows_with_python(),
            None,
            Some(Arc::clone(&observer) as Arc<dyn PrepareObserver>),
        );
        let report = run_strata_update(&plan, &runner).expect("la preparación procede");
        // Informe: motor Strata, fase única, sin conteos inventados.
        assert_eq!(report.engine_id, "strata");
        assert_eq!(report.version, "0.2.29");
        assert_eq!(report.phases_completed, vec![PreparePhase::UpdatingEngine]);
        assert_eq!(report.packages_collected, None);
        assert_eq!(report.packages_total, None);
        assert_eq!(report.space_check, None);
        // «Lista para usarse»: el manifiesto de Strata no declara ninguna
        // comprobación con verificación de archivos (en vacío, declarado).
        assert!(report.ready);
        assert_eq!(report.dependencies.engine_id.as_deref(), Some("strata"));
        assert!(report.dependencies.checks.is_empty());
        // Marcador de preparación: presente y VÁLIDO en la raíz.
        assert!(crate::engines::strata::read_marker(&install_dir).is_some());
        // El lanzamiento registrado es EL documentado: runtime incluido +
        // script de entrada + `update`, SIN plazo total e inactividad
        // acotada, ventana oculta, entorno saneado con el UTF-8 del
        // lanzador.
        let calls = runner.calls();
        assert_eq!(calls.len(), 1, "una sola tarea");
        let call = &calls[0];
        assert_eq!(
            call.program,
            install_dir
                .join("python")
                .join("python.exe")
                .to_string_lossy()
        );
        assert_eq!(
            call.args,
            vec![
                install_dir.join("strata.py").to_string_lossy().into_owned(),
                "update".to_string(),
            ]
        );
        assert_eq!(
            call.working_dir.as_deref(),
            Some(install_dir.to_string_lossy().as_ref())
        );
        assert_eq!(
            call.timeout, None,
            "sin plazo total (la descarga depende de la red)"
        );
        assert_eq!(
            call.inactivity_timeout,
            Some(Duration::from_secs(
                crate::engines::strata::UPDATE_INACTIVITY_SECS
            ))
        );
        let env = call.env.as_ref().expect("entorno saneado");
        assert!(env.contains(&("PYTHONUTF8".to_string(), "1".to_string())));
        assert!(env.contains(&("PYTHONNOUSERSITE".to_string(), "1".to_string())));
        // El observador recibió la fase (no se inventa progreso).
        assert_eq!(observer.progress.lock().expect("mutex").len(), 1);
        assert_eq!(
            observer.progress.lock().expect("mutex")[0].phase,
            PreparePhase::UpdatingEngine
        );
    }

    #[test]
    fn un_rechazo_documentado_deja_frase_llana_y_sin_marcador() {
        // Código 5 (UPDATES.md: firma/integridad/clave no confiable): el
        // mensaje es llano y declara que no se cambió nada; NO hay marcador.
        let dir = TempDir::new("strata-rechaza");
        let exe_path = build_strata_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        runner.script(vec![TaskResult {
            exit_code: Some(5),
            timed_out: false,
            inactivity_timed_out: false,
            cancelled: false,
            stdout: "el canal no pasó la verificación".to_string(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }]);
        let plan = strata_plan_for(
            &install_dir,
            &exe_path,
            facts_windows_with_python(),
            None,
            None,
        );
        let error = run_strata_update(&plan, &runner).expect_err("rechazada");
        assert_eq!(error.code(), "updateFailed");
        let message = error.to_string();
        assert!(message.contains("strata.update.rejected"), "{message}");
        assert!(crate::engines::strata::read_marker(&install_dir).is_none());
    }

    #[test]
    fn un_motor_sirviendo_se_declara_en_frase_llana() {
        // Código 7 (UPDATES.md: hay un motor sirviendo): la frase llana
        // declara que la actualización no procede mientras sirva.
        let dir = TempDir::new("strata-sirviendo");
        let exe_path = build_strata_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let runner = FakeTaskRunner::new();
        runner.script(vec![TaskResult {
            exit_code: Some(7),
            timed_out: false,
            inactivity_timed_out: false,
            cancelled: false,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }]);
        let plan = strata_plan_for(
            &install_dir,
            &exe_path,
            facts_windows_with_python(),
            None,
            None,
        );
        let error = run_strata_update(&plan, &runner).expect_err("no procede");
        assert_eq!(error.code(), "updateFailed");
        let message = error.to_string();
        assert!(message.contains("strata.update.modelRunning"), "{message}");
        assert!(crate::engines::strata::read_marker(&install_dir).is_none());
    }

    #[test]
    fn la_cancelación_y_la_inactividad_no_dejan_marcador() {
        // Cancelación colaborativa: conserva SU código (no se confunde con
        // un rechazo del actualizador) y no ejecuta nada si el token ya venía
        // activado.
        let dir = TempDir::new("strata-cancela");
        let exe_path = build_strata_installation(dir.path());
        let install_dir = install_root(&exe_path);
        let cancel = Arc::new(AtomicBool::new(true));
        let runner = FakeTaskRunner::new();
        let plan = strata_plan_for(
            &install_dir,
            &exe_path,
            facts_windows_with_python(),
            Some(Arc::clone(&cancel)),
            None,
        );
        let error = run_strata_update(&plan, &runner).expect_err("cancelada");
        assert_eq!(error.code(), "cancelled");
        assert!(
            runner.calls().is_empty(),
            "token activado: no se lanzó nada"
        );
        assert!(crate::engines::strata::read_marker(&install_dir).is_none());

        // Inactividad agotada (sin salida durante su plazo): fase declarada.
        let runner2 = FakeTaskRunner::new();
        runner2.script(vec![TaskResult {
            exit_code: None,
            timed_out: false,
            inactivity_timed_out: true,
            cancelled: false,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }]);
        let plan2 = strata_plan_for(
            &install_dir,
            &exe_path,
            facts_windows_with_python(),
            None,
            None,
        );
        let error = run_strata_update(&plan2, &runner2).expect_err("inactividad");
        assert_eq!(error.code(), "inactivityTimeout");
        assert!(
            error.to_string().contains("prepare.phase.updatingEngine"),
            "{error}"
        );
        assert!(crate::engines::strata::read_marker(&install_dir).is_none());
    }

    #[test]
    fn sin_runtime_incluido_no_se_ejecuta_nada() {
        // El Terminal documentado trae su runtime incluido: sin él NO se
        // ejecuta nada (se orienta a reinstalar el paquete, sin enlaces).
        let dir = TempDir::new("strata-sin-runtime");
        let install = dir.path().join("strata").join("0.2.29");
        std::fs::create_dir_all(install.join("bin")).expect("crear bin");
        std::fs::write(install.join("bin").join("strata.cmd"), b"@echo off\r\n")
            .expect("escribir el lanzador ficticio");
        std::fs::write(install.join("strata.py"), b"# ficticio").expect("escribir el script");
        let exe_path = install.join("bin").join("strata.cmd");
        let runner = FakeTaskRunner::new();
        let plan = strata_plan_for(&install, &exe_path, facts_windows_with_python(), None, None);
        let error = run_strata_update(&plan, &runner).expect_err("sin runtime");
        assert_eq!(error.code(), "bundledRuntimeMissing");
        assert!(
            error.to_string().contains("prepare.error.noBundledRuntime"),
            "{error}"
        );
        assert!(runner.calls().is_empty(), "no se lanzó nada");
    }

    #[test]
    fn un_marcador_previo_no_omite_el_comando_documentado() {
        // Decisión de T1.7A: `strata update` es idempotente por diseño
        // («0 hecho o nada que hacer» — UPDATES.md—): un marcador previo NO
        // omite el comando (el motor se mantiene al día; el marcador registra
        // la última preparación exitosa).
        let dir = TempDir::new("strata-marcador-previo");
        let exe_path = build_strata_installation(dir.path());
        let install_dir = install_root(&exe_path);
        crate::engines::strata::write_marker(&install_dir, 1_000).expect("marcador previo");
        let runner = FakeTaskRunner::new();
        runner.script(vec![ok_result()]);
        let plan = strata_plan_for(
            &install_dir,
            &exe_path,
            facts_windows_with_python(),
            None,
            None,
        );
        let report = run_strata_update(&plan, &runner).expect("procede");
        assert!(report.ready);
        assert_eq!(runner.calls().len(), 1, "el comando se ejecutó igual");
        // El marcador queda actualizado (nueva preparación exitosa).
        let marker = crate::engines::strata::read_marker(&install_dir).expect("marcador válido");
        assert_ne!(marker.prepared_at_ms, 1_000);
    }

    #[test]
    fn la_preparación_de_strata_excluye_con_la_instalación_de_basalt() {
        // UNA sola operación de motor a la vez (plaza COMPARTIDA): mientras
        // una INSTALACIÓN de motor (p. ej. la de Basalt) ocupa la plaza, la
        // preparación de Strata se rechaza con el ocupante declarado; al
        // liberar, la preparación de Strata procede.
        let gate = Arc::new(OperationGate::new());
        gate.try_acquire(OperationKind::Install)
            .expect("la instalación de Basalt ocupa la plaza");
        let manager = PrepareManager::new(Arc::clone(&gate));
        let error = manager
            .begin("app-strata-0123456789abcdef", 1_000)
            .expect_err("rechazada por la instalación");
        assert_eq!(error.code(), "operationInProgress");
        assert!(
            error.to_string().contains("operation.label.install"),
            "el mensaje nombra al ocupante: {error}"
        );
        // Al liberar la instalación, la plaza queda libre para Strata.
        gate.release();
        let guard = manager
            .begin("app-strata-0123456789abcdef", 2_000)
            .expect("tras liberar, la preparación de Strata procede");
        drop(guard);
        assert!(gate.try_acquire(OperationKind::Install).is_ok());
    }
}
