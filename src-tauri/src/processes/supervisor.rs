//! Supervisor de procesos propios con máquina de estados tipada (Fase 2.1D.2).
//!
//! Este módulo añade la capa de decisión sobre la capa nativa de procesos
//! ([`crate::processes::windows`]): decide CUÁNDO se crea un proceso propio,
//! cuándo puede considerarse que su servicio está disponible, y cómo se
//! termina. La creación y contención reales siguen vivas en la capa nativa:
//! aquí no se duplica nada de eso.
//!
//! # Máquina de estados
//!
//! Estados: [`SupervisorState::Stopped`] · `Starting` · `Ready` · `Stopping`
//! · `Error`. Transiciones válidas (cualquier otra combinación es un error de
//! programación que las operaciones rechazadas hacen imposible):
//!
//! | Desde | Acción | Hacia |
//! |---|---|---|
//! | `Stopped` | `start` con reserva aceptada | `Starting` |
//! | `Error` | `start` (recuperación manual; **nunca** automática) | `Starting` |
//! | `Starting` | sonda de disponibilidad dice «servicio verificado» | `Ready` |
//! | `Starting` | `stop` durante el arranque | `Stopping` o `Stopped` |
//! | `Starting` | fallo de creación · caducidad de disponibilidad · terminación inesperada | `Error` |
//! | `Ready` | `stop` | `Stopping` |
//! | `Ready` | terminación inesperada (detectada por el vigilante) | `Error` |
//! | `Stopping` | proceso terminado y recogido (código registrado) | `Stopped` |
//! | `Error` | `stop` | `Stopped` |
//!
//! `Ready` **nunca** significa «el proceso existe»: exige que una
//! [`ReadinessProbe`] haya confirmado que el servicio responde. La creación
//! del proceso y la comprobación de disponibilidad están deliberadamente
//! separadas. La sonda recibe, además del PID, un handle del Job Object de la
//! ejecución, de modo que el servicio queda vinculado al proceso gestionado o
//! a un descendiente suyo (pertenencia al job), nunca al PID a secas ni al
//! nombre del proceso (Fase 2.1E.2B).
//!
//! # Generación de ejecución
//!
//! Cada arranque incrementa `generation`. Toda transición asíncrona (la sonda
//! que lleva a `Ready`, el vigilante de vida, el compromiso de un `spawn` aún
//! en vuelo) incluye la generación que originó el evento y solo se aplica si
//! sigue vigente; así los eventos retardados de una ejecución anterior no
//! pueden tocar a la actual. `status()` informa siempre de la generación en
//! curso o de la última terminada.
//!
//! # Concurrencia
//!
//! * Un único `Mutex<Inner>` protege el estado y la posesión del proceso
//!   (único dueño: [`OwnedProcess`] solo existe dentro de `Inner`).
//! * El mutex **nunca** se sostiene durante: la creación del proceso
//!   (`CreateProcessW`), la sonda (puede involucrar red local), ni ninguna
//!   espera de terminación. Las llamadas nativas bajo el mutex son siempre no
//!   bloqueantes (`WaitForSingleObject` con plazo 0).
//! * Un solo vigilante (hilo) por generación. Sus esperas van en trozos
//!   acotados que revalidan generación y cierre.
//! * Arranques duplicados, reinicios simultáneos y operaciones incompatibles
//!   se serializan con el check-and-reserve bajo el mutex: un `start` desde
//!   `Starting | Ready | Stopping` se rechaza con
//!   [`SupervisorError::AlreadyActive`].
//! * La creación del hilo vigilante usa `thread::Builder::spawn` y **no
//!   entra en pánico**: si el sistema no puede crear el hilo, el arranque se
//!   aborta limpiamente (se termina al proceso ya creado, con sus lectores si
//!   los hubiera, contabilidad de drenajes incluida) y `start` devuelve
//!   [`SupervisorError::SpawnFailed`]. No queda nunca un proceso vivo sin
//!   vigilante ni el estado colgado en `Starting`.
//! * `status()` solo copia escalares: no bloquea al hilo de la interfaz de
//!   usuario de forma apreciable ni depende de los vigilantes.
//! * **No hay reinicios automáticos**, ni limitados ni ilimitados: tras un
//!   `Error` el arranque lo decide el usuario.
//!
//! # Seguridad
//!
//! * Solo se gestionan procesos creados por `spawn` en este módulo; no existe
//!   API para adoptar PIDs ajenos, matar por nombre ni lanzar mediante shell
//!   (las garantías viajan de la capa nativa: Job Object con
//!   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, creación suspendida + asignación
//!   previa, límites de ruta y argumentos).
//! * Si el Job Object no puede crearse o el proceso no puede asignarse, `spawn`
//!   ya rechaza el arranque y limpia al candidato: el supervisor propaga el
//!   fallo y **no introduce alternativas que reduzcan garantías**.
//! * La ventana de riesgo entre la creación suspendida y la asignación al Job
//!   Object sigue documentada (y sin resolver) en la capa nativa; este módulo
//!   no la amplía.
//! * **La parada es forzada** (`TerminateProcess` + cierre del Job): hoy no
//!   existe una parada cooperativa verificada (las señales de consola requieren
//!   garantizar antes el aislamiento del grupo de consola). No se simula una
//!   parada «graceful» que no se ha implementado.
//!
//! # Captura de registros (Fase 2.1D.3D.2)
//!
//! [`Supervisor::start_captured`] lanza el proceso con stdout/stderr
//! redirigidos a conductos y arranca los lectores de [`super::capture`] con la
//! **generación reservada** en ese mismo arranque, de modo que todo registro
//! lleva la generación de su ejecución y los lectores de una generación
//! anterior no pueden tocar estado ni recursos de una nueva:
//!
//! * Los lectores viven en [`Inner::capture`]; se detached y se unen
//!   (cancelación + join, ambos acotados por diseño de `capture`) SIEMPRE tras
//!   terminar al proceso, fuera del mutex. El cierre de los conductos es RAII.
//! * `captures_in_join` cuenta los drenajes en vuelo. Ningún `start` reserva
//!   una generación mientras haya un drenaje pendiente (espera acotada fuera
//!   del mutex; si se agota, `AlreadyActive`).
//! * El buffer de logs es propiedad del supervisor (`Arc<Mutex<LogBuffer>>`)
//!   y sobrevive entre ejecuciones; los registros se distinguen por
//!   generación.
//!
//! # Diagnóstico bajo demanda (Fase 2.1D.3D.3)
//!
//! [`Supervisor::diagnose_generation`] deriva hallazgos del motor de
//! [`super::diagnostics`] de los registros **reales** del buffer para una
//! generación dada ([`Supervisor::retained_generations`] lista las
//! conservadas; la en curso o última terminada es la de [`Supervisor::status`]):
//!
//! * Bajo el mutex del buffer se toma una **copia acotada** de los registros
//!   de esa generación ([`super::logs::GenerationSnapshot`]) y se libera el
//!   bloqueo **antes** de analizar: el coste del diagnóstico nunca corre
//!   bajo llave ni en los hilos lectores, y no puede bloquear a la captura.
//! * Cada consulta se ciñe a su generación: nunca mezcla registros de
//!   ejecuciones distintas, y los hallazgos conservan las `sequence` de su
//!   evidencia (el texto vive solo en el buffer).
//! * El informe declara su propia integridad: descartes/limpiezas del buffer
//!   (globales, no por generación) y copias cortadas por límites viajan como
//!   indicadores, de modo que la ausencia de hallazgos no puede leerse como
//!   «no hubo errores» cuando la evidencia pudo perderse.
//! * El diagnóstico es **solo lectura**: no modifica parámetros, no ejecuta
//!   recomendaciones, no toca el proceso ni lanza nada.

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use super::capture::{CaptureConfig, CaptureRunning, start_capture};
use super::diagnostics::{Diagnostic, DiagnosticsLimits, diagnose_with_limits};
use super::error::ProcessError;
use super::logs::{LogBuffer, LogRecord, LogSource};
use super::{JobHandle, OwnedProcess, SpawnOptions, SpawnedProcess, spawn, spawn_captured};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("supervisor.error.alreadyActive", &[]),
    UiCode::new(
        "supervisor.error.spawnFailed",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new("supervisor.error.stoppedDuringStart", &[]),
    UiCode::new("supervisor.last.logReaders", &[("error", ParamKind::Text)]),
    UiCode::new("supervisor.last.watcher", &[("error", ParamKind::Text)]),
    UiCode::new(
        "supervisor.last.endedStarting",
        &[("pid", ParamKind::Int), ("code", ParamKind::Int)],
    ),
    UiCode::new(
        "supervisor.last.jobNotQueried",
        &[("pid", ParamKind::Int), ("error", ParamKind::Text)],
    ),
    UiCode::new("supervisor.last.notOwned", &[("pid", ParamKind::Int)]),
    UiCode::new("supervisor.last.notReady", &[("timeout", ParamKind::Text)]),
    UiCode::new(
        "supervisor.last.endedReady",
        &[("pid", ParamKind::Int), ("code", ParamKind::Int)],
    ),
];

