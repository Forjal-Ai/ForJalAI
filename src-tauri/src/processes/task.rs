//! Procesos «de tarea» de corta duración (T1.5B).
//!
//! # Qué son
//!
//! Procesos que la app lanza Ella MISMA para tareas puntuales y acotadas —en
//! T1.5B, el Python base del equipo (para crear la `.venv` de una instalación)
//! y el pip de esa venv (para instalar sus requisitos y comprobarla)—. NO son
//! motores: el ciclo de vida de los motores es exclusivo del supervisor
//! (`supervisor.rs`). Esta capa los llama «tarea» porque su modelo es el de
//! una ejecución de corta duración con principio y fin observables: se lanza,
//! se espera su término (o se agota su plazo), se recoge su salida y muere.
//!
//! # Garantías (herencia de la capa nativa, sin duplicarla)
//!
//! - El lanzamiento es [`spawn_captured`](super::windows::spawn_captured):
//!   Job Object propio con `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, creación
//!   suspendida → asignación al job → reanudación, stdout/stderr en conductos
//!   anónimos independientes y stdin a NUL. Sin shell y con los argumentos
//!   como vector separado ([`SpawnOptions`]): nunca una línea de comandos
//!   concatenada ni `cmd /c`.
//! - Al perderse de alcance el proceso poseído (éxito, timeout, cancelación o
//!   pánico), `Drop` lo termina y cierra su job: el árbol completo muere con
//!   la app o con la tarea. Ninguna espera es infinita.
//! - La salida se recoge con lecturas NO bloqueantes (`PeekNamedPipe` +
//!   lectura del disponible), acotadas por bytes por conducto: se CONSERRVA
//!   hasta el tope y se SIGUE drenando después (descartando) para que un hijo
//!   que escriba mucho nunca se bloquee contra un conducto lleno.
//!
//! # Acotamiento (todo declarado)
//!
//! - `timeout`: plazo TOTAL de la tarea (`None` = sin plazo total). Agotado,
//!   el proceso se termina (`TerminateProcess`) y el resultado se declara
//!   `timed_out`. T1.5B: `pip install` no tiene tope total (su duración
//!   legítima depende de la red y de las dependencias fijadas).
//! - `inactivity_timeout`: plazo de INACTIVIDAD (T1.5B): sin salida en
//!   ningún conducto durante su plazo, el proceso se termina y el resultado
//!   se declara `inactivity_timed_out`. Toda salida reinicia el plazo. Con
//!   el sondeo de E/S activo (CORRECCIÓN 3 T1.7B: `io_poll_interval` +
//!   `io_observer`), la actividad MEDIDA también lo reinicia: unos
//!   contadores del kernel que avanzan son actividad real, aunque el hijo
//!   no hable por los conductos.
//! - `on_output`: observador de salida EN FLUJO (T1.5B: conteo de paquetes
//!   de pip): recibe bytes crudos por trozo leído. Ve TODO lo leído mientras
//!   la capa ejecuta la tarea, incluido lo drenado tras el término del hijo
//!   (drenaje final): sin eso, las últimas líneas de pip se perderían y el
//!   conteo de paquetes sería incompleto.
//! - `io_poll_interval` + `io_observer` (CORRECCIÓN 3 T1.7B): sondeo de los
//!   contadores de E/S del job (bytes LEÍDOS/ESCRITOS por todo el árbol,
//!   medidos por el kernel) a un intervalo dado, notificados al observador
//!   en flujo. Un hijo que trabaja de forma sostenida tiene actividad MEDIDA
//!   aunque reporte poco: la medida alimenta el reloj de actividad y los
//!   medidores del dominio que la pida (descarga de Strata). La consulta
//!   fallida omite la muestra y se DECLARA (nunca derruba la tarea).
//! - `max_output_bytes`: tope de bytes CONSERVADOS por conducto (lo que se
//!   descarta después se pierde: el hijo ya murió o morirá).
//! - `cancel`: token de cancelación COLABORATIVA comprobado en cada iteración
//!   del sondeo; activado, el proceso se termina y el resultado se declara
//!   `cancelled`. Como en el resto de la capa, una espera en curso no se
//!   interrumpe (el sondeo la acota).
//! - Tras el término (o la terminación forzada) hay un DRENAJE FINAL acotado
//!   por tiempo: si un descendiente heredado conserva el extremo de escritura,
//!   los bytes restantes se abandonan (mueren con el job).
//!
//! # Uso
//!
//! [`run_task_process`] bloquea hasta el término de la tarea (o su plazo):
//! debe ejecutarse fuera del hilo del runtime de Tauri (pool de bloqueo),
//! como todo trabajo bloqueante del proyecto.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{
    Confinement, JobIoCounters, LogPipes, OwnedProcess, PipeReadHandle, SpawnOptions,
    SpawnedProcess, spawn_captured, spawn_confined,
};
use crate::processes::error::ProcessError;

