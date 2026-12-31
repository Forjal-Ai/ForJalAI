//! Comandos IPC del supervisor de procesos (Fase 2.1E.2A).
//!
//! Superficie expuesta a la interfaz (todos los tipos viajan en `camelCase`).
//! **Solo lectura**: esta fase no expone arranque, parada ni reinicio —eso
//! corresponderá a la Fase 2.1E.2B—:
//!
//! | Comando | Entradas | Salida / errores |
//! |---|---|---|
//! | `supervisor_status` | — | `SupervisorStatus` (nunca falla como IPC) |
//!
//! Decisiones:
//! - **Una sola instancia**: el [`Supervisor`] vive en el estado gestionado de
//!   Tauri montado por `lib.rs` como `Arc<Supervisor>`; los comandos lo
//!   reciben por [`State`] y nunca construyen uno propio. La segunda instancia
//!   sería un segundo dueño de procesos, exactamente lo que la arquitectura
//!   prohíbe (un único gestor de procesos).
//! - **Sin superficie de escritura**: ningún comando acepta rutas,
//!   argumentos, PIDs ni `SpawnOptions`. El frontend no puede lanzar ni
//!   terminar procesos por esta vía, ni siquiera accidentalmente.
//! - **Separación motores externos / gestionados**: el DTO describe
//!   exclusivamente procesos creados por este supervisor (Job Object
//!   `KILL_ON_JOB_CLOSE`); no existe API para adoptar PIDs ajenos, así que un
//!   Basalt u otro motor arrancado por el usuario nunca puede aparecer aquí.
//!   Los motores externos se consultan aparte y de solo lectura
//!   (`engines::engine_check`). El DTO no incluye campos de URL ni de puerto
//!   para que la separación sea visible también en el contrato.
//! - **Estados por código estable** ([`SupervisorState::code`]): viaja texto
//!   cerrado (`stopped`/`starting`/`ready`/`stopping`/`error`), nunca el
//!   número de enum, para que un reordenamiento de variantes no rompa el
//!   contrato con TypeScript.
//! - `supervisor_status` es síncrono y **infallible**: [`Supervisor::status`]
//!   solo copia escalares bajo un mutex que jamás se sostiene durante
//!   `CreateProcessW`, sondas ni joins, así que la consulta no puede bloquear
//!   apreciablemente al frontend ni devolver fallo. El único error posible es
//!   del propio puente Tauri (p. ej. estado no gestionado), y viaja como
//!   rechazo IPC estándar que la interfaz muestra como error real.
//! - [`SupervisorCommandError`] prepara la fase siguiente: es la traducción
//!   estructurada de [`SupervisorError`] que usarán los futuros comandos de
//!   control. Hoy no viaja por ningún comando (no hay comandos de control);
//!   se testea aquí para que la Fase 2.1E.2B no introduzca un segundo mapeo.
//! - **T0.I3.3-B (separación de compilaciones)**: con la feature
//!   `experimental-ipc` activa, estos comandos NO se registran en el
//!   `invoke_handler` (solo lo hacen los `experimental_*`); Tauri rechaza su
//!   invocación con «Command … not found» desde cualquier ventana. El cuerpo
//!   sigue compilado (las pruebas de este módulo lo consumen) y
//!   `#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]` declara la
//!   exclusión deliberada del registro sin tocar la compilación normal.

use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::State;

use super::capture::CaptureConfig;
use super::diagnostics::{Diagnostic, DiagnosticsLimits};
use super::supervisor::{
    ManagedLaunch, Supervisor, SupervisorError, SupervisorState, SupervisorStatus,
};
use super::{SpawnOptions, tcp_listen_pids};
use crate::engines::config::{self, BuildArgsError, Severity, ValidationIssue};
use crate::engines::disk_memory::{DiskMemory, SWITCHING};
use crate::engines::store::StoreError;
use crate::engines::{paths, store::ProfileStore, tuning};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Instantánea serializable del supervisor para la interfaz (espejo de
/// [`SupervisorStatus`], sin handles ni tipos internos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupervisorStatusDto {
    /// Estado del ciclo de vida: `stopped` | `starting` | `ready` |
    /// `stopping` | `error` (ver [`SupervisorState::code`]).
    pub state: &'static str,
    /// Generación de la ejecución en curso (o de la última terminada; `0` si
    /// nunca se ha reservado una).
    pub generation: u64,
    /// PID del proceso bajo gestión, solo si existe en este momento. Un PID
    /// ajeno nunca aparece: no hay API de adopción.
    pub pid: Option<u32>,
    /// Código de salida de la última terminación conocida.
    pub exit_code: Option<u32>,
    /// Tiempo de funcionamiento en ms: en curso si el proceso vive, o el
    /// último registrado tras su terminación.
    pub uptime_ms: Option<u64>,
    /// Último error legible conocido (español); `None` si no hay ninguno.
    pub last_error: Option<UiText>,
    /// Identificador del **perfil** de la ejecución en curso (Fase 2.1E.2B):
    /// `Some` solo cuando la ejecución actual fue lanzada por la capa IPC a
    /// partir de un perfil guardado. `None` = sin ejecución o lanzada sin
    /// etiqueta. No es información sensible (es un id interno) y es lo único
    /// que conecta la ejecución gestionada con su configuración, sin exponer
    /// rutas, puerto ni argumentos.
    pub profile_id: Option<String>,
    /// Peticiones de arranque aceptadas (las rechazadas no cuentan).
    pub start_requests: u64,
    /// Paradas efectivamente iniciadas (las idempotentes no cuentan).
    pub stop_requests: u64,
    /// Reinicios solicitados.
    pub restart_requests: u64,
    /// Veces que el servicio superó la sonda y llegó a `ready`.
    pub ready_count: u64,
    /// Terminaciones espontáneas observadas (no las pedidas).
    pub unexpected_terminations: u64,
    /// `true` mientras hay una ejecución en curso: estado `starting`, `ready`
    /// o `stopping`. Deliberadamente distinto de `pid != null`: durante
    /// `stopping` el proceso ya está retirado del estado pero la ejecución
    /// aún no ha terminado. La interfaz usa este campo para «hay proceso
    /// gestionado» y el PID solo para mostrarlo.
    pub active: bool,
}

impl SupervisorStatusDto {
    /// Traducción pura desde el estado interno. Función separada del comando
    /// para poder testear el mapeo sin montar una app Tauri.
    pub fn from_status(status: &SupervisorStatus) -> Self {
        let active = matches!(
            status.state,
            super::supervisor::SupervisorState::Starting
                | super::supervisor::SupervisorState::Ready
                | super::supervisor::SupervisorState::Stopping
        );
        Self {
            state: status.state.code(),
            generation: status.generation,
            pid: status.pid,
            exit_code: status.exit_code,
            uptime_ms: status.uptime_ms,
            last_error: status.last_error.clone(),
            profile_id: status.run_label.clone(),
            start_requests: status.start_requests,
            stop_requests: status.stop_requests,
            restart_requests: status.restart_requests,
            ready_count: status.ready_count,
            unexpected_terminations: status.unexpected_terminations,
            active,
        }
    }
}

/// Informe de diagnóstico de una ejecución gestionada (T1.6): espejo
/// serializable de [`SupervisorDiagnostics`] para la interfaz. Los hallazgos
/// ([`Diagnostic`], ya `camelCase`) proceden exclusivamente de registros
/// reales del buffer (texto saneado y redactado) y citan su evidencia por
/// secuencia; el resto de campos declara la integridad de la evidencia.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedRunDiagnosticsDto {
    /// Generación diagnosticada (la ejecución en curso o la última terminada;
    /// `0` si nunca se reservó ninguna: no hay registros que analizar).
    pub generation: u64,
    /// Hallazgos del motor de diagnóstico, ordenados por secuencia de la
    /// primera evidencia. Vacío = nada que afirmar sobre la evidencia
    /// conservada; NUNCA se lee como «sin errores» (ver los indicadores de
    /// integridad siguientes).
    pub findings: Vec<Diagnostic>,
    /// Registros de esta generación analizados en esta pasada.
    pub records_analyzed: usize,
    /// Registros de esta generación presentes aún en el buffer.
    pub records_in_buffer: usize,
    /// `true` si la copia de registros quedó cortada por un límite de la
    /// consulta: la evidencia pudo no llegar al análisis.
    pub snapshot_capped: bool,
    /// `true` si el buffer ha perdido registros alguna vez (descartes por
    /// saturación o limpiezas; contadores globales). Con `true`, la ausencia
    /// de hallazgos no permite afirmar que el motor no reportó el error.
    pub buffer_discontinuity: bool,
    /// Descartes por saturación del buffer (globales).
    pub dropped_records: u64,
    /// Registros perdidos por limpiezas (globales).
    pub cleared_records: u64,
    /// Registros truncados por límites del buffer (globales).
    pub truncated_records: u64,
}

impl ManagedRunDiagnosticsDto {
    /// Traducción pura desde [`SupervisorDiagnostics`]. Función separada del
    /// comando para poder testear el mapeo sin montar una app Tauri.
    pub fn from_diagnostics(diagnostics: &super::supervisor::SupervisorDiagnostics) -> Self {
        Self {
            generation: diagnostics.generation,
            findings: diagnostics.findings.clone(),
            records_analyzed: diagnostics.records_analyzed,
            records_in_buffer: diagnostics.records_in_buffer,
            snapshot_capped: diagnostics.snapshot_capped,
            buffer_discontinuity: diagnostics.buffer_discontinuity,
            dropped_records: diagnostics.dropped_records,
            cleared_records: diagnostics.cleared_records,
            truncated_records: diagnostics.truncated_records,
        }
    }
}

/// Límite por defecto de la consulta de líneas reales de la ejecución
/// gestionada (los registros MÁS recientes; lo que se corta se declara en
/// `snapshotCapped`, nunca se oculta).
pub const MANAGED_RUN_LOGS_DEFAULT_LIMIT: usize = 200;

/// Líneas REALES del registro de una ejecución gestionada (T1.7B
/// corrección): copia acotada del buffer de registros del supervisor de la
/// generación consultada —texto real de la ejecución (stdout/stderr del
/// proceso y eventos del propio supervisor)— ya saneado (ANSI/controles
/// retirados) y redactado (sin secretos). Solo lectura: el modo AVANZADO lo
/// usa para enseñar lo que el motor dijo DE VERDAS, complementando al
/// diagnóstico (que cita la evidencia por secuencia pero no lleva el
/// texto).
///
/// Los indicadores de integridad siguen el mismo contrato que
/// [`ManagedRunDiagnosticsDto`]: `snapshotCapped` declara una copia cortada,
/// `bufferDiscontinuity` y los contadores globales declaran pérdidas
/// posibles. «Sin líneas» NO se lee nunca como «sin nada que declarar».
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedRunLogsDto {
    /// Generación consultada (la ejecución en curso o la última terminada;
    /// `0` si nunca se reservó ninguna: no hay registros que enseñar).
    pub generation: u64,
    /// Registros reales de la generación en orden de inserción (los más
    /// recientes dentro del límite). Texto ya saneado y redactado.
    pub records: Vec<super::logs::LogRecord>,
    /// Total de registros de la generación presentes al copiar (puede
    /// superar `records.len()` si el límite cortó la copia).
    pub records_in_buffer: usize,
    /// `true` si el límite de la consulta dejó líneas anteriores fuera.
    pub snapshot_capped: bool,
    /// `true` si el buffer ha perdido registros alguna vez (descartes por
    /// saturación o limpiezas; contadores globales).
    pub buffer_discontinuity: bool,
    /// Descartes por saturación del buffer (globales).
    pub dropped_records: u64,
    /// Registros perdidos por limpiezas (globales).
    pub cleared_records: u64,
    /// Registros truncados por límites del buffer (globales).
    pub truncated_records: u64,
}

/// Error estructurado de los comandos de control (Fase 2.1E.2B), al estilo de
/// `engines::ipc::ProfileCommandError`: `code` estable + mensaje legible en
/// español +, cuando el fallo proviene del perfil, los hallazgos concretos
/// (`issues`) para que la interfaz señale el campo exacto sin parsing del
/// texto.
///
/// Códigos posibles (cerrados):
/// - del supervisor (ver [`SupervisorError::code`]): `alreadyActive`,
///   `spawnFailed`, `stoppedDuringStart`;
/// - del preflight: `profileNotFound`, `invalidId`, `corrupted`,
///   `incompatibleSchema`, `tooLarge`, `storageUnavailable` (propagados de
///   [`StoreError::code`]), `invalidProfile` (validación lógica o de
///   construcción de argumentos), `pathsInvalid` (exe/modelo/Python
///   inexistentes), `portOccupied` (otro proceso escucha ya en el puerto);
/// - del puente: `internalError` (el trabajo de bloqueo pereció; nunca debe
///   ocurrir y se comunica como fallo, no como éxito).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupervisorCommandError {
    /// Código estable (ver la lista del doc anterior).
    pub code: String,
    pub message: UiText,
    /// Hallazgos de perfil cuando los hay (validación o rutas). Vacío para
    /// fallos del supervisor o del puente; se omite en el JSON si está vacío
    /// para no ensanchar el contrato cuando no aportan información.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub issues: Vec<ValidationIssue>,
}

impl SupervisorCommandError {
    /// Constructor para los fallos fabricados en el preflight.
    pub fn new(code: &str, message: UiText, issues: Vec<ValidationIssue>) -> Self {
        Self {
            code: code.to_string(),
            message,
            issues,
        }
    }
}

impl From<SupervisorError> for SupervisorCommandError {
    fn from(err: SupervisorError) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.text(),
            issues: Vec::new(),
        }
    }
}

impl From<StoreError> for SupervisorCommandError {
    fn from(err: StoreError) -> Self {
        // Los códigos del store ya son estables y camelCase; el de perfiles
        // inválidos se unifica con el del preflight (`invalidProfile`).
        let issues = match &err {
            StoreError::InvalidProfile(issues) => issues.clone(),
            _ => Vec::new(),
        };
        let code = match err.code() {
            "invalidProfile" => "invalidProfile",
            other => other,
        };
        Self {
            code: code.to_string(),
            message: err.text(),
            issues,
        }
    }
}

impl From<BuildArgsError> for SupervisorCommandError {
    fn from(err: BuildArgsError) -> Self {
        let message = err.text();
        Self {
            code: "invalidProfile".to_string(),
            message,
            issues: err.issues,
        }
    }
}

/// Plan de arranque resultado del preflight (Fase 2.1E.2B): todo lo que el
/// supervisor necesita para lanzar, **verificado contra el sistema real** pero
/// sin haber creado aún ningún proceso.
#[derive(Debug)]
pub(crate) struct LaunchPlan {
    /// Opciones de `spawn`: exe + argumentos ya construidos y rutas comprobadas.
    pub options: SpawnOptions,
    /// Puerto del perfil: fija la sonda de disponibilidad y la comprobación
    /// de conflictos.
    pub port: u16,
    /// Identificador del perfil: alimenta la etiqueta de ejecución
    /// ([`SupervisorStatus::run_label`]).
    pub profile_id: String,
}

/// Preflight de un arranque desde perfil guardado (Fase 2.1E.2B). Orden y
/// por qué:
/// 1. **Leer el perfil del almacén** — la única fuente de la línea de
///    arranque. El frontend nunca envía exe, args ni puerto: viaja solo el
///    `profileId` y todo lo demás se resuelve aquí, en Rust.
/// 2. **Validación lógica** ([`config::validate`]) — límites verificados de
///    Basalt 0.5.7.
/// 3. **Rutas reales** ([`paths::check_paths`]) — exe, modelo y Python
///    (autodetectado si el perfil no lo fija) comprobados en disco *ahora*.
///    Un perfil guardado hace semanas puede apuntar a rutas ya borradas: por
///    eso se revalida en cada arranque, nunca se confía en el guardado.
/// 4. **Construcción de argumentos** ([`config::build_args`]) — misma función
///    que usan el editor de perfiles y las pruebas; host fijado en loopback.
/// 5. **Puerto libre** (solo si `check_port_free`) — tabla TCP del kernel:
///    si otro proceso (gestionado o no) escucha ya en el puerto, se rechaza
///    el arranque **antes** de crear nada. Así el motor nunca comparte ni
///    araña el puerto de un tercero, y una respuesta ajena en el puerto jamás
///    puede leerse como disponibilidad del gestionado (la sonda exige además
///    titularidad del puerto sobre el PID gestionado).
///
/// Para `restart` se pasa `check_port_free = false`: la ejecución en curso es
/// dueña legítima del puerto mientras no se haya parado, y el reinicio
/// prefierta **antes** de pararla para no dejarla sin sucesor si el perfil
/// fuera ya inválido.
fn build_launch_plan(
    store: &ProfileStore,
    profile_id: &str,
    check_port_free: bool,
) -> Result<LaunchPlan, SupervisorCommandError> {
    let stored = store
        .get(profile_id)
        .map_err(SupervisorCommandError::from)?;
    let profile = &stored.profile;

    // 2. Validación lógica.
    let report = config::validate(profile);
    if !report.ok {
        let issues: Vec<ValidationIssue> = report
            .issues
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .collect();
        let message = issues.first().map_or_else(
            || UiText::new("supervisor.error.invalidProfile"),
            |i| {
                UiText::new("supervisor.error.invalidProfileBecause")
                    .text("id", profile_id.to_string())
                    .ui("message", i.message.clone())
            },
        );
        return Err(SupervisorCommandError::new(
            "invalidProfile",
            message,
            issues,
        ));
    }

    // 3. Rutas reales, incluida la de Python resuelta igual que en
    //    `build_args` (valor explícito del perfil o autodetección).
    let python = profile
        .python_path
        .clone()
        .or_else(|| config::detect_python(&profile.exe_path));
    let path_issues = paths::check_paths(&profile.exe_path, &profile.model_path, python.as_deref())
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect::<Vec<_>>();
    if !path_issues.is_empty() {
        let message = UiText::new("supervisor.error.pathsGone").text("id", profile_id.to_string());
        return Err(SupervisorCommandError::new(
            "pathsInvalid",
            message,
            path_issues,
        ));
    }

    // 4. Argumentos (verifica de nuevo la lógica internamente).
    let mut args = config::build_args(profile).map_err(SupervisorCommandError::from)?;
    if tuning::learns_experts(&profile.tuning) {
        // El motor arranca con el mapa si ya existe y lo va guardando. Sin
        // carpeta donde guardarlo se arranca igual, sin recordar.
        let dir = store.launch_dir(&profile.id);
        if std::fs::create_dir_all(&dir).is_ok() {
            args.extend([
                "--expert-profile-save".to_string(),
                tuning::learned_map(&dir, &profile.model_path)
                    .to_string_lossy()
                    .into_owned(),
                "--expert-profile-save-every".to_string(),
                tuning::LEARNED_MAP_EVERY_MIN.to_string(),
            ]);
        }
    }

    // 5. Puerto libre (solo arranques en frío).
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
                // Fail-closed: sin evidencia fiable de que el puerto esté
                // libre no se lanza (la tabla TCP es la única prueba que
                // tenemos antes de crear el proceso).
                return Err(SupervisorCommandError::new(
                    "portOccupied",
                    UiText::new("supervisor.error.portNotChecked").int("port", profile.port),
                    Vec::new(),
                ));
            }
            Ok(_) => {}
        }
    }

    // `working_dir` = carpeta del ejecutable: Basalt resuelve ahí sus rutas
    // relativas de instalación (DLLs junto al exe) sin depender del CWD del
    // proceso de la app. `hide_window`: nunca consolas de motor.
    let mut options = SpawnOptions::new(profile.exe_path.clone());
    options.args = args;
    options.working_dir = profile.exe_path.parent().map(Path::to_path_buf);
    options.hide_window = true;

    Ok(LaunchPlan {
        options,
        port: profile.port,
        profile_id: profile_id.to_string(),
    })
}