#[cfg(test)]
mod tests;

/// Estado del ciclo de vida del proceso gestionado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisorState {
    /// Sin proceso gestionado. Estado inicial y tras cada parada limpia.
    Stopped,
    /// Arranque en curso: el proceso se está creando o ya existe, pero su
    /// servicio todavía no ha superado ninguna comprobación de disponibilidad.
    Starting,
    /// Proceso vivo y servicio disponible verificado por la sonda.
    Ready,
    /// Parada pedida: el proceso se está terminando (de forma forzada, ver
    /// docs del módulo) y su código de salida aún no se ha registrado.
    Stopping,
    /// El último intento falló: fallo de creación (incluido el rechazo del
    /// Job Object), caducidad de disponibilidad o terminación inesperada.
    Error,
}

impl SupervisorState {
    /// Código estable (`snake_case` cerrado) para la capa IPC y la interfaz.
    /// Es la única representación del estado que viaja a TypeScript; los
    /// números de enum no se serializan jamás para que un reordenamiento de
    /// variantes no cambie el contrato.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Ready => "ready",
            Self::Stopping => "stopping",
            Self::Error => "error",
        }
    }
}

/// Vínculo del lanzamiento gestionado con los datos que lo describen (2.1E.3A).
///
/// Viaja con `start_captured_labeled` y queda asociado a la generación que se
/// crea en la misma reserva. Es la fuente canónica para saber **qué** motor
/// externo está sirviendo esta app: el puerto proviene de la configuración
/// **efectiva del lanzamiento** (la resuelta por `build_launch_plan`, que
/// comprueba el sistema real), nunca de una edición posterior del perfil en
/// el almacén — editar el perfil mientras el motor sigue vivo NO reasocia la
/// ejecución en curso (Fase 2.1E.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedLaunch {
    /// Perfil del almacén del que se resolvió este lanzamiento.
    pub profile_id: String,
    /// Puerto efectivo de escucha con el que se lanzó el proceso.
    pub port: u16,
}

/// Instantánea del servicio gestionado activo: todo lo necesario para
/// consultarlo de forma segura (generación + puerto + propiedad del puerto).
///
/// Solo existe mientras hay un proceso vivo o por vivir (`Starting`/`Ready`)
/// con vínculo de lanzamiento. El `JobHandle` duplicado permite verificar la
/// propiedad de los puertos del proceso sin quedar retenido bajo el lock del
/// supervisor (mismo patrón que el vigilante).
pub struct ServiceBinding {
    /// Generación a la que pertenece la ejecución en curso.
    pub generation: u64,
    /// Perfil del que se resolvió el lanzamiento.
    pub profile_id: String,
    /// Puerto efectivo del lanzamiento.
    pub port: u16,
    /// PID registrado del proceso hijo.
    pub pid: u32,
    /// Handle del Job Object del proceso (para `[System]` en probes).
    pub job: JobHandle,
}

/// Comprobación unitaria y acotada de que el servicio del proceso gestionado
/// responde. Es la única fuente que puede llevar el estado a `Ready`.
///
/// Contratos obligatorios para las implementaciones:
/// * Devolver `true` solo si la respuesta **corresponde a nuestro proceso**:
///   verificar la identidad del servicio (p. ej. `/health` con
///   `service == "basalt"`, o la titularidad del puerto), nunca «algo contesta
///   en el puerto ⇒ estamos listos».
/// * Vincular el servicio con el proceso gestionado mediante la pertenencia al
///   Job Object de la ejecución (parámetro `job`), aceptando como dueños
///   legítimos del puerto tanto al proceso principal como a sus descendientes
///   (Fase 2.1E.2B). Nunca confiar en el PID a secas, en el nombre del proceso
///   ni en el `ParentProcessId`.
/// * Ser acotada (timeout interno propio). El supervisor limita cuántas
///   llamadas hace, pero no puede interrumpir una llamada ya iniciada.
/// * No retener `job` más allá de la propia comprobación: prolongar su vida
///   retrasa el cierre del Job Object y con él la contención del árbol.
pub trait ReadinessProbe: Send + Sync + 'static {
    /// Sondeo único. `pid` es el identificador del proceso gestionado creado
    /// por el supervisor, y `job` un handle del Job Object que contiene a ese
    /// proceso y a todos sus descendientes: la implementación debe verificar
    /// la correspondencia servicio ↔ ejecución (principal o descendiente del
    /// job) antes de responder `true`.
    fn is_ready(&self, pid: u32, job: &JobHandle) -> bool;
}

/// Tiempos del supervisor. Todos los plazos son acotados por construcción.
#[derive(Debug, Clone)]
pub struct SupervisorConfig {
    /// Máximo que se espera a que el servicio esté disponible tras crear el
    /// proceso. Al expirar, el proceso se termina y el estado pasa a `Error`.
    pub ready_timeout: Duration,
    /// Intervalo entre sondeos de disponibilidad (mientras `Starting`).
    pub poll_interval: Duration,
    /// Intervalo entre comprobaciones de vida (mientras `Ready`).
    pub monitor_interval: Duration,
    /// Plazo máximo para recoger el código de salida tras la terminación.
    pub stop_timeout: Duration,
}

impl Default for SupervisorConfig {
    fn default() -> Self {
        Self {
            // Un motor cargando un modelo puede tardar mucho en responder, y
            // Basalt delega su HTTP en un hijo Python que añade su propio
            // tiempo de arranque; 5 minutos es un techo provisional generoso
            // pero acotado. Los tests no lo usan: construyen su propio config.
            ready_timeout: Duration::from_secs(300),
            // Preguntar es barato (la tabla de puertos y un `/health` local) y
            // lo que se tarde en verlo se suma a la espera del usuario.
            poll_interval: Duration::from_millis(200),
            monitor_interval: Duration::from_millis(1_000),
            // `OwnedProcess::terminate` espera ya 5 s internos; aquí se
            // recoge el código de salida.
            stop_timeout: Duration::from_millis(10_000),
        }
    }
}

impl SupervisorConfig {
    /// Elimina intervalos nulos (que derivarían en bucles de pulsación
    /// sin dormir) y garantiza plazos no nulos.
    fn normalized(&self) -> Self {
        let floor = Duration::from_millis(10);
        let mut out = self.clone();
        out.poll_interval = self.poll_interval.max(floor);
        out.monitor_interval = self.monitor_interval.max(floor);
        out.ready_timeout = self.ready_timeout.max(floor);
        out.stop_timeout = self.stop_timeout.max(floor);
        out
    }
}

/// Instantánea legible del supervisor, pensada para sondear desde la interfaz
/// sin bloquearla (solo copia escalares).
#[derive(Debug, Clone, PartialEq)]
pub struct SupervisorStatus {
    pub state: SupervisorState,
    /// Generación de la ejecución en curso (o de la última terminada).
    pub generation: u64,
    /// PID del proceso bajo gestión, si existe en este momento.
    pub pid: Option<u32>,
    /// Código de salida de la última terminación conocida del proceso.
    pub exit_code: Option<u32>,
    /// Tiempo de funcionamiento: en curso si el proceso vive, o el último
    /// registrado tras su terminación.
    pub uptime_ms: Option<u64>,
    /// Último error legible conocido (español); se limpia al arrancar.
    pub last_error: Option<UiText>,
    /// Etiqueta de la ejecución en curso (identificador del perfil que la
    /// lanzó, ver el campo interno `run_label`): `Some` solo si la reserva
    /// de esta generación llegó con etiqueta (arranques desde la capa IPC).
    /// Tras una parada o al reservar una nueva generación sin etiqueta,
    /// vuelve a `None`: nunca describe una ejecución terminada.
    pub run_label: Option<String>,
    /// Peticiones de arranque **aceptadas**. Las rechazadas (`AlreadyActive`)
    /// se devuelven al llamante y no alteran el estado.
    pub start_requests: u64,
    /// Paradas efectivamente iniciadas. Las paradas idempotentes (no había
    /// nada vivo, u otro hilo ya está parando) no cuentan.
    pub stop_requests: u64,
    /// Reinicios solicitados (cada uno equivale a una parada + un arranque).
    pub restart_requests: u64,
    /// Veces que el servicio superó la sonda y el estado llegó a `Ready`.
    pub ready_count: u64,
    /// Terminaciones espontáneas observadas durante el arranque o estando
    /// `Ready` (no cuenta las paradas pedidas ni los fallos de disponibilidad,
    /// donde la terminación la provocamos nosotros).
    pub unexpected_terminations: u64,
}

/// En qué quedó un arranque ([`Supervisor::started`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
    /// Todavía no se sabe.
    Pending,
    Ready,
    /// Se cayó, o no llegó a estar listo a tiempo.
    Failed,
    /// Se paró, o en su lugar hay otro.
    Gone,
}