/// Plazo TOTAL por defecto de una tarea (provisional: se revisará con las
/// ejecuciones reales de T1.5B; toda espera queda acotada por este plazo).
pub const DEFAULT_TASK_TIMEOUT: Duration = Duration::from_secs(300);

/// Bytes conservados por defecto POR conducto (lo excedente se drena y se
/// descarta: el límite acota la memoria retenida, no el flujo del hijo).
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 64 * 1024;

/// Intervalo de sondeo entre comprobaciones (cancelación, salida disponible y
/// término). La espera del proceso usa este mismo intervalo como plazo de
/// `WaitForSingleObject`: nunca es infinita.
const TASK_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Tope del drenaje final tras el término (o la terminación forzada): está
/// acotado POR TIEMPO, no por vaciado (mismo criterio que la captura del
/// supervisor).
const TASK_FINAL_DRAIN: Duration = Duration::from_millis(300);

/// Tamaño del buffer de lectura reutilizado por conducto.
const TASK_READ_CHUNK: usize = 8 * 1024;

/// Petición de una tarea: el lanzamiento, sus plazos (total e inactividad),
/// el tope de salida por conducto, el observador de salida en flujo y el
/// token de cancelación opcionales.
pub struct TaskRequest {
    /// Lanzamiento (ejecutable ABSOLUTO + argumentos como vector separado;
    /// nunca shell). Lo valida [`spawn_captured`].
    pub options: SpawnOptions,
    /// Plazo TOTAL de la tarea: agotado, el proceso se termina y el resultado
    /// se declara `timed_out`. `None` = SIN plazo total (la tarea solo queda
    /// acotada por su plazo de inactividad —si lo tiene— y por la
    /// cancelación del llamante; T1.5B: `pip install` no tiene tope total
    /// porque su duración legítima depende de la red y de las dependencias
    /// fijadas).
    pub timeout: Option<Duration>,
    /// Plazo de INACTIVIDAD (T1.5B): sin salida en NINGÚN conducto durante
    /// este plazo, el proceso se termina y el resultado se declara
    /// `inactivity_timed_out`. `None` = sin plazo de inactividad. Toda
    /// salida recibida REINICIA el plazo (una tarea que reporta progreso no
    /// se aborta por larga que sea).
    pub inactivity_timeout: Option<Duration>,
    /// Bytes conservados por conducto (el excedente se drena y se descarta).
    pub max_output_bytes: usize,
    /// Observador de salida EN FLUJO (T1.5B): recibe los bytes crudos de cada
    /// lectura (trozos que pueden partir UTF-8 o líneas: el consumidor
    /// reensambla). `None` = sin observador. Se invoca en el hilo de la
    /// tarea (pool de bloqueo): debe ser RÁPIDO y NO bloqueante (un
    /// consumidor lento retrasa el drenaje, nunca se pierde ejecución).
    pub on_output: Option<Arc<dyn Fn(&[u8]) + Send + Sync>>,
    /// Sondeo de los contadores de E/S del job (CORRECCIÓN 3 T1.7B): con
    /// `Some(intervalo)` Y `io_observer` presente, la capa lee cada
    /// `intervalo` los contadores de E/S del Job Object de la tarea
    /// (`JobObjectBasicAndIoAccountingInformation`: bytes LEÍDOS/ESCRITOS
    /// acumulados por todo el árbol, medidos por el kernel) y los notifica
    /// a `io_observer`. `None` (defecto) = sin sondeo.
    ///
    /// La actividad MEDIDA (contadores que avanzan entre muestras) reinicia
    /// el plazo de inactividad igual que la salida por conductos: un hijo
    /// que trabaja (escribe/lee de forma sostenida) no se declara inactivo
    /// aunque hable poco. Solo aplica a tareas con este sondeo activo.
    pub io_poll_interval: Option<Duration>,
    /// Observador de contadores de E/S EN FLUJO (CORRECCIÓN 3 T1.7B):
    /// recibe la instantánea de cada sondeo (`io_poll_interval`). Se
    /// invoca en el hilo de la tarea: debe ser RÁPIDO y NO bloqueante
    /// (mismo criterio que `on_output`). Un fallo de la consulta al kernel
    /// NO derruba la tarea: la muestra se omite y se declara (la medición
    /// es comodidad acotada; nunca se inventa una cifra).
    pub io_observer: Option<Arc<dyn Fn(JobIoCounters) + Send + Sync>>,
    /// Token de cancelación colaborativa (`None` = tarea no cancelable).
    pub cancel: Option<Arc<AtomicBool>>,
    /// Con qué límites nace: memoria y contenedor (T10, fase 1). `None` = sin
    /// encerrar, como hasta ahora.
    pub(crate) confinement: Option<Confinement>,
}

