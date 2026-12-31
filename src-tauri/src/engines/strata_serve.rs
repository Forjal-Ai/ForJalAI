//! Strata (T1.7B-2): arranque gestionado del servicio (`strata serve`),
//! sonda de disponibilidad, ciclo de vida y comandos de servicio.
//!
//! # Qué es
//!
//! El arranque gestionado de un perfil de Strata
//! ([`super::strata_service::StrataProfile`]) por el supervisor de procesos
//! EXISTENTE ([`crate::processes::Supervisor`]): el proceso gestionado ES el
//! servidor (`strata serve` en primer plano), con Job Object, entorno
//! saneado, captura de registros y generación de ejecución del supervisor.
//! «Detener» es la parada del supervisor (idempotente, forzada: misma
//! política declarada que Basalt). UNA sola ejecución gestionada a la vez,
//! sea Basalt o Strata: la plaza única es la del supervisor (no se
//! introduce ninguna segunda).
//!
//! # Por qué `serve` y NO `launch` (decisión 73, verificada en el código
//! instalado de solo lectura el 2026-12-12)
//!
//! `strata launch --no-tui` devuelve tras arrancar y su servidor en segundo
//! plano nace como HIJO del lanzador SIN breakaway de job: bajo la capa de
//! procesos de la app moriría al terminar el cliente (kill-on-close). La
//! forma documentada apta para gestión propia es `strata serve`
//! (`strata_cli/cli.py`: «start the existing Strata inference server in the
//! foreground»; `strata_control/runtime.py`: «`strata serve` is the
//! foreground form: it ends with this terminal»): el servidor corre
//! DENTRO del proceso gestionado, así que parada = muerte del árbol
//! (semántica correcta) y la sonda verifica titularidad del puerto +
//! `/health`.
//!
//! # El vector de arranque (SOLO flags documentados en el código de serve)
//!
//! `<install_root>\python\python.exe <install_root>\strata.py serve
//! --config <run_config> --host 127.0.0.1 --port <p> --output jsonl
//! --shutdown-timeout 30` (decisión 73; verificado en `strata_cli/cli.py`:
//! `serve` acepta `--profile`/`--config` (obligatoria), `--host`, `--port`,
//! `--output human|json|jsonl` y `--shutdown-timeout` 0..300 con defecto
//! 30). El resto de flags de `serve` NO se emiten (defectos del propio
//! Strata: `--engine strata`, sin `--lazy`, sin API key en local).
//! Entorno: [`strata::launch_environment`] (saneado por lista permitida + el
//! `PYTHONUTF8=1` del lanzador documentado + `PROGRAMFILES`/`PROGRAMW6432`
//! que NVML necesita —evidencia de ejecución real 2026-12-12—);
//! `PYTHONNOUSERSITE=1` ya lo fija el entorno saneado. `working_dir` = raíz
//! de la instalación; ventana oculta.
//!
//! # Listo (criterio de la fase, sobre la máquina de estados del supervisor)
//!
//! El supervisor solo pasa a `Ready` por su sonda ([`ReadinessProbe`]). La
//! sonda de Strata ([`StrataReadinessProbe`]) exige, de forma inseparable y
//! fail-closed:
//!
//! 1. titularidad del puerto por un miembro del Job Object de la ejecución
//!    (MISMA comprobación que la sonda de Basalt:
//!    [`crate::engines::probe::port_owned_by_job`]);
//! 2. `GET /health` 200 con `service == "strata"` y `loaded == true`
//!    (`loaded` distingue «cargando» de «listo»: verificado en
//!    `serve/server.py`, el endpoint declara `"service": "strata"` y
//!    `"loaded": svc.loaded()`); mientras `loaded` sea false el estado
//!    observable es «cargando» (`Starting`). T1.8 (ejecución real
//!    2026-12-13): en el arranque normal `serve` no abre HTTP hasta cargar
//!    el modelo, así que «Cargando el modelo…» se apoya en la línea con la
//!    que el servicio empieza la carga ([`STRATA_LOADING_MODEL_LINE`]),
//!    atribuida a la ejecución por su evento `starting`;
//! 3. el evento jsonl `ready` del ciclo de vida de `serve` para la ejecución
//!    gestionada, conservado en el buffer de registros del supervisor
//!    (`starting`/`ready`/`stopping`/`draining`/`stopped`/`failed`,
//!    verificado en `strata_cli/cli.py::_serve_jsonl`): la app no declara
//!    «listo» sin la declaración del propio servicio Y la respuesta
//!    verificada de `/health`. El evento cuenta con el PID del proceso
//!    gestionado O el de un DESCENDIENTE suyo dentro del job (T1.7B
//!    corrección, evidencia de ejecución real 2026-12-12): el Terminal
//!    instalado traspasa la línea de mando al Control más nuevo
//!    (`strata_cli/handover.py`) y el Control hijo sirve el modelo y emite el
//!    `ready` con su PROPIO pid —exigir la igualdad exacta con el PID
//!    gestionado colgaba la ejecución en «Arrancando…» con `/health`
//!    perfecto—;
//! 4. revalidación de la titularidad tras la comprobación HTTP (mismo
//!    criterio que la sonda de Basalt).
//!
//! Un evento jsonl `failed` (con fase y código) o la salida del proceso
//! producen fallo: la salida la gestiona el vigilante del supervisor
//! (`Error` con código); el `failed` se lee del buffer de registros para la
//! vista de estado ([`strata_service_status`]) con frase llana.
//!
//! # Diagnóstico de un fallo de arranque
//!
//! La frase llana la compone [`serve_failure_phrase`]: el motor de
//! diagnóstico EXISTENTE ([`crate::processes::diagnostics`]) sobre los
//! registros REALES de la generación si algo reconoce (puerto ocupado,
//! memoria insuficiente, modelo no encontrado…) manda; si no, la frase del
//! código de salida documentado de `serve` (2 run config/argumentos, 6
//! fallo de arranque, 8 plazo de drenaje agotado, 130 interrumpido) y, en
//! último caso, el error legible del supervisor o una frase genérica con el
//! código (nunca se inventa un diagnóstico). El detalle completo viaja por
//! el comando existente `managed_run_diagnostics` (motor-agnóstico: sirve
//! igual para una ejecución de Strata).
//!
//! # Parada y exclusión mutua
//!
//! «Detener» es `supervisor_stop` existente (idempotente; parada FORZADA,
//! misma política declarada que Basalt: el drenaje graceful de `serve` solo
//! ocurre en su cierre normal, que la parada forzada no usa). No se
//! introduce un segundo comando de parada: la parada de la ejecución única
//! es la del supervisor (decisión 73). La exclusión mutua con Basalt es la
//! plaza única del supervisor: un arranque de Strata con una ejecución de
//! Basalt en curso (o al revés) se rechaza con `alreadyActive`.
//!
//! # Comandos IPC
//!
//! `strata_service_start` (arranque espejo de `supervisor_start`),
//! `strata_service_status` (estado + evidencia de ciclo de vida + fallo
//! llano) y los de perfiles en [`super::strata_service`]
//! (`strata_profiles_create`/`strata_profiles_list`/`strata_profiles_delete`).
//!
//! # Límites declarados
//!
//! - La puerta del evento `ready` depende del flujo de captura del
//!   supervisor (stdout de `serve` → buffer de registros; el proceso HIJO del
//!   traspaso lo hereda, así que sus eventos llegan igual). Si el evento se
//!   perdiera, la ejecución NO llega a `Ready` y caduca a `Error` por plazo
//!   de disponibilidad (fail-closed: nunca se afirma listo sin evidencia).
//! - PLAZO de disponibilidad DECLARADO: el `ready_timeout` del supervisor
//!   (300 s por defecto, mismo plazo que la vigía de la interfaz) es el
//!   techo: si en ese plazo no hay todo el triángulo (titularidad +
//!   `/health` + evento `ready`), la ejecución se termina y pasa a `Error`
//!   con frase llana que declara el plazo —nunca queda «Arrancando…» para
//!   siempre—. Evidencia de ejecución real (2026-12-12): con el modelo ya
//!   descargado el `ready` llegó a los ~42 s del arranque.
//! - La vista de estado describe la ejecución EN CURSO (o la última en
//!   error mientras su etiqueta sobrevive): tras una parada limpia no hay
//!   ejecución que describir (contrato de `run_label`).
//! - La consulta del servicio ([`check`]) es de solo lectura (mismo cliente
//!   HTTP restringido a loopback que Basalt): ninguna petición de
//!   generación.
//!
//! Las pruebas de este módulo NUNCA lanzan Strata real: auxiliares del
//! binario de pruebas, servidores de prueba en loopback y perfiles
//! ficticios (salvo la prueba REAL opcional `#[ignore]`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use tauri::State;

use super::abilities;
use super::basalt;
use super::error::EngineError;
use super::http::{LocalHttpClient, build_url};
use super::probe::{port_owned_by_job, sync_get};
use super::strata::{self, ENGINE_ID};
use super::strata_models::{self, GB, StrataModelRow};
use super::strata_service::{StrataProfileStore, StrataStoreError, validate_profile};
use super::system_facts::{GpuMemoryKind, GpuVendor, SystemFacts};
use super::tuning::{self, strain::Strain};
use super::types::{EngineCheckResult, ServerIdentity};
use crate::engines::config::{Severity, ValidationIssue};
use crate::processes::diagnostics::{Diagnostic, DiagnosticSeverity, DiagnosticsLimits};
use crate::processes::ipc::{SupervisorCommandError, SupervisorStatusDto, run_blocking};
use crate::processes::logs::{LogBuffer, LogQuery, LogRecord};
use crate::processes::supervisor::{ManagedLaunch, Supervisor, SupervisorState};
use crate::processes::{CaptureConfig, JobHandle, ReadinessProbe, SpawnOptions, tcp_listen_pids};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Host de acceso del servicio gestionado: SOLO esta máquina (decisión 73;
/// `--host` documentado de `serve`). Strata no exige clave de API en local
/// (`launch/settings.py`: el aviso de clave solo aplica si el acceso no es
/// `local`), así que la app no gestiona clave en el flujo local.
pub const SERVE_HOST: &str = "127.0.0.1";

/// `--shutdown-timeout` del vector documentado (segundos; defecto del propio
/// `serve`, rango documentado 0..300). Se emite tal cual lo documenta la
/// decisión 73.
pub const SERVE_SHUTDOWN_TIMEOUT: &str = "30";

/// Epoch ms (misma fuente que el resto de módulos).
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Vector de arranque documentado (puro, testeable)
// ---------------------------------------------------------------------------

/// Argumentos del comando documentado de arranque en primer plano:
/// `serve --config <run_config> --host 127.0.0.1 --port <p> --output jsonl
/// --shutdown-timeout 30`, con el script de entrada como primer argumento
/// (mismo patrón que el lanzador documentado `%PY% "%ROOT%\strata.py" %*` y
/// que la preparación de Strata de T1.7A).
///
/// SOLO flags documentados en el código de `serve` (verificado de solo
/// lectura el 2026-12-12 en `strata_cli/cli.py`): la run config del perfil,
/// el puerto, el acceso local y el flujo jsonl de ciclo de vida. Ningún
/// otro flag se emite (los defectos de Strata bastan: `--engine strata`,
/// carga del modelo al arrancar —sin `--lazy`—, sin API key en local).
pub fn serve_args(script: &Path, run_config: &str, port: u16) -> Vec<String> {
    vec![
        script.to_string_lossy().into_owned(),
        "serve".to_string(),
        "--config".to_string(),
        run_config.to_string(),
        "--host".to_string(),
        SERVE_HOST.to_string(),
        "--port".to_string(),
        port.to_string(),
        "--output".to_string(),
        "jsonl".to_string(),
        "--shutdown-timeout".to_string(),
        SERVE_SHUTDOWN_TIMEOUT.to_string(),
    ]
}

// ---------------------------------------------------------------------------
// Plan de arranque (preflight espejo de `build_launch_plan` de Basalt)
// ---------------------------------------------------------------------------

/// Plan de arranque de Strata ya resuelto: todo lo que el supervisor
/// necesita para lanzar, verificado contra el sistema real pero sin haber
/// creado aún ningún proceso (mismo patrón que el plan de Basalt).
#[derive(Debug)]
pub struct StrataServeLaunchPlan {
    /// Opciones de `spawn`: intérprete incluido + argumentos del vector
    /// documentado + entorno saneado, con las rutas ya comprobadas.
    pub options: SpawnOptions,
    /// Puerto del perfil: fija la sonda de disponibilidad y la comprobación
    /// de conflictos.
    pub port: u16,
    /// Identificador del perfil: alimenta la etiqueta de ejecución del
    /// supervisor (`run_label`).
    pub profile_id: String,
    /// Modelo del perfil (selectores del catálogo): dice cuánta memoria
    /// necesita.
    pub family: String,
    pub model: String,
    /// El motor que pide la run config («strata-inkling»…). `None` = no se sabe.
    pub engine: Option<String>,
    /// El perfil lee del disco, a propósito, lo que no cabe en memoria.
    pub streams_from_disk: bool,
    /// RAM que el perfil pide para expertos (GB decimales).
    pub expert_ram_gb: Option<f64>,
    /// Lo que le espera a quien lo arranca, si no cabe (decisión 199).
    pub strain: Option<Strain>,
}

/// El motor que nombra la run config (`"exe": "component:strata-inkling"`).
fn engine_of(config: &Value) -> Option<String> {
    config
        .get("exe")?
        .as_str()?
        .strip_prefix("component:")
        .map(str::to_string)
}

/// ¿Está el motor para la tarjeta de este equipo? Sin él, Strata se cierra a los pocos segundos
/// (T11).
fn check_card(engine: Option<&str>, facts: &SystemFacts) -> Result<(), SupervisorCommandError> {
    match engine.and_then(|engine| super::strata_engines::missing_here(Some(engine), facts)) {
        Some(_) => Err(SupervisorCommandError::new(
            "wrongCard",
            UiText::new("strataServe.error.wrongCard"),
            Vec::new(),
        )),
        None => Ok(()),
    }
}

/// Comprueba que la RAM que el perfil pide para expertos está libre: pedir
/// más de la que hay deja el equipo sin memoria.
fn check_expert_ram(
    wanted_gb: Option<f64>,
    facts: &SystemFacts,
) -> Result<(), SupervisorCommandError> {
    let (Some(wanted_gb), Some(free)) = (wanted_gb, facts.ram_available_bytes) else {
        return Ok(());
    };
    let free_gb = free as f64 / GB;
    if free_gb >= wanted_gb {
        return Ok(());
    }
    Err(SupervisorCommandError::new(
        "insufficientMemory",
        UiText::new("strataServe.error.expertRam")
            .num("wantedGb", wanted_gb)
            .num("freeGb", free_gb),
        Vec::new(),
    ))
}

/// Comprueba, justo antes de arrancar, que los pesos del modelo caben en la
/// memoria LIBRE (RAM + tarjetas NVIDIA). Si no caben, Strata los relee del
/// disco sin parar y el equipo se queda bloqueado (caso real, 2026-12-18).
///
/// Solo rechaza cuando SE SABE que no caben: sin lectura de la memoria, con un
/// modelo fuera del catálogo o con uno cuya cifra documentada no dice cuánto
/// se carga ([`StrataModelRow::loaded_weights_gb`]), el arranque sigue.
fn check_free_memory(
    family: &str,
    model: &str,
    facts: &SystemFacts,
) -> Result<(), SupervisorCommandError> {
    let Some(needed_gb) =
        StrataModelRow::find(family, model).and_then(|row| row.loaded_weights_gb())
    else {
        return Ok(());
    };
    // Strata tiene motor para NVIDIA y para AMD, y usa las de una de las dos (T11).
    let free_on = |vendor: GpuVendor| -> Option<u64> {
        facts
            .gpus
            .iter()
            .filter(|gpu| gpu.vendor == vendor && gpu.memory_kind == GpuMemoryKind::Vram)
            .map(|gpu| gpu.memory_free_bytes)
            .sum()
    };
    let cards = free_on(GpuVendor::Nvidia).zip(free_on(GpuVendor::Amd));
    // Sin detección concluyente, la falta de tarjetas no prueba nada.
    let Some((nvidia, amd)) = cards.filter(|_| facts.nvidia_detection_conclusive) else {
        return Ok(());
    };
    check_weights_fit(needed_gb, facts.ram_available_bytes, nvidia.max(amd))
}

/// La comprobación de [`check_free_memory`] con las cifras ya sabidas (la
/// comparte llama.cpp, que toma la del modelo del tamaño del archivo).
pub(crate) fn check_weights_fit(
    needed_gb: f64,
    free_ram: Option<u64>,
    free_card: u64,
) -> Result<(), SupervisorCommandError> {
    let Some(ram) = free_ram else {
        return Ok(());
    };
    let free_gb = (ram + free_card) as f64 / GB;
    if free_gb >= needed_gb {
        return Ok(());
    }
    Err(SupervisorCommandError::new(
        "insufficientMemory",
        UiText::new("strataServe.error.insufficientMemory")
            .num("neededGb", needed_gb)
            .num("freeGb", free_gb),
        Vec::new(),
    ))
}

/// Los GB libres que hacen falta, además de los expertos, para que el equipo no se quede sin
/// memoria: los ocupan el motor, lo que no cabe en la tarjeta y la propia carga. Medido con
/// Inkling GSQ-RCO en una Radeon RX 6650 XT (2026-12-31): con 3,3 de más quedó 1 libre, y Windows
/// mandó al disco 0,8 de otros programas.
const BESIDES_EXPERTS_GB: f64 = 3.5;

/// El código de «antes hay que saber cómo va a ir»: no es un fallo, y se puede arrancar igual.
pub const SLOW_START: &str = "slowStart";

/// Lo último antes de arrancar (decisión 199): que haya RAM para los expertos, y que quien lo
/// arranca sepa si va a ir muy despacio. `accepted` = el aviso que ya aceptó de este perfil: ese no
/// se repite.
fn check_strain(
    strain: Option<Strain>,
    free_ram: Option<u64>,
    accepted: Option<&str>,
) -> Result<(), SupervisorCommandError> {
    let Some(strain) = strain else {
        return Ok(());
    };
    let warning = match strain {
        Strain::SomeOnDisk | Strain::AllOnDisk => strain.warning(),
        Strain::InRam(needed) => {
            let Some(free) = free_ram else {
                return Ok(());
            };
            let (needed_gb, free_gb) = (needed as f64 / GB, free as f64 / GB);
            if free_gb < needed_gb {
                return Err(SupervisorCommandError::new(
                    "insufficientMemory",
                    UiText::new("strataServe.error.ramShort")
                        .num("neededGb", needed_gb)
                        .num("freeGb", free_gb),
                    Vec::new(),
                ));
            }
            let wanted_gb = needed_gb + BESIDES_EXPERTS_GB;
            if free_gb >= wanted_gb {
                return Ok(());
            }
            Some(
                UiText::new("strataServe.slow.tightRam")
                    .num("neededGb", wanted_gb)
                    .num("freeGb", free_gb),
            )
        }
    };
    match warning.filter(|warning| accepted != Some(warning.code)) {
        Some(warning) => Err(SupervisorCommandError::new(SLOW_START, warning, Vec::new())),
        None => Ok(()),
    }
}

/// Traducción de un fallo del almacén de perfiles de Strata al error
/// estructurado de los comandos de control (MISMOS códigos estables que la
/// traducción de Basalt: la interfaz diferencia el tipo de fallo sin
/// depender del texto).
pub(crate) fn strata_store_command_error(err: &StrataStoreError) -> SupervisorCommandError {
    let issues = match err {
        StrataStoreError::InvalidProfile(issues) => issues
            .iter()
            .map(|issue| ValidationIssue {
                // El almacén de Strata informa hallazgos como frases
                // llanas sin campo nominal (a diferencia de la validación
                // tipada de Basalt): se declaran como hallazgos del perfil
                // completo. Nunca se ocultan.
                field: "profile".to_string(),
                code: "invalidProfile".to_string(),
                message: issue.clone(),
                severity: Severity::Error,
            })
            .collect(),
        _ => Vec::new(),
    };
    SupervisorCommandError::new(err.code(), err.text(), issues)
}

/// Preflight de un arranque de Strata desde perfil guardado (espejo de
/// [`crate::processes::ipc::build_launch_plan`], decisión 73). Orden y por
/// qué:
///
/// 1. **Leer el perfil del almacén de Strata** — la única fuente de la
///    línea de arranque. El frontend nunca envía rutas, argumentos ni
///    puerto: viaja solo el `profileId`.
/// 2. **Validación lógica** ([`validate_profile`]) — límites verificados
///    del perfil de Strata (fail-closed: con cualquier hallazgo no se
///    lanza).
/// 3. **Rutas reales** — runtime incluido de la instalación (intérprete +
///    script) y run config escrita por la descarga documentada, comprobados
///    en disco *ahora* (un perfil guardado hace semanas puede apuntar a
///    rutas ya borradas: «motor ausente» se declara antes de crear nada).
/// 4. **Puerto libre** (solo si `check_port_free`) — tabla TCP del kernel:
///    si otro proceso (gestionado o no) escucha ya en el puerto, se rechaza
///    el arranque **antes** de crear nada (misma política que Basalt).
///
/// Para un reinicio sobre ejecución propia se pasaría
/// `check_port_free = false` (la ejecución en curso es dueña legítima del
/// puerto mientras no se haya parado); los comandos de esta fase solo
/// ofrecen arranque en frío.
pub fn build_strata_launch_plan(
    store: &StrataProfileStore,
    profile_id: &str,
    check_port_free: bool,
) -> Result<StrataServeLaunchPlan, SupervisorCommandError> {
    // 1. Perfil del almacén de Strata (la única fuente).
    let stored = store
        .get(profile_id)
        .map_err(|err| strata_store_command_error(&err))?;
    let profile = &stored.profile;

    // 2. Validación lógica (fail-closed).
    let issues = validate_profile(profile);
    if !issues.is_empty() {
        let message = UiText::new("supervisor.error.invalidProfileBecause")
            .text("id", profile_id.to_string())
            .ui("message", issues.first().expect("no vacío").clone());
        let mapped = strata_store_command_error(&StrataStoreError::InvalidProfile(issues));
        return Err(SupervisorCommandError {
            code: mapped.code,
            message,
            issues: mapped.issues,
        });
    }

    // 3. Rutas reales: runtime incluido + run config (solo lectura de
    //    metadatos; NUNCA se ejecuta nada aquí).
    let (python, script) = strata::runtime_paths(Path::new(&profile.install_root));
    let runtime_ok = std::fs::metadata(&python).is_ok_and(|m| m.is_file())
        && std::fs::metadata(&script).is_ok_and(|m| m.is_file());
    let run_config_ok =
        std::fs::metadata(Path::new(&profile.run_config)).is_ok_and(|m| m.is_file());
    if !runtime_ok || !run_config_ok {
        let mut reasons: Vec<UiText> = Vec::new();
        if !runtime_ok {
            reasons.push(UiText::new("strataServe.reason.noRuntime"));
        }
        if !run_config_ok {
            reasons.push(UiText::new("strataServe.reason.noRunConfig"));
        }
        return Err(SupervisorCommandError::new(
            "pathsInvalid",
            UiText::new("strataServe.error.cannotStart")
                .text("id", profile_id.to_string())
                .list("reasons", reasons),
            vec![
                ValidationIssue {
                    field: "installRoot".to_string(),
                    code: "runtimeMissing".to_string(),
                    message: UiText::new("strataServe.issue.runtimeMissing"),
                    severity: Severity::Error,
                },
                ValidationIssue {
                    field: "runConfig".to_string(),
                    code: "runConfigMissing".to_string(),
                    message: UiText::new("strataServe.issue.runConfigMissing"),
                    severity: Severity::Error,
                },
            ],
        ));
    }

    // 3b. Ajustes del perfil: tienen que valer para el modelo que dice AHORA
    //     la run config (Strata puede haberla reescrito).
    let config = strata_models::read_run_config(Path::new(&profile.run_config));
    let engine = config.as_ref().and_then(engine_of);
    if !profile.tuning.is_empty() {
        let issues = config.as_ref().map_or_else(
            || {
                vec![ValidationIssue {
                    field: "runConfig".to_string(),
                    code: "runConfigUnreadable".to_string(),
                    message: UiText::new("strataProfile.issue.configUnreadable"),
                    severity: Severity::Error,
                }]
            },
            |config| tuning::validate_strata(config, &profile.tuning),
        );
        if let Some(first) = issues.first() {
            return Err(SupervisorCommandError::new(
                "invalidProfile",
                UiText::new("supervisor.error.invalidProfileBecause")
                    .text("id", profile_id.to_string())
                    .ui("message", first.message.clone()),
                issues,
            ));
        }
    }
    let strain = config
        .as_ref()
        .and_then(|config| tuning::strain::strain(config, &profile.tuning));

    // 4. Puerto libre (solo arranques en frío; fail-closed: sin evidencia
    //    fiable de que el puerto esté libre no se lanza).
    if check_port_free {
        match tcp_listen_pids(profile.port) {
            Ok(pids) if !pids.is_empty() => {
                return Err(SupervisorCommandError::new(
                    "portOccupied",
                    UiText::new("supervisor.error.portInUse").int("port", profile.port),
                    Vec::new(),
                ));
            }
            Err(_) => {
                return Err(SupervisorCommandError::new(
                    "portOccupied",
                    UiText::new("supervisor.error.portNotChecked").int("port", profile.port),
                    Vec::new(),
                ));
            }
            Ok(_) => {}
        }
    }

    // 5. Con ajustes, o si la de Strata deja la RAM sin usar, se arranca con
    //    una run config propia, derivada de la suya, que no se toca.
    let own = config
        .as_ref()
        .filter(|config| tuning::needs_own_run_config(config, &profile.tuning));
    let run_config = match own {
        None => profile.run_config.clone(),
        Some(config) => tuning::write_run_config(
            &store.launch_dir(&profile.id),
            Path::new(&profile.run_config),
            config,
            &profile.tuning,
        )
        .map_err(|_| {
            SupervisorCommandError::new(
                "storageUnavailable",
                UiText::new("strataServe.error.tunedConfig"),
                Vec::new(),
            )
        })?
        .to_string_lossy()
        .into_owned(),
    };

    // 6. Vector documentado: intérprete incluido + script + argumentos,
    //    entorno de lanzamiento de Strata (saneado + UTF-8 del lanzador +
    //    las variables de sistema que NVML necesita: ver
    //    [`strata::launch_environment`]), carpeta de trabajo = raíz de la
    //    instalación, ventana oculta (nunca consolas de motor).
    let env = strata::launch_environment();
    let options = SpawnOptions {
        program: python,
        args: serve_args(&script, &run_config, profile.port),
        working_dir: Some(PathBuf::from(&profile.install_root)),
        hide_window: true,
        env: Some(env),
    };

    Ok(StrataServeLaunchPlan {
        options,
        port: profile.port,
        profile_id: profile_id.to_string(),
        family: profile.family.clone(),
        model: profile.model.clone(),
        engine,
        streams_from_disk: tuning::streams_from_disk(&profile.tuning),
        expert_ram_gb: tuning::expert_ram_gb(
            config.as_ref().and_then(tuning::StrataKind::of),
            &profile.tuning,
        ),
        strain,
    })
}
// ---------------------------------------------------------------------------
// Sonda de disponibilidad de una ejecución gestionada de Strata
// ---------------------------------------------------------------------------

/// Sonda de disponibilidad de una ejecución gestionada de Strata: espejo
/// estructural de [`super::probe::BasaltReadinessProbe`] (misma titularidad
/// por miembro del job, misma revalidación tras el HTTP) con los dos
/// criterios propios de Strata: `/health` declarando `service == "strata"`
/// CON `loaded == true` (mientras el modelo carga, `loaded` es false y el
/// servicio está «cargando», nunca «listo») y el evento jsonl `ready` del
/// ciclo de vida de `serve` conservado en el buffer de registros del
/// supervisor. El evento cuenta con el PID del proceso gestionado O el de un
/// DESCENDIENTE suyo dentro del job (T1.7B corrección, evidencia de
/// ejecución real 2026-12-12): el Terminal instalado traspasa la línea de
/// mando al Control más nuevo (`strata_cli/handover.py`) y el Control hijo
/// sirve el modelo emitiendo el `ready` con su PROPIO pid —exigir la
/// igualdad exacta con el PID gestionado colgaba la ejecución en
/// «Arrancando…» con `/health` perfecto—. Es síncrona y acotada (timeouts
/// internos de [`sync_get`] más las consultas de tabla y de pertenencia,
/// que son lecturas inmediatas del kernel).
///
/// Fail-closed en todo: sin evidencia completa (titularidad, identidad,
/// carga o evento `ready`) no se afirma disponibilidad. Un evento `ready`
/// de una ejecución anterior que casualmente compartiera PID con la actual
/// solo podría RETRASAR el `Ready` (las puertas reales son `/health` y la
/// titularidad): jamás producirlo sin servicio verificado. Un `ready` de un
/// PID fuera del job no es evidencia (ni abre la puerta a eventos de
/// descendientes: el PID sondeado también debe ser miembro del job).
pub struct StrataReadinessProbe {
    /// Puerto donde se lanzó el servicio (el del perfil, fijado por Rust).
    pub port: u16,
    /// Buffer de registros del supervisor (la captura de esta ejecución
    /// publica ahí los eventos jsonl de `serve` con su generación).
    log: Arc<Mutex<LogBuffer>>,
    /// Memoria de «evento `ready` visto» para el PID sondeado (acota el
    /// barrido del buffer a una pasada por PID; ver [`Self::ready_seen`]).
    ready_memo: Mutex<Option<u32>>,
    /// T1.8 — Observación compartida de la evidencia de carga (¿el modelo
    /// sigue cargando?): la lee la vista de estado
    /// ([`strata_service_status_dto`]) para exponer «Cargando el modelo…».
    observation: Arc<StrataStartObservation>,
    /// T1.8 — Memoria de «línea de carga del modelo vista» para el PID
    /// sondeado (una pasada de barrido por PID; ver
    /// [`Self::loading_line_seen`]).
    loading_memo: Mutex<Option<u32>>,
}

impl std::fmt::Debug for StrataReadinessProbe {
    /// Volcado sin exponer el buffer compartido (ni los handles del job):
    /// solo el puerto y la memoria de barrido.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let memo = self
            .ready_memo
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f.debug_struct("StrataReadinessProbe")
            .field("port", &self.port)
            .field("ready_memo_pid", &*memo)
            .finish()
    }
}

