//! Capa nativa de creación, propiedad y terminación segura de procesos
//! propios en Windows (Fase 2.1D.1).
//!
//! Esta capa aún no expone nada a la interfaz ni a la máquina de estados:
//! solo proporciona las primitivas de bajo nivel sobre las que se apoyarán
//! las fases siguientes. No implementa señales Ctrl+C/Ctrl+Break (se
//! estudiarán aparte, garantizando el aislamiento de consola).
//!
//! ## Modelo de propiedad
//!
//! Solo se pueden gestionar procesos creados por esta aplicación mediante
//! [`spawn`], que devuelve un [`OwnedProcess`] que los posee. No se admiten:
//! - adopción de procesos externos ni PIDs arbitrarios;
//! - terminación por nombre de proceso;
//! - utilidades externas como `taskkill` o `Stop-Process`.
//!
//! ## Contención por Job Object
//!
//! Cada proceso creado se asocia, estando aún suspendido, a un Job Object
//! propio con el límite `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. Al cerrar la
//! última referencia del job, el sistema termina de forma atómica a todos sus
//! miembros: el proceso principal y cualquier descendiente que haya heredado
//! el job. Por tanto, un descendiente no puede salir voluntariamente del job:
//! no existe API para desasignarse; la única vía de escape conocida,
//! `CREATE_BREAKAWAY_FROM_JOB`, está prohibida aquí porque el job se crea sin
//! `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK` y nunca se pasa esa bandera.
//!
//! ## Ventana de riesgo documentada (no resuelta)
//!
//! Entre `CreateProcessW(CREATE_SUSPENDED)` y `AssignProcessToJobObject`
//! existe una ventana en la que el proceso recién creado aún no está bajo el
//! job. En esa ventana su hilo principal está suspendido y no ejecuta código
//! del candidato, así que el único riesgo observable es un cierre abrupto del
//! padre en ese intervalo exacto (p. ej. un `TerminateProcess` externo sobre
//! nuestra app): el candidato suspendido sobreviviría como proceso huérfano,
//! pues el job todavía no lo contiene. No existe API de Windows que haga
//! atómicos creación + asignación; no se afirma lo contrario. Mitigación
//! actual: la ventana es mínima (ninguna llamada bloqueante entre medias) y
//! las rutas de error terminan siempre al candidato. El estudio de un caso
//! completo (p. ej. monitor de PIDs al arranque) queda pendiente y sin
//! resolución demostrada.
//!
//! ## Plataformas
//!
//! La implementación es específica de Windows. En otro sistema este módulo
//! no compila (error claro), porque no hay Job Objects.

/// Motor de diagnóstico determinista (Fase 2.1D.3C): convierte registros
/// procesados y redactados en hallazgos explicados. Conectado al supervisor
/// mediante `Supervisor::diagnose_generation` (Fase 2.1D.3D.3).
pub mod diagnostics;
pub mod error;
/// Comandos IPC del supervisor (Fase 2.1E.2A): solo lectura del estado real
/// de los procesos gestionados. Ningún comando de arranque/parada (Fase
/// 2.1E.2B).
pub mod ipc;
/// Infraestructura temporal de registros (Fase 2.1D.3B): ensamblado de
/// líneas, buffer circular con límites y redacción de secretos. Conectada al
/// supervisor a través de los lectores de captura (Fase 2.1D.3D.2).
pub mod logs;
pub mod supervisor;

pub use diagnostics::{
    DEFAULT_MAX_EVIDENCE_PER_FINDING, DEFAULT_MAX_FINDINGS, Diagnostic, DiagnosticCode,
    DiagnosticSeverity, DiagnosticsLimits, diagnose, diagnose_with_limits,
};
pub use logs::{
    AssembledLine, DEFAULT_MAX_LINE_BYTES, DEFAULT_MAX_RECORDS, DEFAULT_RECORD_BYTES,
    DEFAULT_TOTAL_BYTES, LineAssembler, LogBuffer, LogBufferLimits, LogQuery, LogRecord,
    LogSeverity, LogSource, REDACTION_MARKER, infer_severity, redact_secrets,
};

/// Lectores concurrentes de stdout/stderr sobre los conductos nativos con su
/// `LineAssembler` por canal y su inserción en `LogBuffer` (Fases 2.1D.3D.1
/// y 2.1D.3D.2). Conectado al supervisor mediante
/// [`supervisor::Supervisor::start_captured`].
#[cfg(windows)]
pub mod capture;

/// Procesos «de tarea» de corta duración (T1.5B): lanzamientos puntuales
/// acotados (el Python base y el pip de la preparación del entorno) sobre la
/// MISMA creación nativa que el supervisor (Job Object kill-on-close +
/// captura), sin máquina de estados ni generación.
#[cfg(windows)]
pub mod task;

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use capture::{CaptureConfig, CaptureRunning, start_capture};

#[cfg(windows)]
pub use task::{TaskRequest, TaskResult, run_task_process};

#[cfg(windows)]
pub use windows::{
    ConfinedProcess, JobHandle, JobIoCounters, JobObjectNesting, LogPipes, OwnedProcess,
    PipeReadHandle, SpawnOptions, SpawnedProcess, job_nesting, spawn, spawn_captured,
    tcp_listen_pids,
};

/// Lo que limita a una aplicación: el contenedor de Windows y el tope de memoria (T9,
/// fase 2a).
#[cfg(windows)]
#[cfg_attr(feature = "experimental-ipc", allow(unused_imports))]
pub(crate) use windows::{Confinement, Container, Sid, spawn_confined};

/// Reexporte del módulo de pruebas de la capa nativa para las pruebas de otros
/// dominios (p. ej. la sonda en `engines::probe`, que no puede alcanzar el
/// módulo privado `windows` por su ruta). Solo existe bajo `cfg(test)`: nunca
/// forma parte del crate compilado para producción.
#[cfg(all(windows, test))]
pub(crate) use windows::tests as native_tests;

pub use supervisor::{
    ReadinessProbe, Supervisor, SupervisorConfig, SupervisorDiagnostics, SupervisorError,
    SupervisorState, SupervisorStatus,
};

#[cfg(not(windows))]
compile_error!(
    "El módulo `processes` solo está implementado para Windows (usa Job Objects). \
     En otras plataformas debe añadirse una implementación propia o excluir el módulo."
);