impl TaskRequest {
    /// Petición con el plazo total por defecto, sin plazo de inactividad, sin
    /// observador y sin cancelación por defecto.
    pub fn new(options: SpawnOptions) -> Self {
        Self {
            options,
            timeout: Some(DEFAULT_TASK_TIMEOUT),
            inactivity_timeout: None,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            on_output: None,
            io_poll_interval: None,
            io_observer: None,
            cancel: None,
            confinement: None,
        }
    }
}

/// Resultado de una tarea terminada (o terminada por la capa).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskResult {
    /// Código de salida del proceso; `None` si no terminó por sí solo
    /// (plazo, inactividad o cancelación: la capa lo terminó).
    pub exit_code: Option<u32>,
    /// `true` si se agotó el plazo TOTAL y la capa terminó al proceso.
    pub timed_out: bool,
    /// `true` si se agotó el plazo de INACTIVIDAD (sin salida) y la capa
    /// terminó al proceso (T1.5B).
    pub inactivity_timed_out: bool,
    /// `true` si el token de cancelación estaba activado y la capa terminó al
    /// proceso.
    pub cancelled: bool,
    /// stdout conservado (hasta el tope; UTF-8 con pérdida).
    pub stdout: String,
    /// stderr conservado (hasta el tope; UTF-8 con pérdida).
    pub stderr: String,
    /// `true` si el stdout superó el tope conservado (se descartó el
    /// excedente: lo declarado, nunca ocultado).
    pub stdout_truncated: bool,
    /// `true` si el stderr superó el tope conservado.
    pub stderr_truncated: bool,
}

impl TaskResult {
    /// ¿El proceso terminó por sí solo con éxito (código 0)?
    pub fn succeeded(&self) -> bool {
        !self.timed_out
            && !self.inactivity_timed_out
            && !self.cancelled
            && self.exit_code == Some(0)
    }
}