impl ReadinessProbe for StrataReadinessProbe {
    fn is_ready(&self, pid: u32, job: &JobHandle) -> bool {
        // T1.8 (verificado con ejecución real, 2026-12-13): mientras Strata
        // carga el modelo el puerto TODAVÍA no está abierto (`serve` abre
        // HTTP solo tras cargar), así que `/health` no puede declarar
        // `loaded:false` en el arranque normal. La evidencia de «cargando»
        // es la línea que el propio servicio escribe al empezar la carga,
        // atribuida a esta ejecución (ver [`Self::loading_line_seen`]). Va
        // ANTES de la titularidad del puerto, que aún falla en ese tramo.
        if self.loading_line_seen(pid, job) {
            self.observation.record(pid, true);
        }
        // 1. Titularidad (antes del HTTP): la evidencia debe existir incluso
        //    para no gastar una conexión contra un puerto que no es nuestro
        //    (MISMA comprobación que la sonda de Basalt).
        if !port_owned_by_job(self.port, pid, job) {
            return false;
        }
        // 2. Identidad + carga: /health debe declarar Strata CON el modelo
        //    cargado. Que el puerto sea nuestro no basta, y «el servicio
        //    contesta» sin modelo cargado es «cargando», no «listo».
        let Ok(response) = sync_get(self.port, "/health") else {
            return false;
        };
        if response.status != 200 {
            return false;
        }
        // T1.8: la respuesta verificada de Strata se anota (titularidad ya
        // comprobada en 1): `loaded == false` es la evidencia de «cargando
        // el modelo» que la vista de estado expone. Una respuesta ajena (no
        // Strata o no JSON) no se anota.
        let loaded = strata_health_loaded_field(&response.body);
        if let Some(field) = loaded {
            self.observation.record(pid, field == Some(false));
        }
        if loaded != Some(Some(true)) {
            return false;
        }
        // 3. El propio servicio declaró su arranque completo (evento jsonl
        //    `ready` del PID gestionado o de un descendiente suyo dentro del
        //    job: el traspaso al Control más nuevo sirve en un HIJO —ver
        //    [`Self`] y las pruebas `la_puerta_del_evento_ready_cuenta_al_gestionado_y_a_los_miembros_del_job`
        //    y `el_listo_acepta_el_ready_del_hijo_del_traspaso`).
        if !self.ready_seen(pid, job) {
            return false;
        }
        // 4. Revalidación de la titularidad: entre la comprobación 1 y esta
        //    puede haber transcurrido toda la ventana HTTP (fail-closed,
        //    mismo criterio que la sonda de Basalt).
        port_owned_by_job(self.port, pid, job)
    }
}

impl StrataReadinessProbe {
    /// ¿El evento jsonl `ready` de esta ejecución está conservado en el
    /// buffer de registros? Barrido acotado (el buffer tiene límites por
    /// construcción) con memoria por PID gestionado: una vez visto el `ready`
    /// de la ejecución sondeada no se vuelve a barrer. La memoria es solo una
    /// optimización de coste: las puertas reales del `Ready` siguen siendo
    /// `/health` y la titularidad (ver el doc del tipo).
    ///
    /// Cuenta el `ready` del PID gestionado Y el de cualquier DESCENDIENTE
    /// demostrablemente miembro del job (T1.7B corrección, evidencia de
    /// ejecución real 2026-12-12): el Terminal instalado traspasa la línea de
    /// mando al Control más nuevo (`strata_cli/handover.py`), que sirve en un
    /// proceso HIJO cuyo `os.getpid()` es el del evento `ready`. Exigir la
    /// igualdad exacta con el PID gestionado dejaba la ejecución colgada en
    /// «Arrancando…» para siempre pese a `/health` perfecto. Un PID ajeno al
    /// job NO es evidencia (fail-closed); un evento sin `pid` tampoco.
    fn ready_seen(&self, pid: u32, job: &JobHandle) -> bool {
        {
            let memo = self
                .ready_memo
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if *memo == Some(pid) {
                return true;
            }
        }
        let found = {
            let buffer = self
                .log
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let records = buffer.query(&LogQuery {
                // El tope real lo fija el propio buffer (`max_records`).
                limit: usize::MAX,
                ..LogQuery::default()
            });
            records
                .iter()
                .any(|record| record_ready_for_run(record, pid, job))
        };
        if found {
            let mut memo = self
                .ready_memo
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *memo = Some(pid);
        }
        found
    }

    /// T1.8 — ¿Esta ejecución ya escribió la línea con la que `serve`
    /// empieza a cargar el modelo ([`STRATA_LOADING_MODEL_LINE`])? Se
    /// atribuye por GENERACIÓN: la línea humana no lleva PID, así que debe
    /// ser de la misma generación del buffer que el evento jsonl `starting`
    /// de ESTA ejecución (PID gestionado o descendiente en su job, mismo
    /// criterio que el `ready`) y posterior a él. Sin el `starting` propio,
    /// o si una versión de Strata cambia el texto, no hay evidencia y la
    /// vista sigue en «Arrancando…» (nunca se afirma la carga sin ella).
    /// Barrido acotado con memoria por PID, como [`Self::ready_seen`].
    fn loading_line_seen(&self, pid: u32, job: &JobHandle) -> bool {
        {
            let memo = self
                .loading_memo
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if *memo == Some(pid) {
                return true;
            }
        }
        let found = {
            let buffer = self
                .log
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let records = buffer.query(&LogQuery {
                limit: usize::MAX,
                ..LogQuery::default()
            });
            loading_line_for_run(&records, pid, job)
        };
        if found {
            let mut memo = self
                .loading_memo
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *memo = Some(pid);
        }
        found
    }
}

/// Constructor compartido por la capa IPC: la sonda vive ligada al puerto
/// elegido por el backend al construir los argumentos de arranque y al
/// buffer de registros del supervisor (mismo patrón que
/// [`super::probe::basalt_probe`]).
/// (T1.8: en producción se usa [`strata_probe_observed`]; esta forma, con
/// observación propia, la usan las pruebas.)
#[cfg(test)]
pub fn strata_probe(port: u16, log: Arc<Mutex<LogBuffer>>) -> Arc<dyn ReadinessProbe> {
    strata_probe_observed(port, log, Arc::new(StrataStartObservation::default()))
}

/// Igual que [`strata_probe`], pero anotando la última `/health` verificada
/// en una observación COMPARTIDA con la vista de estado (T1.8: el comando de
/// arranque usa esta forma con el estado gestionado de la app).
pub fn strata_probe_observed(
    port: u16,
    log: Arc<Mutex<LogBuffer>>,
    observation: Arc<StrataStartObservation>,
) -> Arc<dyn ReadinessProbe> {
    Arc::new(StrataReadinessProbe {
        port,
        log,
        ready_memo: Mutex::new(None),
        observation,
        loading_memo: Mutex::new(None),
    })
}

/// T1.8 — Última evidencia de carga del modelo de la sonda de Strata,
/// compartida entre la sonda (escribe) y la vista de estado (lee). Solo
/// guarda lo que la sonda VERIFICÓ, de dos fuentes:
///
/// - la línea con la que `serve` empieza a cargar el modelo
///   ([`STRATA_LOADING_MODEL_LINE`]), atribuida a esta ejecución por su
///   evento `starting` (la evidencia del arranque normal: el puerto aún no
///   está abierto mientras carga, comprobado con ejecución real);
/// - `/health` 200 declarando `service == "strata"` con su `loaded`
///   (titularidad del puerto ya comprobada): `false` = sigue cargando,
///   `true` = cargado (la última `/health` manda sobre la línea).
///
/// La observación va ligada al PID gestionado sondeado: la de una ejecución
/// anterior nunca se atribuye a la actual (y el arranque la limpia).
#[derive(Debug, Default)]
pub struct StrataStartObservation {
    inner: Mutex<Option<StartObservation>>,
}

/// Contenido de [`StrataStartObservation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StartObservation {
    pid: u32,
    loading_model: bool,
}

impl StrataStartObservation {
    /// Anota la última evidencia verificada de la ejecución `pid`.
    pub fn record(&self, pid: u32, loading_model: bool) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *inner = Some(StartObservation { pid, loading_model });
    }

    /// Olvida la observación (nuevo arranque).
    pub fn clear(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *inner = None;
    }

    /// ¿La última evidencia verificada de la ejecución `pid` dice que el
    /// modelo sigue cargando? Sin observación de ESE PID: `false` (no se
    /// afirma).
    pub fn loading_model_for(&self, pid: u32) -> bool {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        matches!(*inner, Some(StartObservation { pid: seen, loading_model: true }) if seen == pid)
    }
}

/// ¿El registro del buffer es el evento jsonl `ready` de ESTA ejecución? El
/// evento viaja como una línea JSON del flujo `--output jsonl` de `serve`
/// (`{"schema_version":1,"event":"ready",…,"pid":<pid>,…}`); las líneas
/// humanas del proceso (progreso de carga, texto de stderr) no son JSON de
/// evento y se ignoran. Un registro truncado NUNCA es un evento (una línea
/// cortada a mitad no es evidencia): se descarta.
///
/// Cuenta el `ready` cuyo `pid` es el del proceso gestionado O el de un
/// descendiente demostrablemente miembro del job de la ejecución (T1.7B
/// corrección: el traspaso al Control más nuevo —`strata_cli/handover.py`—
/// sirve en un proceso HIJO que hereda el job y emite el evento con su
/// propio PID; evidencia de ejecución real 2026-12-12).
///
/// Fail-closed en los dos extremos: un PID fuera del job no es evidencia de
/// ESTA ejecución, y los eventos de descendientes SOLO cuentan cuando el PID
/// sondeado es él mismo miembro del job (el proceso gestionado): sondear con
/// un PID ajeno no puede abrir la puerta al `ready` de otra ejecución.
fn record_ready_for_run(record: &LogRecord, pid: u32, job: &JobHandle) -> bool {
    record_event_for_run(record, "ready", pid, job)
}