/// El supervisor puede tardar en lanzar (`CreateProcessW`), terminar o esperar
/// códigos: todo el trabajo bloqueante se aparta del hilo de los comandos con
/// `spawn_blocking`. El `Arc<Supervisor>` es la única instancia compartida;
/// un `JoinError` significaría que el trabajo pereció por pánico interno, y
/// se reporta como `internalError` (nunca como éxito).
///
/// `pub(crate)` (T1.7B-2): lo reutilizan los comandos de arranque de Strata
/// (`engines::strata_serve`), que lanzan por el MISMO supervisor y con el
/// MISMO patrón de pasarela bloqueante.
pub(crate) async fn run_blocking<T: Send + 'static>(
    what: UiText,
    task: impl FnOnce() -> Result<T, SupervisorCommandError> + Send + 'static,
) -> Result<T, SupervisorCommandError> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|_| {
            SupervisorCommandError::new(
                "internalError",
                UiText::new("supervisor.error.workInterrupted").ui("what", what),
                Vec::new(),
            )
        })?
}

/// Comando IPC: estado real del supervisor de procesos gestionados
/// (solo lectura). No lanza, no termina, no modifica nada.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn supervisor_status(supervisor: State<'_, Arc<Supervisor>>) -> SupervisorStatusDto {
    SupervisorStatusDto::from_status(&supervisor.status())
}

/// Comando IPC: iniciar el motor descrito por un perfil guardado
/// (Fase 2.1E.2B). Viaja **solo** el `profileId`: el ejecutable, los
/// argumentos, el puerto y la sonda se resuelven íntegros en Rust desde el
/// almacén, revalidados contra el sistema real (ver [`build_launch_plan`]).
///
/// Devuelve la instantánea del estado tras aceptar el arranque (estado
/// `starting`): el frontend debe seguir consultando `supervisor_status` para
/// saber cuándo hay `ready`; esta respuesta **nunca** afirma disponibilidad.
/// Rechazos: perfil inexistente/inválido/rutas muertas (`invalidProfile`,
/// `pathsInvalid`, y los códigos del store), puerto ocupado (`portOccupied`),
/// ya hay ejecución (`alreadyActive`), o fallo de creación (`spawnFailed`; el
/// supervisor queda en `error` y su proceso, si hubo alguno, contenido).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn supervisor_start(
    app: tauri::AppHandle,
    profile_id: String,
    supervisor: State<'_, Arc<Supervisor>>,
    store: State<'_, ProfileStore>,
) -> Result<SupervisorStatusDto, SupervisorCommandError> {
    // Preflight en el hilo del comando async (I/O ligera de lectura); el
    // lanzamiento real, bloqueante, va aparte.
    let plan = build_launch_plan(store.inner(), &profile_id, true)?;
    let supervisor = Arc::clone(supervisor.inner());
    // Basalt reparte él solo según lo que vea libre: que lo vea ya libre.
    if matches!(
        supervisor.status().state,
        SupervisorState::Stopped | SupervisorState::Error
    ) {
        let _ = crate::engines::free_memory::before_start(&app, &supervisor).await;
    }
    let status = run_blocking(UiText::new("supervisor.work.start"), move || {
        let probe = crate::engines::probe::basalt_probe(plan.port);
        supervisor.start_captured_labeled(
            &plan.options,
            probe,
            CaptureConfig::default(),
            Some(ManagedLaunch {
                profile_id: plan.profile_id.clone(),
                // Puerto **efectivo** resuelto en el preflight contra el
                // sistema real, no el que el perfil diga después (2.1E.3A).
                port: plan.port,
            }),
        )?;
        Ok(supervisor.status())
    })
    .await?;
    Ok(SupervisorStatusDto::from_status(&status))
}

/// Comando IPC: detener la ejecución gestionada en curso (Fase 2.1E.2B).
/// Solo puede terminar procesos del supervisor: no recibe PIDs ni puertos y
/// no existe ninguna vía para pedir la parada de un motor externo — ese sigue
/// siendo consultable, pero intocable, por `engines::engine_check`.
///
/// Idempotente: sin ejecución en curso no hace nada y devuelve el estado de
/// reposo (no es un error). La parada es síncrona desde el punto de vista de
/// la llamada: al volver, el proceso ya está terminado y el estado es
/// `stopped`.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn supervisor_stop(
    supervisor: State<'_, Arc<Supervisor>>,
    disk_memory: State<'_, Arc<DiskMemory>>,
) -> Result<SupervisorStatusDto, SupervisorCommandError> {
    // T12: lo leído de la última conversación se guarda antes, si compensa.
    disk_memory.leave(SWITCHING).await;
    let supervisor = Arc::clone(supervisor.inner());
    let status = run_blocking(UiText::new("supervisor.work.stop"), move || {
        supervisor.stop();
        Ok(supervisor.status())
    })
    .await?;
    disk_memory.stopped();
    Ok(SupervisorStatusDto::from_status(&status))
}

/// Comando IPC: reiniciar la ejecución gestionada con el perfil indicado
/// (Fase 2.1E.2B). Orden deliberado: **primero se prefierta el perfil**
/// (lógica, rutas, argumentos — sin comprobar el puerto, que ahora posee la
/// ejecución en curso) y solo si el plan es sano se detiene la ejecución
/// anterior y se lanza la nueva. Así un perfil modificado y roto desde el
/// último arranque no puede dejar al usuario sin motor tras un fallo de
/// preflight a mitad de camino; y nunca se relanza «en silencio» una
/// configuración distinta de la elegida: la nueva ejecución es exactamente el
/// perfil preflightado.
///
/// Sin ejecución en curso se comporta como un arranque en frío (incluida la
/// comprobación de puerto libre). La parada del anterior es completa antes de
/// reservar la nueva generación: no hay observador que vea dos ejecuciones ni
/// dos etiquetas a la vez.
///
/// Con ejecución en curso, el puerto se **revalida después** de parar la
/// anterior y antes de lanzar la nueva: el preflight no lo comprueba (lo
/// poseía legítimamente el motor en curso) y la ventana entre la parada y el
/// arranque es justo cuando un tercero puede ocuparlo. Si al parar queda
/// ocupado, se devuelve el fallo y se deja el supervisor parado — no se lanza
/// el perfil elegido contra un puerto ajeno (fail-closed).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn supervisor_restart(
    profile_id: String,
    supervisor: State<'_, Arc<Supervisor>>,
    store: State<'_, ProfileStore>,
    disk_memory: State<'_, Arc<DiskMemory>>,
) -> Result<SupervisorStatusDto, SupervisorCommandError> {
    // `SupervisorStatus` no publica `active` (eso lo deriva el DTO): para
    // decidir si hay dueña legítima del puerto usamos el propio estado.
    let had_run = matches!(
        supervisor.status().state,
        SupervisorState::Starting | SupervisorState::Ready | SupervisorState::Stopping
    );
    // El puerto lo comprueba el preflight solo si nadie lo posee ya (en
    // reinicio sobre ejecución propia, el propio motor lo tiene).
    let plan = build_launch_plan(store.inner(), &profile_id, !had_run)?;
    // T12: el que se para puede ser de llama.cpp.
    disk_memory.leave(SWITCHING).await;
    disk_memory.stopped();
    let supervisor = Arc::clone(supervisor.inner());
    let status = run_blocking(UiText::new("supervisor.work.restart"), move || {
        if had_run {
            revalidar_puerto_tras_parada(supervisor.as_ref(), plan.port)?;
        }
        let probe = crate::engines::probe::basalt_probe(plan.port);
        supervisor.restart_captured_labeled(
            &plan.options,
            probe,
            CaptureConfig::default(),
            Some(ManagedLaunch {
                profile_id: plan.profile_id.clone(),
                port: plan.port,
            }),
        )?;
        Ok(supervisor.status())
    })
    .await?;
    Ok(SupervisorStatusDto::from_status(&status))
}

/// Parada completa de la ejecución en curso + revalidación del puerto que
/// necesita el nuevo perfil, en ese orden (solo tiene sentido en el reinicio:
/// sin ejecución anterior el puerto ya se comprobó en el preflight).
///
/// `stop()` es síncrono y completo (terminación + espera + drenaje), y
/// `wait_not_active()` cubre la parada concurrente de otro hilo; al volver de
/// ambos, la tabla TCP ya refleja la liberación del motor parado. Si tras
/// ello el puerto está ocupado —o la tabla no puede leerse— se devuelve el
/// mismo código `portOccupied` del preflight: coherencia de contrato para la
/// interfaz. En ese caso la ejecución anterior ya está parada, pero el nuevo
/// perfil NO se lanza: mejor parado que lanzado contra un puerto ajeno.
fn revalidar_puerto_tras_parada(
    supervisor: &Supervisor,
    port: u16,
) -> Result<(), SupervisorCommandError> {
    supervisor.stop();
    supervisor.wait_not_active();
    match tcp_listen_pids(port) {
        Ok(pids) if !pids.is_empty() => Err(SupervisorCommandError::new(
            "portOccupied",
            UiText::new("supervisor.error.portTakenOnRestart").int("port", port),
            Vec::new(),
        )),
        Err(_) => Err(SupervisorCommandError::new(
            "portOccupied",
            UiText::new("supervisor.error.portNotCheckedOnRestart").int("port", port),
            Vec::new(),
        )),
        Ok(_) => Ok(()),
    }
}

/* ─────────── Motor gestionado: consulta del propio servicio (2.1E.3A) ─────────── */

/// Momento de la comprobación (epoch en ms), mismo criterio que
/// `engines::basalt::checked_at_ms`.
fn checked_at_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

/// Estado verificado del motor que **esta app** lanzó (Fase 2.1E.3A).
///
/// Complementa —nunca sustituye— a [`SupervisorStatusDto`]: aquel describe al
/// proceso gestionado y por contrato cerrado no puede exponer puerto ni URL
/// (ver el test del contrato); este DTO publica el puerto del servicio porque
/// **la aplicación se conecta a su propio motor**, elegido por Rust, no por
/// el usuario. Sigue sin exponer línea de mando, ejecutables ni credenciales.
///
/// Garantías que definen cada campo:
/// * los datos de red (`models`, `identity`, `http_status`) proceden siempre
///   de una consulta HTTP hecha **tras** verificar que el puerto lo posee el
///   proceso de la generación consultada, y **revalidadas** la titularidad y
///   la generación al terminar la consulta;
/// * `serviceVerified == true` solo si el servicio respondió, el puerto
///   seguía siendo del proceso gestionado, la generación no cambió y
///   `/health` declaró `service == "basalt"`;
/// * si la verificación falla, los datos de red se **descartan** (no se
///   mezclan resultados de ejecuciones distintas) y el motivo viaja en
///   `errorCode` con el mensaje legible en `error`.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ManagedEngineStatusDto {
    /// Hay ejecución gestionada vinculada (estado `Starting` o `Ready` con
    /// proceso y vínculo de lanzamiento). `false` ≠ error: es «no hay motor
    /// gestionado que consultar».
    pub present: bool,
    /// Código de estado del supervisor en el momento de la consulta
    /// (`stopped`/`starting`/`ready`/`stopping`/`error`).
    pub state: String,
    /// Generación consultada (`None` si no había ejecución vinculada).
    pub generation: Option<u64>,
    /// Perfil del que se resolvió el lanzamiento en curso.
    pub profile_id: Option<String>,
    /// Motor que lanzó la ejecución gestionada (`"basalt"`, `"strata"` o
    /// `"llama-cpp"`),
    /// resuelto con los almacenes de perfiles (T1.7B corrección: la
    /// interfaz debe etiquetar cada motor con su propio nombre —nunca
    /// «Basalt verificado» para una ejecución de Strata—). `None` sin
    /// ejecución vinculada o con motor no reconocible: NO se adivina.
    pub engine: Option<String>,
    /// Puerto **efectivo** del lanzamiento (configuración efectiva, no el
    /// valor actual del perfil en el almacén).
    pub port: Option<u16>,
    /// URL de la API consultada (`None` sin ejecución vinculada).
    pub url: Option<String>,
    /// Momento de la comprobación (epoch en milisegundos).
    pub checked_at_ms: u64,
    /// Código HTTP cuando hubo respuesta.
    pub http_status: Option<u16>,
    /// Identidad del servicio según `/health` (cerrado: el frontend no
    /// inventa variantes).
    pub identity: crate::engines::types::ServerIdentity,
    /// Ver. garantía de `serviceVerified` en el doc del DTO.
    pub service_verified: bool,
    /// Modelos cargados, solo si la verificación fue completa (si no, vacío).
    pub models: Vec<crate::engines::types::EngineModel>,
    /// Código estable del descarte/fallo, si lo hubo (`portNotOwned`,
    /// `generationChanged`, `runStopped`, o los de `engines::error` como
    /// `unreachable`/`timeout`/`httpStatus`/`invalidJson`/`badStructure`).
    pub error_code: Option<String>,
    /// Mensaje legible del fallo, si lo hubo.
    pub error: Option<UiText>,
}

impl ManagedEngineStatusDto {
    /// Instantánea sin ejecución gestionada vinculada: sin datos de red ni
    /// error (no consultar nada no es un fallo).
    fn absent(state: crate::processes::supervisor::SupervisorState) -> Self {
        Self {
            present: false,
            state: state.code().to_string(),
            generation: None,
            profile_id: None,
            engine: None,
            port: None,
            url: None,
            checked_at_ms: checked_at_ms(),
            http_status: None,
            identity: crate::engines::types::ServerIdentity::NotChecked,
            service_verified: false,
            models: Vec::new(),
            error_code: None,
            error: None,
        }
    }
}