/// Lanza una tarea y espera su término (o sus plazos), recogiendo su salida
/// de forma acotada. BLOQUEANTE: ejecútala en el pool de bloqueo.
///
/// Garantías:
/// - el proceso nace bajo su propio Job Object (`KILL_ON_JOB_CLOSE`) antes de
///   reanudarse (heredado de [`spawn_captured`]);
/// - cualquier salida (éxito, plazos, cancelación, error) termina al proceso
///   y cierra sus recursos: no quedan procesos ni hilos poseídos;
/// - la espera nunca es infinita con los plazos por defecto; con
///   `timeout = None` E `inactivity_timeout = None` la única cota es la
///   salida natural del hijo (o la cancelación del llamante) —el llamante
///   debe fijar al menos un plazo o aceptar esa cota—;
/// - el observador (`on_output`, T1.5B) ve TODO lo leído durante la ejecución
///   de la tarea, incluido lo drenado tras el término (drenaje final): las
///   últimas líneas de pip pueden caer ahí y el conteo de paquetes debe verlas.
pub fn run_task_process(request: TaskRequest) -> Result<TaskResult, ProcessError> {
    let SpawnedProcess { process, pipes } = match &request.confinement {
        None => spawn_captured(request.options)?,
        // Su entrada se cierra ya: nadie le va a escribir.
        Some(limits) => {
            let confined = spawn_confined(request.options, limits)?;
            SpawnedProcess {
                process: confined.process,
                pipes: confined.pipes,
            }
        }
    };
    let deadline = request.timeout.map(|timeout| Instant::now() + timeout);
    let mut last_output = Instant::now();
    let mut stdout = BoundedText::new(request.max_output_bytes);
    let mut stderr = BoundedText::new(request.max_output_bytes);
    let mut chunk = vec![0u8; TASK_READ_CHUNK];
    // El observador ve TODO lo leído durante la tarea, también lo drenado tras
    // el término (drenaje final): se resuelve una vez y se propaga.
    let observer = request.on_output.as_deref();
    // Sondeo de E/S del job (CORRECCIÓN 3 T1.7B): solo procede con intervalo
    // Y observador presentes. Los contadores los lleva el kernel (todo el
    // árbol de la tarea); la actividad medida (contadores que avanzan)
    // reinicia el plazo de inactividad igual que la salida por conductos.
    let io_observer = request.io_observer.as_deref();
    let io_poll_interval = request.io_poll_interval.as_ref();
    let mut last_io_poll = Instant::now();
    let mut last_io_counters: Option<JobIoCounters> = None;
    let mut last_io_activity: Option<Instant> = None;

    loop {
        // 1. Cancelación colaborativa: se termina al proceso y se drena lo
        //    recogido hasta ese instante.
        if cancel_requested(request.cancel.as_deref()) {
            terminate_process(&process);
            drain_final(&pipes, &mut stdout, &mut stderr, &mut chunk, observer);
            let (stdout_text, stdout_truncated) = stdout.take();
            let (stderr_text, stderr_truncated) = stderr.take();
            return Ok(TaskResult {
                exit_code: None,
                timed_out: false,
                inactivity_timed_out: false,
                cancelled: true,
                stdout: stdout_text,
                stderr: stderr_text,
                stdout_truncated,
                stderr_truncated,
            });
        }
        // 2. Drenaje no bloqueante de lo disponible en ambos conductos: lo
        //    leído se notifica al observador EN FLUJO (T1.5B) y cualquier
        //    salida REINICIA el plazo de inactividad.
        let got_stdout = drain_available(&pipes.stdout, &mut stdout, &mut chunk, observer)?;
        let got_stderr = drain_available(&pipes.stderr, &mut stderr, &mut chunk, observer)?;
        if got_stdout || got_stderr {
            last_output = Instant::now();
        }
        // 2b. Sondeo de E/S del job (CORRECCIÓN 3 T1.7B, si se pidió):
        //     lectura de solo lectura de los contadores del kernel; se
        //     notifica al observador en flujo y la actividad medida
        //     (contadores que avanzan entre muestras) se anota para el
        //     plazo de inactividad. Un fallo de la consulta omite la
        //     muestra y se DECLARA (la medición no derruba la tarea).
        if let (Some(interval), Some(io_observer)) = (io_poll_interval, io_observer) {
            if last_io_poll.elapsed() >= *interval {
                last_io_poll = Instant::now();
                if let Ok(counters) = process.job_io_counters() {
                    let advanced = last_io_counters.is_some_and(|previous| {
                        counters.write_bytes > previous.write_bytes
                            || counters.read_bytes > previous.read_bytes
                    });
                    last_io_counters = Some(counters);
                    if advanced {
                        last_io_activity = Some(Instant::now());
                    }
                    io_observer(counters);
                }
            }
        }
        // 3. Espera acotada al término: si ya terminó, se recoge su código y
        //    se hace el drenaje final (lo que quedó en el conducto).
        if let Some(code) = process.wait(TASK_POLL_INTERVAL)? {
            drain_final(&pipes, &mut stdout, &mut stderr, &mut chunk, observer);
            let (stdout_text, stdout_truncated) = stdout.take();
            let (stderr_text, stderr_truncated) = stderr.take();
            return Ok(TaskResult {
                exit_code: Some(code),
                timed_out: false,
                inactivity_timed_out: false,
                cancelled: false,
                stdout: stdout_text,
                stderr: stderr_text,
                stdout_truncated,
                stderr_truncated,
            });
        }
        // 4. Plazo TOTAL agotado (si lo tiene): el proceso se termina (el job
        //    mata a cualquier descendiente heredado al cerrarse) y se declara.
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            terminate_process(&process);
            drain_final(&pipes, &mut stdout, &mut stderr, &mut chunk, observer);
            let (stdout_text, stdout_truncated) = stdout.take();
            let (stderr_text, stderr_truncated) = stderr.take();
            return Ok(TaskResult {
                exit_code: None,
                timed_out: true,
                inactivity_timed_out: false,
                cancelled: false,
                stdout: stdout_text,
                stderr: stderr_text,
                stdout_truncated,
                stderr_truncated,
            });
        }
        // 5. Plazo de INACTIVIDAD agotado (si lo tiene): sin salida en
        //    ningún conducto (ni actividad de E/S medida, si el sondeo está
        //    activo) durante su plazo, se termina al proceso y se declara
        //    (T1.5B: `pip install` sin tope total pero con tope de
        //    inactividad; CORRECCIÓN 3 T1.7B: el trabajo medido cuenta como
        //    actividad).
        if request.inactivity_timeout.is_some_and(|limit| {
            last_output.elapsed() >= limit
                && last_io_activity.map_or(true, |activity| activity.elapsed() >= limit)
        }) {
            terminate_process(&process);
            drain_final(&pipes, &mut stdout, &mut stderr, &mut chunk, observer);
            let (stdout_text, stdout_truncated) = stdout.take();
            let (stderr_text, stderr_truncated) = stderr.take();
            return Ok(TaskResult {
                exit_code: None,
                timed_out: false,
                inactivity_timed_out: true,
                cancelled: false,
                stdout: stdout_text,
                stderr: stderr_text,
                stdout_truncated,
                stderr_truncated,
            });
        }
    }
}