/// Línea humana con la que `serve` empieza a cargar el modelo (sin
/// `--lazy`, que la app nunca pasa). Verificado de solo lectura en
/// `serve/server.py` de Strata 0.2.29 (`print("loading the model (the
/// first start takes a minute or two) ...")`) y con ejecución real
/// (2026-12-13, Inkling-2-Mini GSQ-RCO-IQ3_S): llega ~1 s después del
/// evento `starting` y ~20 s antes del `ready`, con el puerto aún cerrado.
pub const STRATA_LOADING_MODEL_LINE: &str = "loading the model";

/// T1.8 — ¿Hay, para ESTA ejecución, la línea de carga del modelo? Busca el
/// evento `starting` de la ejecución (mismo criterio de atribución que el
/// `ready`: PID gestionado o descendiente en su job) y, en la MISMA
/// generación y después de él, una línea humana que empiece por
/// [`STRATA_LOADING_MODEL_LINE`]. Una línea de otra generación o anterior al
/// `starting` propio no es evidencia.
fn loading_line_for_run(records: &[LogRecord], pid: u32, job: &JobHandle) -> bool {
    let Some(starting) = records
        .iter()
        .rev()
        .find(|record| record_event_for_run(record, "starting", pid, job))
    else {
        return false;
    };
    records.iter().any(|record| {
        record.generation == starting.generation
            && record.sequence > starting.sequence
            && record
                .message
                .trim_start()
                .starts_with(STRATA_LOADING_MODEL_LINE)
    })
}

/// ¿El registro del buffer es el evento jsonl `event` (p. ej. `ready` o
/// `starting`) de ESTA ejecución? Criterio de atribución descrito en
/// [`record_ready_for_run`].
fn record_event_for_run(record: &LogRecord, event: &str, pid: u32, job: &JobHandle) -> bool {
    if record.truncated {
        return false;
    }
    // Prefiltro barato antes de parsear: el evento contiene su nombre; el
    // resto del flujo (progreso, texto humano) ni siquiera llega a
    // parsearse.
    if !record.message.contains(event) {
        return false;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(record.message.trim()) else {
        return false;
    };
    if value.get("schema_version").and_then(|v| v.as_u64()) != Some(1) {
        return false;
    }
    if value.get("event").and_then(|v| v.as_str()) != Some(event) {
        return false;
    }
    let Some(event_pid) = value.get("pid").and_then(|v| v.as_u64()) else {
        // Sin PID el evento no se puede atribuir a ninguna ejecución.
        return false;
    };
    if event_pid == u64::from(pid) {
        return true;
    }
    // Descendiente de la ejecución: el PID del evento y el PID sondeado
    // deben ser miembros demostrables del MISMO job (el sondeado es el
    // gestionado; un PID ajeno al job no abre la puerta).
    u32::try_from(event_pid).is_ok_and(|event_pid| {
        super::probe::member_of_job(job, event_pid) && super::probe::member_of_job(job, pid)
    })
}

/// ¿El cuerpo JSON de `/health` declara `service == "strata"` CON
/// `loaded == true`? Comparte criterio con [`check`] (la misma clave y los
/// mismos valores), pero sobre bytes crudos por venir de la sonda
/// síncrona. `loaded` es el campo que distingue «cargando» de «listo»
/// (verificado en `serve/server.py`: `"loaded": svc.loaded()`).
#[cfg(test)]
fn health_says_strata_loaded(body: &[u8]) -> bool {
    strata_health_loaded_field(body) == Some(Some(true))
}

/// Lectura de `/health` de Strata (T1.8): `None` si el cuerpo no es JSON o
/// no declara `service == "strata"`; `Some(campo)` con el valor booleano de
/// `loaded` si existe (`Some(None)` = sin `loaded` booleano: no se afirma ni
/// carga ni «cargando»).
fn strata_health_loaded_field(body: &[u8]) -> Option<Option<bool>> {
    let json = serde_json::from_slice::<serde_json::Value>(body).ok()?;
    if json.get("service").and_then(Value::as_str) != Some("strata") {
        return None;
    }
    Some(json.get("loaded").and_then(Value::as_bool))
}

// ---------------------------------------------------------------------------
// Ciclo de vida de `serve` en jsonl (parser PURO y tolerante)
// ---------------------------------------------------------------------------

/// Evento de ciclo de vida del `serve` de Strata en modo `--output jsonl`
/// (verificado de solo lectura el 2026-12-12 en `strata_cli/cli.py::_serve_jsonl`:
/// `starting{profile,model_id,pid}`, `ready{instance_id,pid,api_url,
/// bound_host,bound_port,model_id,model_state,api_state}`, `stopping
/// {instance_id,reason}`, `draining{instance_id,pending_requests,
/// deadline_s}`, `stopped{instance_id,reason,drained,cancelled_requests,
/// exit_code}`, `failed{phase,exit_code}`; el `failed` del rechazo previo
/// lleva además `error.message`).
///
/// Serializa con etiqueta `event` y campos camelCase (mismo contrato que
/// [`super::chat_ipc::InferenceEventDto`]: `rename_all` fija las etiquetas
/// de variante y `rename_all_fields` los campos de las variantes —sin este
/// segundo, los campos quedarían en snake_case como el JSON del motor,
/// fuera del contrato camelCase de la interfaz). Lo consume la vista de
/// estado ([`StrataLifecycleDto`]). Todos los campos son opcionales por
/// contrato del parser (tolerante): un campo ausente o de otro tipo es
/// `None`, nunca un valor inventado.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    tag = "event",
    rename_all_fields = "camelCase"
)]
pub enum StrataLifecycleEvent {
    /// `starting`: el servicio comienza (perfil/documento del plan, modelo
    /// y PID propios).
    Starting {
        profile: Option<String>,
        model_id: Option<String>,
        pid: Option<u64>,
    },
    /// `ready`: la API está sirviendo (URL, host y puerto efektivos,
    /// modelo, estado del modelo y de la API).
    Ready {
        instance_id: Option<String>,
        pid: Option<u64>,
        api_url: Option<String>,
        bound_host: Option<String>,
        bound_port: Option<u64>,
        model_id: Option<String>,
        model_state: Option<String>,
        api_state: Option<String>,
    },
    /// `stopping`: parada en curso.
    Stopping {
        instance_id: Option<String>,
        reason: Option<String>,
    },
    /// `draining`: drenaje de peticiones pendientes (plazo acotado).
    Draining {
        instance_id: Option<String>,
        pending_requests: Option<u64>,
        deadline_s: Option<f64>,
    },
    /// `stopped`: parada completada (drenaje y código de salida).
    Stopped {
        instance_id: Option<String>,
        reason: Option<String>,
        drained: Option<bool>,
        cancelled_requests: Option<u64>,
        exit_code: Option<u64>,
    },
    /// `failed`: fallo con fase (`startup`/`running`) y código; el mensaje
    /// llano del rechazo solo existe en el `failed` previo al arranque
    /// (`error.message`).
    Failed {
        phase: Option<String>,
        exit_code: Option<u64>,
        message: Option<String>,
    },
}

/// Resultado de clasificar UNA línea del buffer: evento reconocido o basura
/// (texto humano del proceso, otro JSON, esquema distinto). El truncado no
/// llega aquí: una línea cortada se declara en el escaneo
/// ([`scan_lifecycle_lines`]/[`scan_lifecycle_records`]) antes de parsear,
/// porque la marca vive en el registro, no en su texto.
#[derive(Debug, Clone, PartialEq)]
pub enum LifecycleLine {
    /// Evento de ciclo de vida reconocido.
    Event(StrataLifecycleEvent),
    /// Línea que no es un evento jsonl de `serve` (se cuenta, no se muestra
    /// como evento).
    Garbage,
}

/// Parsea UNA línea del flujo jsonl de `serve` (puro y tolerante): solo es
/// evento un objeto JSON con `schema_version == 1` y un `event` conocido;
/// los campos se leen con tolerancia (ausente o de otro tipo = `None`).
/// Cualquier otra línea (texto humano, JSON ajeno, esquema distinto, JSON
/// roto) es basura: nunca derrumba la ejecución ni se inventa un evento.
pub fn parse_lifecycle_line(line: &str) -> LifecycleLine {
    // Línea vacía (o solo saltos): no es basura, se ignora como garbage.
    if line.trim().is_empty() {
        return LifecycleLine::Garbage;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
        return LifecycleLine::Garbage;
    };
    let Some(object) = value.as_object() else {
        return LifecycleLine::Garbage;
    };
    // schema_version == 1 (el único que emite el `serve` verificado).
    if object.get("schema_version").and_then(|v| v.as_u64()) != Some(1) {
        return LifecycleLine::Garbage;
    }
    let str_field = |key: &str| object.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let u64_field = |key: &str| object.get(key).and_then(|v| v.as_u64());
    let f64_field = |key: &str| object.get(key).and_then(|v| v.as_f64());
    let bool_field = |key: &str| object.get(key).and_then(|v| v.as_bool());
    let event = object
        .get("event")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let parsed = match event {
        "starting" => StrataLifecycleEvent::Starting {
            profile: str_field("profile"),
            model_id: str_field("model_id"),
            pid: u64_field("pid"),
        },
        "ready" => StrataLifecycleEvent::Ready {
            instance_id: str_field("instance_id"),
            pid: u64_field("pid"),
            api_url: str_field("api_url"),
            bound_host: str_field("bound_host"),
            bound_port: u64_field("bound_port"),
            model_id: str_field("model_id"),
            model_state: str_field("model_state"),
            api_state: str_field("api_state"),
        },
        "stopping" => StrataLifecycleEvent::Stopping {
            instance_id: str_field("instance_id"),
            reason: str_field("reason"),
        },
        "draining" => StrataLifecycleEvent::Draining {
            instance_id: str_field("instance_id"),
            pending_requests: u64_field("pending_requests"),
            deadline_s: f64_field("deadline_s"),
        },
        "stopped" => StrataLifecycleEvent::Stopped {
            instance_id: str_field("instance_id"),
            reason: str_field("reason"),
            drained: bool_field("drained"),
            cancelled_requests: u64_field("cancelled_requests"),
            exit_code: u64_field("exit_code"),
        },
        "failed" => {
            // El `failed` previo al arranque (rechazo de configuración o
            // argumentos) lleva el mensaje llano en `error.message`; el
            // `failed` de fallo en ejecución solo lleva fase y código.
            let message = object
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            StrataLifecycleEvent::Failed {
                phase: str_field("phase"),
                exit_code: u64_field("exit_code"),
                message,
            }
        }
        _ => return LifecycleLine::Garbage,
    };
    LifecycleLine::Event(parsed)
}

/// Pase de clasificación sobre líneas crudas (texto + marca de truncado):
/// cuenta eventos, basura y truncados. Lo consume [`scan_lifecycle_records`]
/// y las pruebas del parser.
pub fn scan_lifecycle_lines<'a>(
    lines: impl Iterator<Item = (&'a str, bool)>,
) -> StrataLifecycleScan {
    let mut scan = StrataLifecycleScan::default();
    for (line, truncated) in lines {
        if truncated {
            scan.truncated_lines += 1;
            continue;
        }
        match parse_lifecycle_line(line) {
            LifecycleLine::Event(event) => scan.events.push(event),
            LifecycleLine::Garbage => scan.garbage_lines += 1,
        }
    }
    scan
}

/// Pase de clasificación sobre los registros REALES del buffer de
/// registros: cada registro es una línea ya ensamblada (saneada y
/// redactada). Los registros truncados se declaran como tales (una línea
/// cortada a mitad no es un evento).
pub fn scan_lifecycle_records(records: &[LogRecord]) -> StrataLifecycleScan {
    scan_lifecycle_lines(
        records
            .iter()
            .map(|record| (record.message.as_str(), record.truncated)),
    )
}

/// Resultado del pase de ciclo de vida de una generación: los eventos
/// reconocidos en orden de llegada y los contadores de lo que NO es
/// evento (basura y truncados): se declaran por conteo, nunca se ocultan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StrataLifecycleScan {
    /// Eventos reconocidos, en orden de llegada.
    pub events: Vec<StrataLifecycleEvent>,
    /// Líneas que no son evento (texto humano del proceso, JSON ajeno).
    pub garbage_lines: usize,
    /// Líneas truncadas por los límites del buffer (declaradas).
    pub truncated_lines: usize,
}

impl StrataLifecycleScan {
    /// El último evento `failed` conservado (fase + código del fallo; el
    /// mensaje llano solo existe en el `failed` previo al arranque).
    pub fn last_failed(&self) -> Option<&StrataLifecycleEvent> {
        self.events
            .iter()
            .rev()
            .find(|event| matches!(event, StrataLifecycleEvent::Failed { .. }))
    }

    /// El último evento `ready` conservado.
    pub fn last_ready(&self) -> Option<&StrataLifecycleEvent> {
        self.events
            .iter()
            .rev()
            .find(|event| matches!(event, StrataLifecycleEvent::Ready { .. }))
    }
}
// ---------------------------------------------------------------------------
// Frases llanas del fallo de arranque (códigos verificados en el código
// instalado de solo lectura el 2026-12-12: `strata_cli/cli.py::_serve`,
// `_serve_error` y `_serve_jsonl`)
// ---------------------------------------------------------------------------

/// ¿Es un código de salida reconocible del `serve`? (0 parada drenada;
/// 2 rechazo de configuración/argumentos; 6 fallo de arranque; 8 plazo de
/// drenaje agotado; 130 interrumpido). Cualquier otro: genérico con el
/// código (nunca se inventa un diagnóstico).
pub fn is_known_serve_exit_code(exit_code: u32) -> bool {
    matches!(exit_code, 0 | 2 | 6 | 8 | 130)
}

/// Frase LLANA del fallo del servicio según el CÓDIGO DE SALIDA y el
/// mensaje del evento jsonl `failed` (si lo hubo: el `failed` previo al
/// arranque lleva `error.message`). `None` = el código no tiene frase
/// documentada específica (el llamante compone una genérica con el código:
/// nunca se inventa un diagnóstico).
///
/// Códigos verificados en el código instalado:
/// - `2`: `ProfileError` (run config inválida) o argparse (`--port must be
///   in 0..65535`…). El lanzador documentado no produce errores de
///   argparse porque la app construye los argumentos.
/// - `6`: fallo de arranque (problemas de run config detectados por
///   `cfg_paths.repair`, excepción no controlada del servidor, `SystemExit`
///   de configuración).
/// - `8`: plazo de drenaje agotado al detener (peticiones canceladas).
/// - `130`: interrumpido (`KeyboardInterrupt`).
/// - `0`: parada drenada normal; si ocurre SIN que la app lo pidiera, es
///   una terminación espontánea (el vigilante la publica como error).
pub fn serve_exit_failure(exit_code: u32, message: Option<&str>) -> Option<UiText> {
    let declare = |phrase: UiText| match message {
        Some(message) if !message.trim().is_empty() => UiText::new("strataServe.exit.declared")
            .ui("phrase", phrase)
            .text("message", message.to_string()),
        _ => phrase,
    };
    match exit_code {
        2 => Some(declare(UiText::new("strataServe.exit.refused"))),
        6 => Some(declare(UiText::new("strataServe.exit.startFailed"))),
        8 => Some(declare(UiText::new("strataServe.exit.drainTimeout"))),
        130 => Some(UiText::new("strataServe.exit.interrupted")),
        0 => Some(UiText::new("strataServe.exit.endedAlone")),
        _ => None,
    }
}

/// Frase LLANA del fallo de una ejecución de Strata, componiendo las
/// fuentes REALES disponibles (orden de prioridad, todas declaradas):
///
/// 1. El motor de diagnóstico EXISTENTE sobre los registros REALES de la
///    generación (si reconoció algo —puerto ocupado, memoria insuficiente,
///    modelo no encontrado…—, su título + observación es la frase llana:
///    es lo que los registros dicen de verdad).
/// 2. La frase del código de salida documentado ([`serve_exit_failure`]),
///    con la declaración del propio servicio si el evento `failed` la traía.
/// 3. El error legible del supervisor (`last_error`: p. ej. un fallo de
///    creación del proceso).
/// 4. Una frase genérica con el código (nunca se inventa un diagnóstico).
pub fn serve_failure_phrase(
    exit_code: Option<u32>,
    failed: Option<&StrataLifecycleEvent>,
    findings: &[Diagnostic],
    last_error: Option<&UiText>,
) -> UiText {
    // 1) Motor de diagnóstico existente sobre registros reales.
    if let Some(finding) = findings
        .iter()
        .find(|finding| finding.severity == DiagnosticSeverity::Error)
    {
        return UiText::new("strataServe.failure.finding")
            .ui("title", finding.title.clone())
            .ui("observation", finding.observation.clone());
    }
    // 2) Código documentado + declaración del servicio (si la hubo).
    let message = match failed {
        Some(StrataLifecycleEvent::Failed { message, .. }) => message.as_deref(),
        _ => None,
    };
    if let Some(code) = exit_code {
        if let Some(phrase) = serve_exit_failure(code, message) {
            return phrase;
        }
    }
    // 3) Error legible del supervisor.
    if let Some(last_error) = last_error {
        return last_error.clone();
    }
    // 4) Genérica con el código (nunca un diagnóstico inventado).
    match exit_code {
        Some(code) => UiText::new("strataServe.failure.exitCode").int("code", code),
        None => UiText::new("strataServe.failure.noExitCode"),
    }
}

// ---------------------------------------------------------------------------
// Consulta de solo lectura del servicio gestionado de Strata
// (espejo de [`super::basalt::check`]; decisión 73)
// ---------------------------------------------------------------------------

/// Identificador del servicio en `/health` de Strata (verificado en
/// `serve/server.py`: el endpoint declara `"service": "strata"`).
pub const SERVICE_IDENTITY: &str = ENGINE_ID;

/// Comprueba la API del servicio gestionado de Strata en el puerto
/// indicado (solo lectura: `/v1/models` + `/health`). Nunca devuelve
/// `Err`: los fallos viajan dentro del resultado (mismo contrato que
/// [`super::basalt::check`]).
///
/// El parseador de modelos es el de Basalt ([`basalt::parse_models`]): la
/// API OpenAI-compatible de Strata publica la forma que reconoce
/// (`data[].id`, `status.value`, `meta.n_ctx`,
/// `architecture.{input,output}_modalities` —verificado de solo lectura en
/// `serve/server.py`—), así que no se duplica nada.
pub async fn check(port: u16) -> EngineCheckResult {
    let http = LocalHttpClient::new();
    check_with(&http, port).await
}

/// Núcleo de la comprobación, con el cliente inyectado para poder probarse
/// con tiempos de espera reducidos (mismo patrón que Basalt).
async fn check_with(http: &LocalHttpClient, port: u16) -> EngineCheckResult {
    let checked_at_ms = now_ms();
    let url = build_url(port, basalt::MODELS_PATH);

    let response = match http.get_json(port, basalt::MODELS_PATH).await {
        Ok(response) => response,
        Err(error) => {
            // Errores de conexión pura (sin respuesta HTTP) dejan el
            // servicio como no accesible; los demás significan que algo
            // respondió pero la API no es válida.
            let reachable = !matches!(error, EngineError::Unreachable | EngineError::Timeout);
            return EngineCheckResult {
                engine: SERVICE_IDENTITY.to_string(),
                url,
                reachable,
                http_status: match error {
                    EngineError::HttpStatus(code) => Some(code),
                    _ => None,
                },
                identity: ServerIdentity::NotChecked,
                models: Vec::new(),
                checked_at_ms,
                error_code: Some(error.code().to_string()),
                error: Some(error.text()),
            };
        }
    };

    let mut models = match basalt::parse_models(&response.json) {
        Ok(models) => models,
        Err(error) => {
            return EngineCheckResult {
                engine: SERVICE_IDENTITY.to_string(),
                url,
                reachable: true,
                http_status: Some(response.status),
                identity: ServerIdentity::NotChecked,
                models: Vec::new(),
                checked_at_ms,
                error_code: Some(error.code().to_string()),
                error: Some(error.text()),
            };
        }
    };

    // Mejor esfuerzo: verificar identidad sin que un fallo de /health
    // invalide la comprobación principal de modelos (mismo criterio que
    // Basalt).
    let identity = match http.get_json(port, "/health").await {
        Ok(health) => identity_from_health(&health.json),
        Err(_) => ServerIdentity::NotChecked,
    };
    // Mejor esfuerzo también: sin esto, solo no se ofrece Programar ni «Piensa».
    if identity == ServerIdentity::Verified
        && models.iter().any(abilities::is_loaded)
        && let Some(props) = abilities::props(http, port).await
    {
        abilities::declare(&mut models, &props, &abilities::by_template(&props));
    }

    EngineCheckResult {
        engine: SERVICE_IDENTITY.to_string(),
        url,
        reachable: true,
        http_status: Some(response.status),
        identity,
        models,
        checked_at_ms,
        error_code: None,
        error: None,
    }
}