/// Qué lugar ocupa un arranque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Only,
    /// Con repuesto: si el motor no llega a estar listo, quien lo pide seguirá con otro. Hasta que
    /// lo haga ([`Turn::Instead`]) o lo deje ([`Supervisor::no_spare`]), hacia fuera sigue
    /// arrancando: la interfaz deja de mirar en cuanto ve un fallo, y ese no es el final.
    WithSpare,
    /// El repuesto, en lugar de la generación que falló. Si entretanto se ha parado o se ha
    /// arrancado otra cosa, no arranca nada (`StoppedDuringStart`).
    Instead(u64),
}

/// Fallo al pedir una operación. Los fallos asíncronos (caducidad de
/// disponibilidad, terminación inesperada) no viajan aquí: se publican en
/// [`SupervisorStatus`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupervisorError {
    /// Ya hay un proceso vivo, iniciándose o parándose: la solicitud se
    /// rechaza en vez de lanzar un segundo proceso o de solaparse. También se
    /// rechaza si siguen en vuelo lectores de una ejecución anterior cuyo
    /// drenaje acotado no ha terminado dentro del plazo de espera.
    AlreadyActive,
    /// La capa nativa rechazó crear el proceso (ejecutable inexistente, Job
    /// Object no asignable, …). El mensaje es el de la capa nativa.
    SpawnFailed(UiText),
    /// El proceso se creó, pero se pidió la parada antes de que el supervisor
    /// pudiera adoptarlo; se terminó al recién nacido y no quedó nada vivo.
    StoppedDuringStart,
}

impl SupervisorError {
    /// Identificador estable (camelCase) para la interfaz.
    pub fn code(&self) -> &'static str {
        match self {
            Self::AlreadyActive => "alreadyActive",
            Self::SpawnFailed(_) => "spawnFailed",
            Self::StoppedDuringStart => "stoppedDuringStart",
        }
    }
}

impl SupervisorError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::AlreadyActive => UiText::new("supervisor.error.alreadyActive"),
            Self::SpawnFailed(detail) => {
                UiText::new("supervisor.error.spawnFailed").ui("detail", detail.clone())
            }
            Self::StoppedDuringStart => UiText::new("supervisor.error.stoppedDuringStart"),
        }
    }
}

impl std::fmt::Display for SupervisorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for SupervisorError {}

/// Resultado de consultar el diagnóstico derivado del buffer real del
/// supervisor para una generación ([`Supervisor::diagnose_generation`],
/// Fase 2.1D.3D.3).
///
/// Los hallazgos ([`Diagnostic`]) proceden exclusivamente de registros de
/// `generation` ya redactados, y citan su evidencia por `sequence`. El resto
/// de campos declaran la **integridad de la evidencia**: no afirman nada del
/// proceso, solo lo que el buffer aún conserva.
#[derive(Debug, Clone, PartialEq)]
pub struct SupervisorDiagnostics {
    /// Generación consultada: todos los registros analizados y todos los
    /// hallazgos pertenecen a ella.
    pub generation: u64,
    /// Hallazgos del motor, ordenados por secuencia de la primera evidencia.
    pub findings: Vec<Diagnostic>,
    /// Registros de esta generación analizados en esta pasada.
    pub records_analyzed: usize,
    /// Registros de esta generación presentes aún en el buffer. Puede superar
    /// a `records_analyzed` si la copia quedó cortada por los límites.
    pub records_in_buffer: usize,
    /// `true` si la copia de registro quedó cortada por un límite de la
    /// consulta: la evidencia pudo no llegar al análisis.
    pub snapshot_capped: bool,
    /// `true` si el buffer ha perdido registros alguna vez (descartes por
    /// saturación o limpiezas, contadores **globales**: pueden deberse a otra
    /// generación). Con `true`, la ausencia de hallazgos de esta generación
    /// no permite afirmar que el proceso no reportó el error.
    pub buffer_discontinuity: bool,
    /// Descartes por saturación del buffer (globales).
    pub dropped_records: u64,
    /// Registros perdidos por limpiezas (globales).
    pub cleared_records: u64,
    /// Registros truncados por límites del buffer (globales; el truncamiento
    /// exacto viaja además en cada `LogRecord::truncated` y lo refleja el
    /// motor con `evidence_incomplete`).
    pub truncated_records: u64,
}

/// Registros de una ejecución sin nada que pueda venir de una conversación
/// ([`Supervisor::run_logs_without_chat`]).
#[derive(Debug, Clone, PartialEq)]
pub struct RunLogsWithoutChat {
    pub records: Vec<LogRecord>,
    /// Líneas que se dejan fuera porque podrían llevar parte de un chat.
    pub withheld: usize,
}

/// Procesos vivos de la ejecución gestionada
/// ([`Supervisor::managed_processes`]).
pub struct ManagedProcesses {
    pub profile_id: Option<String>,
    pub pids: Result<Vec<u32>, ProcessError>,
}

/// Estado interno protegido por el único mutex.
struct Inner {
    state: SupervisorState,
    generation: u64,
    /// Único dueño real del proceso. Vaciar esta opción bajo el mutex
    /// transfiere la posesión al sacante, que debe limpiar **fuera** del
    /// mutex (terminar y cerrar nunca se hace sosteniendo la llave).
    process: Option<OwnedProcess>,
    /// Momento de creación del proceso actual (para el tiempo de servicio).
    started_at: Option<Instant>,
    /// Cuándo se terminó de parar el último motor ([`Supervisor::stopped_ago`]).
    stopped_at: Option<Instant>,
    exit_code: Option<u32>,
    uptime_ms: Option<u64>,
    last_error: Option<UiText>,
    /// Etiqueta de la ejecución en curso (identificador del perfil que la
    /// lanzó, Fase 2.1E.2B). Vive exactamente como el proceso gestionado: se
    /// fija bajo el mismo bloqueo que reserva la generación y se limpia al
    /// reservar la siguiente. No es un campo de proceso: solo permite a la
    /// interfaz distinguir «ejecución gestionada» de «ejecución gestionada
    /// **de qué perfil**».
    run_label: Option<String>,
    /// Vínculo del lanzamiento de la generación en curso (perfil + puerto
    /// efectivo, 2.1E.3A). Viaja con la reserva de la generación y se limpia
    /// junto a ella: describe a la ejecución que vive, no al perfil guardado.
    managed_run: Option<ManagedLaunch>,
    /// Generación de la última ejecución reservada. `generation` también
    /// avanza al parar: sin este dato, los registros de una ejecución parada
    /// no se encontrarían.
    run_generation: u64,
    /// T6 — Primera secuencia del buffer que ya pudo escribirse con el motor
    /// atendiendo conversaciones (`None` = todavía no atiende). Se fija una
    /// sola vez por ejecución; ver [`Supervisor::run_logs_without_chat`].
    chat_from_sequence: Option<u64>,
    /// Es un arranque con repuesto y aún no ha estado listo ([`Turn::WithSpare`]).
    spare: bool,
    /// El programa de la última ejecución ([`Supervisor::running_program`]).
    program: Option<PathBuf>,
    /// Contadores de seguimiento (ver [`SupervisorStatus`]).
    start_requests: u64,
    stop_requests: u64,
    restart_requests: u64,
    ready_count: u64,
    unexpected_terminations: u64,
    /// true cuando el supervisor se está destruyendo: los vigilantes deben
    /// salir sin tocar nada más.
    shutdown: bool,
    /// Lectores de stdout/stderr de la ejecución en curso (solo mientras el
    /// arranque con captura está comprometido). Se detached bajo el mutex y
    /// se cancelan+unen **fuera** de él, siempre después de terminar al
    /// proceso (así el drenaje final ve la salida pendiente del hijo).
    capture: Option<CaptureRunning>,
}

/// Estado compartido entre el [`Supervisor`] y el vigilante de su generación.
struct Shared {
    inner: Mutex<Inner>,
    config: SupervisorConfig,
    /// Nº de vigilantes vivos. Solo para observación/depuración.
    watchers_alive: AtomicUsize,
    /// Buffer de registros propiedad del supervisor. Los lectores de cada
    /// generación publican aquí con su generación; sobrevive entre
    /// ejecuciones (los descartes los rige el propio [`LogBuffer`]).
    log_buffer: Arc<Mutex<LogBuffer>>,
    /// Drenajes de lectores (cancel + join) en vuelo tras invalidar una
    /// generación. Ningún arranque reserva generación mientras sea > 0.
    captures_in_join: AtomicUsize,
    /// Presupuesto de tiempo (ms) que puede tardar el drenaje acotado más
    /// reciente: `intervalo de sondeo + drenaje final + margen` de la última
    /// captura comprometida. Se usa como plazo de espera en `start`; si no
    /// hay captures, sigue el valor mínimo.
    capture_drain_budget_ms: AtomicU64,
}

impl Shared {
    /// Bloquea el estado. Un pánico previo bajo el mutex no debe bloquear el
    /// supervisor para siempre (regla: los errores no bloquean permanentemente),
    /// así que se recupera el guard intoxicado.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl fmt::Debug for Shared {
    /// Volcado de diagnóstico sin exponer handles: el contenido de `Inner`
    /// incluye tipos sin `Debug` (handles) y no debe aparecer en logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.lock();
        f.debug_struct("Shared")
            .field("state", &inner.state)
            .field("generation", &inner.generation)
            .field("shutdown", &inner.shutdown)
            .finish()
    }
}