/// ¿El token de cancelación está activado? (`None` = nunca.)
fn cancel_requested(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|token| token.load(Ordering::SeqCst))
}

/// Termina al proceso de forma inmediata (sin esperar su consentimiento: la
/// espera acotada de `terminate` es solo para que el estado sea coherente al
/// volver). Los descendientes los barre el job al cerrarse.
fn terminate_process(process: &OwnedProcess) {
    // Un fallo al terminar NO se propaga como error de la tarea: el cierre del
    // job en el `Drop` (al devolver el resultado) es la red de seguridad.
    let _ = process.terminate();
}

/// Drena lo disponible de un conducto (no bloqueante) hacia el buffer
/// acotado. Los bytes más allá del tope se DRENAN igual (para no bloquear al
/// hijo contra un conducto lleno) pero se descartan. Cada trozo leído se
/// notifica al observador EN FLUJO (`observer`, T1.5B): los bytes son crudos
/// (trozos que pueden partir UTF-8 o líneas: el consumidor reensambla).
/// Devuelve `true` si se leyó algún byte (reinicia el plazo de inactividad).
fn drain_available(
    pipe: &PipeReadHandle,
    sink: &mut BoundedText,
    chunk: &mut [u8],
    observer: Option<&(dyn Fn(&[u8]) + Send + Sync)>,
) -> Result<bool, ProcessError> {
    let mut got_any = false;
    loop {
        let n = pipe.read_available(chunk)?;
        if n == 0 {
            return Ok(got_any);
        }
        sink.push(&chunk[..n]);
        if let Some(observer) = observer {
            observer(&chunk[..n]);
        }
        got_any = true;
        if n < chunk.len() {
            // Lectura parcial: lo disponible se agotó por ahora.
            return Ok(got_any);
        }
    }
}