/// Interpreta el campo `service` de `/health` de Strata: solo
/// `service == "strata"` es identidad verificada (mismo criterio que
/// [`basalt`] con su propio identificador).
fn identity_from_health(json: &Value) -> ServerIdentity {
    match json.get("service").and_then(Value::as_str) {
        Some("strata") => ServerIdentity::Verified,
        // Respondió a /health pero no declara ser Strata (o no declara
        // nada): identidad ajena o no verificable.
        _ => ServerIdentity::Mismatch,
    }
}
// ---------------------------------------------------------------------------
// Vista de estado del servicio gestionado (`strata_service_status`)
// ---------------------------------------------------------------------------

/// Instantánea del estado del servicio gestionado para la interfaz
/// (espejo serializable: solo datos ya verificados por el backend).
///
/// Complementa —nunca sustituye— a [`SupervisorStatusDto`]: aquel describe
/// al proceso gestionado con un contrato cerrado (sin motor ni puerto);
/// este añade lo específico de la ejecución de Strata: qué motor la lanzó,
/// la evidencia de ciclo de vida jsonl conservada en el buffer de
/// registros y, si la ejecución falló, la frase llana del fallo.
///
/// Garantías que definen cada campo:
/// * `engine` describe la ejecución EN CURSO (o la última en error mientras
///   su etiqueta sobrevive, contrato de `run_label`): `"strata"` si el
///   perfil del vínculo vive en el almacén de Strata, `"basalt"` si vive
///   en el de Basalt ( Basalt primero: los identificadores no colisionan,
///   decisión 73) y `None` si no hay ejecución o el perfil no es
///   reconocible en ningún almacén (no se adivina);
/// * `lifecycle` son los eventos jsonl REALES del ciclo de vida de `serve`
///   conservados para la generación en curso (o la última terminada), con
///   los contadores de lo que no es evento (basura y truncados);
/// * `failure` solo existe cuando la ejecución es de Strata y terminó en
///   `error`: fase y código del evento `failed` (si lo hubo) y frase llana
///   ([`serve_failure_phrase`], sobre el motor de diagnóstico existente y
///   los registros reales). El detalle completo viaja por
///   `managed_run_diagnostics` (existente, motor-agnóstico).
///
/// El comando es síncrono e infalible como IPC (mismo criterio que
/// `supervisor_status`): las lecturas (estado, buffer, almacenes,
/// diagnóstico) son acotadas; un perfil ilegible deja `engine` en `None`
/// (nunca se adivina) y el fallo del almacén se declara por los comandos
/// de perfiles.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataServiceStatusDto {
    /// Estado del ciclo de vida del supervisor (código cerrado:
    /// `stopped`/`starting`/`ready`/`stopping`/`error`, ver
    /// [`SupervisorState::code`]).
    pub state: &'static str,
    /// Generación de la ejecución en curso (o de la última terminada).
    pub generation: u64,
    /// Motor de la ejecución en curso (`strata`/`basalt`/`llama-cpp`); `None` = sin
    /// ejecución o perfil no reconocible (no se adivina).
    pub engine: Option<&'static str>,
    /// Perfil de la ejecución en curso (identificador interno, no ruta ni
    /// destino): `None` sin ejecución en curso.
    pub profile_id: Option<String>,
    /// PID del proceso bajo gestión, solo si existe en este momento.
    pub pid: Option<u32>,
    /// Código de salida de la última terminación conocida.
    pub exit_code: Option<u32>,
    /// Tiempo de funcionamiento en ms (en curso o el último registrado).
    pub uptime_ms: Option<u64>,
    /// Último error legible conocido del supervisor (español).
    pub last_error: Option<UiText>,
    /// Evidencia de ciclo de vida jsonl de Strata de la generación
    /// consultada (solo si hay eventos conservados o la ejecución es de
    /// Strata; `None` = nada que describir).
    pub lifecycle: Option<StrataLifecycleDto>,
    /// Fallo de la ejecución (solo si es de Strata y terminó en `error`).
    pub failure: Option<StrataFailureDto>,
    /// T1.8 — Subestado del arranque: `"loadingModel"` SOLO si el estado es
    /// `starting`, la ejecución es de Strata y la última `/health`
    /// verificada de ESE PID declaró `loaded: false` (el modelo carga);
    /// `None` en cualquier otro caso (no se adivina).
    pub starting_detail: Option<&'static str>,
}

/// Evidencia de ciclo de vida de una generación de Strata: los eventos
/// jsonl REALES conservados en el buffer de registros (en orden de llegada)
/// y los contadores de lo que no es evento. Se declara por conteo lo que
/// no se puede mostrar (basura y truncados): nunca se ocultan.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataLifecycleDto {
    /// Eventos de ciclo de vida reconocidos, en orden de llegada.
    pub events: Vec<StrataLifecycleEvent>,
    /// Líneas que no son evento jsonl de `serve` (texto humano del
    /// proceso, JSON ajeno): conteo declarado.
    pub garbage_lines: usize,
    /// Líneas truncadas por los límites del buffer: conteo declarado.
    pub truncated_lines: usize,
}

/// Fallo de una ejecución de Strata: fase y código del evento `failed`
/// (si lo hubo; la salida del proceso también aporta código) y frase
/// llana para el modo sencillo. El detalle completo (hallazgos del motor
/// de diagnóstico sobre los registros reales) viaja por
/// `managed_run_diagnostics` existente.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataFailureDto {
    /// Fase declarada por el evento `failed` (`startup`/`running`);
    /// `None` si no hubo evento (p. ej. fallo de creación del proceso).
    pub phase: Option<String>,
    /// Código de salida del fallo: el del evento `failed` si lo hubo, si
    /// no el de la última terminación del proceso.
    pub exit_code: Option<u32>,
    /// Frase llana del fallo ([`serve_failure_phrase`]).
    pub phrase: UiText,
}

/// Motor de la ejecución gestionada según los almacenes de sus perfiles:
/// Basalt primero (su camino es byte a byte el existente), Strata si el
/// perfil NO está en el almacén de Basalt pero SÍ en el de Strata
/// (decisión 73; los identificadores no colisionan: política de ids +
/// almacenes separados). `None` = perfil no reconocible en ninguno (no se
/// adivina). Compartido por la consulta del servicio gestionado y la vista
/// de estado, para que nunca se discrepen sobre qué motor lanzó la
/// ejecución.
pub fn resolve_engine_kind(
    profile_id: &str,
    basalt: &super::store::ProfileStore,
    strata: &StrataProfileStore,
) -> Option<&'static str> {
    if basalt.get(profile_id).is_ok() {
        Some("basalt")
    } else if strata.get(profile_id).is_ok() {
        Some("strata")
    } else if super::llama::owns(profile_id) {
        // Su identificador ya lo dice ([`super::llama::ID_PREFIX`]).
        Some(super::llama::ENGINE_ID)
    } else {
        None
    }
}

/// Núcleo consultable sin app Tauri (así es testeable directamente):
/// combina el estado del supervisor con la evidencia de ciclo de vida y el
/// fallo llano de la ejecución de Strata en curso (o la última en error).
pub fn strata_service_status_dto(
    supervisor: &Supervisor,
    basalt_profiles: &super::store::ProfileStore,
    strata_profiles: &StrataProfileStore,
    observation: &StrataStartObservation,
) -> StrataServiceStatusDto {
    let status = supervisor.status();
    let engine = status
        .run_label
        .as_deref()
        .and_then(|profile_id| resolve_engine_kind(profile_id, basalt_profiles, strata_profiles));

    // Evidencia de ciclo de vida de la generación en curso (o la última
    // terminada): copia acotada del buffer, análisis fuera del lock (mismo
    // criterio que el diagnóstico del supervisor).
    let scan = {
        let buffer = supervisor.log_buffer();
        let snapshot = {
            let buffer = buffer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            buffer.snapshot_generation(status.generation, usize::MAX)
        };
        scan_lifecycle_records(&snapshot.records)
    };

    // Fallo: solo si la ejecución es de Strata y terminó en error (una
    // parada pedida —aunque el código de salida sea de terminación forzada—
    // no es un fallo: el contrato de `run_label` ya limpió la ejecución).
    let failure = if engine == Some("strata") && status.state == SupervisorState::Error {
        let failed = scan.last_failed();
        let exit_code = failed
            .and_then(|event| match event {
                StrataLifecycleEvent::Failed { exit_code, .. } => {
                    exit_code.and_then(|code| u32::try_from(code).ok())
                }
                _ => None,
            })
            .or(status.exit_code);
        let phase = failed.and_then(|event| match event {
            StrataLifecycleEvent::Failed { phase, .. } => phase.clone(),
            _ => None,
        });
        let diagnostics =
            supervisor.diagnose_generation(status.generation, &DiagnosticsLimits::default());
        let phrase = serve_failure_phrase(
            exit_code,
            failed,
            &diagnostics.findings,
            status.last_error.as_ref(),
        );
        Some(StrataFailureDto {
            phase,
            exit_code,
            phrase,
        })
    } else {
        None
    };

    // La evidencia de ciclo de vida se publica si hay algo que describir:
    // eventos conservados para la generación (aunque la ejecución ya no
    // sea de Strata) o una ejecución de Strata en curso.
    let lifecycle = if !scan.events.is_empty() || engine == Some("strata") {
        Some(StrataLifecycleDto {
            events: scan.events,
            garbage_lines: scan.garbage_lines,
            truncated_lines: scan.truncated_lines,
        })
    } else {
        None
    };

    // T1.8: «cargando el modelo» solo con evidencia de ESTA ejecución.
    let starting_detail = (status.state == SupervisorState::Starting
        && engine == Some("strata")
        && status
            .pid
            .is_some_and(|pid| observation.loading_model_for(pid)))
    .then_some("loadingModel");

    StrataServiceStatusDto {
        state: status.state.code(),
        generation: status.generation,
        engine,
        profile_id: status.run_label.clone(),
        pid: status.pid,
        exit_code: status.exit_code,
        uptime_ms: status.uptime_ms,
        last_error: status.last_error.clone(),
        lifecycle,
        failure,
        starting_detail,
    }
}

// ---------------------------------------------------------------------------
// Comandos IPC (la interfaz solo envía identificadores)
// ---------------------------------------------------------------------------

/// Comando IPC: iniciar el servicio gestionado de Strata descrito por un
/// perfil guardado (T1.7B-2, decisión 73). Viaja **solo** el `profileId`:
/// el intérprete incluido, la run config, el puerto, el entorno y la sonda
/// se resuelven íntegros en Rust desde el almacén de Strata, revalidados
/// contra el sistema real (ver [`build_strata_launch_plan`]). `accepted` es
/// el aviso que ya aceptó quien lo arranca (ver [`check_strain`]).
///
/// El proceso gestionado ES el servidor (`strata serve` en primer plano):
/// Job Object, entorno saneado, captura de registros y generación del
/// supervisor existente. UNA sola ejecución gestionada a la vez (la plaza
/// única del supervisor): con una ejecución de Basalt o de Strata en curso
/// se rechaza con `alreadyActive`.
///
/// Devuelve la instantánea del estado tras aceptar el arranque (estado
/// `starting`): el frontend debe seguir consultando `supervisor_status` /
/// `strata_service_status` para saber cuándo hay `ready`; esta respuesta
/// **nunca** afirma disponibilidad. «Detener» es `supervisor_stop`
/// existente (idempotente; parada forzada declarada).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn strata_service_start(
    app: tauri::AppHandle,
    profile_id: String,
    accepted: Option<String>,
    supervisor: State<'_, Arc<Supervisor>>,
    store: State<'_, StrataProfileStore>,
    observation: State<'_, Arc<StrataStartObservation>>,
) -> Result<SupervisorStatusDto, SupervisorCommandError> {
    // Preflight en el hilo del comando async (I/O ligera de lectura); el
    // lanzamiento real, bloqueante, va aparte (mismo patrón que
    // `supervisor_start`).
    let plan = build_strata_launch_plan(store.inner(), &profile_id, true)?;
    let supervisor = Arc::clone(supervisor.inner());
    // Con una ejecución en curso la memoria está ocupada por ella: manda su
    // rechazo (`alreadyActive`), no este.
    if matches!(
        supervisor.status().state,
        SupervisorState::Stopped | SupervisorState::Error
    ) {
        // Lectura FRESCA: la memoria libre de hace un rato no sirve. Si no se
        // puede leer, no se afirma nada y el arranque sigue.
        let facts = super::free_memory::before_start(&app, &supervisor).await;
        if let Some(facts) = &facts {
            check_card(plan.engine.as_deref(), facts)?;
            check_expert_ram(plan.expert_ram_gb, facts)?;
            if !plan.streams_from_disk {
                check_free_memory(&plan.family, &plan.model, facts)?;
            }
        }
        let free_ram = facts.and_then(|facts| facts.ram_available_bytes);
        check_strain(plan.strain, free_ram, accepted.as_deref())?;
    }
    let log_buffer = supervisor.log_buffer();
    let observation = Arc::clone(observation.inner());
    let status = run_blocking(UiText::new("supervisor.work.startStrata"), move || {
        // La sonda vive ligada al puerto del plan y al buffer de registros
        // del supervisor (la captura de ESTA generación publica ahí los
        // eventos jsonl de `serve`).
        // T1.8: la observación compartida empieza limpia en cada arranque
        // (la de una ejecución anterior nunca describe a esta).
        observation.clear();
        let probe = strata_probe_observed(plan.port, Arc::clone(&log_buffer), observation);
        supervisor.start_captured_labeled(
            &plan.options,
            probe,
            CaptureConfig::default(),
            Some(ManagedLaunch {
                profile_id: plan.profile_id.clone(),
                // Puerto efectivo resuelto en el preflight (mismo criterio
                // que el arranque de Basalt, 2.1E.3A).
                port: plan.port,
            }),
        )?;
        Ok(supervisor.status())
    })
    .await?;
    Ok(SupervisorStatusDto::from_status(&status))
}