/// Tiempo transcurrido desde la creación del proceso, si la hay.
fn elapsed_ms(inner: &Inner) -> Option<u64> {
    inner
        .started_at
        .map(|started| started.elapsed().as_millis() as u64)
}

/// Lee el código de salida **sin esperar**: una sola llamada a
/// `WaitForSingleObject` con plazo 0 (`OwnedProcess::wait(Duration::ZERO)`).
/// Solo es válido llamarlo bajo el mutex. `None` = sigue vivo o no hay
/// proceso; el vigilante trata ambos como «sin evidencia de muerte».
fn exit_code_now(inner: &Inner) -> Option<u32> {
    match inner.process.as_ref() {
        Some(process) => process.wait(Duration::ZERO).ok().flatten(),
        None => None,
    }
}

/// Transfiere la posesión del proceso al sacante y devuelve su tiempo de
/// servicio. Debe llamarse bajo el mutex; la limpieza del devuelto se hace
/// **fuera**.
fn detach_process(inner: &mut Inner) -> (Option<OwnedProcess>, Option<u64>) {
    inner.stopped_at = Some(Instant::now());
    (inner.process.take(), elapsed_ms(inner))
}

/// Transfiere proceso y lectores de la generación, publicando el drenaje bajo
/// el mismo bloqueo que los retira (ningún `start` puede pasar por alto a los
/// lectores retirados). Debe llamarse bajo el mutex; la limpieza de los
/// devueltos se hace **fuera** con [`drain_process_and_capture`].
fn detach_process_and_capture(
    inner: &mut Inner,
    shared: &Shared,
) -> (Option<OwnedProcess>, Option<CaptureRunning>, Option<u64>) {
    let (process, uptime_ms) = detach_process(inner);
    let capture = inner.capture.take();
    if capture.is_some() {
        shared.captures_in_join.fetch_add(1, Ordering::Relaxed);
    }
    (process, capture, uptime_ms)
}