/// Drenaje final ACOTADO POR TIEMPO tras el término: recoge lo que quedó en
/// los conductos hasta EOF o hasta agotar el presupuesto. Con un descendiente
/// heredado que aún escriba, el EOF puede retrasarse: agotado el tope, los
/// bytes restantes se abandonan (mueren con el job). Lo drenado aquí SÍ se
/// notifica al observador EN FLUJO (`observer`, T1.5B): la tarea todavía no ha
/// devuelto resultado y las últimas líneas de pip pueden caer en este tramo
/// (el conteo de paquetes debe ver todo lo retenido).
fn drain_final(
    pipes: &LogPipes,
    stdout: &mut BoundedText,
    stderr: &mut BoundedText,
    chunk: &mut [u8],
    observer: Option<&(dyn Fn(&[u8]) + Send + Sync)>,
) {
    let start = Instant::now();
    loop {
        // Los errores de lectura se tratan como fin del drenaje: el proceso
        // ya murió y lo recogido hasta aquí es lo retenible.
        let out_done = drain_available(&pipes.stdout, stdout, chunk, observer).is_err()
            || pipes.stdout.is_eof().unwrap_or(true);
        let err_done = drain_available(&pipes.stderr, stderr, chunk, observer).is_err()
            || pipes.stderr.is_eof().unwrap_or(true);
        if out_done && err_done {
            return;
        }
        if start.elapsed() >= TASK_FINAL_DRAIN {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Texto acotado por bytes: conserva hasta el tope y después descarta
/// (contando lo descartado para poder declararlo). La decodificación UTF-8 es
/// con pérdida al cerrar (los bytes son del hijo: pueden no ser UTF-8).
struct BoundedText {
    kept: Vec<u8>,
    max_bytes: usize,
    dropped_bytes: usize,
}

impl BoundedText {
    fn new(max_bytes: usize) -> Self {
        Self {
            kept: Vec::new(),
            max_bytes,
            dropped_bytes: 0,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        let room = self.max_bytes.saturating_sub(self.kept.len());
        let take = bytes.len().min(room);
        self.kept.extend_from_slice(&bytes[..take]);
        self.dropped_bytes += bytes.len() - take;
    }

    /// ¿Se descartó contenido por el tope? (lo declara el consumidor si lo
    /// necesita; aquí solo se conserva el dato).
    fn truncated(&self) -> bool {
        self.dropped_bytes > 0
    }

    /// Decodificación final con pérdida + bandera de truncamiento (el texto y
    /// su honestidad viajan juntos: nadie olvida declarar el descarte).
    fn take(self) -> (String, bool) {
        (
            String::from_utf8_lossy(&self.kept).into_owned(),
            self.truncated(),
        )
    }
}

#[cfg(test)]
#[path = "task_tests.rs"]
mod tests;