/// Núcleo consultable sin app Tauri (así es testeable directamente): lee el
/// vínculo activo del supervisor y, si lo hay, consulta el servicio con el
/// orden de garantías de [`ManagedEngineStatusDto`].
///
/// `engines` (T1.7B-2): los almacenes de perfiles de los dos motores
/// gestionados. Con `Some`, el motor de la ejecución en curso se resuelve
/// con [`crate::engines::strata_serve::resolve_engine_kind`] (Basalt
/// primero, Strata si el perfil no está en el almacén de Basalt pero sí en
/// el de Strata) y la verificación de identidad usa el adaptador de ese
/// motor (`service == "basalt"` o `service == "strata"`). Con `None` (o con
/// un perfil no reconocible) se conserva el camino de Basalt byte a byte.
pub(crate) async fn query_managed_service(
    supervisor: &Supervisor,
    engines: Option<(
        &ProfileStore,
        &crate::engines::strata_service::StrataProfileStore,
    )>,
) -> ManagedEngineStatusDto {
    let Some(binding) = supervisor.service_binding() else {
        return ManagedEngineStatusDto::absent(supervisor.status().state);
    };
    // Motor de la ejecución en curso (T1.7B-2): Basalt por defecto; Strata
    // solo si el perfil del vínculo vive en su almacén (no se adivina).
    let engine_kind = engines.and_then(|(basalt, strata)| {
        crate::engines::strata_serve::resolve_engine_kind(&binding.profile_id, basalt, strata)
    });
    let is_strata = engine_kind == Some("strata");
    let is_llama = engine_kind == Some(crate::engines::llama::ENGINE_ID);
    let url = crate::engines::http::build_url(binding.port, "/v1/models");
    let base = ManagedEngineStatusDto {
        present: true,
        state: supervisor.status().state.code().to_string(),
        generation: Some(binding.generation),
        profile_id: Some(binding.profile_id.clone()),
        // Motor de la ejecución (T1.7B corrección): viaja a la interfaz para
        // que etiquete con el nombre del motor que lanzó (nunca el de otro).
        engine: engine_kind.map(String::from),
        port: Some(binding.port),
        url: Some(url.clone()),
        checked_at_ms: checked_at_ms(),
        http_status: None,
        identity: crate::engines::types::ServerIdentity::NotChecked,
        service_verified: false,
        models: Vec::new(),
        error_code: None,
        error: None,
    };

    // 1. Titularidad antes del HTTP: no se gasta una petición en —ni se
    //    atribuye a esta app— un puerto cuyo socket no es del proceso.
    if !crate::engines::probe::port_owned_by_job(binding.port, binding.pid, &binding.job) {
        return ManagedEngineStatusDto {
            error_code: Some("portNotOwned".to_string()),
            error: Some(
                UiText::new("supervisor.service.portNotOwnedYet").int("port", binding.port),
            ),
            ..base
        };
    }

    // 2. API de solo lectura del motor (adaptador del motor que lanzó la
    //    ejecución: `/v1/models` + `/health`; ninguna petición de
    //    generación). El parseador de modelos es compartido: la API
    //    OpenAI-compatible de Strata publica la forma que reconoce.
    let check = if is_strata {
        crate::engines::strata_serve::check(binding.port).await
    } else if is_llama {
        crate::engines::llama::check(binding.port).await
    } else {
        crate::engines::basalt::check(binding.port).await
    };

    // 3. Revalidación de titularidad: toda la ventana HTTP puede haber
    //    cambiado el dueño del socket. Si cambió, la respuesta ya no es
    //    imputable a esta app y se descarta entera.
    if !crate::engines::probe::port_owned_by_job(binding.port, binding.pid, &binding.job) {
        return ManagedEngineStatusDto {
            error_code: Some("portNotOwned".to_string()),
            error: Some(UiText::new("supervisor.service.portLost").int("port", binding.port)),
            ..base
        };
    }

    // 4. Revalidación de generación: el servicio verificado debe seguir
    //    siendo el de la generación consultada. Parada/reinicio entretanto ⇒
    //    datos ajenos a la situación actual ⇒ descarte.
    match supervisor.service_binding() {
        Some(next) if next.generation == binding.generation => {}
        Some(_) => {
            return ManagedEngineStatusDto {
                error_code: Some("generationChanged".to_string()),
                error: Some(UiText::new("supervisor.service.generationChanged")),
                ..base
            };
        }
        None => {
            return ManagedEngineStatusDto {
                error_code: Some("runStopped".to_string()),
                error: Some(UiText::new("supervisor.service.runStopped")),
                ..base
            };
        }
    }

    // 5. Verificación de identidad: el criterio es el mismo que el de la
    //    sonda de disponibilidad del motor correspondiente. Sin
    //    `service == "basalt"` (o `== "strata"` para una ejecución de
    //    Strata) no se publican modelos —una API compatible con OpenAI que
    //    no sea nuestro motor no es «nuestro motor», por mucho que el puerto
    //    sea nuestro.
    let verified = check.error_code.is_none()
        && check.identity == crate::engines::types::ServerIdentity::Verified;
    let (not_verified_code, not_verified_message) = if is_strata {
        ("notStrata", UiText::new("supervisor.service.notStrata"))
    } else if is_llama {
        ("notLlama", UiText::new("supervisor.service.notLlama"))
    } else {
        ("notBasalt", UiText::new("supervisor.service.notBasalt"))
    };
    ManagedEngineStatusDto {
        state: supervisor.status().state.code().to_string(),
        http_status: check.http_status,
        identity: check.identity,
        service_verified: verified,
        models: if verified { check.models } else { Vec::new() },
        error_code: if verified {
            None
        } else {
            Some(
                check
                    .error_code
                    .clone()
                    .unwrap_or_else(|| not_verified_code.to_string()),
            )
        },
        error: if verified {
            None
        } else {
            Some(check.error.clone().unwrap_or_else(|| not_verified_message))
        },
        ..base
    }
}

/// Comando IPC: estado verificado del motor gestionado por esta app
/// (Fase 2.1E.3A). Solo lectura: no lanza, no termina, no modifica nada.
/// Diferencia fundamental con `engines::engine_check` (motor externo, puerto
/// escrito por el usuario): aquí el puerto lo eligió Rust al lanzar el
/// proceso, y la respuesta solo se publica si se demostró que el servicio es
/// del proceso de la generación consultada (ver [`ManagedEngineStatusDto`]).
///
/// T1.7B-2: la verificación de identidad depende del motor que lanzó la
/// ejecución (resuelto con los dos almacenes de perfiles): `service ==
/// "basalt"` o `service == "strata"`. El camino de Basalt es byte a byte el
/// existente.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn managed_service_status(
    supervisor: State<'_, Arc<Supervisor>>,
    basalt_profiles: State<'_, ProfileStore>,
    strata_profiles: State<'_, crate::engines::strata_service::StrataProfileStore>,
) -> Result<ManagedEngineStatusDto, String> {
    // El núcleo nunca falla: los posibles fallos de verificación viajan
    // dentro del DTO (mismo criterio que `engines::engine_check`).
    Ok(query_managed_service(
        supervisor.inner(),
        Some((basalt_profiles.inner(), strata_profiles.inner())),
    )
    .await)
}

/// Comando IPC: informe de diagnóstico de la ejecución gestionada en curso o
/// de la última terminada (T1.6), derivado del MOTOR DE DIAGNÓSTICO existente
/// sobre los registros **reales** del buffer del supervisor. Solo lectura: no
/// lanza, no termina, no modifica nada y no ejecuta ningún programa.
///
/// Nunca fabrica hallazgos: el informe solo contiene lo que dicen los
/// registros conservados (ya saneados y redactados), junto con los
/// indicadores de integridad de la evidencia (`snapshotCapped`,
/// `bufferDiscontinuity` y los contadores globales). La ausencia de
/// hallazgos con esos indicadores activados NO se lee como «sin errores».
///
/// Sin ejecución alguna (generación `0`) devuelve un informe vacío declarado:
/// no hay registros que analizar.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn managed_run_diagnostics(supervisor: State<'_, Arc<Supervisor>>) -> ManagedRunDiagnosticsDto {
    // La copia del snapshot y el análisis están acotados por los límites del
    // propio buffer y del motor de diagnóstico: la consulta es barata y no
    // bloquea apreciablemente al frontend (mismo criterio que
    // `supervisor_status`).
    let diagnostics = supervisor.diagnose_generation(
        supervisor.last_run_generation(),
        &DiagnosticsLimits::default(),
    );
    ManagedRunDiagnosticsDto::from_diagnostics(&diagnostics)
}

/// Núcleo consultable sin app Tauri (misma razón que
/// [`query_managed_service`]): copia acotada de las líneas reales del buffer.
pub(crate) fn query_managed_run_logs(
    supervisor: &Supervisor,
    limit: Option<usize>,
) -> ManagedRunLogsDto {
    let generation = supervisor.last_run_generation();
    let limit = limit.unwrap_or(MANAGED_RUN_LOGS_DEFAULT_LIMIT).max(1);
    // Copia acotada bajo el mutex del buffer (mismo patrón que
    // `diagnose_generation`: la copia es barata y los lectores pueden
    // publicar mientras). El envenenamiento se tolera igual que en el resto
    // de la capa: un `LogBuffer` envenenado sigue siendo utilizable.
    let snapshot = {
        let buffer = supervisor.log_buffer();
        let buffer = buffer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        buffer.snapshot_generation(generation, limit)
    };
    // La discontinuidad se calcula ANTES de mover `records` (el snapshot no
    // es `Copy`: mover un campo impide prestar el resto después).
    let buffer_discontinuity = snapshot.discontinuity();
    ManagedRunLogsDto {
        generation: snapshot.generation,
        records: snapshot.records,
        records_in_buffer: snapshot.total_in_generation,
        snapshot_capped: snapshot.snapshot_capped,
        buffer_discontinuity,
        dropped_records: snapshot.dropped_records,
        cleared_records: snapshot.cleared_records,
        truncated_records: snapshot.truncated_records,
    }
}