/// Limpieza fuera del mutex de un par retirado por
/// [`detach_process_and_capture`]: termina (si aún viviera) y cierra el job
/// del proceso, y después cancela+une con tope de tiempo los lectores. El
/// orden proceso→lectores hace que el drenaje final vea la salida pendiente.
fn drain_process_and_capture(
    shared: &Shared,
    process: Option<OwnedProcess>,
    capture: Option<CaptureRunning>,
) {
    drop(process); // terminate por RAII si aún viviera; cierre del job
    if let Some(mut capture) = capture {
        capture.cancel_and_join_all(); // acotado (ver docs de `capture`)
        shared.captures_in_join.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Supervisor de un único proceso propio.
///
/// Es `Send + Sync`: puede guardarse en el estado de Tauri y compartirse con
/// `Arc`. Al perderse de alcance ([`Drop`]) pide parada inmediata (forzada) y
/// devuelve al vigilante: no queda ni proceso ni árbol (el Job Object lo
/// garantiza al cerrarse).
#[derive(Debug)]
pub struct Supervisor {
    shared: Arc<Shared>,
}

/// Presupuesto mínimo de espera del drenaje de lectores cuando aún no se ha
/// comprometido ninguna captura (los valores reales se publican al arranque).
const MIN_CAPTURE_DRAIN_MS: u64 = 2_000;

/// Tiempo que puede llegar a tardar el drenaje acotado de una captura con la
/// configuración dada: intervalos de sondeo + drenaje final + margen amplio
/// de planificación. Es una cota conservadora derivada de los términos que
/// el propio lector se fija; el join no puede excederla salvo pánico.
fn capture_drain_budget(cfg: &CaptureConfig) -> Duration {
    cfg.poll_interval + cfg.final_drain + Duration::from_millis(1_000)
}

impl Supervisor {
    pub fn new(config: SupervisorConfig) -> Self {
        Self {
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    state: SupervisorState::Stopped,
                    generation: 0,
                    process: None,
                    started_at: None,
                    stopped_at: None,
                    exit_code: None,
                    uptime_ms: None,
                    last_error: None,
                    run_label: None,
                    managed_run: None,
                    run_generation: 0,
                    chat_from_sequence: None,
                    spare: false,
                    program: None,
                    start_requests: 0,
                    stop_requests: 0,
                    restart_requests: 0,
                    ready_count: 0,
                    unexpected_terminations: 0,
                    shutdown: false,
                    capture: None,
                }),
                config: config.normalized(),
                watchers_alive: AtomicUsize::new(0),
                log_buffer: Arc::new(Mutex::new(LogBuffer::new())),
                captures_in_join: AtomicUsize::new(0),
                capture_drain_budget_ms: AtomicU64::new(MIN_CAPTURE_DRAIN_MS),
            }),
        }
    }

    /// Pide un arranque.
    ///
    /// Flujo: reserva `Starting` + generación bajo el mutex → se crea el
    /// proceso **fuera** del mutex → se compromete (o se descarta, si alguien
    /// pidió parar mientras tanto). Si el proceso queda vivo, se lanza el
    /// vigilante de esta generación, que hará los sondeos de disponibilidad y
    /// luego velará por la vida del proceso.
    ///
    /// Devuelve `Err` si ya había actividad ([`SupervisorError::AlreadyActive`]),
    /// si la capa nativa rechazó crear el proceso, o si una parada interrumpió
    /// el arranque. Nunca deja procesos vivos en ninguna de las tres salidas.
    pub fn start(
        &self,
        options: &SpawnOptions,
        probe: Arc<dyn ReadinessProbe>,
    ) -> Result<(), SupervisorError> {
        self.start_inner(options, probe, None, None, Turn::Only)
    }

    /// Pide un arranque con captura de stdout/stderr (Fase 2.1D.3D.2).
    ///
    /// Idéntico a [`Supervisor::start`] en su máquina de estados, con dos
    /// diferencias:
    /// * el proceso se crea con [`spawn_captured`] y sus conductos pasan de
    ///   inmediato a los lectores de [`super::capture`], que publican en el
    ///   buffer del supervisor [`Supervisor::log_buffer`] con la generación
    ///   reservada en este arranque;
    /// * no se reserva generación mientras haya lectores de ejecuciones
    ///   anteriores sin drenar (ver [`Supervisor::capture_drains_in_flight`]).
    ///
    /// En todos los caminos de fallo (lanzamiento rechazado, parada durante
    /// el arranque, fallo del vigilante posterior) los lectores se cancelan,
    /// se unen de forma acotada y sus conductos se cierran por RAII después
    /// de terminar al proceso: no quedan hilos ni handles vivos.
    pub fn start_captured(
        &self,
        options: &SpawnOptions,
        probe: Arc<dyn ReadinessProbe>,
        capture_config: CaptureConfig,
    ) -> Result<(), SupervisorError> {
        self.start_inner(options, probe, Some(capture_config), None, Turn::Only)
    }

    /// [`Supervisor::start_captured`] con vínculo de ejecución (Fase 2.1E.2B /
    /// 2.1E.3A): la etiqueta viaja en [`SupervisorStatus::run_label`] mientras
    /// la ejecución esté en curso, y el [`ManagedLaunch`] (perfil + puerto
    /// efectivo del lanzamiento) queda asociado a la generación que se reserva
    /// aquí. Ambos se fijan bajo el mismo bloqueo de la reserva, de modo que
    /// ningún estado puede mostrar datos que no pertenezcan a la generación
    /// vigente. Es la vía de arranque de la capa IPC, que lanza siempre
    /// perfiles y quiere poder publicar qué perfil está en marcha y con qué
    /// puerto —sin exponer nunca el puerto por el contrato de
    /// `SupervisorStatus`— para poder consultar su servicio (2.1E.3A).
    pub fn start_captured_labeled(
        &self,
        options: &SpawnOptions,
        probe: Arc<dyn ReadinessProbe>,
        capture_config: CaptureConfig,
        launch: Option<ManagedLaunch>,
    ) -> Result<(), SupervisorError> {
        self.start_in_turn(options, probe, capture_config, launch, Turn::Only)
    }

    /// [`Supervisor::start_captured_labeled`] de un arranque que puede ser una prueba, o el
    /// repuesto de otra ([`Turn`]).
    pub fn start_in_turn(
        &self,
        options: &SpawnOptions,
        probe: Arc<dyn ReadinessProbe>,
        capture_config: CaptureConfig,
        launch: Option<ManagedLaunch>,
        turn: Turn,
    ) -> Result<(), SupervisorError> {
        self.start_inner(options, probe, Some(capture_config), launch, turn)
    }

    /// No hay repuesto para esa generación: si ha fallado, que se vea.
    pub fn no_spare(&self, generation: u64) {
        let mut inner = self.shared.lock();
        if inner.generation == generation {
            inner.spare = false;
        }
    }

    /// El programa que hay en marcha. Mientras se prueba una versión nueva de un motor, no es el
    /// que dice el perfil.
    pub fn running_program(&self) -> Option<PathBuf> {
        let inner = self.shared.lock();
        let program = inner.program.clone();
        program.filter(|_| inner.process.is_some())
    }

    /// En qué quedó el arranque de esa generación.
    pub fn started(&self, generation: u64) -> Started {
        let inner = self.shared.lock();
        if inner.generation != generation || inner.shutdown {
            return Started::Gone;
        }
        match inner.state {
            SupervisorState::Starting => Started::Pending,
            SupervisorState::Ready => Started::Ready,
            SupervisorState::Error => Started::Failed,
            SupervisorState::Stopping | SupervisorState::Stopped => Started::Gone,
        }
    }

    /// El buffer de registros del supervisor. Los lectores de cada generación
    /// publican en él; los consumidores pueden consultarlo en cualquier
    /// momento filtrando por generación ([`super::logs::LogQuery::generation`]).
    pub fn log_buffer(&self) -> Arc<Mutex<LogBuffer>> {
        Arc::clone(&self.shared.log_buffer)
    }

    /// Nº de drenajes de lectores (cancel + join acotado) actualmente en
    /// vuelo tras invalidar una generación. `start` espera acotadamente a
    /// que llegue a 0 antes de reservar.
    pub fn capture_drains_in_flight(&self) -> usize {
        self.shared.captures_in_join.load(Ordering::Relaxed)
    }

    /// Generación de la ejecución en curso o, parado, de la última que hubo
    /// (`0` = ninguna todavía).
    pub fn last_run_generation(&self) -> u64 {
        self.shared.lock().run_generation
    }

    /// T6 — Un turno de chat va a salir hacia la ejecución `generation`: lo
    /// que el motor escriba desde ahora podría llevar parte de la pregunta.
    /// Se llama ANTES de enviar. Sin efecto si ya estaba marcada o si esa
    /// ejecución ya no es la actual.
    pub fn mark_conversation(&self, generation: u64) {
        let next = next_log_sequence(&self.shared);
        let mut inner = self.shared.lock();
        if inner.run_generation == generation {
            inner.chat_from_sequence.get_or_insert(next);
        }
    }

    /// T6 — Registros de la última ejecución que NO pueden contener una
    /// conversación, por construcción: del motor, solo lo escrito antes de
    /// que pudiera atender (antes de quedar disponible y antes del primer
    /// turno); después, solo los eventos del propio supervisor. Se decide por
    /// secuencia, no por hora: un cambio de reloj no abre la puerta.
    pub fn run_logs_without_chat(&self) -> RunLogsWithoutChat {
        let (generation, chat_from) = {
            let inner = self.shared.lock();
            (inner.run_generation, inner.chat_from_sequence)
        };
        let records = self
            .lock_log_buffer()
            .snapshot_generation(generation, usize::MAX)
            .records;
        let total = records.len();
        let records: Vec<LogRecord> = records
            .into_iter()
            .filter(|record| {
                record.source == LogSource::Supervisor
                    || chat_from.is_none_or(|from| record.sequence < from)
            })
            .collect();
        RunLogsWithoutChat {
            withheld: total - records.len(),
            records,
        }
    }

    /// T6 — Perfil y procesos vivos de la ejecución gestionada (los de su Job
    /// Object: el motor y sus descendientes). `None` = no hay proceso. Solo
    /// lectura.
    pub fn managed_processes(&self) -> Option<ManagedProcesses> {
        let inner = self.shared.lock();
        let process = inner.process.as_ref()?;
        Some(ManagedProcesses {
            profile_id: inner.run_label.clone(),
            pids: process.job_process_ids(),
        })
    }

    /// Bloquea el buffer de registros. El envenenamiento se tolera igual que
    /// en los lectores ([`super::capture`]): el mutex solo protege un
    /// `LogBuffer`, y uno envenenado por un pánico a mitad de `push` sigue
    /// siendo utilizable (simplemente falta el registro que abortó).
    fn lock_log_buffer(&self) -> MutexGuard<'_, LogBuffer> {
        self.shared
            .log_buffer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Generaciones con registros aún conservados en el buffer, en orden
    /// ascendente (Fase 2.1D.3D.3). Incluye la en curso y las anteriores que
    /// el buffer no ha descartado aún. Coste acotado (una pasada del buffer).
    pub fn retained_generations(&self) -> Vec<u64> {
        self.lock_log_buffer().generations()
    }

    /// Diagnóstico bajo demanda de una ejecución concreta a partir de los
    /// registros **reales** del buffer (Fase 2.1D.3D.3).
    ///
    /// Flujo: copia acotada de los registros de `generation` bajo el mutex
    /// del buffer → se **libera el bloqueo** → el motor de diagnóstico
    /// analiza la copia fuera de él. Así el coste del análisis no bloquea a
    /// los lectores ni a otras consultas, y puede repetirse tantas veces
    /// como quiera el consumidor sin tocar procesos ni estado del supervisor.
    ///
    /// Garantías del informe:
    /// * Exclusivamente registros de `generation` (los hallazgos no mezclan
    ///   ejecuciones) y exclusivamente texto ya saneado y redactado.
    /// * Los hallazgos citan la evidencia por `sequence` (el texto sigue
    ///   viviendo solo en el buffer; aquí no se copia ninguna segunda vez).
    /// * Los indicadores `snapshot_capped` y `buffer_discontinuity` señalan
    ///   cuando la evidencia pudo perderse (corte de la copia, descartes del
    ///   buffer por saturación o limpiezas): su presencia impide leer
    ///   «sin hallazgos» como «sin errores».
    ///
    /// Nunca modifica nada: no cambia parámetros, no ejecuta recomendaciones,
    /// no termina ni lanza procesos. `limits` acota solo la salida del motor
    /// (la copia de entrada está acotada por los límites del propio buffer).
    pub fn diagnose_generation(
        &self,
        generation: u64,
        limits: &DiagnosticsLimits,
    ) -> SupervisorDiagnostics {
        // Copia acotada bajo el mutex…
        let snapshot = {
            let buffer = self.lock_log_buffer();
            // `usize::MAX`: el tope real lo fija el propio buffer
            // (`max_records`), que es la cota que se quiere respetar.
            buffer.snapshot_generation(generation, usize::MAX)
        };
        // …y análisis fuera de él (los lectores pueden publicar mientras).
        let findings = diagnose_with_limits(&snapshot.records, limits);
        SupervisorDiagnostics {
            generation,
            findings,
            records_analyzed: snapshot.records.len(),
            records_in_buffer: snapshot.total_in_generation,
            snapshot_capped: snapshot.snapshot_capped,
            buffer_discontinuity: snapshot.discontinuity(),
            dropped_records: snapshot.dropped_records,
            cleared_records: snapshot.cleared_records,
            truncated_records: snapshot.truncated_records,
        }
    }

    /// Espera acotada, **fuera del mutex**, a que los drenajes de lectores de
    /// generaciones anteriores terminen. La espera tiene plazo (presupuesto
    /// publicado de la última captura + `stop_timeout`); si se agota, se
    /// devuelve `AlreadyActive` en lugar de arriesgarse a solapar lectores.
    fn await_capture_drains(&self) -> Result<(), SupervisorError> {
        let budget_ms = self.shared.capture_drain_budget_ms.load(Ordering::Relaxed);
        let deadline = Instant::now()
            + Duration::from_millis(budget_ms.max(MIN_CAPTURE_DRAIN_MS))
            + self.shared.config.stop_timeout;
        while self.shared.captures_in_join.load(Ordering::Relaxed) > 0 {
            if Instant::now() >= deadline {
                return Err(SupervisorError::AlreadyActive);
            }
            thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// Núcleo común de [`Supervisor::start`], [`Supervisor::start_captured`] y
    /// sus variantes etiquetadas. `launch` alimenta a la vez
    /// [`SupervisorStatus::run_label`] (su `profile_id`) y el vínculo de
    /// servicio de la generación (ver
    /// [`Supervisor::start_captured_labeled`]).
    fn start_inner(
        &self,
        options: &SpawnOptions,
        probe: Arc<dyn ReadinessProbe>,
        capture_config: Option<CaptureConfig>,
        launch: Option<ManagedLaunch>,
        turn: Turn,
    ) -> Result<(), SupervisorError> {
        let label = launch.as_ref().map(|l| l.profile_id.clone());
        // 0. Lectores de una ejecución anterior siguen drenando: esperar
        //    acotadamente fuera del mutex (nunca reservar generación con
        //    lectores anteriores vivos).
        self.await_capture_drains()?;

        // 1. Reserva: check-and-set atómico bajo el único mutex.
        let generation = {
            let mut inner = self.shared.lock();
            if let Turn::Instead(failed) = turn
                && !(inner.spare
                    && inner.state == SupervisorState::Error
                    && inner.generation == failed)
            {
                return Err(SupervisorError::StoppedDuringStart);
            }
            match inner.state {
                SupervisorState::Stopped | SupervisorState::Error => {
                    debug_assert!(
                        inner.capture.is_none(),
                        "estado {:?} no debe tener lectores sin drenar",
                        inner.state
                    );
                    inner.generation += 1;
                    inner.state = SupervisorState::Starting;
                    inner.spare = matches!(turn, Turn::WithSpare);
                    inner.program = Some(options.program.clone());
                    inner.start_requests += 1;
                    inner.exit_code = None;
                    inner.uptime_ms = None;
                    inner.last_error = None;
                    inner.run_label = label;
                    inner.managed_run = launch;
                    inner.run_generation = inner.generation;
                    inner.chat_from_sequence = None;
                    inner.started_at = None;
                    inner.process = None; // no debería haber ninguno: defensivo
                    inner.capture = None; // idem
                    inner.generation
                }
                SupervisorState::Starting | SupervisorState::Ready | SupervisorState::Stopping => {
                    return Err(SupervisorError::AlreadyActive);
                }
            }
        };

        // 2. Creación del proceso sin sostener el mutex (CreateProcessW es
        //    acotado, pero nunca se bloquea el estado con trabajo externo).
        //    Con captura, los conductos pasan al instante a los lectores: el
        //    generador de salida nunca puede bloquear contra el tope del
        //    conducto aunque nadie haya comprometido la generación todavía.
        let created = match capture_config {
            None => spawn(options.clone()).map(|process| (process, None)),
            Some(_) => spawn_captured(options.clone())
                .map(|SpawnedProcess { process, pipes }| (process, Some(pipes))),
        };

        // 3. Compromiso revalidado por generación.
        let (orphan, outcome) = match created {
            Ok((process, pipes)) => {
                // Los lectores arrancan fuera del mutex, con la generación
                // ya reservada. Desde aquí el supervisor es el dueño de los
                // conductos sea cuál sea el resultado del compromiso.
                let capture = match capture_config {
                    None => None,
                    Some(cfg) => {
                        let pipes = pipes.expect("captura pedida: los conductos existen");
                        self.shared.capture_drain_budget_ms.store(
                            capture_drain_budget(&cfg).as_millis() as u64,
                            Ordering::Relaxed,
                        );
                        match start_capture(
                            pipes,
                            Arc::clone(&self.shared.log_buffer),
                            generation,
                            cfg,
                        ) {
                            Ok(capture) => Some(capture),
                            Err(error) => {
                                // Sin lectores la captura no puede cumplirse:
                                // se termina al recién nacido fuera del mutex
                                // (`start_capture` ya cerró ambos conductos al
                                // fallar) y se registra el fallo si seguimos
                                // siendo dueños de la generación reservada.
                                let _ = process.terminate(); // acotada (5 s)
                                let mut inner = self.shared.lock();
                                if inner.generation == generation {
                                    inner.state = SupervisorState::Error;
                                    inner.last_error = Some(
                                        UiText::new("supervisor.last.logReaders")
                                            .text("error", error.to_string()),
                                    );
                                }
                                drop(inner);
                                drop(process); // cierre de job, fuera del mutex
                                return Err(SupervisorError::SpawnFailed(UiText::literal(
                                    error.to_string(),
                                )));
                            }
                        }
                    }
                };
                let mut inner = self.shared.lock();
                if inner.generation != generation {
                    // Una parada pidió parar mientras creábamos: terminar al
                    // recién nacido y drenar sus lectores fuera del mutex
                    // (nunca llegó a ser gestionado; los registros que
                    // publicaron llevan una generación ya invalidada). Se
                    // termina ANTES de unir lectores: su drenaje final ve la
                    // salida pendiente y el EOF llega rápido.
                    // La cuenta del drenaje se publica bajo el mismo bloqueo
                    // que lo constata: ningún `start` posterior puede reservar
                    // generación sin esperarlo (invariante `captures_in_join`).
                    if capture.is_some() {
                        self.shared.captures_in_join.fetch_add(1, Ordering::Relaxed);
                    }
                    drop(inner);
                    let _ = process.terminate(); // acotada (5 s internos)
                    if let Some(mut capture) = capture {
                        capture.cancel_and_join_all();
                        self.shared.captures_in_join.fetch_sub(1, Ordering::Relaxed);
                    }
                    // El cierre del job queda en el drop diferido de `orphan`.
                    (Some(process), Err(SupervisorError::StoppedDuringStart))
                } else {
                    // Estado garantizado: sigue en Starting y nadie pudo parar
                    // tras comprobar la generación (parar habría incrementado).
                    debug_assert_eq!(inner.state, SupervisorState::Starting);
                    debug_assert!(inner.capture.is_none());
                    let pid = process.process_id();
                    inner.process = Some(process);
                    inner.capture = capture;
                    inner.started_at = Some(Instant::now());
                    drop(inner);
                    if let Err(error) =
                        Self::spawn_watcher(Arc::clone(&self.shared), generation, pid, probe)
                    {
                        // Sin vigilante nunca llegaría la sonda ni se vigilaría
                        // la vida del proceso: el arranque se trata como
                        // fallido. Si una parada válida ya se hizo cargo
                        // (generación descartada), ella limpia; si no, la
                        // retirada es aquí, con la contabilidad de drenajes.
                        let mut inner = self.shared.lock();
                        if inner.generation == generation {
                            debug_assert_eq!(inner.state, SupervisorState::Starting);
                            let (process, capture, uptime_ms) =
                                detach_process_and_capture(&mut inner, &self.shared);
                            inner.state = SupervisorState::Error;
                            inner.uptime_ms = uptime_ms;
                            inner.last_error = Some(
                                UiText::new("supervisor.last.watcher")
                                    .text("error", error.to_string()),
                            );
                            drop(inner);
                            drain_process_and_capture(&self.shared, process, capture);
                        }
                        return Err(SupervisorError::SpawnFailed(UiText::literal(
                            error.to_string(),
                        )));
                    }
                    (None, Ok(()))
                }
            }
            Err(error) => {
                // La capa nativa ya limpió lo que creó (p. ej. rechazó el Job
                // Object tras crear al candidato: lo terminó ella misma; o los
                // conductos no pudieron crearse, caso en el que no hay proceso
                // ni conductos). Aquí solo registramos el fallo si seguimos
                // siendo dueños.
                let mut inner = self.shared.lock();
                if inner.generation == generation {
                    inner.state = SupervisorState::Error;
                    inner.last_error = Some(error.text());
                }
                (None, Err(SupervisorError::SpawnFailed(error.text())))
            }
        };
        // Limpieza del huérfano, fuera del mutex (terminate + cierre de job).
        drop(orphan);
        outcome
    }

    /// Pide la parada del proceso gestionado. Idempotente: si no hay nada vivo
    /// o otra hilo ya está parando, no hace nada y devuelve Ok.
    ///
    /// La terminación es **forzada** (ver docs del módulo): `TerminateProcess`
    /// sobre el proceso propio + cierre del Job que contiene el árbol. La
    /// espera interna de `terminate` (5 s) y la recogida del código
    /// (`stop_timeout`) están acotadas; el proceso ya no es accesible para
    /// nadie más (nadie puede lanzar mientras el estado es `Stopping`).
    ///
    /// Con captura en marcha, los lectores se detached bajo el mutex y se
    /// cancelan+unen fuera de él **después** de terminar al proceso: el
    /// drenaje final (acotado) recoge así la salida pendiente del hijo. El
    /// contador `captures_in_join` queda publicado bajo el mismo bloqueo que
    /// los retira, de modo que ningún `start` posterior puede reservar
    /// generación sin esperarlos.
    pub fn stop(&self) {
        self.stop_matching(None);
    }

    /// Cuánto hace que se paró el último motor, o se cayó. Quien arranca otro sabe así
    /// que la tarjeta puede estar todavía soltando su memoria.
    pub fn stopped_ago(&self) -> Option<Duration> {
        self.shared.lock().stopped_at.map(|at| at.elapsed())
    }

    /// Para la ejecución solo si es la que se lanzó con `profile_id`: quien
    /// arranca un motor por su cuenta (la prueba de velocidad) no puede parar
    /// el que otro haya arrancado después. Se decide bajo el mismo bloqueo
    /// que la retira.
    pub fn stop_run(&self, profile_id: &str) {
        self.stop_matching(Some(profile_id));
    }

    fn stop_matching(&self, only: Option<&str>) {
        let taken = {
            let mut inner = self.shared.lock();
            if only.is_some() && inner.run_label.as_deref() != only {
                return;
            }
            match inner.state {
                SupervisorState::Stopped => return,
                SupervisorState::Error => {
                    // El vigilante ya soltó el proceso muerto: queda cerrar el
                    // ciclo a `Stopped` (transición válida y sin nada que
                    // terminar). Defensivo: si quedara un proceso o lectores,
                    // se recogen.
                    inner.generation += 1;
                    inner.state = SupervisorState::Stopped;
                    inner.stop_requests += 1;
                    inner.run_label = None;
                    inner.managed_run = None;
                    let capture = inner.capture.take();
                    if capture.is_some() {
                        self.shared.captures_in_join.fetch_add(1, Ordering::Relaxed);
                    }
                    (inner.process.take(), inner.started_at.take(), capture)
                }
                SupervisorState::Stopping => return, // otro hilo lo está haciendo
                SupervisorState::Starting | SupervisorState::Ready => {
                    // Invalida al vigilante y a cualquier compromiso en vuelo
                    // de la generación que paramos.
                    inner.generation += 1;
                    inner.state = SupervisorState::Stopping;
                    inner.stop_requests += 1;
                    let capture = inner.capture.take();
                    // La cuenta se publica bajo el mismo bloqueo que retira
                    // los lectores: un `start` concurrente los verá.
                    if capture.is_some() {
                        self.shared.captures_in_join.fetch_add(1, Ordering::Relaxed);
                    }
                    (inner.process.take(), inner.started_at.take(), capture)
                }
            }
        };
        let (process, started_at, capture) = taken;
        // Terminación, cierre y drenaje de lectores siempre fuera del mutex.
        let (code, uptime_ms) = match process {
            Some(process) => {
                let _ = process.terminate(); // acotada (5 s internos)
                let code = process.wait(self.shared.config.stop_timeout).ok().flatten();
                let uptime_ms = started_at.map(|started| started.elapsed().as_millis() as u64);
                drop(process); // cierre de job: mata al árbol heredado
                (code, uptime_ms)
            }
            // Arranque en vuelo sin proceso aún: el compromiso del `start` lo
            // matará al ver la generación descartada.
            None => (None, None),
        };
        if let Some(mut capture) = capture {
            // El proceso ya está muerto (o nunca llegó a existir): EOF
            // inmediato o drenaje por tope de tiempo. Ambos acotados.
            capture.cancel_and_join_all();
            self.shared.captures_in_join.fetch_sub(1, Ordering::Relaxed);
        }
        let mut inner = self.shared.lock();
        if inner.state == SupervisorState::Stopping {
            inner.state = SupervisorState::Stopped;
            inner.exit_code = code;
            inner.uptime_ms = uptime_ms;
            inner.started_at = None;
            inner.stopped_at = Some(Instant::now());
            // La ejecución terminó: la etiqueta de perfil describe solo
            // ejecuciones en curso (contrato de `run_label`), se limpia aquí,
            // la ruta normal tras `Starting`/`Ready`. El vínculo de servicio
            // corre la misma suerte: sin proceso no hay puerto que consultar.
            inner.run_label = None;
            inner.managed_run = None;
        }
    }

    /// Reinicio controlado: parada (forzada, documentada) seguida de arranque.
    /// Si otro hilo estuviera parando, espera acotadamente a que termine antes
    /// de lanzar; si la espera se agota, el arranque subsiguiente devolverá
    /// `AlreadyActive` en vez de solaparse.
    pub fn restart(
        &self,
        options: &SpawnOptions,
        probe: Arc<dyn ReadinessProbe>,
    ) -> Result<(), SupervisorError> {
        self.shared.lock().restart_requests += 1;
        self.stop();
        self.wait_not_active();
        self.start(options, probe)
    }

    /// [`Supervisor::restart`] con captura de stdout/stderr (ver
    /// [`Supervisor::start_captured`]).
    pub fn restart_captured(
        &self,
        options: &SpawnOptions,
        probe: Arc<dyn ReadinessProbe>,
        capture_config: CaptureConfig,
    ) -> Result<(), SupervisorError> {
        self.shared.lock().restart_requests += 1;
        self.stop();
        self.wait_not_active();
        self.start_captured(options, probe, capture_config)
    }

    /// [`Supervisor::restart_captured`] con vínculo de ejecución (ver
    /// [`Supervisor::start_captured_labeled`]).
    /// La parada cierra la ejecución anterior (su etiqueta y su vínculo de
    /// servicio) antes de reservar la nueva: no hay momento observable con
    /// dos etiquetas ni con el vínculo de una generación ya parada.
    pub fn restart_captured_labeled(
        &self,
        options: &SpawnOptions,
        probe: Arc<dyn ReadinessProbe>,
        capture_config: CaptureConfig,
        launch: Option<ManagedLaunch>,
    ) -> Result<(), SupervisorError> {
        self.shared.lock().restart_requests += 1;
        self.stop();
        self.wait_not_active();
        self.start_captured_labeled(options, probe, capture_config, launch)
    }

    /// Instantánea del servicio gestionado activo, lista para ser consultada
    /// de forma segura (2.1E.3A).
    ///
    /// Devuelve `Some` **solo** si el estado es `Starting` o `Ready` y existe
    /// proceso con vínculo de lanzamiento. En `Stopped`, `Stopping` y `Error`
    /// no hay servicio vivo imputable a esta app, así que no hay nada que
    /// consultar (fail-closed): el `run_label` puede sobrevivir en `Error`
    /// —contrato del estado— pero `Error` nunca es un servicio consultable.
    ///
    /// Todos los campos de la instantánea pertenecen a la misma generación y
    /// se capturan bajo el lock del supervisor: tras una parada, reinicio o
    /// cambio de generación, el consumidor que revalide `generation` antes de
    /// publicar descarta por sí solo los resultados de ejecuciones muertas.
    /// El `JobHandle` duplicado permite probar la titularidad de los puertos
    /// sin sostener el lock durante el probe (mismo patrón que el vigilante).
    pub fn service_binding(&self) -> Option<ServiceBinding> {
        let inner = self.shared.lock();
        if !matches!(
            inner.state,
            SupervisorState::Starting | SupervisorState::Ready
        ) {
            return None;
        }
        let launch = inner.managed_run.as_ref()?;
        let process = inner.process.as_ref()?;
        let pid = process.process_id();
        let job = process.job_handle().ok()?;
        Some(ServiceBinding {
            generation: inner.generation,
            profile_id: launch.profile_id.clone(),
            port: launch.port,
            pid,
            job,
        })
    }

    /// Espera acotada, fuera del mutex, a que el estado deje de ser
    /// `Stopping` (otro hilo pudo haber iniciado la parada). Plazo duro: la
    /// parada propia acota `terminate` (5 s) + la recogida del código
    /// (`stop_timeout`); se da margen para el hilo de otro llamante.
    ///
    /// `pub(crate)`: el IPC de reinicio lo necesita para revalidar el puerto
    /// de la nueva ejecución **después** de que la anterior esté completamente parada
    /// (ver `ipc::revalidar_puerto_tras_parada`).
    pub(crate) fn wait_not_active(&self) {
        let deadline =
            Instant::now() + self.shared.config.stop_timeout + Duration::from_millis(6_000);
        loop {
            {
                let inner = self.shared.lock();
                if matches!(
                    inner.state,
                    SupervisorState::Stopped | SupervisorState::Error
                ) {
                    break;
                }
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    /// Instantánea no bloqueante para la interfaz.
    pub fn status(&self) -> SupervisorStatus {
        let inner = self.shared.lock();
        // Ha fallado, pero hay repuesto: no es el final.
        let undecided = inner.spare && inner.state == SupervisorState::Error;
        let uptime_ms = match inner.state {
            // Proceso vivo (o muriendo en este instante): tiempo en curso.
            SupervisorState::Starting | SupervisorState::Ready | SupervisorState::Stopping => {
                elapsed_ms(&inner)
            }
            // Terminado: último tiempo registrado.
            SupervisorState::Stopped | SupervisorState::Error => inner.uptime_ms,
        };
        SupervisorStatus {
            state: if undecided {
                SupervisorState::Starting
            } else {
                inner.state
            },
            generation: inner.generation,
            pid: inner.process.as_ref().map(|p| p.process_id()),
            exit_code: inner.exit_code.filter(|_| !undecided),
            uptime_ms,
            last_error: inner.last_error.clone().filter(|_| !undecided),
            run_label: inner.run_label.clone(),
            start_requests: inner.start_requests,
            stop_requests: inner.stop_requests,
            restart_requests: inner.restart_requests,
            ready_count: inner.ready_count,
            unexpected_terminations: inner.unexpected_terminations,
        }
    }

    /// Hilo vigilante de una generación. Nace con el arranque comprometido y
    /// muere cuando la generación queda invalidada, el proceso muere, la sonda
    /// dictamina `Ready` y después el proceso se para, o el supervisor se
    /// destruye. Todas sus esperas son en trozos cortos que revalidan.
    ///
    /// Devuelve el error de creación del hilo (`Builder::spawn`, sin pánico):
    /// el llamante debe abortar el arranque y limpiar el proceso.
    fn spawn_watcher(
        shared: Arc<Shared>,
        generation: u64,
        pid: u32,
        probe: Arc<dyn ReadinessProbe>,
    ) -> std::io::Result<()> {
        #[cfg(test)]
        if crate::processes::windows::consume_fail_point(
            crate::processes::windows::FailPoint::WatcherThread,
        ) {
            return Err(std::io::Error::other(
                "fallo inyectado de creación del hilo vigilante",
            ));
        }
        // La cuenta de vigilantes vivos la mantienen los propios hilos al
        // empezar y al terminar su rutina.
        thread::Builder::new()
            .name(format!("law-supervisor-gen{generation}"))
            .spawn(move || {
                shared.watchers_alive.fetch_add(1, Ordering::Relaxed);
                run_watcher(Arc::clone(&shared), generation, pid, probe);
                shared.watchers_alive.fetch_sub(1, Ordering::Relaxed);
            })?;
        Ok(())
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        // Marca el cierre antes de parar: el vigilante sale en su próxima
        // comprobación (intervalos cortos) sin esperar ningún join, porque
        // los joins podrían durar más que la sonda. No se quedan recursos:
        // los vigilantes nunca poseen handles y salen por plazo acotado.
        self.shared.lock().shutdown = true;
        // Parada inmediata del proceso propio si lo hubiera: cerrar el Job
        // (Drop de OwnedProcess) termina al árbol completo.
        self.stop();
    }
}

/// Comprueba si el vigilante de `generation` sigue siendo el dueño válido de
/// las transiciones.
fn generation_current(inner: &Inner, generation: u64) -> bool {
    !inner.shutdown && inner.generation == generation
}

/// Secuencia que tendrá el próximo registro. Nunca se llama con el mutex del
/// estado tomado (los dos bloqueos no se anidan).
fn next_log_sequence(shared: &Shared) -> u64 {
    shared
        .log_buffer
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .next_sequence()
}

/// Duerme hasta `interval` en trozos cortos, abortando la espera si la
/// generación deja de ser vigente o el supervisor se cierra. `false` = dejar
/// de trabajar.
fn sleep_bounded(shared: &Shared, generation: u64, interval: Duration) -> bool {
    const SLICE: Duration = Duration::from_millis(25);
    let deadline = Instant::now() + interval;
    while Instant::now() < deadline {
        let slice = (deadline - Instant::now()).min(SLICE);
        thread::sleep(slice);
        if !generation_current(&shared.lock(), generation) {
            return false;
        }
    }
    true
}

/// Rutina del vigilante: fase de disponibilidad (`Starting`) y fase de
/// vigilancia de vida (`Ready`). Ninguna transición se aplica sin revalidar
/// la generación bajo el mutex; las llamadas lentas (sonda, terminaciones)
/// siempre ocurren sin la llave.
///
/// En la fase de arranque, cada sondeo obtiene bajo el mutex un handle
/// duplicado del Job Object de la ejecución ([`JobHandle`]) y lo pasa a la
/// sonda para que vincule el servicio con el proceso gestionado o uno de sus
/// descendientes (Fase 2.1E.2B). El handle se libera **inmediatamente después
/// de cada sondeo**: mientras vivo, la duplicación retrasa el cierre del job,
/// y con él `KILL_ON_JOB_CLOSE`; liberarlo al acabar mantiene la contención
/// garantizada con un retraso acotado por los timeouts internos de la sonda.
fn run_watcher(shared: Arc<Shared>, generation: u64, pid: u32, probe: Arc<dyn ReadinessProbe>) {
    let config = shared.config.clone();

    // --- Fase 1: disponibilidad (estado esperado: Starting) ---
    let deadline = Instant::now() + config.ready_timeout;
    loop {
        // 1a. Validez y vida (solo llamadas acotadas bajo el mutex), y
        //     obtención del handle del job para el sondeo. Sin proceso propio
        //     no hay nada que sondear, y sin handle del job la pertenencia no
        //     puede verificarse: en ambos casos la sonda ni se llama (no hay
        //     evidencia posible) y el ciclo se reintenta hasta la caducidad.
        let mut job = None;
        {
            let mut inner = shared.lock();
            if !generation_current(&inner, generation) {
                return; // la generación ya tiene otro dueño (stop/restart/cierre)
            }
            if inner.state != SupervisorState::Starting {
                return; // alguien paró; él se ocupa de la limpieza
            }
            if let Some(code) = exit_code_now(&inner) {
                // Muerte espontánea durante el arranque.
                let (process, capture, uptime_ms) = detach_process_and_capture(&mut inner, &shared);
                inner.state = SupervisorState::Error;
                inner.exit_code = Some(code);
                inner.uptime_ms = uptime_ms;
                inner.unexpected_terminations += 1;
                inner.last_error = Some(
                    UiText::new("supervisor.last.endedStarting")
                        .int("pid", pid)
                        .int("code", code),
                );
                drop(inner);
                // Limpieza fuera del mutex: proceso y lectores (drenaje acotado).
                drain_process_and_capture(&shared, process, capture);
                return;
            }
            // Duplicar el handle es una llamada nativa inmediata y de solo
            // lectura: apta para hacerse bajo el mutex. Si falla, se deja
            // constar en `last_error` para que sea visible en estado y
            // diagnóstico; el sondeo subsiguiente reintentará.
            match inner.process.as_ref().map(|p| p.job_handle()) {
                Some(Ok(handle)) => job = Some(handle),
                Some(Err(error)) => {
                    inner.last_error = Some(
                        UiText::new("supervisor.last.jobNotQueried")
                            .int("pid", pid)
                            .text("error", error.to_string()),
                    );
                }
                // `Starting` sin proceso es transitorio interno imposible; si
                // ocurriera, se trata igual: sin evidencia no se sondea.
                None => {
                    inner.last_error =
                        Some(UiText::new("supervisor.last.notOwned").int("pid", pid));
                }
            }
        }
        // Desde aquí el motor podría estar ya atendiendo: si la sonda acierta,
        // lo que escriba a partir de este punto no se da por libre de chat.
        let chat_from = next_log_sequence(&shared);
        // 1b. Sonda fuera del mutex: es la parte «de red». Sin handle del job
        //     no se llama a la sonda: afirmar `Ready` sin poder verificar la
        //     pertenencia violaría el contrato (fail-closed).
        let ready = match &job {
            Some(handle) => probe.is_ready(pid, handle),
            None => false,
        };
        // Liberar el handle del job ahora: ver nota del doc de `run_watcher`.
        drop(job);
        // 1c. Compromiso revalidado.
        {
            let mut inner = shared.lock();
            if !generation_current(&inner, generation) {
                return;
            }
            if inner.state != SupervisorState::Starting {
                return;
            }
            if ready {
                inner.state = SupervisorState::Ready;
                inner.spare = false;
                inner.ready_count += 1;
                inner.last_error = None;
                inner.chat_from_sequence.get_or_insert(chat_from);
                break; // paso a vigilar la vida
            }
            if Instant::now() >= deadline {
                // Timeout de disponibilidad: matar al proceso (propio, ya
                // contenido) y pasar a Error.
                let (process, capture, uptime_ms) = detach_process_and_capture(&mut inner, &shared);
                inner.state = SupervisorState::Error;
                inner.uptime_ms = uptime_ms;
                inner.last_error = Some(
                    UiText::new("supervisor.last.notReady")
                        .text("timeout", format!("{:?}", config.ready_timeout)),
                );
                drop(inner);
                if let Some(process) = process {
                    let _ = process.terminate(); // acotada (5 s internos)
                    let code = process.wait(Duration::from_millis(5_000)).ok().flatten();
                    let mut inner = shared.lock();
                    // Solo si seguimos siendo los dueños del relato: si para
                    // entonces otro hilo terminó de parar, él registró el código.
                    if generation_current(&inner, generation)
                        && inner.state == SupervisorState::Error
                    {
                        inner.exit_code = code;
                    }
                    drop(inner); // cerrar el job nunca bajo el mutex
                    drop(process);
                }
                // Lectores: ya terminado el proceso, su EOF es inmediato y el
                // join queda acotado por el propio lector.
                drain_process_and_capture(&shared, None, capture);
                return;
            }
        }
        if !sleep_bounded(&shared, generation, config.poll_interval) {
            return;
        }
    }

    // --- Fase 2: vigilancia de vida (estado esperado: Ready) ---
    loop {
        {
            let mut inner = shared.lock();
            if !generation_current(&inner, generation) {
                return;
            }
            if inner.state != SupervisorState::Ready {
                return; // `stop` tomó el control del proceso
            }
            if let Some(code) = exit_code_now(&inner) {
                // Muerte espontánea tras estar `Ready`.
                let (process, capture, uptime_ms) = detach_process_and_capture(&mut inner, &shared);
                inner.state = SupervisorState::Error;
                inner.exit_code = Some(code);
                inner.uptime_ms = uptime_ms;
                inner.unexpected_terminations += 1;
                inner.last_error = Some(
                    UiText::new("supervisor.last.endedReady")
                        .int("pid", pid)
                        .int("code", code),
                );
                drop(inner);
                // El hijo ya murió: los lectores verán EOF y su join es
                // acotado. Proceso y conductos quedan liberados aquí mismo.
                drain_process_and_capture(&shared, process, capture);
                return;
            }
        }
        if !sleep_bounded(&shared, generation, config.monitor_interval) {
            return;
        }
    }
}