/// Comando IPC: estado del servicio gestionado (T1.7B-2). Solo lectura: no
/// lanza, no termina, no modifica nada. Describe la ejecución EN CURSO
/// (motor, perfil, ciclo de vida jsonl conservado) y, si terminó en error,
/// la frase llana del fallo; el detalle completo del diagnóstico viaja por
/// `managed_run_diagnostics` existente (motor-agnóstico).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn strata_service_status(
    supervisor: State<'_, Arc<Supervisor>>,
    basalt_profiles: State<'_, super::store::ProfileStore>,
    strata_profiles: State<'_, StrataProfileStore>,
    observation: State<'_, Arc<StrataStartObservation>>,
) -> StrataServiceStatusDto {
    strata_service_status_dto(
        supervisor.inner(),
        basalt_profiles.inner(),
        strata_profiles.inner(),
        observation.inner(),
    )
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("strataServe.reason.noRuntime", &[]),
    UiCode::new("strataServe.reason.noRunConfig", &[]),
    UiCode::new(
        "strataServe.error.cannotStart",
        &[("id", ParamKind::Text), ("reasons", ParamKind::UiTextList)],
    ),
    UiCode::new(
        "strataServe.error.insufficientMemory",
        &[
            ("neededGb", ParamKind::Number),
            ("freeGb", ParamKind::Number),
        ],
    ),
    UiCode::new(
        "strataServe.slow.tightRam",
        &[
            ("neededGb", ParamKind::Number),
            ("freeGb", ParamKind::Number),
        ],
    ),
    UiCode::new(
        "strataServe.error.ramShort",
        &[
            ("neededGb", ParamKind::Number),
            ("freeGb", ParamKind::Number),
        ],
    ),
    UiCode::new(
        "strataServe.error.expertRam",
        &[
            ("wantedGb", ParamKind::Number),
            ("freeGb", ParamKind::Number),
        ],
    ),
    UiCode::new("strataServe.error.tunedConfig", &[]),
    UiCode::new("strataServe.error.wrongCard", &[]),
    UiCode::new("strataServe.issue.runtimeMissing", &[]),
    UiCode::new("strataServe.issue.runConfigMissing", &[]),
    UiCode::new(
        "strataServe.exit.declared",
        &[("phrase", ParamKind::UiText), ("message", ParamKind::Text)],
    ),
    UiCode::new("strataServe.exit.refused", &[]),
    UiCode::new("strataServe.exit.startFailed", &[]),
    UiCode::new("strataServe.exit.drainTimeout", &[]),
    UiCode::new("strataServe.exit.interrupted", &[]),
    UiCode::new("strataServe.exit.endedAlone", &[]),
    UiCode::new(
        "strataServe.failure.finding",
        &[
            ("title", ParamKind::UiText),
            ("observation", ParamKind::UiText),
        ],
    ),
    UiCode::new("strataServe.failure.exitCode", &[("code", ParamKind::Int)]),
    UiCode::new("strataServe.failure.noExitCode", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::config::{EngineProfile, ExpertCache, GpuMode, GpuSelection, KvCache};
    use crate::engines::http::test_server::spawn as spawn_test_server;
    use crate::engines::strata_service::StrataProfile;
    use crate::engines::types::ServerIdentity;
    use crate::processes::logs::{LogSeverity, LogSource};
    use crate::processes::native_tests as wtests;
    use crate::processes::supervisor::{SupervisorConfig, SupervisorState};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::time::Duration;

    /// Config rápida para pruebas de rechazo/caducidad (mismo patrón que las
    /// pruebas de IPC de Basalt).
    fn test_config() -> SupervisorConfig {
        SupervisorConfig {
            ready_timeout: Duration::from_millis(1_500),
            poll_interval: Duration::from_millis(40),
            monitor_interval: Duration::from_millis(80),
            stop_timeout: Duration::from_millis(500),
        }
    }

    /// Config para integraciones con la sonda real sobre auxiliares: el
    /// arranque del árbol debe caber holgadamente en el plazo.
    fn boot_config() -> SupervisorConfig {
        SupervisorConfig {
            ready_timeout: Duration::from_secs(20),
            poll_interval: Duration::from_millis(100),
            monitor_interval: Duration::from_millis(80),
            stop_timeout: Duration::from_millis(500),
        }
    }

    /// Puerto TCP libre efímero (bind + liberación; nunca 8081).
    fn free_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind efímero");
        let port = listener.local_addr().expect("dirección").port();
        drop(listener);
        assert_ne!(port, 8081, "el azar dio el puerto de Basalt; reintentar");
        port
    }

    /// Espera acotada a un estado concreto; devuelve el estado alcanzado.
    fn wait_state(sup: &Supervisor, target: SupervisorState, limit: Duration) -> SupervisorState {
        let start = std::time::Instant::now();
        loop {
            let state = sup.status().state;
            if state == target || start.elapsed() >= limit {
                return state;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Árbol de instalación de Strata FICTICIO con runtime incluido y run
    /// config (stubs de prueba: nunca se ejecuta nada).
    struct FakeInstall {
        root: PathBuf,
        run_config: PathBuf,
    }

    fn fake_install(dir: &wtests::TestDir, tag: &str) -> FakeInstall {
        let root = dir.path().join(format!("strata-{tag}"));
        let python = root.join("python").join("python.exe");
        let script = root.join("strata.py");
        std::fs::create_dir_all(root.join("python")).expect("crear carpeta python");
        std::fs::write(&python, b"stub ficticio, nunca ejecutado").expect("stub python");
        std::fs::write(&script, b"# stub ficticio, nunca ejecutado").expect("stub script");
        let run_config = dir.path().join(format!("strata-{tag}.json"));
        std::fs::write(&run_config, b"{}").expect("stub run config");
        FakeInstall { root, run_config }
    }

    /// Perfil de Strata válido sobre la instalación ficticia.
    fn strata_profile(id: &str, install: &FakeInstall, port: u16) -> StrataProfile {
        StrataProfile {
            id: id.to_string(),
            name: format!("Perfil {id}"),
            install_root: install.root.to_string_lossy().into_owned(),
            run_config: install.run_config.to_string_lossy().into_owned(),
            family: "qwen".to_string(),
            model: "IQ3_S".to_string(),
            context_tokens: 32_768,
            port,
            tuning: Default::default(),
        }
    }

    fn strata_store(dir: &wtests::TestDir) -> StrataProfileStore {
        StrataProfileStore::new(dir.path().join("strata-profiles"))
    }

    // ── 0a. Ajustes finos del perfil ────────────────────────────────────

    /// Strata 0.2.47 la dejó así en una Radeon, y el modelo iba a 1,2 tokens por segundo (2026-12-31).
    #[test]
    fn sin_ajustes_en_una_amd_se_arranca_usando_la_ram_y_la_de_strata_no_se_toca() {
        let dir = wtests::TestDir::new("strata-ram");
        let install = fake_install(&dir, "ram");
        let store = strata_store(&dir);
        let profile = strata_profile("strata-ram", &install, free_port());
        store.create(&profile).expect("crear");
        let config = |backend: &str| {
            format!(
                r#"{{"arch":"inkling2_loop","backend":"{backend}","args":["--native","C:\\m.strata","--ram-experts-gb","5.81","--ssd-experts"]}}"#
            )
        };
        let launched = |backend: &str| {
            std::fs::write(&install.run_config, config(backend)).expect("run config");
            let plan = build_strata_launch_plan(&store, &profile.id, true).expect("plan");
            let at = plan.options.args.iter().position(|arg| arg == "--config");
            let path = plan.options.args[at.expect("--config") + 1].clone();
            // La de Strata, igual que estaba.
            let theirs = std::fs::read_to_string(&install.run_config).expect("leer");
            assert_eq!(theirs, config(backend));
            (path, plan.strain)
        };

        let (path, strain) = launched("hip");
        let ours = store.launch_dir(&profile.id).join("strata-ram.json");
        assert_eq!(path, ours.to_string_lossy());
        let ours = std::fs::read_to_string(&ours).expect("leer");
        assert!(
            !ours.contains("--ssd-experts") && ours.contains("5.81"),
            "{ours}"
        );
        assert_eq!(strain, Some(Strain::SomeOnDisk));

        // Con otra tarjeta, la suya tal cual; y también se sabe que leerá del disco.
        let (path, strain) = launched("cuda");
        assert_eq!(path, install.run_config.to_string_lossy());
        assert_eq!(strain, Some(Strain::SomeOnDisk));
    }

    #[test]
    fn antes_de_arrancar_se_dice_si_va_a_ir_muy_despacio() {
        let gb = |gb: f64| Some((gb * GB) as u64);
        let asked = |strain, free, accepted| {
            check_strain(strain, free, accepted)
                .err()
                .map(|error| (error.code == SLOW_START, error.message.code))
        };
        assert_eq!(asked(None, gb(1.0), None), None);
        for (strain, code) in [
            (Strain::SomeOnDisk, "strataServe.slow.someOnDisk"),
            (Strain::AllOnDisk, "strataServe.slow.allOnDisk"),
        ] {
            // Aunque no se sepa cuánta memoria hay.
            assert_eq!(asked(Some(strain), None, None), Some((true, code)));
            assert_eq!(asked(Some(strain), None, Some(code)), None);
            // Haber aceptado otra cosa no vale para esta.
            let other = Some("strataServe.slow.tightRam");
            assert_eq!(asked(Some(strain), None, other), Some((true, code)));
        }
    }

    #[test]
    fn si_la_ram_queda_justa_se_dice_y_si_no_llega_no_se_arranca() {
        let gb = |gb: f64| Some((gb * GB) as u64);
        let needs = Some(Strain::InRam((7.0 * GB) as u64));
        // Los 7 de los expertos y lo que ocupa lo demás.
        let error = check_strain(needs, gb(10.4), None).expect_err("justa");
        assert_eq!(
            (error.code.as_str(), error.message.code),
            (SLOW_START, "strataServe.slow.tightRam")
        );
        let number = |error: &SupervisorCommandError, key: &str| match &error.message.params[key] {
            crate::ui_text::UiParam::Number(gb) => *gb,
            other => panic!("{other:?}"),
        };
        assert!((number(&error, "neededGb") - 10.5).abs() < 1e-6);
        assert!((number(&error, "freeGb") - 10.4).abs() < 1e-6);
        assert!(check_strain(needs, gb(7.1), Some("strataServe.slow.tightRam")).is_ok());
        // Con sitio de sobra, o sin saber cuánta hay, nada.
        assert!(check_strain(needs, gb(10.51), None).is_ok());
        assert!(check_strain(needs, None, None).is_ok());
        // Si no llega, no vale haberlo aceptado antes: bloquearía el equipo.
        let error =
            check_strain(needs, gb(6.9), Some("strataServe.slow.tightRam")).expect_err("no llega");
        assert_eq!(
            (error.code.as_str(), error.message.code),
            ("insufficientMemory", "strataServe.error.ramShort")
        );
        assert!((number(&error, "neededGb") - 7.0).abs() < 1e-6);
        assert!((number(&error, "freeGb") - 6.9).abs() < 1e-6);
    }

    #[test]
    fn con_ajustes_se_arranca_con_una_configuracion_propia() {
        let dir = wtests::TestDir::new("strata-ajustes");
        let install = fake_install(&dir, "ajustes");
        let original = r#"{"arch":"inkling2_loop","args":["--max-context","32768"]}"#;
        std::fs::write(&install.run_config, original).expect("run config");
        let store = strata_store(&dir);
        let mut profile = strata_profile("strata-ajustes", &install, free_port());
        profile
            .tuning
            .insert("expertStore".to_string(), "ramSsd".into());
        profile.tuning.insert("expertRamGb".to_string(), 6.into());
        store.create(&profile).expect("crear");

        let plan = build_strata_launch_plan(&store, &profile.id, true).expect("plan");
        let ours = store.launch_dir(&profile.id).join("strata-ajustes.json");
        assert!(
            plan.options
                .args
                .contains(&ours.to_string_lossy().into_owned())
        );
        assert!(
            !plan
                .options
                .args
                .contains(&install.run_config.to_string_lossy().into_owned())
        );
        assert!(plan.streams_from_disk);
        assert_eq!(plan.expert_ram_gb, Some(6.0));
        // La de Strata no se toca.
        assert_eq!(
            std::fs::read_to_string(&install.run_config).expect("leer"),
            original
        );

        // Strata reescribe la suya para otro modelo: el ajuste ya no vale.
        std::fs::write(&install.run_config, r#"{"arch":"qwen35moe","args":[]}"#).expect("cambiar");
        let error = build_strata_launch_plan(&store, &profile.id, true).expect_err("rechazo");
        assert_eq!(error.code, "invalidProfile");
        assert_eq!(error.issues[0].field, "tuning.expertRamGb");

        // Al borrar el perfil se va también lo que ForJalAI escribió.
        store.delete(&profile.id).expect("borrar");
        assert!(!ours.exists());
        assert!(install.run_config.exists());
    }

    #[test]
    fn no_se_pide_mas_memoria_para_expertos_de_la_que_hay_libre() {
        assert!(check_expert_ram(Some(6.0), &free_memory(Some(8.0), &[])).is_ok());
        let error = check_expert_ram(Some(9.0), &free_memory(Some(8.0), &[])).expect_err("no cabe");
        assert_eq!(error.code, "insufficientMemory");
        // Sin cifra pedida o sin lectura no hay nada que comparar.
        assert!(check_expert_ram(None, &free_memory(Some(1.0), &[])).is_ok());
        assert!(check_expert_ram(Some(9.0), &free_memory(None, &[])).is_ok());
    }

    // ── 0. Memoria libre antes de arrancar ──────────────────────────────

    /// T11: de la run config sale qué motor hace falta, que es el que tiene que ser
    /// para la tarjeta. Si da una ruta en vez de un nombre, no se comprueba.
    #[test]
    fn la_run_config_dice_que_motor_pide() {
        let engine = |config: Value| engine_of(&config);
        assert_eq!(
            engine(serde_json::json!({"exe": "component:strata-inkling", "args": []})).as_deref(),
            Some("strata-inkling")
        );
        for other in [
            serde_json::json!({"exe": "C:\\Strata\\strata.exe"}),
            serde_json::json!({"exe": 7}),
            serde_json::json!({}),
        ] {
            assert_eq!(engine(other), None);
        }
        // Sin saber cuál es, no se impide arrancar.
        assert!(check_card(None, &free_memory(Some(16.0), &[])).is_ok());
    }

    /// Hechos FICTICIOS: RAM y tarjetas libres, en GB decimales.
    fn free_memory(ram_gb: Option<f64>, cards_gb: &[Option<f64>]) -> SystemFacts {
        let bytes = |gb: f64| (gb * GB) as u64;
        SystemFacts {
            ram_total_bytes: Some(bytes(17.0)),
            ram_available_bytes: ram_gb.map(bytes),
            gpus: cards_gb
                .iter()
                .enumerate()
                .map(|(index, free)| crate::engines::system_facts::GpuFacts {
                    index: index as u32,
                    vendor: GpuVendor::Nvidia,
                    name: None,
                    memory_kind: GpuMemoryKind::Vram,
                    memory_total_bytes: Some(bytes(12.9)),
                    memory_free_bytes: free.map(bytes),
                    compute_capability: None,
                    architecture: None,
                    driver_version: None,
                    cuda_driver_api: None,
                    pci_bus: None,
                    unknown_reason: None,
                })
                .collect(),
            nvidia_detection_conclusive: true,
            ..crate::engines::system_facts::current()
        }
    }

    /// El caso real (2026-12-18): Gyro-S pide 27,6 GB y quedaban 11,3 GB de
    /// RAM y 11,8 GB de tarjeta. La app lo arrancaba y el equipo se bloqueaba.
    #[test]
    fn no_se_arranca_un_modelo_que_no_cabe_en_la_memoria_libre() {
        let check = |ram, cards: &[Option<f64>]| {
            check_free_memory("gyro", "Gyro-S", &free_memory(ram, cards))
        };
        let error = check(Some(11.3), &[Some(11.8)]).expect_err("no cabe");
        assert_eq!(error.code, "insufficientMemory");
        assert_eq!(error.message.code, "strataServe.error.insufficientMemory");
        let number = |key: &str| match &error.message.params[key] {
            crate::ui_text::UiParam::Number(gb) => *gb,
            other => panic!("{other:?}"),
        };
        assert!((number("neededGb") - 27.6).abs() < 1e-6);
        assert!((number("freeGb") - 23.1).abs() < 1e-6);
        // El límite, y las tarjetas suman.
        assert!(check(Some(15.9), &[Some(11.8)]).is_ok());
        assert!(check(Some(15.7), &[Some(11.8)]).is_err());
        assert!(check(Some(11.3), &[Some(8.2), Some(8.2)]).is_ok());
        // Sin tarjeta, solo cuenta la RAM.
        assert!(check(Some(20.0), &[]).is_err());
        // La regla «expertos» también sabe cuánto se carga.
        let qwen = free_memory(Some(11.3), &[Some(11.8)]);
        assert!(check_free_memory("qwen", "Q2_0", &qwen).is_err());
    }

    /// Solo se rechaza lo que SE SABE: una lectura que falta, un modelo fuera
    /// del catálogo o una cifra que no dice cuánto se carga no bloquean.
    #[test]
    fn sin_saber_cuanta_memoria_hay_o_hace_falta_el_arranque_sigue() {
        let short = free_memory(Some(1.0), &[Some(1.0)]);
        // Inkling documenta la tarjeta y se ayuda de la RAM: funciona con menos.
        assert!(check_free_memory("inkling-2-mini", "SQ-10", &short).is_ok());
        assert!(check_free_memory("propio", "mi-modelo", &short).is_ok());
        let gyro = |facts: &SystemFacts| check_free_memory("gyro", "Gyro-S", facts);
        assert!(gyro(&short).is_err());
        assert!(gyro(&free_memory(None, &[Some(1.0)])).is_ok());
        assert!(gyro(&free_memory(Some(1.0), &[None])).is_ok());
        let mut unknown_cards = free_memory(Some(1.0), &[]);
        unknown_cards.nvidia_detection_conclusive = false;
        assert!(gyro(&unknown_cards).is_ok());
    }

    // ── 1. El vector de arranque es el exacto documentado (oro de la fase) ──

    /// El oro del vector de arranque (espejo del oro de T1.7A): programa,
    /// argumentos, entorno, carpeta de trabajo y ventana. SOLO flags
    /// documentados en el código de `serve` (verificado de solo lectura el
    /// 2026-12-12): run config del perfil, host loopback, puerto, `--output
    /// jsonl` y `--shutdown-timeout 30`. Ningún proceso se lanza aquí.
    #[test]
    fn el_vector_de_arranque_de_serve_es_el_exacto() {
        let dir = wtests::TestDir::new("serve-vector");
        let install = fake_install(&dir, "vector");
        let store = strata_store(&dir);
        let port = free_port();
        store
            .create(&strata_profile("strata-vector", &install, port))
            .expect("crear perfil");

        let plan = build_strata_launch_plan(&store, "strata-vector", true).expect("plan válido");

        // Programa: el intérprete del runtime incluido.
        assert_eq!(
            plan.options.program,
            install.root.join("python").join("python.exe")
        );
        // Argumentos: el vector EXACTO documentado (script + serve + flags).
        assert_eq!(
            plan.options.args,
            vec![
                install
                    .root
                    .join("strata.py")
                    .to_string_lossy()
                    .into_owned(),
                "serve".to_string(),
                "--config".to_string(),
                install.run_config.to_string_lossy().into_owned(),
                "--host".to_string(),
                "127.0.0.1".to_string(),
                "--port".to_string(),
                port.to_string(),
                "--output".to_string(),
                "jsonl".to_string(),
                "--shutdown-timeout".to_string(),
                "30".to_string(),
            ]
        );
        // Carpentera de trabajo = raíz de la instalación; ventana oculta.
        assert_eq!(
            plan.options.working_dir.as_deref(),
            Some(install.root.as_path())
        );
        assert!(plan.options.hide_window, "nunca consolas de motor");
        // Entorno: el de lanzamiento de Strata COMPLETO (T1.7B corrección:
        // una sola fuente compartida —saneado + UTF-8 del lanzador + las
        // variables de sistema que NVML necesita—).
        let env = plan.options.env.as_ref().expect("entorno explícito");
        assert_eq!(env, &crate::engines::strata::launch_environment());
        assert!(env.contains(&("PYTHONUTF8".to_string(), "1".to_string())));
        assert!(env.contains(&("PYTHONNOUSERSITE".to_string(), "1".to_string())));
        // Sin filtraciones del usuario (lista permitida del entorno saneado).
        for forbidden in ["PYTHONHOME", "PYTHONPATH", "PYTHONSTARTUP"] {
            assert!(
                !env.iter().any(|(name, _)| name == forbidden),
                "no debe filtrarse la variable {forbidden}"
            );
        }
        // Las variables de sistema que NVML necesita viajan si existen
        // (evidencia de ejecución real 2026-12-12: sin ellas el setup de
        // Strata rechaza el equipo «no NVIDIA GPU found»).
        for name in ["PROGRAMFILES", "PROGRAMW6432"] {
            assert_eq!(
                env.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()),
                std::env::var(name).ok(),
                "{name} debe viajar tal cual el entorno heredado"
            );
        }
        assert_eq!(plan.port, port);
        assert_eq!(plan.profile_id, "strata-vector");
    }

    /// Pureza del constructor de argumentos: el vector es SIEMPRE el
    /// documentado (sin rutas ni dependencias del entorno).
    #[test]
    fn los_argumentos_de_serve_solo_llevan_flags_documentados() {
        let script = PathBuf::from("C:\\ficticio\\strata.py");
        let args = serve_args(&script, "C:\\ficticio\\strata-qwen.json", 8080);
        assert_eq!(args[0], "C:\\ficticio\\strata.py");
        assert_eq!(args[1], "serve");
        // Pares flag→valor de la mitad restante: el número de argumentos
        // tras `serve` es par y cada elemento par es un flag documentado.
        assert_eq!((args.len() - 2) % 2, 0, "pares flag→valor");
        for pair in args[2..].chunks(2) {
            assert!(pair[0].starts_with("--"), "todo flag documentado");
        }
        assert!(args.contains(&"--config".to_string()));
        assert!(args.contains(&"--host".to_string()));
        assert!(args.contains(&"127.0.0.1".to_string()));
        assert!(args.contains(&"--port".to_string()));
        assert!(args.contains(&"--output".to_string()));
        assert!(args.contains(&"jsonl".to_string()));
        assert!(args.contains(&"--shutdown-timeout".to_string()));
        // Ningún flag ajeno se emite (defectos de Strata bastan).
        for absent in [
            "--lazy",
            "--engine",
            "--api-key",
            "--vision",
            "--parallel",
            "--kv",
            "--mtp",
            "--drafting",
            "--tune",
            "--offline",
            "--ready-file",
            "--plan",
        ] {
            assert!(
                !args.iter().any(|arg| arg == absent),
                "no se emite {absent}"
            );
        }
    }

    // ── 2. Preflight del arranque (espejo de `build_launch_plan`) ─────────

    /// Perfil inexistente: `profileNotFound` antes de tocar nada.
    #[test]
    fn el_preflight_declara_el_perfil_inexistente() {
        let dir = wtests::TestDir::new("serve-inexistente");
        let store = strata_store(&dir);
        let error = build_strata_launch_plan(&store, "no-existe", true).expect_err("rechazo");
        assert_eq!(error.code, "profileNotFound");
    }

    /// Puerto ocupado por un tercero: rechazo `portOccupied` SIN crear nada
    /// (misma política que el preflight de Basalt).
    #[test]
    fn el_preflight_rechaza_el_puerto_ocupado() {
        let dir = wtests::TestDir::new("serve-ocupado");
        let install = fake_install(&dir, "ocupado");
        let store = strata_store(&dir);
        let port = free_port();
        store
            .create(&strata_profile("strata-ocupado", &install, port))
            .expect("crear perfil");
        // Tercero en el puerto durante toda la comprobación.
        let third = TcpListener::bind(("127.0.0.1", port)).expect("bind del tercero");
        let error =
            build_strata_launch_plan(&store, "strata-ocupado", true).expect_err("puerto ocupado");
        assert_eq!(error.code, "portOccupied");
        assert!(error.message.carries(&port.to_string()));
        drop(third);
    }

    /// Runtime incluido ausente («motor ausente»): rechazo `pathsInvalid`
    /// con frase llana antes de crear nada.
    #[test]
    fn el_preflight_declara_el_motor_ausente() {
        let dir = wtests::TestDir::new("serve-sin-runtime");
        let install = fake_install(&dir, "sin-runtime");
        // Se retira el runtime incluido de la instalación ficticia.
        std::fs::remove_file(install.root.join("python").join("python.exe")).expect("quitar");
        let store = strata_store(&dir);
        let port = free_port();
        store
            .create(&strata_profile("strata-sin-runtime", &install, port))
            .expect("crear perfil");
        let error =
            build_strata_launch_plan(&store, "strata-sin-runtime", true).expect_err("sin runtime");
        assert_eq!(error.code, "pathsInvalid");
        assert!(error.message.has("strataServe.reason.noRuntime"));
    }

    /// Run config ausente: rechazo `pathsInvalid` (la descarga la escribió
    /// antes; si desapareció, el arranque no procede).
    #[test]
    fn el_preflight_declara_la_run_config_ausente() {
        let dir = wtests::TestDir::new("serve-sin-config");
        let install = fake_install(&dir, "sin-config");
        std::fs::remove_file(&install.run_config).expect("quitar run config");
        let store = strata_store(&dir);
        let port = free_port();
        store
            .create(&strata_profile("strata-sin-config", &install, port))
            .expect("crear perfil");
        let error = build_strata_launch_plan(&store, "strata-sin-config", true)
            .expect_err("sin run config");
        assert_eq!(error.code, "pathsInvalid");
        assert!(error.message.has("strataServe.reason.noRunConfig"));
    }

    /// Perfil editado a mano con la run config/valores inválidos (el
    /// archivo sigue teniendo esquema válido): la validación lógica del
    /// preflight lo rechaza (`invalidProfile`) sin lanzar nada.
    #[test]
    fn el_preflight_rechaza_un_perfil_editado_a_mano() {
        let dir = wtests::TestDir::new("serve-editado");
        let install = fake_install(&dir, "editado");
        let store = strata_store(&dir);
        let port = free_port();
        store
            .create(&strata_profile("strata-editado", &install, port))
            .expect("crear perfil");
        // Edición manual del archivo: puerto 0 (fuera de política). El
        // almacén lee el registro (esquema válido) pero la validación
        // lógica del preflight lo detecta.
        let path = dir
            .path()
            .join("strata-profiles")
            .join("strata-editado.json");
        let texto = std::fs::read_to_string(&path).expect("leer el archivo");
        let mut valor: serde_json::Value = serde_json::from_str(&texto).expect("JSON válido");
        valor["profile"]["port"] = serde_json::json!(0);
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&valor).expect("reescribir"),
        )
        .expect("escribir");
        let error =
            build_strata_launch_plan(&store, "strata-editado", true).expect_err("perfil inválido");
        assert_eq!(error.code, "invalidProfile");
        assert!(!error.issues.is_empty(), "los hallazgos viajan");
    }

    /// Con `check_port_free = false` (reinicio sobre ejecución propia) el
    /// preflight NO comprueba el puerto: la ejecución en curso es dueña
    /// legítima mientras no se haya parado.
    #[test]
    fn el_preflight_sin_comprobacion_de_puerto_no_choca_con_el_mismo_puerto() {
        let dir = wtests::TestDir::new("serve-sin-comprobacion");
        let install = fake_install(&dir, "sin-comprobacion");
        let store = strata_store(&dir);
        let port = free_port();
        store
            .create(&strata_profile("strata-sin-comprobacion", &install, port))
            .expect("crear perfil");
        let third = TcpListener::bind(("127.0.0.1", port)).expect("bind del tercero");
        let plan = build_strata_launch_plan(&store, "strata-sin-comprobacion", false)
            .expect("sin comprobación de puerto el plan se construye");
        assert_eq!(plan.port, port);
        drop(third);
    }

    // ── 3. Parser del ciclo de vida jsonl de `serve` ──────────────────────

    /// Los seis eventos documentados del `serve --output jsonl` (copias
    /// fieles de las que emite el código instalado verificado el
    /// 2026-12-12: `starting`/`ready`/`stopping`/`draining`/`stopped`/
    /// `failed`).
    #[test]
    fn el_parser_reconoce_los_seis_eventos_del_ciclo_de_vida() {
        let starting = r#"{"schema_version":1,"event":"starting","at":1765000000.0,"profile":null,"model_id":"Qwen3.8-Flash-Next","pid":4242}"#;
        let ready = r#"{"schema_version":1,"event":"ready","at":1765000001.0,"instance_id":"inst-abc","pid":4242,"api_url":"http://127.0.0.1:8080","bound_host":"127.0.0.1","bound_port":8080,"model_id":"Qwen3.8-Flash-Next","model_state":"ready","api_state":"ready"}"#;
        let stopping = r#"{"schema_version":1,"event":"stopping","at":1765000002.0,"instance_id":"inst-abc","reason":"normal"}"#;
        let draining = r#"{"schema_version":1,"event":"draining","at":1765000003.0,"instance_id":"inst-abc","pending_requests":2,"deadline_s":28.5}"#;
        let stopped = r#"{"schema_version":1,"event":"stopped","at":1765000004.0,"instance_id":"inst-abc","reason":"normal","drained":true,"cancelled_requests":0,"exit_code":0}"#;
        let failed = r#"{"schema_version":1,"event":"failed","at":1765000005.0,"phase":"startup","exit_code":6}"#;
        let failed_con_mensaje = r#"{"schema_version":1,"event":"failed","at":1765000006.0,"exit_code":2,"error":{"message":"--port must be in 0..65535"}}"#;

        match parse_lifecycle_line(starting) {
            LifecycleLine::Event(StrataLifecycleEvent::Starting {
                profile,
                model_id,
                pid,
            }) => {
                assert!(profile.is_none());
                assert_eq!(model_id.as_deref(), Some("Qwen3.8-Flash-Next"));
                assert_eq!(pid, Some(4242));
            }
            other => panic!("evento inesperado: {other:?}"),
        }
        match parse_lifecycle_line(ready) {
            LifecycleLine::Event(StrataLifecycleEvent::Ready {
                instance_id,
                pid,
                api_url,
                bound_host,
                bound_port,
                model_id,
                model_state,
                api_state,
            }) => {
                assert_eq!(instance_id.as_deref(), Some("inst-abc"));
                assert_eq!(pid, Some(4242));
                assert_eq!(api_url.as_deref(), Some("http://127.0.0.1:8080"));
                assert_eq!(bound_host.as_deref(), Some("127.0.0.1"));
                assert_eq!(bound_port, Some(8080));
                assert_eq!(model_id.as_deref(), Some("Qwen3.8-Flash-Next"));
                assert_eq!(model_state.as_deref(), Some("ready"));
                assert_eq!(api_state.as_deref(), Some("ready"));
            }
            other => panic!("evento inesperado: {other:?}"),
        }
        match parse_lifecycle_line(stopping) {
            LifecycleLine::Event(StrataLifecycleEvent::Stopping {
                instance_id,
                reason,
            }) => {
                assert_eq!(instance_id.as_deref(), Some("inst-abc"));
                assert_eq!(reason.as_deref(), Some("normal"));
            }
            other => panic!("evento inesperado: {other:?}"),
        }
        match parse_lifecycle_line(draining) {
            LifecycleLine::Event(StrataLifecycleEvent::Draining {
                instance_id,
                pending_requests,
                deadline_s,
            }) => {
                assert_eq!(instance_id.as_deref(), Some("inst-abc"));
                assert_eq!(pending_requests, Some(2));
                assert_eq!(deadline_s, Some(28.5));
            }
            other => panic!("evento inesperado: {other:?}"),
        }
        match parse_lifecycle_line(stopped) {
            LifecycleLine::Event(StrataLifecycleEvent::Stopped {
                instance_id,
                reason,
                drained,
                cancelled_requests,
                exit_code,
            }) => {
                assert_eq!(instance_id.as_deref(), Some("inst-abc"));
                assert_eq!(reason.as_deref(), Some("normal"));
                assert_eq!(drained, Some(true));
                assert_eq!(cancelled_requests, Some(0));
                assert_eq!(exit_code, Some(0));
            }
            other => panic!("evento inesperado: {other:?}"),
        }
        match parse_lifecycle_line(failed) {
            LifecycleLine::Event(StrataLifecycleEvent::Failed {
                phase,
                exit_code,
                message,
            }) => {
                assert_eq!(phase.as_deref(), Some("startup"));
                assert_eq!(exit_code, Some(6));
                assert!(message.is_none());
            }
            other => panic!("evento inesperado: {other:?}"),
        }
        match parse_lifecycle_line(failed_con_mensaje) {
            LifecycleLine::Event(StrataLifecycleEvent::Failed {
                phase,
                exit_code,
                message,
            }) => {
                assert!(phase.is_none());
                assert_eq!(exit_code, Some(2));
                assert_eq!(message.as_deref(), Some("--port must be in 0..65535"));
            }
            other => panic!("evento inesperado: {other:?}"),
        }
    }

    /// Basura tolerada: texto humano del proceso, JSON ajeno, esquema
    /// distinto y evento desconocido se cuentan como basura; nunca derruban
    /// la ejecución ni se inventan eventos. Campos ausentes o de otro tipo
    /// son `None` (tolerancia declarada del parser).
    #[test]
    fn el_parser_tolera_basura_y_esquemas_ajenos() {
        for garbage in [
            "",
            "   ",
            "loading the model (the first start takes a minute or two) ...",
            "strata: foreground service startup failed; inspect the profile",
            "no-es-json{",
            r#"{"schema_version":2,"event":"ready","pid":1}"#,
            r#"{"event":"ready","pid":1}"#,
            r#"["starting"]"#,
            r#"{"schema_version":1,"event":"otro-evento","pid":1}"#,
            r#"{"schema_version":1,"event":"ready","pid":"no-es-numero"}"#,
        ] {
            // El evento con `pid` de otro tipo no es reconocible como tal:
            // o bien es basura (evento desconocido tras el filtro) o el
            // campo queda `None`; en ningún caso un valor inventado.
            match parse_lifecycle_line(garbage) {
                LifecycleLine::Garbage => {}
                LifecycleLine::Event(StrataLifecycleEvent::Ready { pid, .. }) => {
                    assert!(pid.is_none(), "campo de otro tipo = None");
                }
                other => panic!("basura inesperada como evento: {other:?}"),
            }
        }
    }

    /// El escaneo sobre registros REALES del buffer: eventos en orden de
    /// llegada, basura por conteo y registros truncados DECLARADOS (una
    /// línea cortada a mitad no es un evento).
    #[test]
    fn el_escaneo_de_registros_cuenta_eventos_basura_y_truncados() {
        let mut buffer = LogBuffer::new();
        buffer.push(
            7,
            LogSource::Stdout,
            r#"{"schema_version":1,"event":"starting","profile":null,"model_id":"m","pid":9}"#,
        );
        buffer.push(7, LogSource::Stderr, "loading the model ...");
        buffer.push(
            7,
            LogSource::Stdout,
            r#"{"schema_version":1,"event":"ready","instance_id":"i","pid":9,"api_state":"ready"}"#,
        );
        // Registro truncado con contenido de evento: se declara, no se parsea.
        buffer.push_truncated(
            7,
            LogSource::Stdout,
            LogSeverity::Unknown,
            r#"{"schema_version":1,"event":"stopped","instance_id":"i","r"#,
            true,
        );
        // Registros de OTRA generación tampoco se mezclan en el escaneo de
        // esta generación (el consumidor copia por generación antes de
        // escanear; aquí se verifica el escaneo puro sobre la copia).
        buffer.push(
            8,
            LogSource::Stdout,
            r#"{"schema_version":1,"event":"ready","pid":10}"#,
        );
        let snapshot = buffer.snapshot_generation(7, usize::MAX);
        let scan = scan_lifecycle_records(&snapshot.records);
        assert_eq!(scan.events.len(), 2, "starting + ready de la generación 7");
        assert_eq!(scan.garbage_lines, 1, "el texto humano se cuenta");
        assert_eq!(scan.truncated_lines, 1, "el truncado se declara");
        assert!(matches!(
            scan.events[0],
            StrataLifecycleEvent::Starting { .. }
        ));
        assert!(matches!(scan.events[1], StrataLifecycleEvent::Ready { .. }));
        // Los accesores del último fallo/último listo.
        assert!(scan.last_ready().is_some());
        assert!(scan.last_failed().is_none());
        let failed_line =
            r#"{"schema_version":1,"event":"failed","phase":"running","exit_code":130}"#;
        let scan2 = scan_lifecycle_lines([(failed_line, false)].into_iter());
        assert!(matches!(
            scan2.last_failed(),
            Some(StrataLifecycleEvent::Failed {
                exit_code: Some(130),
                ..
            })
        ));
    }

    // ── 4. Frases llanas del fallo ────────────────────────────────────────

    /// Cada código documentado del `serve` tiene frase llana; los
    /// reconocibles son exactamente 0/2/6/8/130; el mensaje del evento
    /// `failed` se declara cuando existe.
    #[test]
    fn las_frases_llanas_cubren_los_codigos_documentados() {
        for code in [2, 6, 8, 130, 0] {
            assert!(
                is_known_serve_exit_code(code),
                "el código {code} es reconocible"
            );
            assert!(
                serve_exit_failure(code, None).is_some(),
                "el código {code} tiene frase"
            );
        }
        assert!(!is_known_serve_exit_code(42));
        assert!(
            serve_exit_failure(42, None).is_none(),
            "sin frase inventada"
        );
        // La declaración del servicio se añade cuando el evento la trae.
        let phrase = serve_exit_failure(2, Some("--port must be in 0..65535")).expect("frase");
        assert!(phrase.carries("--port must be in 0..65535"));
        assert!(phrase.has("strataServe.exit.declared"));
        // Mensaje vacío: no se añade basura.
        let phrase = serve_exit_failure(6, Some("   ")).expect("frase");
        assert!(!phrase.has("strataServe.exit.declared"));
        // Las frases son llanas (sin jerga prohibida del modo sencillo).
        for code in [2, 6, 8, 130] {
            let phrase = serve_exit_failure(code, None).expect("frase");
            // T3b 4b-4 (D6 A): que las frases no lleven jerga («Terminal»,
            // «jsonl», «serve», «run config JSON») lo comprueba
            // backend.test.ts sobre el diccionario.
            assert!(phrase.code.starts_with("strataServe.exit."), "{phrase}");
        }
    }

    /// Composición de la frase llana del fallo: el motor de diagnóstico
    /// existente sobre registros reales manda; si no, el código documentado;
    /// si no, el error del supervisor; si no, genérica con el código (nunca
    /// un diagnóstico inventado).
    #[test]
    fn la_frase_llana_del_fallo_prioriza_la_evidencia_real() {
        let finding = Diagnostic {
            code: crate::processes::DiagnosticCode::PortInUse,
            severity: DiagnosticSeverity::Error,
            title: UiText::new("diagnosis.title.portInUse"),
            observation: UiText::new("diagnosis.observation.portInUse"),
            possible_cause: "posible causa: otra instancia.".into(),
            recommendation: "detén el otro servicio.".into(),
            generation: 3,
            evidence: vec![1],
            evidence_total: 1,
            evidence_incomplete: false,
        };
        // 1) Hallazgo del motor de diagnóstico sobre registros reales.
        let phrase = serve_failure_phrase(Some(6), None, &[finding.clone()], None);
        assert_eq!(
            phrase,
            UiText::new("strataServe.failure.finding")
                .ui("title", UiText::new("diagnosis.title.portInUse"))
                .ui(
                    "observation",
                    UiText::new("diagnosis.observation.portInUse")
                )
        );
        // 2) Sin hallazgos: frase del código documentado.
        let phrase = serve_failure_phrase(Some(6), None, &[], None);
        assert!(phrase.has("strataServe.exit.startFailed"), "{phrase}");
        // 3) Sin código reconocible: error legible del supervisor.
        let phrase = serve_failure_phrase(Some(42), None, &[], Some(&"fallo de creación".into()));
        assert_eq!(phrase, "fallo de creación".into());
        // 4) Nada: genérica con el código.
        let phrase = serve_failure_phrase(Some(42), None, &[], None);
        assert!(phrase.carries("42"), "{phrase}");
        let phrase = serve_failure_phrase(None, None, &[], None);
        assert!(phrase.has("strataServe.failure.noExitCode"), "{phrase}");
        // El `failed` con fase aporta su mensaje a la frase del código.
        let failed = StrataLifecycleEvent::Failed {
            phase: Some("startup".to_string()),
            exit_code: Some(2),
            message: Some("the run config is invalid".to_string()),
        };
        let phrase = serve_failure_phrase(Some(2), Some(&failed), &[], None);
        assert!(phrase.carries("the run config is invalid"), "{phrase}");
    }

    // ── 5. Consulta de solo lectura del servicio de Strata ────────────────

    fn json_ok(body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    /// Respuesta con la forma OpenAI-compatible de Strata para `/v1/models`
    /// (verificada de solo lectura en `serve/server.py`) y `/health` de
    /// identidad.
    const STRATA_MODELS_BODY: &str = concat!(
        r#"{"object":"list","data":[{"id":"modelo-strata","object":"model","#,
        r#""created":1795899167,"owned_by":"strata","status":{"value":"loaded"},"#,
        r#""meta":{"n_ctx":32768},"#,
        r#""architecture":{"input_modalities":["text"],"output_modalities":["text"]}}]}"#
    );

    #[tokio::test]
    async fn la_consulta_verifica_la_identidad_strata_y_parsea_sus_modelos() {
        let port = spawn_test_server(|path| {
            if path == "/health" {
                json_ok(r#"{"status":"ok","service":"strata","loaded":true}"#)
            } else {
                json_ok(STRATA_MODELS_BODY)
            }
        });
        let result = check(port).await;
        assert_eq!(result.engine, "strata");
        assert_eq!(result.identity, ServerIdentity::Verified);
        assert_eq!(result.error_code, None);
        assert_eq!(result.models.len(), 1);
        assert_eq!(result.models[0].id, "modelo-strata");
        assert_eq!(result.models[0].owned_by.as_deref(), Some("strata"));
        assert_eq!(result.models[0].status.as_deref(), Some("loaded"));
        assert_eq!(result.models[0].context_tokens, Some(32768));
    }

    #[tokio::test]
    async fn la_consulta_rechaza_un_servicio_ajeno_al_puerto() {
        // Un servicio que NO se declara Strata: identidad fallida (sus
        // modelos se descartan aguas arriba).
        let port = spawn_test_server(|path| {
            if path == "/health" {
                json_ok(r#"{"status":"ok","service":"otro-motor"}"#)
            } else {
                json_ok(STRATA_MODELS_BODY)
            }
        });
        let result = check(port).await;
        assert_eq!(result.identity, ServerIdentity::Mismatch);
        // Un /health que no declara servicio tampoco es identidad
        // verificada (ajena por omisión: Mismatch, nunca Verified).
        let port = spawn_test_server(|path| {
            if path == "/health" {
                json_ok(r#"{"status":"ok"}"#)
            } else {
                json_ok(STRATA_MODELS_BODY)
            }
        });
        let result = check(port).await;
        assert_eq!(result.identity, ServerIdentity::Mismatch);
    }

    #[tokio::test]
    async fn la_consulta_propaga_los_errores_del_transport() {
        // Un 500 en /v1/models nunca se interpreta como «sin modelos».
        let port = spawn_test_server(|_| {
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}"
                .to_vec()
        });
        let result = check(port).await;
        assert_eq!(result.error_code.as_deref(), Some("httpStatus"));
        assert_eq!(result.identity, ServerIdentity::NotChecked);
        // Puerto sin nadie escuchando: no accesible, sin inventar datos.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("dirección").port();
        drop(listener);
        let result = check(port).await;
        assert!(!result.reachable);
        assert_eq!(result.models.len(), 0);
    }

    // ── 6. Sonda: «cargando» no es «listo» ────────────────────────────────

    /// Pureza de la puerta de identidad+carga: solo `/health` declarando
    /// `service == "strata"` CON `loaded == true` es «listo»; «cargando»
    /// (`loaded: false`), identidad ajena, campos ausentes, tipos ajenos o
    /// JSON roto no son evidencia de disponibilidad.
    #[test]
    fn la_sonda_distinge_cargando_de_listo() {
        assert!(health_says_strata_loaded(
            br#"{"service":"strata","loaded":true}"#
        ));
        assert!(
            !health_says_strata_loaded(br#"{"service":"strata","loaded":false}"#),
            "«cargando» no es «listo»"
        );
        assert!(
            !health_says_strata_loaded(br#"{"service":"basalt","loaded":true}"#),
            "identidad ajena no vale"
        );
        assert!(
            !health_says_strata_loaded(br#"{"service":"strata"}"#),
            "sin `loaded` no se afirma carga"
        );
        assert!(
            !health_says_strata_loaded(br#"{"service":"strata","loaded":"true"}"#),
            "un tipo ajeno no es evidencia"
        );
        assert!(!health_says_strata_loaded(b"no-es-json"));
        assert!(!health_says_strata_loaded(b""));
    }

    /// Puerta del evento `ready` (T1.7B corrección): cuenta el evento jsonl
    /// del PID gestionado O el de un miembro demostrable del job de la
    /// ejecución (descendiente: el traspaso al Control más nuevo sirve en un
    /// hijo); un PID fuera del job, un evento sin `pid`, texto humano,
    /// esquema ajeno o un registro truncado NO son evidencia. La memoria por
    /// PID es solo una optimización de coste.
    #[test]
    fn la_puerta_del_evento_ready_cuenta_al_gestionado_y_a_los_miembros_del_job() {
        let _tree = wtests::tree_guard();
        // Proceso gestionado real: su Job Object contiene SOLO a él.
        let managed = wtests::must_spawn_helper(wtests::MODE_SLEEP, &["8"]);
        let managed_pid = managed.process_id();
        let job = managed
            .job_handle()
            .expect("handle del job de un proceso vivo");
        // Un PID fuera del job: el propio proceso de pruebas.
        let external_pid = std::process::id();
        assert_ne!(external_pid, managed_pid);

        let mut buffer = LogBuffer::new();
        buffer.push(
            1,
            LogSource::Stdout,
            &format!(
                r#"{{"schema_version":1,"event":"ready","pid":{managed_pid},"api_state":"ready"}}"#
            ),
        );
        buffer.push(
            1,
            LogSource::Stdout,
            &format!(r#"{{"schema_version":1,"event":"starting","pid":{managed_pid}}}"#),
        );
        buffer.push(1, LogSource::Stderr, "loading the model ...");
        let probe = StrataReadinessProbe {
            port: 8080,
            log: Arc::new(Mutex::new(buffer)),
            ready_memo: Mutex::new(None),
            observation: Arc::default(),
            loading_memo: Mutex::new(None),
        };
        assert!(
            probe.ready_seen(managed_pid, &job),
            "el ready del PID gestionado es evidencia"
        );
        // La memoria no falsea: el PID visto sigue viéndose sin rebarrer.
        assert!(probe.ready_seen(managed_pid, &job));
        // El ready de un PID AJENO al job no es evidencia de ESTA ejecución.
        assert!(
            !probe.ready_seen(external_pid, &job),
            "el ready de un PID fuera del job no es evidencia"
        );

        // Un evento `ready` SIN `pid` no se puede atribuir: no es evidencia.
        let mut sin_pid = LogBuffer::new();
        sin_pid.push(
            1,
            LogSource::Stdout,
            r#"{"schema_version":1,"event":"ready","api_state":"ready"}"#,
        );
        let probe = StrataReadinessProbe {
            port: 8080,
            log: Arc::new(Mutex::new(sin_pid)),
            ready_memo: Mutex::new(None),
            observation: Arc::default(),
            loading_memo: Mutex::new(None),
        };
        assert!(!probe.ready_seen(managed_pid, &job));

        // Un registro truncado NUNCA es evidencia (línea cortada a mitad).
        let mut truncado = LogBuffer::new();
        truncado.push_truncated(
            1,
            LogSource::Stdout,
            LogSeverity::Unknown,
            &format!(r#"{{"schema_version":1,"event":"ready","pid":{managed_pid},"api"#),
            true,
        );
        let probe = StrataReadinessProbe {
            port: 8080,
            log: Arc::new(Mutex::new(truncado)),
            ready_memo: Mutex::new(None),
            observation: Arc::default(),
            loading_memo: Mutex::new(None),
        };
        assert!(!probe.ready_seen(managed_pid, &job));
    }

    /// La puerta con las líneas **REALES** capturadas de la ejecución de
    /// serve de esta máquina (2026-12-12, evidencia v5.1: el jsonl del
    /// Control hijo lleva el espaciado por defecto de `json.dumps` —`"event":
    /// "ready"` con espacios— y los campos reales del modelo
    /// `inkling-2-mini-sq-10`): el parser tolerante las acepta TAL CUAL. El
    /// `ready` del PID gestionado es evidencia; el `ready` de un PID fuera
    /// del job NO lo es (fail-closed); y el `starting` (también real) no
    /// abre la puerta (solo el `ready` declara el arranque completo).
    #[test]
    fn la_puerta_acepta_la_linea_real_capturada_del_serve() {
        let _tree = wtests::tree_guard();
        // Proceso gestionado real: su Job Object contiene SOLO a él.
        let managed = wtests::must_spawn_helper(wtests::MODE_SLEEP, &["8"]);
        let managed_pid = managed.process_id();
        let job = managed
            .job_handle()
            .expect("handle del job de un proceso vivo");
        // Línea REAL capturada (serve v5.1, ejecución real 2026-12-12): el
        // pid del evento era el del hijo del hand-over (12736 ≠ gestionado).
        const REAL_READY_TEMPLATE: &str = concat!(
            r#"{"schema_version": 1, "event": "ready", "at": 1797094486.7831838, "#,
            r#""instance_id": "150d7e6fea654fa69187c2b9dc4b66e5", "pid": {PID}, "#,
            r#""api_url": "http://127.0.0.1:8080", "bound_host": "127.0.0.1", "#,
            r#""bound_port": 8080, "model_id": "inkling-2-mini-sq-10", "#,
            r#""model_state": "ready", "api_state": "ready"}"#
        );
        const REAL_STARTING: &str = concat!(
            r#"{"schema_version": 1, "event": "starting", "at": 1797094368.6089122, "#,
            r#""profile": null, "model_id": "inkling-2-mini-sq-10", "pid": {PID}}"#
        );
        let ready_con_pid_gestionado =
            REAL_READY_TEMPLATE.replace("{PID}", &managed_pid.to_string());
        // El `ready` REAL (espaciado json.dumps + campos reales) con el pid
        // gestionado: es evidencia de ESTA ejecución.
        let mut buffer = LogBuffer::new();
        buffer.push(1, LogSource::Stdout, &ready_con_pid_gestionado);
        let probe = StrataReadinessProbe {
            port: 8080,
            log: Arc::new(Mutex::new(buffer)),
            ready_memo: Mutex::new(None),
            observation: Arc::default(),
            loading_memo: Mutex::new(None),
        };
        assert!(
            probe.ready_seen(managed_pid, &job),
            "la línea real capturada con el pid gestionado es evidencia"
        );
        // El MISMO evento real con un pid AJENO al job (como el hijo 12736
        // de la ejecución real, que en ESTA prueba no es miembro): no es
        // evidencia (fail-closed: sin pertenencia demostrable no hay
        // afirmación).
        let mut ajeno = LogBuffer::new();
        ajeno.push(
            1,
            LogSource::Stdout,
            &REAL_READY_TEMPLATE.replace("{PID}", "12736"),
        );
        let probe = StrataReadinessProbe {
            port: 8080,
            log: Arc::new(Mutex::new(ajeno)),
            ready_memo: Mutex::new(None),
            observation: Arc::default(),
            loading_memo: Mutex::new(None),
        };
        assert!(
            !probe.ready_seen(managed_pid, &job),
            "un pid fuera del job no es evidencia de ESTA ejecución"
        );
        // El `starting` REAL tampoco abre la puerta (el arranque completo lo
        // declara solo el `ready`).
        let mut solo_starting = LogBuffer::new();
        solo_starting.push(
            1,
            LogSource::Stdout,
            &REAL_STARTING.replace("{PID}", &managed_pid.to_string()),
        );
        let probe = StrataReadinessProbe {
            port: 8080,
            log: Arc::new(Mutex::new(solo_starting)),
            ready_memo: Mutex::new(None),
            observation: Arc::default(),
            loading_memo: Mutex::new(None),
        };
        assert!(!probe.ready_seen(managed_pid, &job));
    }

    // ── 7. Doble del supervisor: arranque, parada, fallo y exclusión ──────

    /// Opciones para lanzar el auxiliar `zlisten` como proceso gestionado,
    /// enlazando SIEMPRE el puerto fijo pedido (mismo patrón que las
    /// pruebas del servicio gestionado de Basalt).
    fn listener_options(dir: &wtests::TestDir, behavior: &str, port: u16) -> SpawnOptions {
        let portfile = dir.path().join("port.txt");
        wtests::helper_options(
            wtests::MODE_LISTEN,
            &[&portfile.to_string_lossy(), behavior, &port.to_string()],
        )
    }

    /// Perfil de Basalt ficticio (para las pruebas de motor de la vista de
    /// estado): solo datos, nunca se lanza nada.
    fn basalt_draft(id: &str, port: u16) -> EngineProfile {
        EngineProfile {
            id: id.to_string(),
            name: format!("Perfil {id}"),
            exe_path: "C:\\Basalt\\bin\\basalt.exe".into(),
            python_path: Some("C:\\Basalt\\.venv\\Scripts\\python.exe".into()),
            model_path: "D:\\modelos\\qwen.basalt".into(),
            port,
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

    /// Éxito completo: el servicio (auxiliar `zlisten strata-serve`, NUNCA
    /// Strata real) arranca bajo el supervisor existente con la sonda de
    /// Strata: solo hay `Ready` cuando el puerto es posesión del job,
    /// `/health` declara Strata con el modelo cargado Y el evento jsonl
    /// `ready` del PID gestionado está conservado. La parada es idempotente.
    #[tokio::test]
    async fn el_supervisor_lanza_el_servicio_de_strata_y_lo_detiene() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("serve-supervisor");
        let port = free_port();
        let options = listener_options(&dir, "strata-serve", port);
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options,
                strata_probe(port, supervisor.log_buffer()),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-supervisor".to_string(),
                    port,
                }),
            )
            .expect("el auxiliar listener arranca");
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20));
        assert_eq!(
            state,
            SupervisorState::Ready,
            "estado: {:?}",
            supervisor.status()
        );

        // La vista de estado ve el motor y la evidencia jsonl REAL conservada.
        let install = fake_install(&dir, "supervisor");
        let strata = strata_store(&dir);
        strata
            .create(&strata_profile("strata-supervisor", &install, port))
            .expect("crear perfil");
        let basalt_dir = dir.path().join("basalt-profiles");
        let basalt = crate::engines::store::ProfileStore::new(basalt_dir);
        let dto = strata_service_status_dto(
            &supervisor,
            &basalt,
            &strata,
            &StrataStartObservation::default(),
        );
        assert_eq!(dto.state, "ready");
        assert_eq!(dto.engine, Some("strata"));
        assert_eq!(dto.profile_id.as_deref(), Some("strata-supervisor"));
        let lifecycle = dto.lifecycle.expect("evidencia de ciclo de vida");
        assert!(
            lifecycle
                .events
                .iter()
                .any(|event| matches!(event, StrataLifecycleEvent::Starting { .. })),
            "evento starting: {lifecycle:?}"
        );
        assert!(
            lifecycle
                .events
                .iter()
                .any(|event| matches!(event, StrataLifecycleEvent::Ready { .. })),
            "evento ready: {lifecycle:?}"
        );
        assert!(dto.failure.is_none(), "éxito no es fallo");

        // Parada idempotente: la primera para, la segunda no-op (decisión
        // 73: «detener» es `supervisor_stop` existente).
        supervisor.stop();
        supervisor.stop();
        let state = wait_state(
            &supervisor,
            SupervisorState::Stopped,
            Duration::from_secs(5),
        );
        assert_eq!(state, SupervisorState::Stopped);
        // Tras la parada limpia no hay ejecución que describir (contrato de
        // `run_label`): ni motor ni fallo.
        let dto = strata_service_status_dto(
            &supervisor,
            &basalt,
            &strata,
            &StrataStartObservation::default(),
        );
        assert_eq!(dto.engine, None);
        assert!(dto.failure.is_none());
    }

    /// REGRESIÓN del fallo real de «Arrancando…» (T1.7B corrección, evidencia
    /// de ejecución real 2026-12-12): la topología de Strata es la de
    /// hand-over —el proceso gestionado traspasa la línea de mando al Control
    /// más nuevo (`strata_cli/handover.py`), que sirve en un proceso HIJO que
    /// emite el evento `ready` con su PROPIO pid y posee el puerto—. Exigir la
    /// igualdad exacta del evento con el PID gestionado colgaba la ejecución
    /// en «Arrancando…» con `/health` perfecto. Con la corrección, el evento
    /// del descendiente (miembro del job) + titularidad + `/health` llevan la
    /// ejecución a `Ready`.
    #[tokio::test]
    async fn el_listo_acepta_el_ready_del_hijo_del_traspaso() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("serve-handover");
        let port = free_port();
        let portfile = dir.path().join("port.txt");
        let childpidfile = dir.path().join("child.txt");
        let options = wtests::helper_options(
            wtests::MODE_STRATA_HANDOVER,
            &[
                &portfile.to_string_lossy(),
                &childpidfile.to_string_lossy(),
                &port.to_string(),
            ],
        );
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options,
                strata_probe(port, supervisor.log_buffer()),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-handover".to_string(),
                    port,
                }),
            )
            .expect("el gestionado arranca");
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20));
        assert_eq!(
            state,
            SupervisorState::Ready,
            "el `ready` del descendiente es evidencia de ESTA ejecución: {:?}",
            supervisor.status()
        );
        // La topología es la real: el puerto lo posee un proceso DISTINTO del
        // gestionado (el hijo del traspaso), miembro del mismo job.
        let child_pid = wtests::wait_u32_file(&childpidfile, Duration::from_secs(10));
        let managed_pid = supervisor.status().pid.expect("PID gestionado vivo");
        assert_ne!(child_pid, managed_pid, "el hijo es distinto del gestionado");
        let owners = crate::processes::tcp_listen_pids(port).expect("tabla TCP");
        assert!(
            owners.contains(&child_pid),
            "el puerto lo posee el hijo del traspaso: {owners:?}"
        );
        supervisor.stop();
    }

    /// Fail-closed del criterio de carga: el servicio escucha y declara
    /// identidad Strata, pero el modelo NO carga (`loaded: false`
    /// permanente): «cargando» no es «listo» y la ejecución NO llega a
    /// `Ready` (caduca a `Error` por plazo de disponibilidad: nunca se
    /// afirma disponible sin evidencia completa).
    #[tokio::test]
    async fn el_servicio_cargando_no_llega_a_listo() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("serve-no-carga");
        let port = free_port();
        let options = listener_options(&dir, "strata-loading", port);
        let supervisor = Supervisor::new(test_config());
        supervisor
            .start_captured_labeled(
                &options,
                strata_probe(port, supervisor.log_buffer()),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-no-carga".to_string(),
                    port,
                }),
            )
            .expect("el auxiliar arranca");
        let state = wait_state(&supervisor, SupervisorState::Error, Duration::from_secs(10));
        assert_eq!(
            state,
            SupervisorState::Error,
            "«cargando» no puede afirmarse «listo»: {:?}",
            supervisor.status()
        );
        supervisor.stop();
    }

    /// Límite DECLARADO de la puerta del evento: aunque el servicio esté
    /// escuchando y verificado (`loaded: true`), si el evento jsonl `ready`
    /// no llega a conservarse en el buffer la ejecución NO llega a `Ready`
    /// y caduca a `Error` por plazo (fail-closed: sin toda la evidencia no
    /// se afirma listo).
    #[tokio::test]
    async fn sin_evento_ready_conservado_no_hay_listo() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("serve-sin-evento");
        let port = free_port();
        let options = listener_options(&dir, "strata", port);
        let supervisor = Supervisor::new(test_config());
        supervisor
            .start_captured_labeled(
                &options,
                strata_probe(port, supervisor.log_buffer()),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-sin-evento".to_string(),
                    port,
                }),
            )
            .expect("el auxiliar arranca");
        let state = wait_state(&supervisor, SupervisorState::Error, Duration::from_secs(10));
        assert_eq!(
            state,
            SupervisorState::Error,
            "sin el evento `ready` conservado no hay listo: {:?}",
            supervisor.status()
        );
        supervisor.stop();
    }

    /// «Cargando» no es «listo», pero tampoco es un fallo permanente: el
    /// servicio declara `loaded: false` en las dos primeras lecturas
    /// `/health` y `loaded: true` a partir de la tercera (transición
    /// determinista del auxiliar, CON los eventos jsonl del ciclo de vida).
    /// La sonda gestiona persiste mientras el modelo carga y sólo afirma
    /// `Ready` cuando identidad + carga + evento `ready` coinciden.
    #[tokio::test]
    async fn el_sondo_persiste_mientras_el_modelo_carga_hasta_el_listo() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("serve-cargando");
        let port = free_port();
        let options = listener_options(&dir, "strata-serve-flip", port);
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options,
                strata_probe(port, supervisor.log_buffer()),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-cargando".to_string(),
                    port,
                }),
            )
            .expect("el auxiliar arranca");
        // Las dos primeras lecturas dicen «cargando»: la sonda NO puede
        // afirmar disponibilidad… pero tampoco la ejecución fracasa: al
        // cargar el modelo y coincidir el evento `ready`, hay `Ready`.
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20));
        assert_eq!(
            state,
            SupervisorState::Ready,
            "estado: {:?}",
            supervisor.status()
        );
        supervisor.stop();
    }

    /// T1.8 — Mientras `/health` declara `loaded: false` (dos primeras
    /// lecturas del auxiliar `strata-serve-flip`, NUNCA Strata real), la
    /// vista de estado expone `startingDetail: "loadingModel"` con el estado
    /// `starting`; al cargar el modelo y llegar a `Ready` el subestado
    /// desaparece. Una ejecución sin observación compartida no lo afirma.
    #[tokio::test]
    async fn la_vista_de_estado_expone_cargando_el_modelo_mientras_carga() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("serve-cargando-vista");
        let port = free_port();
        let install = fake_install(&dir, "cargando-vista");
        let strata = strata_store(&dir);
        strata
            .create(&strata_profile("strata-cargando-vista", &install, port))
            .expect("crear perfil");
        let basalt = crate::engines::store::ProfileStore::new(dir.path().join("basalt-profiles"));
        let observation = Arc::new(StrataStartObservation::default());
        let options = listener_options(&dir, "strata-serve-flip", port);
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options,
                strata_probe_observed(port, supervisor.log_buffer(), Arc::clone(&observation)),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-cargando-vista".to_string(),
                    port,
                }),
            )
            .expect("el auxiliar arranca");
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut seen_loading = false;
        loop {
            let dto = strata_service_status_dto(&supervisor, &basalt, &strata, &observation);
            if dto.starting_detail == Some("loadingModel") {
                assert_eq!(
                    dto.state, "starting",
                    "el subestado solo vive en `starting`"
                );
                seen_loading = true;
            }
            if dto.state == "ready" {
                assert_eq!(dto.starting_detail, None, "listo no es «cargando»");
                break;
            }
            assert!(std::time::Instant::now() < deadline, "sin `Ready`: {dto:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            seen_loading,
            "la vista debe exponer «cargando el modelo» mientras carga"
        );
        // Sin la observación de ESTA ejecución no se afirma nada.
        let dto = strata_service_status_dto(
            &supervisor,
            &basalt,
            &strata,
            &StrataStartObservation::default(),
        );
        assert_eq!(dto.starting_detail, None);
        supervisor.stop();
    }

    /// Fallo de arranque: el servicio sale con el código documentado 6
    /// escribiendo registros que el motor de diagnóstico existente reconoce
    /// (puerto en uso). El supervisor termina en `error` y la vista de
    /// estado compone la frase LLANA sobre los registros reales (el
    /// hallazgo del motor manda) declarando fase y código.
    #[tokio::test]
    async fn el_fallo_de_arranque_publica_frase_llana_sobre_registros_reales() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("serve-fallo");
        let port = free_port();
        let options = listener_options(&dir, "strata-fail", port);
        let supervisor = Supervisor::new(test_config());
        supervisor
            .start_captured_labeled(
                &options,
                strata_probe(port, supervisor.log_buffer()),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-fallo".to_string(),
                    port,
                }),
            )
            .expect("el auxiliar arranca (para fallar)");
        let state = wait_state(&supervisor, SupervisorState::Error, Duration::from_secs(10));
        assert_eq!(
            state,
            SupervisorState::Error,
            "estado: {:?}",
            supervisor.status()
        );

        let install = fake_install(&dir, "fallo");
        let strata = strata_store(&dir);
        strata
            .create(&strata_profile("strata-fallo", &install, port))
            .expect("crear perfil");
        let basalt = crate::engines::store::ProfileStore::new(dir.path().join("basalt-profiles"));
        let dto = strata_service_status_dto(
            &supervisor,
            &basalt,
            &strata,
            &StrataStartObservation::default(),
        );
        assert_eq!(dto.engine, Some("strata"), "la etiqueta sobrevive al error");
        let failure = dto.failure.expect("fallo con frase llana");
        assert_eq!(failure.exit_code, Some(6), "código del evento `failed`");
        assert_eq!(failure.phase.as_deref(), Some("startup"));
        // Prioridad 1: el hallazgo del motor de diagnóstico sobre los
        // registros reales (la línea de stderr del auxiliar).
        assert!(
            failure.phrase.has("diagnosis.title.portInUse"),
            "frase: {}",
            failure.phrase
        );
        // La evidencia jsonl conservada declara el evento `failed`.
        let lifecycle = dto.lifecycle.expect("evidencia conservada");
        assert!(
            lifecycle
                .events
                .iter()
                .any(|event| matches!(event, StrataLifecycleEvent::Failed { .. }))
        );
    }

    /// UNA sola ejecución gestionada a la vez (la plaza única del
    /// supervisor): con una ejecución de Basalt en curso el arranque de
    /// Strata se rechaza (`alreadyActive`), y viceversa. Los dos motores se
    /// simulan con el auxiliar `zlisten` (nunca se lanza un motor real).
    #[tokio::test]
    async fn solo_hay_una_ejecucion_gestionada_a_la_vez() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("serve-exclusion");
        let port_basalt = free_port();
        let port_strata = free_port();
        let supervisor = Supervisor::new(boot_config());

        // Ejecución 1 («Basalt»): el listener sirve `/health` de Basalt.
        supervisor
            .start_captured_labeled(
                &listener_options(&dir, "basalt", port_basalt),
                crate::engines::probe::basalt_probe(port_basalt),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "perfil-basalt".to_string(),
                    port: port_basalt,
                }),
            )
            .expect("la ejecución 1 arranca");
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20));
        assert_eq!(state, SupervisorState::Ready);

        // Ejecución 2 (Strata) sobre la ejecución en curso: rechazada.
        let error = supervisor
            .start_captured_labeled(
                &listener_options(&dir, "strata", port_strata),
                strata_probe(port_strata, supervisor.log_buffer()),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-exclusion".to_string(),
                    port: port_strata,
                }),
            )
            .expect_err("la segunda ejecución debe rechazarse");
        assert_eq!(SupervisorCommandError::from(error).code, "alreadyActive");

        // Y viceversa: parada la primera, arranca Strata y Basalt se rechaza.
        supervisor.stop();
        let state = wait_state(
            &supervisor,
            SupervisorState::Stopped,
            Duration::from_secs(5),
        );
        assert_eq!(state, SupervisorState::Stopped);
        supervisor
            .start_captured_labeled(
                &listener_options(&dir, "strata-serve", port_strata),
                strata_probe(port_strata, supervisor.log_buffer()),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-exclusion".to_string(),
                    port: port_strata,
                }),
            )
            .expect("la ejecución de Strata arranca");
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20));
        assert_eq!(state, SupervisorState::Ready);
        let error = supervisor
            .start_captured_labeled(
                &listener_options(&dir, "basalt", port_basalt),
                crate::engines::probe::basalt_probe(port_basalt),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "perfil-basalt".to_string(),
                    port: port_basalt,
                }),
            )
            .expect_err("el arranque de Basalt sobre la de Strata debe rechazarse");
        assert_eq!(SupervisorCommandError::from(error).code, "alreadyActive");
        supervisor.stop();
    }

    // ── 8. Motor de la ejecución y vista de estado ────────────────────────

    /// El motor se resuelve por el almacén del perfil: Basalt primero (su
    /// camino es byte a byte el existente), Strata si el perfil no está en
    /// el de Basalt pero sí en el de Strata; sin almacén que lo reconozca,
    /// `None` (no se adivina).
    #[test]
    fn el_motor_se_resuelve_por_el_almacen_del_perfil() {
        let dir = wtests::TestDir::new("serve-engine-kind");
        let basalt = crate::engines::store::ProfileStore::new(dir.path().join("basalt-profiles"));
        let strata = strata_store(&dir);
        let install = fake_install(&dir, "engine-kind");
        let port = free_port();

        // Solo Strata: el motor es Strata.
        strata
            .create(&strata_profile("strata-solo", &install, port))
            .expect("crear perfil de Strata");
        assert_eq!(
            resolve_engine_kind("strata-solo", &basalt, &strata),
            Some("strata")
        );

        // Solo Basalt: el motor es Basalt.
        basalt
            .create(&basalt_draft("basalt-solo", port))
            .expect("crear perfil de Basalt");
        assert_eq!(
            resolve_engine_kind("basalt-solo", &basalt, &strata),
            Some("basalt")
        );

        // En ambos (los ids no colisionan por política, pero el almacén
        // separado lo permitiría): Basalt manda (camino byte a byte).
        strata
            .create(&strata_profile("compartido", &install, port))
            .expect("crear perfil compartido en Strata");
        basalt
            .create(&basalt_draft("compartido", port))
            .expect("crear perfil compartido en Basalt");
        assert_eq!(
            resolve_engine_kind("compartido", &basalt, &strata),
            Some("basalt")
        );

        // En ninguno: no se adivina.
        assert_eq!(resolve_engine_kind("fantasma", &basalt, &strata), None);
    }

    /// Sin ejecución no hay nada que describir: estado `stopped`, sin
    /// motor, sin evidencia y sin fallo (nunca se inventa).
    #[test]
    fn la_vista_de_estado_declara_la_ausencia_sin_inventar() {
        let dir = wtests::TestDir::new("serve-status-vacio");
        let supervisor = Supervisor::new(test_config());
        let basalt = crate::engines::store::ProfileStore::new(dir.path().join("basalt-profiles"));
        let strata = strata_store(&dir);
        let dto = strata_service_status_dto(
            &supervisor,
            &basalt,
            &strata,
            &StrataStartObservation::default(),
        );
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.generation, supervisor.status().generation);
        assert_eq!(dto.engine, None);
        assert_eq!(dto.profile_id, None);
        assert_eq!(dto.pid, None);
        assert!(dto.lifecycle.is_none());
        assert!(dto.failure.is_none());
    }

    /// La evidencia jsonl conservada se publica con sus contadores
    /// (basura declarada por conteo). Sin ejecución en curso el motor NO se
    /// adivina (la evidencia viaja, la atribución no).
    #[test]
    fn la_vista_de_estado_publica_la_evidencia_jsonl_conservada() {
        let dir = wtests::TestDir::new("serve-status-evidencia");
        let supervisor = Supervisor::new(test_config());
        let generation = supervisor.status().generation;
        {
            let buffer = supervisor.log_buffer();
            let mut buffer = buffer.lock().unwrap_or_else(|p| p.into_inner());
            buffer.push(
                generation,
                LogSource::Stdout,
                r#"{"schema_version":1,"event":"starting","pid":1}"#,
            );
            buffer.push(generation, LogSource::Stderr, "texto humano del proceso");
        }
        let basalt = crate::engines::store::ProfileStore::new(dir.path().join("basalt-profiles"));
        let strata = strata_store(&dir);
        let dto = strata_service_status_dto(
            &supervisor,
            &basalt,
            &strata,
            &StrataStartObservation::default(),
        );
        let lifecycle = dto.lifecycle.expect("evidencia conservada");
        assert_eq!(lifecycle.events.len(), 1);
        assert!(matches!(
            lifecycle.events[0],
            StrataLifecycleEvent::Starting { .. }
        ));
        assert_eq!(lifecycle.garbage_lines, 1, "la basura se declara");
        assert_eq!(dto.engine, None, "sin ejecución no se adivina el motor");
        assert!(dto.failure.is_none());
    }

    // ── 9. Prueba REAL opcional (fuera de la suite normal) ────────────────

    /// Prueba REAL opcional: `cargo test` la salta (`#[ignore]`). Con
    /// `LAWA_REAL_STRATA_ROOT` apuntando a la raíz de una instalación REAL
    /// de Strata, verifica —SOLO LECTURA de metadatos— que el runtime
    /// incluido existe en las rutas documentadas (intérprete + script de
    /// entrada): son los hechos sobre los que descansa el vector de
    /// arranque. NUNCA lanza el motor ni toca nada.
    #[test]
    #[ignore]
    fn el_instalacion_real_trae_el_runtime_incluido() {
        let Ok(root) = std::env::var("LAWA_REAL_STRATA_ROOT") else {
            // Sin autorización explícita no se toca el motor real.
            return;
        };
        let root = PathBuf::from(root);
        assert!(
            root.is_dir(),
            "la raíz de instalación real no existe: {root:?}"
        );
        let (python, script) = strata::runtime_paths(&root);
        assert!(python.is_file(), "falta el intérprete incluido: {python:?}");
        assert!(script.is_file(), "falta el script de entrada: {script:?}");
    }

    /// T1.8 — Prueba REAL opcional: `cargo test` la salta (`#[ignore]`). Con
    /// `LAWA_REAL_STRATA_ROOT` (raíz de una instalación REAL) y
    /// `LAWA_REAL_STRATA_RUN_CONFIG` (run config de un modelo YA presente:
    /// no descarga nada) arranca `serve` con el MISMO vector que la app
    /// (intérprete incluido, [`serve_args`], entorno de lanzamiento, carpeta
    /// de trabajo = raíz) bajo el supervisor con su plazo de producción y la
    /// sonda observada, y comprueba que mientras está en `Starting` la
    /// observación afirma «cargando el modelo» para su PID —la condición de
    /// `startingDetail = "loadingModel"`— antes de llegar a `Ready`. Necesita
    /// la GPU libre y el puerto `LAWA_REAL_STRATA_PORT` (8080 por defecto)
    /// libre; siempre detiene lo que lanza.
    #[test]
    #[ignore]
    fn el_arranque_real_muestra_cargando_el_modelo_antes_de_listo() {
        let (Ok(root), Ok(run_config)) = (
            std::env::var("LAWA_REAL_STRATA_ROOT"),
            std::env::var("LAWA_REAL_STRATA_RUN_CONFIG"),
        ) else {
            // Sin autorización explícita no se toca el motor real.
            return;
        };
        let port: u16 = std::env::var("LAWA_REAL_STRATA_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(8080);
        let (python, script) = strata::runtime_paths(Path::new(&root));
        let options = SpawnOptions {
            program: python,
            args: serve_args(&script, &run_config, port),
            working_dir: Some(PathBuf::from(&root)),
            hide_window: true,
            env: Some(strata::launch_environment()),
        };
        let supervisor = Supervisor::new(SupervisorConfig::default());
        let observation = Arc::new(StrataStartObservation::default());
        supervisor
            .start_captured_labeled(
                &options,
                strata_probe_observed(port, supervisor.log_buffer(), Arc::clone(&observation)),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: "strata-real".to_string(),
                    port,
                }),
            )
            .expect("Strata arranca");
        let start = std::time::Instant::now();
        let mut loading_seen_at = None;
        let final_state = loop {
            let status = supervisor.status();
            if status.state == SupervisorState::Starting
                && loading_seen_at.is_none()
                && status
                    .pid
                    .is_some_and(|pid| observation.loading_model_for(pid))
            {
                loading_seen_at = Some(start.elapsed());
            }
            if status.state != SupervisorState::Starting
                || start.elapsed() > Duration::from_secs(320)
            {
                break status.state;
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        let ready_at = start.elapsed();
        supervisor.stop();
        eprintln!(
            "cargando visto a {loading_seen_at:?}; estado final {final_state:?} a {ready_at:?}"
        );
        assert_eq!(
            final_state,
            SupervisorState::Ready,
            "el modelo real debe llegar a listo"
        );
        assert!(
            loading_seen_at.is_some(),
            "durante el arranque real debe observarse «cargando el modelo»"
        );
    }

    // ── 10. Goldens del contrato de estado (T1.7B-2) ─────────────────────

    /// Golden del ESTADO DEL SERVICIO (`strata_service_status`): la FORMA
    /// del contrato (claves camelCase, eventos jsonl serializados con su
    /// etiqueta `event`) con valores FICTICIOS deterministas. Los eventos
    /// se parsean de líneas REALES del ciclo de vida (verificadas de solo
    /// lectura el 2026-12-12 en el código instalado): el golden fija el
    /// viaje completo parseador→serializador. La regresión TS valida la
    /// aceptación real.
    #[test]
    fn el_estado_del_servicio_deja_un_golden() {
        let lifecycle = scan_lifecycle_lines(
            [
                (
                    r#"{"schema_version":1,"event":"starting","at":0,"profile":null,"model_id":"Qwen3.8-Flash-Next","pid":4242}"#,
                    false,
                ),
                (
                    r#"{"schema_version":1,"event":"ready","at":0,"instance_id":"inst-abc","pid":4242,"api_url":"http://127.0.0.1:8080","bound_host":"127.0.0.1","bound_port":8080,"model_id":"Qwen3.8-Flash-Next","model_state":"ready","api_state":"ready"}"#,
                    false,
                ),
            ]
            .into_iter(),
        );
        let dto = StrataServiceStatusDto {
            state: "ready",
            generation: 1,
            engine: Some("strata"),
            profile_id: Some("strata-golden".to_string()),
            pid: Some(4242),
            exit_code: None,
            uptime_ms: Some(5_000),
            last_error: None,
            lifecycle: Some(StrataLifecycleDto {
                events: lifecycle.events,
                garbage_lines: 2,
                truncated_lines: 0,
            }),
            failure: None,
            starting_detail: None,
        };
        crate::engines::golden::assert_golden("strata_service_status", &dto);
    }

    /// Golden del ESTADO en FALLO: fase y código del evento `failed` +
    /// frase llana (composición sobre el código documentado). Fija la forma
    /// del contrato de fallo.
    #[test]
    fn el_estado_en_fallo_deja_un_golden() {
        let scan = scan_lifecycle_lines(
            [(
                r#"{"schema_version":1,"event":"failed","at":0,"phase":"startup","exit_code":6}"#,
                false,
            )]
            .into_iter(),
        );
        let failed = scan.last_failed().cloned();
        let phrase = serve_failure_phrase(Some(6), failed.as_ref(), &[], None);
        let dto = StrataServiceStatusDto {
            state: "error",
            generation: 2,
            engine: Some("strata"),
            profile_id: Some("strata-golden-fallo".to_string()),
            pid: None,
            exit_code: Some(6),
            uptime_ms: None,
            last_error: None,
            lifecycle: Some(StrataLifecycleDto {
                events: scan.events,
                garbage_lines: 0,
                truncated_lines: 0,
            }),
            failure: Some(StrataFailureDto {
                phase: Some("startup".to_string()),
                exit_code: Some(6),
                phrase,
            }),
            starting_detail: None,
        };
        crate::engines::golden::assert_golden("strata_service_status_fallo", &dto);
    }

    /// T1.8 — Golden del estado ARRANCANDO con el modelo cargando
    /// (`startingDetail: "loadingModel"`): fija la forma del subestado que
    /// consume la interfaz («Cargando el modelo…»).
    #[test]
    fn el_estado_cargando_el_modelo_deja_un_golden() {
        let lifecycle = scan_lifecycle_lines(
            [(
                r#"{"schema_version":1,"event":"starting","at":0,"profile":null,"model_id":"Qwen3.8-Flash-Next","pid":4242}"#,
                false,
            )]
            .into_iter(),
        );
        let dto = StrataServiceStatusDto {
            state: "starting",
            generation: 3,
            engine: Some("strata"),
            profile_id: Some("strata-golden-cargando".to_string()),
            pid: Some(4242),
            exit_code: None,
            uptime_ms: Some(12_000),
            last_error: None,
            lifecycle: Some(StrataLifecycleDto {
                events: lifecycle.events,
                garbage_lines: 0,
                truncated_lines: 0,
            }),
            failure: None,
            starting_detail: Some("loadingModel"),
        };
        crate::engines::golden::assert_golden("strata_service_status_cargando", &dto);
    }

    /// T1.8 (evidencia de ejecución real 2026-12-13) — Atribución de la
    /// línea de carga del modelo: cuenta SOLO en la misma generación que el
    /// evento `starting` de ESTA ejecución y después de él. Sin `starting`
    /// propio, con la línea en otra generación o antes del `starting`, o con
    /// el `starting` de un PID ajeno al job, no hay evidencia. Con la
    /// evidencia, la sonda anota «cargando» aunque el puerto siga cerrado
    /// (en el arranque real `serve` no abre HTTP hasta cargar el modelo).
    #[test]
    fn la_linea_de_carga_cuenta_solo_tras_el_starting_de_esta_ejecucion() {
        let _tree = wtests::tree_guard();
        let managed = wtests::must_spawn_helper(wtests::MODE_SLEEP, &["8"]);
        let managed_pid = managed.process_id();
        let job = managed
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let external_pid = std::process::id();
        let starting = |pid: u32| {
            format!(
                r#"{{"schema_version":1,"event":"starting","profile":null,"model_id":"inkling-2-mini-gsq-rco-iq3_s","pid":{pid}}}"#
            )
        };
        let loading = "loading the model (the first start takes a minute or two) ...";
        let records = |lines: &[(u64, &str)]| {
            let mut buffer = LogBuffer::new();
            for (generation, line) in lines {
                buffer.push(*generation, LogSource::Stderr, line);
            }
            buffer.query(&LogQuery {
                limit: usize::MAX,
                ..LogQuery::default()
            })
        };

        // Secuencia real: `starting` (stdout) → texto de ajustes → línea de
        // carga (stderr), misma generación.
        let real = records(&[
            (2, &starting(managed_pid)),
            (
                2,
                "[strata] run settings: gpu was edited by hand, gpu_roles ignored",
            ),
            (2, loading),
            (
                2,
                "[strata] starting the engine: reading the model's weights ...",
            ),
        ]);
        assert!(loading_line_for_run(&real, managed_pid, &job));

        // Sin `starting` propio no hay atribución.
        assert!(!loading_line_for_run(
            &records(&[(2, loading)]),
            managed_pid,
            &job
        ));
        // La línea de una generación anterior no describe a esta ejecución.
        assert!(!loading_line_for_run(
            &records(&[(1, loading), (2, &starting(managed_pid))]),
            managed_pid,
            &job
        ));
        // Anterior al `starting` propio (misma generación): tampoco.
        assert!(!loading_line_for_run(
            &records(&[(2, loading), (2, &starting(managed_pid))]),
            managed_pid,
            &job
        ));
        // El `starting` de un PID fuera del job no es de ESTA ejecución.
        assert!(!loading_line_for_run(
            &records(&[(2, &starting(external_pid)), (2, loading)]),
            managed_pid,
            &job
        ));
        // El modo perezoso (que la app nunca pide) no afirma carga.
        assert!(!loading_line_for_run(
            &records(&[
                (2, &starting(managed_pid)),
                (2, "model unloaded; the first request loads it ...")
            ]),
            managed_pid,
            &job
        ));

        // La sonda anota «cargando» con el puerto CERRADO (titularidad aún
        // imposible) y no afirma «listo».
        let mut buffer = LogBuffer::new();
        buffer.push(2, LogSource::Stdout, &starting(managed_pid));
        buffer.push(2, LogSource::Stderr, loading);
        let observation = Arc::new(StrataStartObservation::default());
        let probe = StrataReadinessProbe {
            port: free_port(),
            log: Arc::new(Mutex::new(buffer)),
            ready_memo: Mutex::new(None),
            observation: Arc::clone(&observation),
            loading_memo: Mutex::new(None),
        };
        assert!(!probe.is_ready(managed_pid, &job), "cargando no es listo");
        assert!(observation.loading_model_for(managed_pid));
        assert!(
            !observation.loading_model_for(external_pid),
            "otra ejecución no hereda la carga"
        );
    }

    /// T1.8 — La observación va ligada al PID: solo `loaded: false` de ESA
    /// ejecución afirma «cargando»; otra ejecución, `loaded: true`, la
    /// limpieza o la ausencia de observación no afirman nada.
    #[test]
    fn la_observacion_de_carga_es_de_la_ejecucion_sondeada() {
        let observation = StrataStartObservation::default();
        assert!(
            !observation.loading_model_for(10),
            "sin observación no se afirma"
        );
        observation.record(10, true);
        assert!(observation.loading_model_for(10));
        assert!(
            !observation.loading_model_for(11),
            "otro PID no hereda la carga"
        );
        observation.record(10, false);
        assert!(
            !observation.loading_model_for(10),
            "`loaded: true` ya no carga"
        );
        observation.record(10, true);
        observation.clear();
        assert!(!observation.loading_model_for(10), "el arranque la limpia");
    }

    /// T1.8 — Lectura de `/health`: solo Strata se anota; `loaded` ausente o
    /// de otro tipo no afirma «cargando».
    #[test]
    fn la_lectura_de_health_distingue_cargando_de_listo() {
        assert_eq!(
            strata_health_loaded_field(br#"{"service":"strata","loaded":false}"#),
            Some(Some(false))
        );
        assert_eq!(
            strata_health_loaded_field(br#"{"service":"strata","loaded":true}"#),
            Some(Some(true))
        );
        assert_eq!(
            strata_health_loaded_field(br#"{"service":"strata"}"#),
            Some(None)
        );
        assert_eq!(
            strata_health_loaded_field(br#"{"service":"strata","loaded":"false"}"#),
            Some(None)
        );
        assert_eq!(
            strata_health_loaded_field(br#"{"service":"basalt","loaded":false}"#),
            None
        );
        assert_eq!(strata_health_loaded_field(b"no-es-json"), None);
    }
}