/// Comando IPC: las ÚLTIMAS líneas reales (saneadas y redactadas) del
/// registro de la ejecución gestionada en curso o de la última terminada
/// (T1.7B corrección: el modo AVANZADO necesita enseñar lo que el motor dijo
/// de veras —stdout/stderr reales—, no solo las inferencias del diagnóstico,
/// que citan la evidencia por secuencia sin llevar el texto).
///
/// Solo lectura: una copia acotada del buffer de registros del supervisor;
/// nunca una segunda copia del texto en otro sitio, nunca nada fabricado.
/// Mismas garantías de integridad que `managed_run_diagnostics`: registros
/// exclusivamente de la generación consultada, texto ya saneado y redactado
/// y los indicadores que impiden leer «sin líneas» como «sin nada que
/// declarar». `limit` acota los registros devueltos (defecto
/// [`MANAGED_RUN_LOGS_DEFAULT_LIMIT`]; el tope propio del buffer se aplica
/// además).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn managed_run_logs(
    supervisor: State<'_, Arc<Supervisor>>,
    limit: Option<usize>,
) -> ManagedRunLogsDto {
    query_managed_run_logs(supervisor.inner(), limit)
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("supervisor.work.start", &[]),
    UiCode::new("supervisor.work.stop", &[]),
    UiCode::new("supervisor.work.restart", &[]),
    UiCode::new("supervisor.work.startStrata", &[]),
    UiCode::new("supervisor.work.startLlama", &[]),
    UiCode::new("supervisor.work.checkLlama", &[]),
    UiCode::new("supervisor.error.invalidProfile", &[]),
    UiCode::new(
        "supervisor.error.invalidProfileBecause",
        &[("id", ParamKind::Text), ("message", ParamKind::UiText)],
    ),
    UiCode::new("supervisor.error.pathsGone", &[("id", ParamKind::Text)]),
    UiCode::new("supervisor.error.portInUse", &[("port", ParamKind::Int)]),
    UiCode::new(
        "supervisor.error.portNotChecked",
        &[("port", ParamKind::Int)],
    ),
    UiCode::new(
        "supervisor.error.workInterrupted",
        &[("what", ParamKind::UiText)],
    ),
    UiCode::new(
        "supervisor.error.portTakenOnRestart",
        &[("port", ParamKind::Int)],
    ),
    UiCode::new(
        "supervisor.error.portNotCheckedOnRestart",
        &[("port", ParamKind::Int)],
    ),
    UiCode::new(
        "supervisor.service.portNotOwnedYet",
        &[("port", ParamKind::Int)],
    ),
    UiCode::new("supervisor.service.portLost", &[("port", ParamKind::Int)]),
    UiCode::new("supervisor.service.generationChanged", &[]),
    UiCode::new("supervisor.service.runStopped", &[]),
    UiCode::new("supervisor.service.notStrata", &[]),
    UiCode::new("supervisor.service.notLlama", &[]),
    UiCode::new("supervisor.service.notBasalt", &[]),
];

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::processes::supervisor::{SupervisorConfig, SupervisorState};
    use std::path::PathBuf;

    /// Vínculo de lanzamiento para las pruebas de `run_label`: el puerto solo
    /// se almacena (estas pruebas no consultan servicios), basta uno que
    /// nunca entra en juego. Las pruebas del servicio gestionado (2.1E.3A)
    /// construyen su `ManagedLaunch` con el puerto real de su auxiliar.
    fn managed_launch(profile_id: &str) -> ManagedLaunch {
        ManagedLaunch {
            profile_id: profile_id.to_string(),
            port: 45_100,
        }
    }

    /// Configura un supervisor rápido, apto para rechazos de arranque.
    fn test_config() -> SupervisorConfig {
        SupervisorConfig {
            ready_timeout: Duration::from_millis(2_000),
            poll_interval: Duration::from_millis(40),
            monitor_interval: Duration::from_millis(80),
            stop_timeout: Duration::from_millis(500),
        }
    }

    /// Ayudante: construye un `SupervisorStatus` completo y distinguible para
    /// probar el mapeo sin necesidad de procesos reales.
    fn full_status(state: SupervisorState) -> SupervisorStatus {
        SupervisorStatus {
            state,
            generation: 7,
            pid: Some(4242),
            exit_code: Some(3),
            uptime_ms: Some(12_345),
            last_error: Some("error de prueba".into()),
            run_label: Some("perfil-de-prueba".to_string()),
            start_requests: 4,
            stop_requests: 2,
            restart_requests: 1,
            ready_count: 2,
            unexpected_terminations: 1,
        }
    }

    // ── 1. Consulta sin procesos gestionados ──────────────────────────────

    /// Un supervisor recién montado responde `stopped`, sin PID ni error, con
    /// todas las métricas a cero y `active = false`.
    #[test]
    fn status_sin_procesos_gestionados() {
        let supervisor = Arc::new(Supervisor::new(test_config()));
        let dto = SupervisorStatusDto::from_status(&supervisor.status());

        assert_eq!(dto.state, "stopped");
        assert!(!dto.active);
        assert_eq!(dto.generation, 0);
        assert_eq!(dto.pid, None);
        assert_eq!(dto.exit_code, None);
        assert_eq!(dto.uptime_ms, None);
        assert_eq!(dto.last_error, None);
        assert_eq!(dto.start_requests, 0);
        assert_eq!(dto.stop_requests, 0);
        assert_eq!(dto.restart_requests, 0);
        assert_eq!(dto.ready_count, 0);
        assert_eq!(dto.unexpected_terminations, 0);
    }

    /// La serialización JSON del DTO usa `camelCase` y las claves esperadas,
    /// sin campos internos ni de proceso ajeno.
    #[test]
    fn dto_serializable_en_camel_case() {
        let dto = SupervisorStatusDto {
            state: "ready",
            generation: 2,
            pid: Some(1000),
            exit_code: None,
            uptime_ms: Some(900),
            last_error: None,
            profile_id: Some("perfil-base".to_string()),
            start_requests: 2,
            stop_requests: 0,
            restart_requests: 0,
            ready_count: 1,
            unexpected_terminations: 0,
            active: true,
        };
        let json: serde_json::Value = serde_json::to_value(&dto).expect("serialización");
        let keys: Vec<&String> = json.as_object().expect("objeto").keys().collect();
        for key in [
            "state",
            "generation",
            "pid",
            "exitCode",
            "uptimeMs",
            "lastError",
            "profileId",
            "startRequests",
            "stopRequests",
            "restartRequests",
            "readyCount",
            "unexpectedTerminations",
            "active",
        ] {
            assert!(keys.contains(&&key.to_string()), "falta clave {key}");
        }
        assert_eq!(json["state"], "ready");
        assert_eq!(json["active"], true);
        assert_eq!(json["exitCode"], serde_json::Value::Null);
    }

    // ── T1.6: informe de diagnóstico de la ejecución gestionada ─────────

    /// Mapeo puro: `from_diagnostics` conserva todos los campos sin alterar
    /// nada (los hallazgos viajan tal cual los produce el motor de
    /// diagnóstico sobre registros reales).
    #[test]
    fn diagnostico_mapeado_sin_alterar_nada() {
        let informe = crate::processes::supervisor::SupervisorDiagnostics {
            generation: 5,
            findings: vec![Diagnostic {
                code: crate::processes::diagnostics::DiagnosticCode::PortInUse,
                severity: crate::processes::diagnostics::DiagnosticSeverity::Error,
                title: UiText::new("diagnosis.title.portInUse"),
                observation: "el motor no pudo escuchar porque el puerto ya estaba en uso".into(),
                possible_cause: "posible causa: otra instancia tiene el puerto.".into(),
                recommendation: "detén el otro servicio desde la app.".into(),
                generation: 5,
                evidence: vec![1, 2],
                evidence_total: 2,
                evidence_incomplete: false,
            }],
            records_analyzed: 12,
            records_in_buffer: 12,
            snapshot_capped: false,
            buffer_discontinuity: false,
            dropped_records: 0,
            cleared_records: 0,
            truncated_records: 0,
        };
        let dto = ManagedRunDiagnosticsDto::from_diagnostics(&informe);
        assert_eq!(dto.generation, 5);
        assert_eq!(dto.findings.len(), 1);
        assert_eq!(
            dto.findings[0].code,
            crate::processes::diagnostics::DiagnosticCode::PortInUse
        );
        assert_eq!(dto.findings[0].evidence, vec![1, 2]);
        assert_eq!(dto.records_analyzed, 12);
        assert_eq!(dto.records_in_buffer, 12);
        assert!(!dto.snapshot_capped);
        assert!(!dto.buffer_discontinuity);
        assert_eq!(dto.dropped_records, 0);
        assert_eq!(dto.cleared_records, 0);
        assert_eq!(dto.truncated_records, 0);
    }

    /// Un supervisor que nunca ha reservado una generación (0) produce un
    /// informe vacío declarado: no hay registros que analizar. No afirma
    /// «sin errores»: solo que no hay evidencia.
    #[test]
    fn diagnostico_sin_ejecuciones_informe_vacio() {
        let supervisor = Supervisor::new(test_config());
        assert_eq!(supervisor.status().generation, 0);
        let informe = supervisor.diagnose_generation(0, &DiagnosticsLimits::default());
        let dto = ManagedRunDiagnosticsDto::from_diagnostics(&informe);
        assert_eq!(dto.generation, 0);
        assert!(dto.findings.is_empty());
        assert_eq!(dto.records_analyzed, 0);
        assert_eq!(dto.records_in_buffer, 0);
        assert!(!dto.snapshot_capped);
        assert!(!dto.buffer_discontinuity);
    }

    /// La serialización JSON usa `camelCase` en el informe, códigos de
    /// hallazgo estables (SCREAMING_SNAKE_CASE) y severidad camelCase; la
    /// evidencia viaja por secuencia (el texto vive solo en el buffer).
    #[test]
    fn diagnostico_serializable_en_camel_case() {
        let dto = ManagedRunDiagnosticsDto {
            generation: 3,
            findings: vec![Diagnostic {
                code: crate::processes::diagnostics::DiagnosticCode::NoCudaDevice,
                severity: crate::processes::diagnostics::DiagnosticSeverity::Warning,
                title: "Ningún dispositivo CUDA".into(),
                observation: "los registros dicen que no hay dispositivos CUDA".into(),
                possible_cause: "posible causa: el paquete no ve tarjetas.".into(),
                recommendation: "revisa las tarjetas y el driver.".into(),
                generation: 3,
                evidence: vec![7],
                evidence_total: 1,
                evidence_incomplete: false,
            }],
            records_analyzed: 4,
            records_in_buffer: 4,
            snapshot_capped: true,
            buffer_discontinuity: true,
            dropped_records: 2,
            cleared_records: 1,
            truncated_records: 0,
        };
        let json: serde_json::Value = serde_json::to_value(&dto).expect("serialización");
        let obj = json.as_object().expect("objeto");
        for key in [
            "generation",
            "findings",
            "recordsAnalyzed",
            "recordsInBuffer",
            "snapshotCapped",
            "bufferDiscontinuity",
            "droppedRecords",
            "clearedRecords",
            "truncatedRecords",
        ] {
            assert!(obj.contains_key(key), "falta clave {key}");
        }
        assert_eq!(json["findings"][0]["code"], "NO_CUDA_DEVICE");
        assert_eq!(json["findings"][0]["severity"], "warning");
        assert_eq!(json["findings"][0]["evidence"], serde_json::json!([7]));
        assert_eq!(json["snapshotCapped"], true);
        assert_eq!(json["bufferDiscontinuity"], true);
    }

    /// Golden del contrato de diagnóstico de la ejecución gestionada (T1.6):
    /// la SERIALIZACIÓN REAL del DTO que consume la interfaz (informe con un
    /// hallazgo de puerto ocupado —texto real de la tabla de reglas— y los
    /// indicadores de integridad de la evidencia). La regresión TS
    /// `src/lib/__tests__/guidedSetup.golden.test.ts` lo valida con su guarda.
    /// Valores deterministas (ficticios): el golden fija la FORMA del
    /// contrato, no valores de una máquina real.
    #[test]
    fn el_contrato_de_diagnóstico_deja_un_golden_para_la_interfaz() {
        let dto = ManagedRunDiagnosticsDto {
            generation: 4,
            findings: vec![Diagnostic {
                code: crate::processes::diagnostics::DiagnosticCode::PortInUse,
                severity: crate::processes::diagnostics::DiagnosticSeverity::Error,
                title: UiText::new("diagnosis.title.portInUse"),
                observation: UiText::new("diagnosis.observation.portInUse"),
                possible_cause: UiText::new("diagnosis.possibleCause.portInUse"),
                recommendation: UiText::new("diagnosis.recommendation.portInUse"),
                generation: 4,
                evidence: vec![12, 13],
                evidence_total: 2,
                evidence_incomplete: false,
            }],
            records_analyzed: 30,
            records_in_buffer: 30,
            snapshot_capped: false,
            buffer_discontinuity: false,
            dropped_records: 0,
            cleared_records: 0,
            truncated_records: 0,
        };
        crate::engines::golden::assert_golden("managed_run_diagnostics", &dto);
    }

    // ── T1.7B: últimas líneas reales de la ejecución gestionada ───────────

    /// Las líneas REALES viajan tal cual las conserva el buffer (texto ya
    /// saneado y redactado por la propia capa de registros), en orden de
    /// inserción y acotadas por el límite pedido: lo que se corta se DECLARA
    /// (`snapshotCapped`), nunca se oculta.
    #[test]
    fn las_lineas_reales_llegan_saneadas_y_acotadas() {
        let supervisor = Supervisor::new(test_config());
        {
            let buffer = supervisor.log_buffer();
            let mut buffer = buffer.lock().unwrap_or_else(|p| p.into_inner());
            for i in 0..5 {
                buffer.push(
                    0,
                    crate::processes::logs::LogSource::Stderr,
                    &format!("línea {i}"),
                );
            }
        }
        // Límite por defecto: caben las cinco (sin corte).
        let dto = query_managed_run_logs(&supervisor, None);
        assert_eq!(dto.generation, 0);
        assert_eq!(dto.records.len(), 5);
        assert_eq!(dto.records_in_buffer, 5);
        assert!(!dto.snapshot_capped);
        assert!(!dto.buffer_discontinuity);
        assert_eq!(dto.records[0].message, "línea 0");
        assert_eq!(dto.records[4].message, "línea 4");
        // Límite explícito pequeño: llegan las MÁS recientes y el corte se
        // declara.
        let dto = query_managed_run_logs(&supervisor, Some(2));
        assert_eq!(dto.records.len(), 2);
        assert_eq!(dto.records_in_buffer, 5, "el total presente no se oculta");
        assert!(dto.snapshot_capped, "el corte se declara");
        assert_eq!(dto.records[0].message, "línea 3");
        assert_eq!(dto.records[1].message, "línea 4");
    }

    /// Sin ejecución alguna (generación 0, buffer vacío) no hay líneas que
    /// enseñar: se declara vacío, jamás «sin nada que declarar».
    #[test]
    fn sin_ejecucion_no_hay_lineas_que_ensenar() {
        let supervisor = Supervisor::new(test_config());
        let dto = query_managed_run_logs(&supervisor, None);
        assert_eq!(dto.generation, 0);
        assert!(dto.records.is_empty());
        assert_eq!(dto.records_in_buffer, 0);
        assert!(!dto.snapshot_capped);
        assert!(!dto.buffer_discontinuity);
        assert_eq!(dto.dropped_records, 0);
        assert_eq!(dto.cleared_records, 0);
        assert_eq!(dto.truncated_records, 0);
    }

    /// Las pérdidas del buffer (limpiezas) se DECLARAN en el contrato: la
    /// ausencia de líneas no permite afirmar que el motor no dijo nada.
    #[test]
    fn las_perdidas_del_buffer_se_declaran() {
        let supervisor = Supervisor::new(test_config());
        {
            let buffer = supervisor.log_buffer();
            let mut buffer = buffer.lock().unwrap_or_else(|p| p.into_inner());
            buffer.push(0, crate::processes::logs::LogSource::Stdout, "primera");
            buffer.clear();
        }
        let dto = query_managed_run_logs(&supervisor, None);
        assert!(dto.records.is_empty());
        assert!(dto.buffer_discontinuity, "la limpieza se declara");
        assert_eq!(dto.cleared_records, 1);
    }

    /// La serialización JSON del contrato usa `camelCase` y los registros
    /// viajan con sus campos reales (`sequence`, `timestampMs`,
    /// `generation`, `source`, `severity`, `message`, `truncated`).
    #[test]
    fn las_lineas_reales_serializan_en_camel_case() {
        let dto = ManagedRunLogsDto {
            generation: 2,
            records: vec![crate::processes::logs::LogRecord {
                sequence: 9,
                timestamp_ms: 1_700_000_000_000,
                generation: 2,
                source: crate::processes::logs::LogSource::Stderr,
                severity: crate::processes::logs::LogSeverity::Error,
                message: "fallo real de prueba".to_string(),
                truncated: false,
            }],
            records_in_buffer: 1,
            snapshot_capped: false,
            buffer_discontinuity: false,
            dropped_records: 0,
            cleared_records: 0,
            truncated_records: 0,
        };
        let json: serde_json::Value = serde_json::to_value(&dto).expect("serialización");
        let obj = json.as_object().expect("objeto");
        for key in [
            "generation",
            "records",
            "recordsInBuffer",
            "snapshotCapped",
            "bufferDiscontinuity",
            "droppedRecords",
            "clearedRecords",
            "truncatedRecords",
        ] {
            assert!(obj.contains_key(key), "falta clave {key}");
        }
        let record = &json["records"][0];
        for key in [
            "sequence",
            "timestampMs",
            "generation",
            "source",
            "severity",
            "message",
            "truncated",
        ] {
            assert!(
                record.as_object().expect("registro").contains_key(key),
                "falta {key}"
            );
        }
        assert_eq!(record["source"], "stderr");
        assert_eq!(record["severity"], "error");
    }

    // ── 2. Serialización y coherencia de estados ──────────────────────────

    /// Los cinco estados se traducen a los cinco códigos cerrados, y `active`
    /// vale `true` exactamente en `starting`, `ready` y `stopping`.
    #[test]
    fn todos_los_estados_serializan_coherentes() {
        let cases = [
            (SupervisorState::Stopped, "stopped", false),
            (SupervisorState::Starting, "starting", true),
            (SupervisorState::Ready, "ready", true),
            (SupervisorState::Stopping, "stopping", true),
            (SupervisorState::Error, "error", false),
        ];
        for (state, code, active) in cases {
            let dto = SupervisorStatusDto::from_status(&full_status(state));
            assert_eq!(dto.state, code, "estado {state:?}");
            assert_eq!(dto.active, active, "estado {state:?}");
            // El resto de campos viajan sin alteraciones para cualquier
            // estado: la traducción no pierde información.
            assert_eq!(dto.generation, 7);
            assert_eq!(dto.pid, Some(4242));
            assert_eq!(dto.exit_code, Some(3));
            assert_eq!(dto.uptime_ms, Some(12_345));
            assert_eq!(dto.last_error, Some("error de prueba".into()));
            assert_eq!(dto.profile_id.as_deref(), Some("perfil-de-prueba"));
            assert_eq!(dto.start_requests, 4);
            assert_eq!(dto.stop_requests, 2);
            assert_eq!(dto.restart_requests, 1);
            assert_eq!(dto.ready_count, 2);
            assert_eq!(dto.unexpected_terminations, 1);
        }
    }

    /// En `stopping` no hay PID (el proceso ya se retiró del estado), pero la
    /// ejecución sigue activa: el frontend no puede leer `pid == null` como
    /// «sin actividad».
    #[test]
    fn stopping_activo_sin_pid() {
        let mut status = full_status(SupervisorState::Stopping);
        status.pid = None;
        let dto = SupervisorStatusDto::from_status(&status);
        assert_eq!(dto.state, "stopping");
        assert!(dto.active);
        assert_eq!(dto.pid, None);
    }

    // ── 3. Consultas concurrentes ─────────────────────────────────────────

    /// Numerosos hilos consultan el estado simultáneamente (el patrón real
    /// cuando el frontend refresca mientras los vigilantes publican): todas
    /// las respuestas son válidas, consistentes entre sí, y la consulta
    /// termina (el mutex del estado nunca se sostiene en trabajo lento).
    #[test]
    fn consultas_concurrentes() {
        let supervisor = Arc::new(Supervisor::new(test_config()));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let supervisor = Arc::clone(&supervisor);
            handles.push(
                thread::Builder::new()
                    .name("ipc-status-concurrent".to_string())
                    .spawn(move || {
                        let mut snapshots = 0usize;
                        for _ in 0..50 {
                            let dto = SupervisorStatusDto::from_status(&supervisor.status());
                            // Supervisor jamás arrancado en este test: toda
                            // respuesta debe ser la de reposo.
                            assert_eq!(dto.state, "stopped");
                            assert!(!dto.active);
                            assert_eq!(dto.generation, 0);
                            snapshots += 1;
                        }
                        snapshots
                    })
                    .expect("hilo de prueba"),
            );
        }
        let total: usize = handles.into_iter().map(|h| h.join().expect("hilo")).sum();
        assert_eq!(total, 8 * 50);
    }

    // ── 4. Propagación de errores ─────────────────────────────────────────

    /// Cada variante de `SupervisorError` se traduce a un `code` estable y un
    /// mensaje legible; el detalle de `SpawnFailed` se conserva.
    #[test]
    fn errores_traducidos_a_codigos_estables() {
        let cases = [
            (
                SupervisorError::AlreadyActive,
                "alreadyActive",
                "supervisor.error.alreadyActive",
            ),
            (
                SupervisorError::SpawnFailed("el ejecutable no existe".into()),
                "spawnFailed",
                "el ejecutable no existe",
            ),
            (
                SupervisorError::StoppedDuringStart,
                "stoppedDuringStart",
                "supervisor.error.stoppedDuringStart",
            ),
        ];
        for (error, code, fragment) in cases {
            let dto = SupervisorCommandError::from(error.clone());
            assert_eq!(dto.code, code);
            assert!(
                dto.message.has(fragment) || dto.message.carries(fragment),
                "mensaje de {code} inesperado: {}",
                dto.message
            );
        }
    }

    /// Un arranque rechazado por la capa nativa deja constancia visible en el
    /// estado (viaja como `lastError` del DTO, no solo como respuesta del
    /// comando) y el JSON del error estructurado usa `camelCase`.
    #[test]
    fn error_de_arranque_se_propaga_al_estado() {
        let supervisor = Supervisor::new(test_config());
        // Ejecutable absoluto inexistente: la capa nativa rechaza antes de
        // crear nada (no se lanza ningún proceso real en este test).
        let options = crate::processes::SpawnOptions::new(PathBuf::from(
            "C:\\Windows\\no-existe-law-ipc-test.exe",
        ));
        let probe = Arc::new(FnProbe(|_| true)); // sonda trivial: nunca se consulta
        let error = supervisor
            .start(&options, probe)
            .expect_err("el arranque debe rechazarse");
        assert!(
            matches!(error, SupervisorError::SpawnFailed(_)),
            "fallo inesperado: {error:?}"
        );

        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "error");
        assert!(!dto.active, "Error no es una ejecución en curso");
        assert_eq!(dto.generation, 1, "la reserva fallida consume generación");
        assert_eq!(dto.pid, None, "nunca existió proceso");
        assert_eq!(dto.start_requests, 1);
        let last_error = dto.last_error.expect("el fallo debe quedar registrado");
        assert!(!last_error.code.is_empty());

        // `stop` desde `Error` cierra el ciclo a `stopped` (transición del
        // contrato del supervisor), y el DTO lo refleja.
        supervisor.stop();
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.generation, 2);

        // El error estructurado también es serializable en camelCase.
        let json = serde_json::to_value(SupervisorCommandError::from(error)).expect("json");
        assert!(json.as_object().unwrap().contains_key("code"));
        assert!(json.as_object().unwrap().contains_key("message"));
    }

    /// Sonda trivial para el test anterior (no se llega a consultar).
    struct FnProbe<F: Fn(u32) -> bool + Send + Sync>(F);
    impl<F: Fn(u32) -> bool + Send + Sync + 'static> crate::processes::ReadinessProbe for FnProbe<F> {
        fn is_ready(&self, pid: u32, _job: &crate::processes::JobHandle) -> bool {
            (self.0)(pid)
        }
    }

    // ── 5. Separación motores externos / gestionados ──────────────────────

    /// El contrato del DTO no admite campos de URL ni de puerto: todo lo que
    /// describe es un proceso bajo Job Object propio. Un motor externo (Basalt
    /// en un puerto) solo puede consultarse por `engines::engine_check`.
    #[test]
    fn contrato_no_exposa_campos_de_motor_externo() {
        let dto = SupervisorStatusDto::from_status(&full_status(SupervisorState::Ready));
        let json = serde_json::to_value(&dto).expect("serialización");
        let object = json.as_object().unwrap();
        for forbidden in ["url", "port", "commandLine", "exePath", "args", "ownedBy"] {
            assert!(
                !object.contains_key(forbidden),
                "el contrato no debe contener {forbidden}"
            );
        }
    }

    /// Un PID ajeno nunca puede poblar el DTO: la única vía de `pid` es el
    /// proceso poseído por este supervisor (no existe API de adopción). Lo
    /// comprueba el ciclo de vida completo: antes de arrancar nada el PID es
    /// `None` pese a que en el sistema haya muchos procesos vivos (el propio
    /// TEST y cualquier motor del usuario).
    #[test]
    fn pid_ajeno_nunca_aparece() {
        let supervisor = Supervisor::new(test_config());
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.pid, None);
        assert!(!dto.active);
        // Tras un Drop sin arranque, sigue sin haber nada gestionado y el
        // contador de drenajes lo confirma (ningún hilo huérfano).
        assert_eq!(supervisor.capture_drains_in_flight(), 0);
    }

    // ── 6. Ciclo de vida del supervisor ───────────────────────────────────

    /// Ciclo de vida mínimo observable sin procesos reales: `Stopped` →
    /// (arranque rechazado) → `Error` → `stop` → `Stopped`; el contador de
    /// drenajes vuelve a 0 y ningún arranque posterior queda colgado.
    #[test]
    fn ciclo_de_vida_sin_procesos_reales() {
        let supervisor = Arc::new(Supervisor::new(test_config()));

        // Estado inicial.
        assert_eq!(supervisor.status().state, SupervisorState::Stopped);

        // Parada idempotente sobre supervisor en reposo: no inventa actividad.
        supervisor.stop();
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.generation, 0);
        assert_eq!(dto.stop_requests, 0, "una parada sin nada vivo no cuenta");

        // Arranque rechazado (ejecutable inexistente): pasa a Error sin
        // dejar proceso ni lectores.
        let options = crate::processes::SpawnOptions::new(PathBuf::from(
            "C:\\Windows\\no-existe-law-ipc-lifecycle.exe",
        ));
        let probe = Arc::new(FnProbe(|_| true));
        assert!(supervisor.start(&options, probe).is_err());
        assert_eq!(supervisor.capture_drains_in_flight(), 0);
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "error");
        assert!(!dto.active);

        // Cierre del ciclo.
        supervisor.stop();
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.stop_requests, 1);
        assert_eq!(supervisor.capture_drains_in_flight(), 0);
    }

    // ── 7. Preflight de arranque desde perfil (Fase 2.1E.2B) ──────────────
    //
    // Toda la superficie de control se prueba aquí sobre las funciones reales
    // del comando (`build_launch_plan` + APIs etiquetadas del supervisor), sin
    // montar una app Tauri: los comandos async solo añaden el passthrough por
    // `spawn_blocking`. Ninguna prueba lanza Basalt real ni toca el 8081: los
    // procesos son siempre el auxiliar de este binario, y los puertos,
    // efímeros.

    use std::net::TcpListener;
    use std::time::Instant;

    use crate::engines::config::{EngineProfile, ExpertCache, GpuSelection, KvCache};
    use crate::engines::http::test_server::spawn as spawn_test_server;
    use crate::engines::probe::BasaltReadinessProbe;
    use crate::engines::store::ProfileStore;
    use crate::processes::ReadinessProbe;
    use crate::processes::windows::tests as wtests;

    /// Config para pruebas que dejan ejecuciones vivas un rato (el auxiliar
    /// duerme; la sonda trivial responde `false`). Tiempo de disponibilidad
    /// largo a propósito: así el estado observable es `starting`, no un `error`
    /// por caducidad que enmascararía el escenario probado.
    fn live_config() -> SupervisorConfig {
        SupervisorConfig {
            ready_timeout: Duration::from_secs(8),
            poll_interval: Duration::from_millis(40),
            monitor_interval: Duration::from_millis(80),
            stop_timeout: Duration::from_millis(500),
        }
    }

    /// Config para integraciones con sonda real sobre auxiliares: lanzar el
    /// binario de pruebas, que lance a su vez al listener y que este enlance
    /// tarda más que las sondas triviales de las demás pruebas; el margen de
    /// disponibilidad debe cubrir el arranque completo del árbol.
    fn boot_config() -> SupervisorConfig {
        SupervisorConfig {
            ready_timeout: Duration::from_secs(20),
            poll_interval: Duration::from_millis(100),
            monitor_interval: Duration::from_millis(80),
            stop_timeout: Duration::from_millis(500),
        }
    }

    /// Config con caducidad de disponibilidad corta (escenario de puerto
    /// robado tras el preflight: hay que ver el `error` rápido).
    fn timeout_config() -> SupervisorConfig {
        SupervisorConfig {
            ready_timeout: Duration::from_millis(1_200),
            poll_interval: Duration::from_millis(40),
            monitor_interval: Duration::from_millis(80),
            stop_timeout: Duration::from_millis(500),
        }
    }

    /// Espera acotada a un estado concreto; devuelve el estado alcanzado.
    fn wait_state(sup: &Supervisor, target: SupervisorState, limit: Duration) -> SupervisorState {
        let start = Instant::now();
        loop {
            let state = sup.status().state;
            if state == target || start.elapsed() >= limit {
                return state;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Espera a que el servicio simulado abra su puerto: con la sonda trivial,
    /// «listo» no lo garantiza y la consulta podía llegar antes.
    fn wait_listening(port: u16) {
        let start = Instant::now();
        while tcp_listen_pids(port).expect("tabla TCP").is_empty() {
            assert!(start.elapsed() < Duration::from_secs(10), "nadie escucha");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Puerto TCP libre efímero: se reserva con un bind y se suelta. Nunca es
    /// 8081 (el puerto de desarrollo queda fuera de toda prueba).
    fn free_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind efímero");
        let port = listener.local_addr().expect("dirección").port();
        drop(listener);
        assert_ne!(port, 8081, "el azar dio el puerto de Basalt; reintentar");
        port
    }

    /// Ficheros ficticios del «motor» y del «modelo» en un directorio de
    /// prueba: el preflight solo exige que existan como archivo. Nunca se
    /// ejecutan.
    fn make_stubs(dir: &wtests::TestDir) -> (PathBuf, PathBuf, PathBuf) {
        let exe = dir.path().join("basalt.exe");
        let model = dir.path().join("modelo.basalt");
        let python = dir.path().join("python.exe");
        for path in [&exe, &model, &python] {
            std::fs::write(path, b"stub de prueba, nunca ejecutado").expect("crear stub");
        }
        (exe, model, python)
    }

    /// Perfil lógico válido (pasa `config::validate`) con las rutas dadas.
    fn draft(id: &str, exe: PathBuf, model: PathBuf, python: PathBuf, port: u16) -> EngineProfile {
        EngineProfile {
            id: id.to_string(),
            name: format!("Perfil {id}"),
            exe_path: exe,
            python_path: Some(python),
            model_path: model,
            port,
            max_context: 8_192,
            gpu: GpuSelection::Auto,
            gpu_mode: None,
            gpu_share: Vec::new(),
            peer_reserve_mib: 128,
            kv: KvCache::Fp16,
            kv_resident: 0,
            expert_cache: ExpertCache::Auto,
            vram_reserve_mib: 1_024,
            ram_reserve_mib: 2_048,
            resident_experts: false,
            parallel: 1,
            slot_full_context: false,
            ple_io: None,
            tuning: Default::default(),
        }
    }

    /// Almacén de perfiles sobre el directorio de prueba.
    fn test_store(dir: &wtests::TestDir) -> ProfileStore {
        ProfileStore::new(dir.path().join("profiles"))
    }

    /// Guarda un perfil de prueba completo y devuelve su id.
    fn save_profile(store: &ProfileStore, dir: &wtests::TestDir, id: &str) -> String {
        let (exe, model, python) = make_stubs(dir);
        let profile = draft(id, exe, model, python, free_port());
        store
            .create(&profile)
            .unwrap_or_else(|e| panic!("no se pudo crear el perfil {id}: {e}"));
        id.to_string()
    }

    /// Con «recordar expertos» el motor recibe dónde guardar su mapa, dentro
    /// de lo que ForJalAI guarda del perfil; al borrarlo se va con él.
    #[test]
    fn el_mapa_de_expertos_se_guarda_con_el_perfil() {
        let dir = wtests::TestDir::new("ipc-mapa");
        let store = test_store(&dir);
        let id = save_profile(&store, &dir, "con-mapa");
        let model = dir.path().join("Qwen3.8-FN-NVFP4-DQ6_K.basalt");
        std::fs::write(&model, b"stub").expect("modelo ficticio");
        let mut profile = store.get(&id).expect("perfil").profile;
        profile.model_path = model.clone();
        profile.tuning.insert("learnExperts".into(), true.into());
        store.update(&profile).expect("guardar");

        let plan = build_launch_plan(&store, &id, true).expect("plan");
        let map = tuning::learned_map(&store.launch_dir(&id), &model);
        assert!(plan.options.args.ends_with(&[
            "--expert-profile-save".to_string(),
            map.to_string_lossy().into_owned(),
            "--expert-profile-save-every".to_string(),
            "1".to_string(),
        ]));
        assert!(store.launch_dir(&id).is_dir());
        store.delete(&id).expect("borrar");
        assert!(!store.launch_dir(&id).exists());
    }

    /// Preflight válido para un perfil recién guardado: sirve para afirmar
    /// sobre el plan construido (programa, puerto, argumentos).
    #[test]
    fn plan_valido_desde_perfil_guardado() {
        let dir = wtests::TestDir::new("ipc-plan");
        let store = test_store(&dir);
        let id = save_profile(&store, &dir, "plan-ok");

        let plan = build_launch_plan(&store, &id, true).expect("el plan debe construirse");

        assert_eq!(plan.profile_id, id);
        assert!(plan.port >= 1024);
        // El programa es el exe del perfil (resuelto en Rust, no del frontend).
        assert_eq!(plan.options.program, dir.path().join("basalt.exe"));
        assert!(plan.options.hide_window, "nunca consolas de motor");
        assert_eq!(
            plan.options.working_dir.as_deref(),
            Some(dir.path()),
            "el CWD del motor es su carpeta de instalación"
        );
        // Argumentos construidos por `config::build_args`: verbo, modelo,
        // Python, y SIEMPRE loopback en el puerto del perfil.
        let args = plan.options.args.join(" ");
        assert!(args.starts_with("serve "));
        assert!(args.contains("--host 127.0.0.1"));
        assert!(args.contains(&format!("--port {}", plan.port)));
        assert!(args.contains("--python"));
        // Ninguna otra dirección puede aparecer: el host lo fijó Rust.
        assert!(!args.contains("0.0.0.0"));
    }

    #[test]
    fn perfil_inexistente_se_rechaza_sin_tocar_nada() {
        let dir = wtests::TestDir::new("ipc-404");
        let store = test_store(&dir);
        let error = build_launch_plan(&store, "no-existe", true).expect_err("el perfil no existe");
        assert_eq!(error.code, "profileNotFound");
        assert!(!error.message.code.is_empty());
    }

    #[test]
    fn perfil_logicamente_invalido_invalid_profile() {
        // El perfil se guarda válido y luego se corrompe SU archivo a mano
        // (única vía de tener en el almacén un perfil que `validate` rechaza:
        // `save`/`create` nunca aceptarían uno inválido). Simula un perfil
        // manipulado tras guardarlo: el preflight debe rechazarlo.
        let dir = wtests::TestDir::new("ipc-invalid");
        let store = test_store(&dir);
        let id = save_profile(&store, &dir, "invalido");
        let path = dir.path().join("profiles").join(format!("{id}.json"));
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("leer perfil"))
                .expect("parsear perfil");
        json["profile"]["port"] = serde_json::Value::from(80u32);
        std::fs::write(&path, serde_json::to_string(&json).expect("serializar"))
            .expect("escribir perfil");

        let error =
            build_launch_plan(&store, &id, true).expect_err("el perfil manipulado debe fallar");
        assert_eq!(error.code, "invalidProfile");
        assert_eq!(
            error
                .issues
                .iter()
                .map(|i| i.code.as_str())
                .collect::<Vec<_>>(),
            vec!["portTooLow"]
        );
    }

    #[test]
    fn rutas_inexistentes_paths_invalid() {
        let dir = wtests::TestDir::new("ipc-paths");
        let store = test_store(&dir);
        let id = save_profile(&store, &dir, "rutas-muertas");
        // «Borramos» el motor y el modelo tras guardar: perfiles de hace
        // semanas apuntando a rutas ya inexistentes.
        std::fs::remove_file(dir.path().join("basalt.exe")).expect("borrar exe");
        std::fs::remove_file(dir.path().join("modelo.basalt")).expect("borrar modelo");

        let error =
            build_launch_plan(&store, &id, true).expect_err("las rutas muertas deben rechazarse");
        assert_eq!(error.code, "pathsInvalid");
        let fields: Vec<&str> = error.issues.iter().map(|i| i.field.as_str()).collect();
        assert!(fields.contains(&"exePath"), "hallazgos: {fields:?}");
        assert!(fields.contains(&"modelPath"), "hallazgos: {fields:?}");
    }

    #[test]
    fn puerto_ocupado_no_lanza_nada_y_respeta_al_ajeno() {
        let dir = wtests::TestDir::new("ipc-port");
        let store = test_store(&dir);
        // Un tercero escucha ya en el puerto (proceso AJENO a cualquier
        // supervisor de esta prueba): representado por un listener propio.
        let third = TcpListener::bind("127.0.0.1:0").expect("bind del tercero");
        let port = third.local_addr().expect("dirección").port();
        let (exe, model, python) = make_stubs(&dir);
        store
            .create(&draft("puerto-ocupado", exe, model, python, port))
            .expect("crear perfil en el puerto ocupado");

        let error = build_launch_plan(&store, "puerto-ocupado", true)
            .expect_err("el puerto ocupado debe rechazarse antes de crear nada");
        assert_eq!(error.code, "portOccupied");

        // Prueba de protección del proceso externo: el tercero sigue vivo y
        // sigue siendo el dueño del puerto. La app no abrió, cerró ni tocó su
        // socket: solo leyó la tabla TCP del kernel.
        let owners = tcp_listen_pids(port).expect("tabla TCP");
        assert!(
            owners.contains(&std::process::id()),
            "el listener ajeno a la app (aquí, del proceso de prueba) sigue dueño del puerto"
        );
        assert!(
            third.local_addr().is_ok(),
            "el socket del tercero sigue vivo"
        );
    }

    #[test]
    fn preflight_de_reinicio_tolera_puerto_en_uso() {
        // Durante un reinicio, el puerto lo posee legítimamente la ejecución
        // en curso; el preflight de `restart` se llama sin comprobarlo (la
        // liberación es parte del propio reinicio). Aquí el «dueño» es el
        // listener de prueba.
        let dir = wtests::TestDir::new("ipc-restart-port");
        let store = test_store(&dir);
        let held = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = held.local_addr().expect("dirección").port();
        let (exe, model, python) = make_stubs(&dir);
        store
            .create(&draft("reinicio-puerto", exe, model, python, port))
            .expect("crear perfil");

        let plan = build_launch_plan(&store, "reinicio-puerto", false)
            .expect("el preflight de reinicio no exige puerto libre");
        assert_eq!(plan.port, port);
    }

    #[test]
    fn errores_de_store_y_argumentos_mapeados() {
        // Del store: códigos estables propagados.
        let error = SupervisorCommandError::from(StoreError::ProfileNotFound("x".into()));
        assert_eq!(error.code, "profileNotFound");
        let error = SupervisorCommandError::from(StoreError::TooLarge);
        assert_eq!(error.code, "tooLarge");
        assert!(error.issues.is_empty());
        // De perfiles inválidos del store: viajan los hallazgos.
        let issue = ValidationIssue {
            field: "port".into(),
            code: "portTooLow".into(),
            message: "puerto bajo".into(),
            severity: crate::engines::config::Severity::Error,
        };
        let error = SupervisorCommandError::from(StoreError::InvalidProfile(vec![issue.clone()]));
        assert_eq!(error.code, "invalidProfile");
        assert_eq!(error.issues, vec![issue]);
        // De la construcción de argumentos: unificado con `invalidProfile`.
        let error = SupervisorCommandError::from(BuildArgsError {
            issues: vec![ValidationIssue {
                field: "pythonPath".into(),
                code: "pythonNotDetected".into(),
                message: "sin python".into(),
                severity: crate::engines::config::Severity::Error,
            }],
        });
        assert_eq!(error.code, "invalidProfile");
        assert_eq!(error.issues.len(), 1);
        // Serialización: `issues` se omite cuando está vacío (contrato
        // mínimo) y viaja cuando aporta información.
        let json =
            serde_json::to_value(SupervisorCommandError::from(StoreError::Io)).expect("json");
        assert!(!json.as_object().unwrap().contains_key("issues"));
        let json = serde_json::to_value(SupervisorCommandError::new(
            "pathsInvalid",
            "sin exe".into(),
            vec![ValidationIssue {
                field: "exePath".into(),
                code: "exePathMissing".into(),
                message: "no existe".into(),
                severity: crate::engines::config::Severity::Error,
            }],
        ))
        .expect("json");
        assert!(json.as_object().unwrap().contains_key("issues"));
    }

    // ── 8. Ciclo de vida etiquetado con procesos reales (auxiliares) ──────

    /// Arranque etiquetado aceptado publica `profileId` en el estado y un
    /// segundo arranque se rechaza sin lanzar un segundo proceso; la parada
    /// devuelve `profileId` a `None` (nunca describe ejecuciones cerradas).
    #[test]
    fn arranque_duplicado_y_etiqueta_del_perfil() {
        let supervisor = Supervisor::new(live_config());
        let options = wtests::helper_options(wtests::MODE_SLEEP, &["6"]);
        let probe = Arc::new(FnProbe(|_| false));

        supervisor
            .start_captured_labeled(
                &options,
                probe.clone(),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("el primer arranque debe aceptarse");
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "starting");
        assert!(dto.active);
        assert_eq!(dto.profile_id.as_deref(), Some("perfil-A"));

        // Duplicado: rechazado, y la etiqueta vigente no cambia.
        let error = supervisor
            .start_captured_labeled(
                &options,
                probe,
                CaptureConfig::default(),
                Some(managed_launch("perfil-B")),
            )
            .expect_err("no puede haber dos ejecuciones");
        assert_eq!(SupervisorCommandError::from(error).code, "alreadyActive");
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.profile_id.as_deref(), Some("perfil-A"));
        assert_eq!(dto.start_requests, 1, "el rechazo no cuenta");

        supervisor.stop();
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "stopped");
        assert!(!dto.active);
        assert_eq!(dto.profile_id, None, "la parada limpia la etiqueta");
        assert_eq!(supervisor.capture_drains_in_flight(), 0);
    }

    /// Parada pedida durante el arranque (el auxiliar duerme y la sonda nunca
    /// dice «listo»): la ejecución se cierra por completo — estado `stopped`,
    /// sin PID, etiqueta limpia y drenajes terminados.
    #[test]
    fn parada_durante_arranque_cierra_todo() {
        let supervisor = Supervisor::new(live_config());
        let options = wtests::helper_options(wtests::MODE_SLEEP, &["20"]);
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| false)),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("arranque");
        assert_eq!(supervisor.status().state, SupervisorState::Starting);

        supervisor.stop();
        let state = wait_state(
            &supervisor,
            SupervisorState::Stopped,
            Duration::from_secs(10),
        );
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(state, SupervisorState::Stopped, "DTO: {dto:?}");
        assert_eq!(dto.pid, None);
        assert_eq!(dto.profile_id, None);
        assert_eq!(supervisor.capture_drains_in_flight(), 0);
    }

    /// Escenario clave de protección de procesos ajenos: el puerto estaba
    /// libre en el preflight, pero entre medias un tercero lo tomó. El motor
    /// gestionado (aquí, el auxiliar) nunca pudo escuchar: la sonda
    /// [`BasaltReadinessProbe`] verifica titularidad del puerto sobre el PID
    /// gestionado, así que JAMÁS afirma disponibilidad, la ejecución caduca a
    /// `error` y el proceso propio es terminado. El tercero conserva su socket.
    #[test]
    fn puerto_robado_tras_preflight_nunca_es_ready_y_se_limpia() {
        let _guard = wtests::tree_guard();
        // Tercero: listener que mantiene el puerto mientras dura la prueba.
        let third = TcpListener::bind("127.0.0.1:0").expect("bind del tercero");
        let port = third.local_addr().expect("dirección").port();

        let supervisor = Supervisor::new(timeout_config());
        let options = wtests::helper_options(wtests::MODE_SLEEP, &["30"]);
        let probe = Arc::new(BasaltReadinessProbe { port });
        supervisor
            .start_captured_labeled(
                &options,
                probe,
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("el auxiliar arranca (es el proceso gestionado)");
        let managed_pid = supervisor.status().pid.expect("PID gestionado");

        // Caducidad de disponibilidad: `ready_timeout` + margen de sondas.
        let state = wait_state(&supervisor, SupervisorState::Error, Duration::from_secs(12));
        assert_eq!(
            state,
            SupervisorState::Error,
            "el puerto nunca fue del gestionado"
        );
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "error");
        assert_eq!(
            dto.pid, None,
            "el proceso gestionado fue terminado por el vigilante"
        );
        assert!(dto.last_error.is_some());
        assert_eq!(dto.ready_count, 0, "jamás se declaró listo");

        // El auxiliar (proceso propio) murió con su job; el tercero intacto.
        assert!(
            wtests::wait_pid_gone(managed_pid, Duration::from_secs(10)),
            "el proceso gestionado quedó huérfano"
        );
        let owners = tcp_listen_pids(port).expect("tabla TCP");
        assert!(
            owners.contains(&std::process::id()),
            "el tercero sigue dueño del puerto tras el fallo"
        );
    }

    /// Integración supervisor + sonda real (Fase 2.1E.2B.1): cuando el socket
    /// lo posee un HIJO DIRECTO del proceso gestionado —el caso real de Basalt
    /// delegando su HTTP en un hijo Python— la ejecución llega a `Ready` de
    /// verdad. Al parar, el Job Object barre el árbol completo: principal e
    /// hijo listener.
    #[test]
    fn sonda_acepta_titularidad_de_hijo_y_llega_a_ready_integrado() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("ipc-child-ready");
        let portfile = dir.path().join("port.txt");
        let childpidfile = dir.path().join("child.txt");
        // El perfil real ya conoce el puerto antes de lanzar el motor, así que
        // la sonda puede construirse con él: se reserva uno efímero y se pasa
        // como puerto fijo al listener del hijo.
        let port = free_port();
        let options = wtests::helper_options(
            wtests::MODE_LISTEN_CHILD,
            &[
                &portfile.to_string_lossy(),
                &childpidfile.to_string_lossy(),
                "basalt",
                &port.to_string(),
            ],
        );
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(BasaltReadinessProbe { port }),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("el auxiliar arranca");
        let managed_pid = supervisor.status().pid.expect("PID gestionado");

        // El hijo directo publica su PID y enlaza el puerto reservado: desde
        // ese instante el socket lo posee un miembro del Job Object, no el
        // proceso gestionado.
        let child_pid = wtests::wait_u32_file(&childpidfile, Duration::from_secs(15));
        assert_ne!(child_pid, managed_pid, "el listener es un proceso distinto");
        assert_eq!(
            wtests::wait_u32_file(&portfile, Duration::from_secs(15)) as u16,
            port,
            "el hijo enlazó el puerto reservado"
        );

        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20));
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(state, SupervisorState::Ready, "DTO: {dto:?}");
        assert_eq!(dto.pid, Some(managed_pid));
        assert!(dto.last_error.is_none(), "sin errores de sonda: {dto:?}");
        assert_eq!(dto.ready_count, 1, "se declaró listo exactamente una vez");

        supervisor.stop();
        let state = wait_state(
            &supervisor,
            SupervisorState::Stopped,
            Duration::from_secs(10),
        );
        assert_eq!(state, SupervisorState::Stopped);
        // El barrido del job no distingue generaciones: principal y listener.
        assert!(
            wtests::wait_pid_gone(managed_pid, Duration::from_secs(10)),
            "el proceso gestionado quedó huérfano"
        );
        assert!(
            wtests::wait_pid_gone(child_pid, Duration::from_secs(10)),
            "el hijo listener quedó huérfano"
        );
    }

    /// Cancelación durante el arranque con la sonda REAL (Fase 2.1E.2B.1): el
    /// puerto sí es del árbol gestionado, pero el servicio que responde no es
    /// Basalt, así que la ejecución nunca llega a `Ready`. Pararla en pleno
    /// `Starting` cierra todo (estado `stopped`, sin PID, etiqueta limpia) y
    /// el job barre el árbol completo, principal e hijo listener.
    #[test]
    fn parada_con_sonda_real_during_arranque_cierra_arbol() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("ipc-child-cancel");
        let portfile = dir.path().join("port.txt");
        let childpidfile = dir.path().join("child.txt");
        let port = free_port();
        let options = wtests::helper_options(
            wtests::MODE_LISTEN_CHILD,
            &[
                &portfile.to_string_lossy(),
                &childpidfile.to_string_lossy(),
                "other",
                &port.to_string(),
            ],
        );
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(BasaltReadinessProbe { port }),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("el auxiliar arranca");
        let managed_pid = supervisor.status().pid.expect("PID gestionado");
        let child_pid = wtests::wait_u32_file(&childpidfile, Duration::from_secs(15));
        wtests::wait_u32_file(&portfile, Duration::from_secs(15));

        // Con el servicio escuchando ya, la sonda sigue sin dar `Ready`: la
        // identidad no es Basalt. Y seguimos en `Starting`, cancelable.
        thread::sleep(Duration::from_millis(600));
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "starting", "DTO: {dto:?}");

        supervisor.stop();
        let state = wait_state(
            &supervisor,
            SupervisorState::Stopped,
            Duration::from_secs(10),
        );
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(state, SupervisorState::Stopped, "DTO: {dto:?}");
        assert_eq!(dto.pid, None);
        assert_eq!(dto.profile_id, None);
        assert_eq!(dto.ready_count, 0, "jamás se declaró listo");
        assert!(
            wtests::wait_pid_gone(managed_pid, Duration::from_secs(10)),
            "el proceso gestionado quedó huérfano"
        );
        assert!(
            wtests::wait_pid_gone(child_pid, Duration::from_secs(10)),
            "el hijo listener quedó huérfano"
        );
    }

    /// La sonda de disponibilidad no se fía de que «algo responda» en el
    /// puerto: si el dueño del socket no es miembro del Job Object de la
    /// ejecución, nunca dice «listo», aunque la respuesta declare ser Basalt.
    /// Este es exactamente el ataque de la API externa en el puerto que la
    /// fase prohíbe aceptar.
    #[test]
    fn sonda_rechaza_servicio_ajeno_que_no_posee_el_puerto() {
        let port = spawn_test_server(|_| {
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n\
              {\"status\":\"ok\",\"service\":\"basalt\"}"
                .to_vec()
        });
        let probe = BasaltReadinessProbe { port };
        // Un auxiliar vivo (su job no contiene al dueño del puerto: el server
        // de pruebas es del propio test) jamás ve su ejecución «lista», pese
        // a que /health responde como Basalt.
        let helper = wtests::must_spawn_helper(wtests::MODE_SLEEP, &["3"]);
        let helper_pid = helper.process_id();
        let job = helper
            .job_handle()
            .expect("handle del job de un auxiliar vivo");
        assert!(
            !probe.is_ready(helper_pid, &job),
            "la identidad sin titularidad en el job no basta"
        );
        // PID inexistente: ídem.
        assert!(!probe.is_ready(0, &job));
    }

    /// Y al revés: aunque el titular del puerto sea legítimo (miembro del
    /// job), una respuesta que no declara `service == "basalt"` no vale como
    /// disponibilidad (motor distinto, servidor cualquiera).
    #[test]
    fn sonda_exige_identidad_basalt() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("ipc-ident");
        let portfile = dir.path().join("port.txt");
        // Listener gestionado dentro del job que responde como OTRO motor:
        // la titularidad pasa, la identidad no.
        let owned =
            wtests::must_spawn_helper(wtests::MODE_LISTEN, &[&portfile.to_string_lossy(), "other"]);
        let port = wtests::wait_u32_file(&portfile, Duration::from_secs(20)) as u16;
        let probe = BasaltReadinessProbe { port };
        let job = owned
            .job_handle()
            .expect("handle del job de un auxiliar vivo");
        assert!(
            !probe.is_ready(owned.process_id(), &job),
            "titularidad sin identidad Basalt no basta"
        );
    }

    /// Terminación espontánea de un servicio que sí llegó a estar «listo»: se
    /// publica como `error` con contador específico, y el contrato de la
    /// etiqueta se mantiene (describe la última reserva hasta cerrar el ciclo
    /// con `stop`).
    #[test]
    fn terminacion_inesperada_se_publica_en_el_estado() {
        let supervisor = Supervisor::new(test_config());
        let options = wtests::helper_options(wtests::MODE_EXIT_AFTER, &["1", "9"]);
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| true)),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("arranque");
        let state = wait_state(&supervisor, SupervisorState::Error, Duration::from_secs(15));
        assert_eq!(state, SupervisorState::Error);
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.pid, None);
        assert_eq!(
            dto.unexpected_terminations, 1,
            "solo cuenta terminaciones espontáneas"
        );
        assert_eq!(dto.exit_code, Some(9));
        supervisor.stop();
        assert_eq!(
            SupervisorStatusDto::from_status(&supervisor.status()).profile_id,
            None
        );
    }

    /// Reinicio seguro: la ejecución anterior se cierra por completo (se para
    /// y se espera) antes de reservar la nueva; solo hay una ejecución viva,
    /// la etiqueta describe a la nueva, y la generación es estrictamente mayor.
    #[test]
    fn reinicio_cambia_perfil_generacion_y_etiqueta() {
        let supervisor = Supervisor::new(live_config());
        let options = wtests::helper_options(wtests::MODE_SLEEP, &["12"]);
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| false)),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("primera ejecución");
        let first = supervisor.status();
        assert_eq!(first.run_label.as_deref(), Some("perfil-A"));

        supervisor
            .restart_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| false)),
                CaptureConfig::default(),
                Some(managed_launch("perfil-B")),
            )
            .expect("reinicio");
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "starting");
        assert_eq!(dto.profile_id.as_deref(), Some("perfil-B"));
        assert!(
            dto.generation > first.generation,
            "la generación nunca retrocede: {} -> {}",
            first.generation,
            dto.generation
        );
        assert!(dto.pid.is_some(), "una sola ejecución viva y visible");
        assert_eq!(dto.restart_requests, 1);

        supervisor.stop();
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.profile_id, None);
        assert_eq!(supervisor.capture_drains_in_flight(), 0);
    }

    /// Revalidación del IPC de reinicio: la ejecución en curso se para por
    /// completo, y si al liberarse el puerto un tercero lo ocupa, se rechaza
    /// con `portOccupied` y el supervisor queda parado — el nuevo perfil no se
    /// lanza contra un puerto ajeno (fail-closed), y el tercero conserva su
    /// socket intacto.
    #[test]
    fn reinicio_revalida_puerto_y_rechaza_al_tercero_que_lo_ocupa() {
        let _guard = wtests::tree_guard();
        let supervisor = Supervisor::new(live_config());
        let options = wtests::helper_options(wtests::MODE_SLEEP, &["30"]);
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| false)),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("ejecución en curso");
        let managed_pid = supervisor.status().pid.expect("PID gestionado");

        // El tercero ocupa el puerto del nuevo perfil MIENTRAS la ejecución
        // anterior sigue viva (la ventana que el preflight no puede cubrir).
        let third = TcpListener::bind("127.0.0.1:0").expect("bind del tercero");
        let port = third.local_addr().expect("dirección").port();
        assert_ne!(port, 8081, "nunca contra la API externa protegida");

        let error = revalidar_puerto_tras_parada(&supervisor, port)
            .expect_err("el puerto ocupado tras la parada debe rechazar el relanzamiento");
        assert_eq!(error.code, "portOccupied");

        // La parada se ejecutó completa: estado parado, sin PID, sin proceso
        // propio vivo y sin drenajes pendientes.
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "stopped");
        assert!(!dto.active);
        assert_eq!(
            dto.profile_id, None,
            "el ciclo cerrado no describe ejecuciones pasadas"
        );
        assert_eq!(dto.pid, None);
        assert_eq!(supervisor.capture_drains_in_flight(), 0);
        assert!(
            wtests::wait_pid_gone(managed_pid, Duration::from_secs(10)),
            "el proceso gestionado quedó huérfano tras la parada"
        );

        // El tercero intacto: la app solo leyó la tabla TCP del kernel.
        let owners = tcp_listen_pids(port).expect("tabla TCP");
        assert!(
            owners.contains(&std::process::id()),
            "el tercero sigue dueño del puerto tras el rechazo"
        );
        assert!(
            third.local_addr().is_ok(),
            "el socket del tercero sigue vivo"
        );
    }

    /// Caso favorable de la misma revalidación: al parar la ejecución el
    /// puerto queda libre (el tercero que lo llegara a tener se fue) y el
    /// reinicio puede continuar.
    #[test]
    fn reinicio_revalida_puerto_libre_y_continua() {
        let _guard = wtests::tree_guard();
        let supervisor = Supervisor::new(live_config());
        let options = wtests::helper_options(wtests::MODE_SLEEP, &["30"]);
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| false)),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("ejecución en curso");
        let managed_pid = supervisor.status().pid.expect("PID gestionado");

        let port = {
            let held = TcpListener::bind("127.0.0.1:0").expect("bind");
            let port = held.local_addr().expect("dirección").port();
            assert_ne!(port, 8081, "nunca contra la API externa protegida");
            drop(held); // el tercero suelta el puerto antes de la revalidación
            port
        };

        revalidar_puerto_tras_parada(&supervisor, port)
            .expect("puerto libre: el reinicio continúa");
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.pid, None);
        assert!(
            wtests::wait_pid_gone(managed_pid, Duration::from_secs(10)),
            "la parada de la revalidación debe ser completa"
        );
    }

    /// Arranque y parada concurrentes desde varios hilos (el patrón real de
    /// doble clic + refrescos): ningún entrelazado produce dos ejecuciones ni
    /// procesos huérfanos — al cerrar el ciclo, todo queda en reposo.
    #[test]
    fn arranques_y_paradas_concurrentes_terminan_limpio() {
        let supervisor = Arc::new(Supervisor::new(live_config()));
        let mut handles = Vec::new();
        for n in 0..3 {
            let supervisor = Arc::clone(&supervisor);
            handles.push(
                thread::Builder::new()
                    .name(format!("ipc-life-start-{n}"))
                    .spawn(move || {
                        let mut aceptados = 0usize;
                        for _ in 0..4 {
                            let options = wtests::helper_options(wtests::MODE_SLEEP, &["3"]);
                            let result = supervisor.start_captured_labeled(
                                &options,
                                Arc::new(FnProbe(|_| false)),
                                CaptureConfig::default(),
                                Some(managed_launch("perfil-X")),
                            );
                            if result.is_ok() {
                                aceptados += 1;
                            }
                            // El error legítimo de exclusión mutua es parte
                            // del test; cualquier otro, también tolerado: se
                            // comprueba el resultado final, no el recuento.
                            thread::sleep(Duration::from_millis(30));
                        }
                        aceptados
                    })
                    .expect("hilo de arranques"),
            );
        }
        {
            let supervisor = Arc::clone(&supervisor);
            handles.push(
                thread::Builder::new()
                    .name("ipc-life-stop".to_string())
                    .spawn(move || {
                        for _ in 0..6 {
                            supervisor.stop();
                            thread::sleep(Duration::from_millis(20));
                        }
                        // Mismo tipo de retorno que los hilos de arranque,
                        // para que `handles` sea homogéneo.
                        0usize
                    })
                    .expect("hilo de paradas"),
            );
        }
        for handle in handles {
            handle.join().expect("hilo");
        }

        // Cierre del ciclo con calma: tras el caos, la parada definitiva deja
        // reposo completo (sin PID, sin etiqueta, sin drenajes vivos).
        supervisor.stop();
        let state = wait_state(
            &supervisor,
            SupervisorState::Stopped,
            Duration::from_secs(10),
        );
        let dto = SupervisorStatusDto::from_status(&supervisor.status());
        assert_eq!(state, SupervisorState::Stopped, "DTO: {dto:?}");
        assert_eq!(dto.pid, None);
        assert_eq!(dto.profile_id, None);
        assert!(!dto.active);
        // Drenajes de captura: acotados, terminan solos.
        let start = Instant::now();
        while supervisor.capture_drains_in_flight() > 0 && start.elapsed() < Duration::from_secs(10)
        {
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(supervisor.capture_drains_in_flight(), 0);
    }

    /// Cierre de la aplicación (Drop del supervisor): el proceso gestionado
    /// —incluido lo que haga su hijo— muere con el Job Object. El auxiliar
    /// publica su PID para poder verificarlo desde fuera.
    #[test]
    fn drop_del_supervisor_termina_al_gestionado() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("ipc-drop");
        let pid_file = dir.path().join("pid.txt");
        let supervisor = Supervisor::new(live_config());
        let options = wtests::helper_options(
            wtests::MODE_PID_SLEEP,
            &[pid_file.to_str().expect("ruta"), "30"],
        );
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| false)),
                CaptureConfig::default(),
                Some(managed_launch("perfil-A")),
            )
            .expect("arranque");
        // El auxiliar escribe su PID al arrancar; lo recogemos acotadamente.
        let pid = {
            let start = Instant::now();
            loop {
                if let Ok(text) = std::fs::read_to_string(&pid_file) {
                    match text.trim().parse::<u32>() {
                        Ok(pid) => break pid,
                        Err(_) => panic!("PID ilegible: {text:?}"),
                    }
                }
                assert!(
                    start.elapsed() < Duration::from_secs(8),
                    "el auxiliar no publicó su PID"
                );
                thread::sleep(Duration::from_millis(25));
            }
        };
        assert!(wtests::probe_alive(pid), "el gestionado debía estar vivo");

        // «Cierre de la app»: la única referencia se pierde.
        drop(supervisor);
        assert!(
            wtests::wait_pid_gone(pid, Duration::from_secs(10)),
            "el Drop del supervisor dejó un proceso gestionado vivo"
        );
    }

    // ── 9. Consulta del motor gestionado (Fase 2.1E.3A) ───────────────────
    //
    // Todas las pruebas interrogan `query_managed_service` —el núcleo del
    // comando IPC, sin app Tauri— contra auxiliares `zlisten` de este propio
    // binario. Ninguna lanza Basalt real ni consulta el 8081: los puertos son
    // efímeros y los servicios, fixtures con la API mínima de solo lectura.

    use crate::engines::types::{EngineModel, ServerIdentity};

    /// Vinculo de lanzamiento con el puerto real del auxiliar de prueba.
    fn launch_on(port: u16, profile_id: &str) -> ManagedLaunch {
        ManagedLaunch {
            profile_id: profile_id.to_string(),
            port,
        }
    }

    /// Opciones para lanzar el auxiliar `zlisten` como proceso gestionado,
    /// enlazando SIEMPRE el puerto fijo pedido (la consulta debe poder
    /// predecirlo) y con el comportamiento de API indicado.
    fn listener_options(dir: &wtests::TestDir, behavior: &str, port: u16) -> SpawnOptions {
        let portfile = dir.path().join("port.txt");
        wtests::helper_options(
            wtests::MODE_LISTEN,
            &[&portfile.to_string_lossy(), behavior, &port.to_string()],
        )
    }

    /// Un supervisor sin motor gestionado responde «ausente» sin inventar
    /// datos ni errores: la ausencia de motor no es un fallo de consulta.
    /// Incluye la ejecución fallida (estado `error`): tampoco hay allí nada
    /// consultable, y tras `stop` se mantiene la ausencia.
    #[tokio::test]
    async fn consulta_sin_motor_gestionado_devuelve_ausente() {
        let supervisor = Supervisor::new(test_config());

        let dto = query_managed_service(&supervisor, None).await;
        assert!(!dto.present, "sin arranque previo no hay motor gestionado");
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.generation, None);
        assert_eq!(dto.profile_id, None);
        assert_eq!(dto.port, None);
        assert_eq!(dto.url, None);
        assert_eq!(dto.http_status, None);
        assert_eq!(dto.identity, ServerIdentity::NotChecked);
        assert!(!dto.service_verified);
        assert!(dto.models.is_empty());
        assert_eq!(dto.error_code, None, "ausencia no es un error");
        assert_eq!(dto.error, None);

        // Arranque rechazado (ejecutable inexistente): estado `error` y sigue
        // sin haber nada consultable.
        let options = crate::processes::SpawnOptions::new(PathBuf::from(
            "C:\\Windows\\no-existe-law-ipc-consulta.exe",
        ));
        assert!(
            supervisor
                .start(&options, Arc::new(FnProbe(|_| true)))
                .is_err()
        );
        let dto = query_managed_service(&supervisor, None).await;
        assert!(!dto.present);
        assert_eq!(dto.state, "error");
        assert_eq!(dto.generation, None);
        assert_eq!(dto.error_code, None);

        // Y tras cerrar el ciclo, ídem: la consulta describe solo la
        // ejecución en curso, nunca pasados.
        supervisor.stop();
        let dto = query_managed_service(&supervisor, None).await;
        assert!(!dto.present);
        assert_eq!(dto.state, "stopped");
    }

    /// Camino de éxito completo: con el motor gestionado escuchando y
    /// verificado (`Ready` con la sonda real), la consulta publica puerto,
    /// perfil, generación, identidad y modelos reales del servicio. Tras
    /// parar, la consulta vuelve a «ausente» (ni datos ni errores viejos).
    #[tokio::test]
    async fn motor_gestionado_listo_se_consulta_y_verifica() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("ipc-mgmt-ok");
        let port = free_port();
        let options = listener_options(&dir, "basalt-models", port);
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options,
                crate::engines::probe::basalt_probe(port),
                CaptureConfig::default(),
                Some(launch_on(port, "perfil-gestionado")),
            )
            .expect("el auxiliar listener arranca");
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20));
        assert_eq!(
            state,
            SupervisorState::Ready,
            "DTO: {:?}",
            supervisor.status()
        );

        let dto = query_managed_service(&supervisor, None).await;
        assert!(dto.present);
        assert_eq!(dto.state, "ready");
        assert_eq!(dto.generation, Some(1));
        assert_eq!(dto.profile_id.as_deref(), Some("perfil-gestionado"));
        assert_eq!(dto.port, Some(port));
        assert_eq!(
            dto.url.as_deref(),
            Some(crate::engines::http::build_url(port, "/v1/models").as_str())
        );
        assert!(dto.checked_at_ms > 0);
        assert_eq!(dto.http_status, Some(200));
        assert_eq!(dto.identity, ServerIdentity::Verified);
        assert!(dto.service_verified, "verificación completa: {dto:?}");
        assert_eq!(dto.error_code, None);
        assert_eq!(dto.error, None);
        // Modelos reales del servicio, tal como los parsea el adaptador.
        assert_eq!(dto.models.len(), 2, "modelos: {:?}", dto.models);
        let modelo_a = dto
            .models
            .iter()
            .find(|m| m.id == "modelo-a")
            .expect("modelo-a");
        assert_eq!(modelo_a.created, Some(1_795_899_167));
        assert_eq!(modelo_a.owned_by.as_deref(), Some("basalt"));
        assert_eq!(modelo_a.status.as_deref(), Some("loaded"));
        assert_eq!(modelo_a.asleep, Some(false));
        assert_eq!(modelo_a.context_tokens, Some(1024));
        let modelo_b = dto
            .models
            .iter()
            .find(|m| m.id == "modelo-b")
            .expect("modelo-b");
        assert_eq!(modelo_b.status, None, "campo ausente en fixture = None");
        assert_eq!(modelo_b.context_tokens, None);

        // Parada: la consulta deja de tener nada que consultar.
        supervisor.stop();
        let state = wait_state(
            &supervisor,
            SupervisorState::Stopped,
            Duration::from_secs(10),
        );
        assert_eq!(state, SupervisorState::Stopped);
        let dto = query_managed_service(&supervisor, None).await;
        assert!(!dto.present);
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.port, None);
        assert!(dto.models.is_empty(), "sin datos de una ejecución cerrada");
        assert_eq!(dto.error_code, None);
    }

    /// Ejecución «lista» con sonda trivial sobre un puerto que nadie escucha
    /// (el motor aún no arrancó o nunca levantó el servicio): la consulta NO
    /// gasta una petición contra un puerto que no es posesión demostrable del
    /// gestionado y responde con el código estable, sin modelos ni identidad.
    #[tokio::test]
    async fn consulta_sin_nadie_escuchando_en_el_puerto_no_inventa_datos() {
        let supervisor = Supervisor::new(live_config());
        let port = free_port();
        supervisor
            .start_captured_labeled(
                &wtests::helper_options(wtests::MODE_SLEEP, &["20"]),
                Arc::new(FnProbe(|_| true)),
                CaptureConfig::default(),
                Some(launch_on(port, "perfil-sin-servicio")),
            )
            .expect("el auxiliar duerme (la sonda trivial lo declara listo)");
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(10));
        assert_eq!(state, SupervisorState::Ready);

        let dto = query_managed_service(&supervisor, None).await;
        assert!(dto.present, "hay ejecución, aunque su servicio no escuche");
        assert_eq!(dto.port, Some(port));
        assert_eq!(
            dto.error_code.as_deref(),
            Some("portNotOwned"),
            "DTO: {dto:?}"
        );
        assert!(!dto.service_verified);
        assert!(dto.models.is_empty());
        assert_eq!(dto.http_status, None, "nunca se abrió conexión alguna");
        assert_eq!(dto.identity, ServerIdentity::NotChecked);
        assert!(
            dto.error
                .as_ref()
                .expect("motivo legible")
                .carries(&port.to_string())
        );

        supervisor.stop();
    }

    /// Escenario de seguridad central: el puerto del «lanzamiento» lo posee
    /// un servicio AJENO (lanzado fuera de todo job propio, con una API
    /// Basalt perfectamente válida). La consulta lo rechaza con `portNotOwned`
    /// y NO publica ni un solo dato de ese servicio; y el ajeno sigue vivo e
    /// intacto: la app solo leyó la tabla TCP del kernel, ni siquiera gastó
    /// una petición HTTP contra él.
    #[tokio::test]
    async fn servicio_ajeno_en_el_puerto_jamas_se_publica_como_gestionado() {
        let _guard = wtests::tree_guard();
        let external = wtests::ExternalListener::spawn("ipc-mgmt-ajeno", "basalt-models");
        assert_ne!(external.port, 8081, "nunca contra el Basalt de desarrollo");

        let supervisor = Supervisor::new(live_config());
        supervisor
            .start_captured_labeled(
                &wtests::helper_options(wtests::MODE_SLEEP, &["30"]),
                Arc::new(FnProbe(|_| true)),
                CaptureConfig::default(),
                Some(launch_on(external.port, "perfil-fantasma")),
            )
            .expect("el auxiliar duerme (jamás escucha en el puerto ajeno)");
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(10));
        assert_eq!(state, SupervisorState::Ready);

        let dto = query_managed_service(&supervisor, None).await;
        assert!(dto.present, "la ejecución existe; lo ajeno es el puerto");
        assert_eq!(
            dto.error_code.as_deref(),
            Some("portNotOwned"),
            "DTO: {dto:?}"
        );
        assert!(!dto.service_verified);
        assert!(dto.models.is_empty(), "ningún dato del ajeno se publica");
        assert_eq!(dto.identity, ServerIdentity::NotChecked);

        // Protección del externo: vivo y sano, sin que la app lo haya tocado
        // (la comprobación directa usa el mismo adaptador, a título de
        // diagnóstico de que sigue intacto).
        assert!(
            wtests::probe_alive(external.pid()),
            "el externo no puede ser terminado"
        );
        let check = crate::engines::basalt::check(external.port).await;
        assert_eq!(check.http_status, Some(200));
        assert!(check.reachable);
        assert_eq!(check.identity, ServerIdentity::Verified);
        assert_eq!(check.models.len(), 2, "el externo atiende sano");

        // Parar el supervisor tampoco toca al externo.
        supervisor.stop();
        let state = wait_state(
            &supervisor,
            SupervisorState::Stopped,
            Duration::from_secs(10),
        );
        assert_eq!(state, SupervisorState::Stopped);
        assert!(
            wtests::probe_alive(external.pid()),
            "el gestor no termina procesos ajenos ni al parar"
        );
    }

    /// El puerto sí es del gestionado y su API responde como es debido, pero
    /// `/health` no declara `service == "basalt"` (otro motor en nuestro
    /// puerto): la identidad verificada es el filtro final y los modelos se
    /// descartan — no son «nuestro» motor, por mucho que el socket sea nuestro.
    #[tokio::test]
    async fn motor_gestionado_que_no_declara_basalt_descarta_los_modelos() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("ipc-mgmt-mismatch");
        let port = free_port();
        let options = listener_options(&dir, "mismatch", port);
        // Sonda trivial: aquí se prueba el filtrado de la CONSULTA. Con la
        // sonda real esta ejecución ni siquiera llegaría a `Ready`, que es
        // exactamente la garantía de la fase anterior ya probada.
        let supervisor = Supervisor::new(live_config());
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| true)),
                CaptureConfig::default(),
                Some(launch_on(port, "perfil-no-basalt")),
            )
            .expect("el listener del gestionado arranca");
        let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(10));
        assert_eq!(state, SupervisorState::Ready);
        wait_listening(port);

        let dto = query_managed_service(&supervisor, None).await;
        assert!(dto.present);
        assert_eq!(dto.port, Some(port));
        assert_eq!(dto.http_status, Some(200), "el servicio respondió");
        assert_eq!(dto.identity, ServerIdentity::Mismatch);
        assert!(!dto.service_verified);
        assert_eq!(dto.error_code.as_deref(), Some("notBasalt"), "DTO: {dto:?}");
        assert!(
            dto.models.is_empty(),
            "API sana pero ajena: modelos descartados"
        );
        assert!(dto.error.is_some(), "el motivo viaja legible");

        supervisor.stop();
    }

    /// Respuestas incorrectas del propio motor gestionado: JSON ilegible y
    /// fallo HTTP viajan como códigos estables, sin modelos ni verificación.
    #[tokio::test]
    async fn respuestas_invalidas_del_motor_gestionado_viajan_en_el_dto() {
        let _guard = wtests::tree_guard();
        let casos = [
            // Sin respuesta JSON parseable: ni siquiera hay estado HTTP
            // publicable (el adaptador no lo atribuye sin cuerpo válido).
            ("badjson", "invalidJson", None),
            // 500 en `/v1/models`: sí hay estado HTTP, la API respondió mal.
            ("models500", "httpStatus", Some(500u16)),
        ];
        for (behavior, expected_code, expected_status) in casos {
            let dir = wtests::TestDir::new(&format!("ipc-mgmt-{behavior}"));
            let port = free_port();
            let options = listener_options(&dir, behavior, port);
            let supervisor = Supervisor::new(live_config());
            supervisor
                .start_captured_labeled(
                    &options,
                    Arc::new(FnProbe(|_| true)),
                    CaptureConfig::default(),
                    Some(launch_on(port, "perfil-api-mala")),
                )
                .expect("el listener del gestionado arranca");
            let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(10));
            assert_eq!(state, SupervisorState::Ready);
            wait_listening(port);

            let dto = query_managed_service(&supervisor, None).await;
            assert!(dto.present);
            assert_eq!(dto.port, Some(port));
            assert_eq!(
                dto.http_status, expected_status,
                "comportamiento {behavior}: DTO {dto:?}"
            );
            assert_eq!(
                dto.error_code.as_deref(),
                Some(expected_code),
                "comportamiento {behavior}"
            );
            assert!(!dto.service_verified);
            assert!(dto.models.is_empty());
            assert_eq!(dto.identity, ServerIdentity::NotChecked);

            supervisor.stop();
            let state = wait_state(
                &supervisor,
                SupervisorState::Stopped,
                Duration::from_secs(10),
            );
            assert_eq!(state, SupervisorState::Stopped);
        }
    }

    /// Parada y relanzamiento: la consulta describe SOLO la ejecución en
    /// curso. Parado: ausente. Relanzado en otro puerto con otro perfil: el
    /// DTO muestra el puerto nuevo y una generación estrictamente mayor; del
    /// ciclo anterior no queda ni un dato.
    #[tokio::test]
    async fn parada_y_relanzamiento_invalidan_y_reasocian_el_puerto() {
        let _guard = wtests::tree_guard();
        let dir1 = wtests::TestDir::new("ipc-mgmt-restart-1");
        let port1 = free_port();
        let options1 = listener_options(&dir1, "basalt-models", port1);
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options1,
                crate::engines::probe::basalt_probe(port1),
                CaptureConfig::default(),
                Some(launch_on(port1, "perfil-ciclo-1")),
            )
            .expect("primer motor gestionado");
        assert_eq!(
            wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20)),
            SupervisorState::Ready
        );
        let dto = query_managed_service(&supervisor, None).await;
        assert!(dto.service_verified, "DTO: {dto:?}");
        assert_eq!(dto.port, Some(port1));
        let primera_generacion = dto.generation.expect("generación inicial");
        assert_eq!(dto.models.len(), 2);

        // Parada completa: nada consultable, ni datos ni errores residuales.
        supervisor.stop();
        assert_eq!(
            wait_state(
                &supervisor,
                SupervisorState::Stopped,
                Duration::from_secs(10)
            ),
            SupervisorState::Stopped
        );
        let dto = query_managed_service(&supervisor, None).await;
        assert!(!dto.present);
        assert_eq!(dto.state, "stopped");
        assert_eq!(dto.generation, None);
        assert_eq!(dto.port, None, "el puerto viejo no describe nada vivo");
        assert!(dto.models.is_empty());

        // Relanzamiento: otro perfil, otro puerto, nueva generación.
        let dir2 = wtests::TestDir::new("ipc-mgmt-restart-2");
        let port2 = free_port();
        assert_ne!(port1, port2, "el escenario exige puertos distintos");
        let options2 = listener_options(&dir2, "basalt-models", port2);
        supervisor
            .restart_captured_labeled(
                &options2,
                crate::engines::probe::basalt_probe(port2),
                CaptureConfig::default(),
                Some(launch_on(port2, "perfil-ciclo-2")),
            )
            .expect("reinicio del motor gestionado");
        assert_eq!(
            wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20)),
            SupervisorState::Ready
        );
        let dto = query_managed_service(&supervisor, None).await;
        assert!(dto.service_verified, "DTO: {dto:?}");
        assert_eq!(
            dto.port,
            Some(port2),
            "el puerto publicado es el del lanzamiento vigente"
        );
        assert_eq!(dto.profile_id.as_deref(), Some("perfil-ciclo-2"));
        assert!(
            dto.generation.expect("generación") > primera_generacion,
            "la generación nunca retrocede"
        );
        assert_eq!(dto.models.len(), 2);
        supervisor.stop();
    }

    /// El puerto publicado es el **efectivo del lanzamiento**, resuelto por el
    /// plan al arrancar el proceso: editar el perfil en el almacén mientras
    /// el motor sigue vivo no reasocia la ejecución en curso ni desvía la
    /// consulta a un puerto que el motor nunca llegó a escuchar.
    #[tokio::test]
    async fn el_perfil_editado_durante_la_ejecucion_no_desvia_la_consulta() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("ipc-mgmt-edicion");
        let store = test_store(&dir);
        let (exe, model, python) = make_stubs(&dir);
        let port_efectivo = free_port();
        store
            .create(&draft(
                "perfil-editable",
                exe.clone(),
                model.clone(),
                python.clone(),
                port_efectivo,
            ))
            .expect("crear perfil");

        // El plan resuelve el puerto del perfil: es el que viaja en el
        // vínculo del lanzamiento (igual que en el comando real).
        let plan = build_launch_plan(&store, "perfil-editable", true).expect("plan válido");
        assert_eq!(plan.port, port_efectivo);

        let options = listener_options(&dir, "basalt-models", port_efectivo);
        let supervisor = Supervisor::new(boot_config());
        supervisor
            .start_captured_labeled(
                &options,
                crate::engines::probe::basalt_probe(port_efectivo),
                CaptureConfig::default(),
                Some(ManagedLaunch {
                    profile_id: plan.profile_id.clone(),
                    port: plan.port,
                }),
            )
            .expect("motor gestionado en el puerto del plan");
        assert_eq!(
            wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20)),
            SupervisorState::Ready
        );

        // Edición del perfil EN CALIENTE: el almacén pasa a otro puerto, pero
        // nadie escucha en él y la ejecución sigue viva en el viejo.
        let port_editado = free_port();
        assert_ne!(port_editado, port_efectivo);
        store
            .update(&draft("perfil-editable", exe, model, python, port_editado))
            .expect("actualizar el perfil");
        assert_eq!(
            store
                .get("perfil-editable")
                .expect("leer perfil")
                .profile
                .port,
            port_editado,
            "el almacén ya refleja la edición"
        );

        let dto = query_managed_service(&supervisor, None).await;
        assert!(dto.service_verified, "DTO: {dto:?}");
        assert_eq!(
            dto.port,
            Some(port_efectivo),
            "la consulta describe el lanzamiento, no el almacén editado"
        );
        assert_ne!(dto.port, Some(port_editado));
        supervisor.stop();
    }

    /// Un arranque que caducó sin alcanzar `Ready` (el puerto nunca fue del
    /// gestionado) tampoco es consultable: estado `error`, ausencia, sin una
    /// sola petición HTTP contra un motor que nunca fue nuestro.
    #[tokio::test]
    async fn arranque_caducado_no_es_consultable() {
        let _guard = wtests::tree_guard();
        let port = free_port();
        let supervisor = Supervisor::new(timeout_config());
        supervisor
            .start_captured_labeled(
                &wtests::helper_options(wtests::MODE_SLEEP, &["30"]),
                crate::engines::probe::basalt_probe(port),
                CaptureConfig::default(),
                Some(launch_on(port, "perfil-caducado")),
            )
            .expect("el auxiliar arranca, pero jamás escucha en el puerto");
        assert_eq!(
            wait_state(&supervisor, SupervisorState::Error, Duration::from_secs(12)),
            SupervisorState::Error,
            "DTO: {:?}",
            supervisor.status()
        );

        let dto = query_managed_service(&supervisor, None).await;
        assert!(!dto.present, "una reserva fallida nunca es un servicio");
        assert_eq!(dto.state, "error");
        assert_eq!(dto.port, None);
        assert_eq!(dto.generation, None);
        assert_eq!(dto.error_code, None);
        assert!(dto.models.is_empty());
        supervisor.stop();
    }

    /// Carrera de invalidación determinista: el servicio del gestionado
    /// desaparece justo tras responder `/v1/models` (`vanishmodels`). Todas
    /// las salvaguardas posteriores (revalidación de titularidad y de
    /// generación) deben descartar lo ya recibido: ni un modelo ni una
    /// verificación a medias de una ejecución que ya no existe.
    #[tokio::test]
    async fn motor_que_desaparece_a_mitad_de_consulta_descarta_todo() {
        let _guard = wtests::tree_guard();
        let dir = wtests::TestDir::new("ipc-mgmt-vanish");
        let port = free_port();
        let options = listener_options(&dir, "vanishmodels", port);
        // Sonda trivial para llegar a `Ready` rápido: lo probado aquí es el
        // descarte, no la disponibilidad (la sonda real ya tiene sus pruebas).
        let supervisor = Supervisor::new(live_config());
        supervisor
            .start_captured_labeled(
                &options,
                Arc::new(FnProbe(|_| true)),
                CaptureConfig::default(),
                Some(launch_on(port, "perfil-vanish")),
            )
            .expect("el listener del gestionado arranca");
        assert_eq!(
            wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(10)),
            SupervisorState::Ready
        );

        let dto = query_managed_service(&supervisor, None).await;
        assert!(
            matches!(
                dto.error_code.as_deref(),
                Some("portNotOwned") | Some("generationChanged") | Some("runStopped")
            ),
            "el descarte debe atribuirse a una de las revalidaciones: DTO {dto:?}"
        );
        assert!(
            dto.models.is_empty(),
            "nunca se publican modelos de una ejecución ya muerta"
        );
        assert!(!dto.service_verified);

        // Cierre del ciclo con calma: el proceso se terminó por sí mismo; el
        // supervisor debe cerrarlo sin dejar colgado nada.
        supervisor.stop();
        assert_eq!(
            wait_state(
                &supervisor,
                SupervisorState::Stopped,
                Duration::from_secs(10)
            ),
            SupervisorState::Stopped
        );
    }

    /// El contrato JSON del frontend: claves camelCase estables, identidad
    /// cerrada y modelos con los campos del adaptador. Un cambio de forma en
    /// el DTO rompe esta prueba antes que la interfaz.
    #[test]
    fn dto_gestionado_serializa_en_camel_case() {
        let dto = ManagedEngineStatusDto {
            present: true,
            state: "ready".to_string(),
            generation: Some(3),
            profile_id: Some("perfil-contrato".to_string()),
            engine: Some("basalt".to_string()),
            port: Some(45_100),
            url: Some("http://127.0.0.1:45100/v1/models".to_string()),
            checked_at_ms: 1_795_899_167_000,
            http_status: Some(200),
            identity: ServerIdentity::Verified,
            service_verified: true,
            models: vec![EngineModel {
                id: "modelo-a".to_string(),
                created: Some(1_795_899_167),
                owned_by: Some("basalt".to_string()),
                status: Some("loaded".to_string()),
                asleep: Some(false),
                context_tokens: Some(1024),
                input_modalities: Some(vec!["text".to_string()]),
                output_modalities: Some(vec!["text".to_string()]),
                thinking: Vec::new(),
                tools: None,
            }],
            error_code: None,
            error: None,
        };
        let json = serde_json::to_value(&dto).expect("serialización");
        let objeto = json.as_object().expect("objeto");
        for clave in [
            "present",
            "state",
            "generation",
            "profileId",
            "engine",
            "port",
            "url",
            "checkedAtMs",
            "httpStatus",
            "identity",
            "serviceVerified",
            "models",
            "errorCode",
            "error",
        ] {
            assert!(objeto.contains_key(clave), "falta clave {clave}");
        }
        assert_eq!(json["engine"], "basalt");
        assert_eq!(json["identity"], "verified");
        assert_eq!(json["serviceVerified"], true);
        let modelo = json["models"].as_array().expect("modelos")[0].clone();
        for clave in [
            "id",
            "created",
            "ownedBy",
            "status",
            "asleep",
            "contextTokens",
        ] {
            assert!(
                modelo.as_object().expect("modelo").contains_key(clave),
                "falta clave de modelo {clave}"
            );
        }
        assert_eq!(modelo["contextTokens"], 1024);

        // La variante de ausencia también es contrato: siempre presente y
        // sin inventos.
        let ausente = ManagedEngineStatusDto::absent(SupervisorState::Stopped);
        let json = serde_json::to_value(&ausente).expect("serialización");
        assert_eq!(json["present"], false);
        assert_eq!(json["state"], "stopped");
        assert_eq!(json["identity"], "notChecked");
        assert!(json["models"].as_array().expect("modelos").is_empty());
        assert_eq!(json["errorCode"], serde_json::Value::Null);
        // Sin ejecución no hay motor que declarar: `null` (nunca inventado).
        assert_eq!(json["engine"], serde_json::Value::Null);
    }

    // ── Golden de los contratos IPC (T3b, 4b-3/4b-4) ─────────────────

    /// `supervisor_status`: sin ejecuciones y tras un arranque rechazado (los
    /// dos REALES), en marcha y con cada último error que publica el
    /// supervisor (estos, con números ficticios: PID, código y plazo).
    #[test]
    fn supervisor_status_deja_un_golden_para_el_contrato_ipc() {
        let supervisor = Supervisor::new(test_config());
        let mut statuses = vec![SupervisorStatusDto::from_status(&supervisor.status())];
        let options = SpawnOptions::new(PathBuf::from("C:\\Windows\\no-existe-law-golden.exe"));
        supervisor
            .start(&options, Arc::new(FnProbe(|_| true)))
            .expect_err("el arranque debe rechazarse");
        statuses.push(SupervisorStatusDto::from_status(&supervisor.status()));
        assert_eq!(statuses[1].state, "error");
        assert!(statuses[1].last_error.is_some());

        statuses.push(SupervisorStatusDto::from_status(&SupervisorStatus {
            exit_code: None,
            last_error: None,
            ..full_status(SupervisorState::Ready)
        }));
        for last_error in [
            UiText::new("supervisor.last.endedStarting")
                .int("pid", 4242)
                .int("code", 3),
            UiText::new("supervisor.last.endedReady")
                .int("pid", 4242)
                .int("code", 3),
            UiText::new("supervisor.last.notReady").text("timeout", "120s"),
            UiText::new("supervisor.last.notOwned").int("pid", 4242),
            UiText::new("supervisor.last.jobNotQueried")
                .int("pid", 4242)
                .text("error", "os error 5"),
            UiText::new("supervisor.last.logReaders").text("error", "os error 5"),
            UiText::new("supervisor.last.watcher").text("error", "os error 5"),
        ] {
            statuses.push(SupervisorStatusDto::from_status(&SupervisorStatus {
                pid: None,
                last_error: Some(last_error),
                ..full_status(SupervisorState::Error)
            }));
        }
        crate::engines::golden::assert_golden("supervisor_status", &statuses);
    }

    /// Los rechazos REALES de arrancar y reiniciar: los del preflight salen de
    /// `build_launch_plan` con perfiles guardados y los demás, de sus propias
    /// conversiones. Solo se sustituyen la carpeta temporal y el puerto.
    #[tokio::test]
    async fn supervisor_error_deja_un_golden_para_el_contrato_ipc() {
        let dir = wtests::TestDir::new("ipc-golden");
        let store = test_store(&dir);
        let reject = |id: &str| build_launch_plan(&store, id, true).expect_err("debe rechazarse");

        // Puerto ocupado por un tercero.
        let third = TcpListener::bind("127.0.0.1:0").expect("bind del tercero");
        let port = third.local_addr().expect("dirección").port();
        let (exe, model, python) = make_stubs(&dir);
        store
            .create(&draft(
                "puerto-ocupado",
                exe.clone(),
                model.clone(),
                python.clone(),
                port,
            ))
            .expect("crear el perfil");
        let port_in_use = reject("puerto-ocupado");

        // Perfil manipulado tras guardarlo.
        store
            .create(&draft(
                "manipulado",
                exe.clone(),
                model.clone(),
                python.clone(),
                8_123,
            ))
            .expect("crear el perfil");
        let file = dir.path().join("profiles").join("manipulado.json");
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).expect("leer el perfil"))
                .expect("parsear el perfil");
        json["profile"]["port"] = serde_json::Value::from(80u32);
        std::fs::write(&file, json.to_string()).expect("escribir el perfil");
        let invalid = reject("manipulado");

        // Rutas borradas después de guardar.
        std::fs::remove_file(&exe).expect("borrar el motor");
        std::fs::remove_file(&model).expect("borrar el modelo");
        let paths_gone = reject("puerto-ocupado");

        // Sin Python derivable (construcción de argumentos).
        let no_python = config::build_args(&EngineProfile {
            exe_path: PathBuf::from("basalt.exe"),
            python_path: None,
            ..draft("sin-python", exe, model, python, 8_123)
        })
        .expect_err("sin Python no hay argumentos");

        let supervisor = Supervisor::new(test_config());
        let missing = SpawnOptions::new(PathBuf::from("C:\\Windows\\no-existe-law-golden.exe"));
        let spawn_failed = supervisor
            .start(&missing, Arc::new(FnProbe(|_| true)))
            .expect_err("el arranque debe rechazarse");
        let interrupted = run_blocking::<()>(UiText::new("supervisor.work.start"), || {
            panic!("pánico de prueba")
        })
        .await
        .expect_err("el trabajo interrumpido se declara");

        let errors = vec![
            invalid,
            paths_gone,
            port_in_use,
            reject("no-existe"),
            SupervisorCommandError::from(no_python),
            SupervisorCommandError::from(spawn_failed),
            SupervisorCommandError::from(SupervisorError::AlreadyActive),
            SupervisorCommandError::from(SupervisorError::StoppedDuringStart),
            interrupted,
        ];
        assert_eq!(
            errors.iter().map(|e| e.code.as_str()).collect::<Vec<_>>(),
            [
                "invalidProfile",
                "pathsInvalid",
                "portOccupied",
                "profileNotFound",
                "invalidProfile",
                "spawnFailed",
                "alreadyActive",
                "stoppedDuringStart",
                "internalError",
            ]
        );
        crate::engines::golden::assert_golden_replacing(
            "supervisor_error",
            &errors,
            &[
                (&dir.path().to_string_lossy(), "C:\\ficticio"),
                (&port.to_string(), "8123"),
            ],
        );
    }

    /// `managed_service_status` con consultas REALES a procesos auxiliares de
    /// prueba (nunca un motor): sin ejecución, servicio verificado, puerto que
    /// nadie abrió, otro servicio, JSON ilegible y error HTTP. Solo se
    /// sustituyen el puerto y la hora.
    #[tokio::test]
    async fn managed_service_status_deja_un_golden_para_el_contrato_ipc() {
        let _guard = wtests::tree_guard();
        let mut statuses = vec![query_managed_service(&Supervisor::new(test_config()), None).await];
        let mut ports = Vec::new();
        for behavior in ["basalt-models", "", "mismatch", "badjson", "models500"] {
            let dir = wtests::TestDir::new(&format!("ipc-golden-mgmt-{behavior}"));
            let store = test_store(&dir);
            let strata = crate::engines::strata_service::StrataProfileStore::new(
                dir.path().join("strata-profiles"),
            );
            let (exe, model, python) = make_stubs(&dir);
            let port = free_port();
            store
                .create(&draft("perfil-gestionado", exe, model, python, port))
                .expect("crear el perfil");
            let options = if behavior.is_empty() {
                wtests::helper_options(wtests::MODE_SLEEP, &["20"])
            } else {
                listener_options(&dir, behavior, port)
            };
            let supervisor = Supervisor::new(boot_config());
            let probe: Arc<dyn ReadinessProbe> = if behavior == "basalt-models" {
                crate::engines::probe::basalt_probe(port)
            } else {
                Arc::new(FnProbe(|_| true))
            };
            supervisor
                .start_captured_labeled(
                    &options,
                    probe,
                    CaptureConfig::default(),
                    Some(launch_on(port, "perfil-gestionado")),
                )
                .expect("el auxiliar arranca");
            let state = wait_state(&supervisor, SupervisorState::Ready, Duration::from_secs(20));
            assert_eq!(state, SupervisorState::Ready, "{:?}", supervisor.status());
            // Con la sonda trivial se llega a `Ready` antes de que el auxiliar
            // abra el puerto: se espera a que lo posea.
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !behavior.is_empty()
                && tcp_listen_pids(port).expect("tabla TCP").is_empty()
                && std::time::Instant::now() < deadline
            {
                thread::sleep(Duration::from_millis(40));
            }
            statuses.push(query_managed_service(&supervisor, Some((&store, &strata))).await);
            supervisor.stop();
            ports.push(port.to_string());
        }
        assert_eq!(
            statuses
                .iter()
                .map(|s| s.error_code.as_deref())
                .collect::<Vec<_>>(),
            [
                None,
                None,
                Some("portNotOwned"),
                Some("notBasalt"),
                Some("invalidJson"),
                Some("httpStatus"),
            ]
        );
        assert!(statuses[1].service_verified);
        for status in &mut statuses {
            status.checked_at_ms = 1_700_000_000_000;
        }
        let replacements: Vec<(&str, &str)> =
            ports.iter().map(|port| (port.as_str(), "45100")).collect();
        crate::engines::golden::assert_golden_replacing(
            "managed_service_status",
            &statuses,
            &replacements,
        );
    }
}
