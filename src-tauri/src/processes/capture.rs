//! Lectores concurrentes de stdout/stderr sobre los conductos nativos
//! (Fase 2.1D.3D.1).
//!
//! Este módulo conecta las primitivas de [`super::windows`] (conductos de
//! lectura de un proceso propio) con la infraestructura de registros de
//! [`super::logs`] (ensamblado de líneas, saneado, redacción y buffer
//! circular), sin tocar todavía el supervisor:
//!
//! - Un hilo lector **por canal** (stdout y stderr) consume su conducto de
//!   forma independiente y simultánea.
//! - Cada canal mantiene su [`LineAssembler`] propia: la fragmentación de
//!   líneas entre lecturas se resuelve por canal, sin interferencias.
//! - Los registros se insertan ya ensamblados, saneados y redactados mediante
//!   [`LogBuffer::push_line`] (que aplica redacción, severidad y propaga la
//!   bandera `truncated` de la línea física) conservando el origen
//!   (`Stdout`/`Stderr`) y la **generación** que el llamante declare.
//! - La última línea (la que llega sin `\n` final) se emite al confirmarse
//!   EOF o al cancelarse el lector, mediante [`LineAssembler::finish`].
//!
//! ## Termino acotado y cancelación
//!
//! Los lectores usan exclusivamente lecturas **no bloqueantes**
//! ([`PipeReadHandle::read_available`]) con sondeos de intervalo fijo. Nunca
//! hay bloqueos ni esperas potenciales infinitas: al solicitar cancelación,
//! cada lector termina tras un drenaje final igualmente acotado por tiempo.
//! Por tanto `join` de un lector está acotado (intervalo de sondeo + drenaje
//! final + margen de planificación); no se usan `read_blocking`.
//!
//! ## Memoria acotada
//!
//! Por lector: un buffer de lectura de tamaño fijo reutilizado y el ensamblador
//! (cuyo pendiente nunca supera `max_line_bytes`). El volumen no consumido se
//! queda en el conducto del SO o lo descarta el [`LogBuffer`] por sus límites
//! propios. No hay colas intermedias propias.
//!
//! ## Límites conocidos (documentados, no ocultos)
//!
//! - El cierre definitivo de un conducto puede tardar mientras exista algún
//!   descendiente del hijo con el extremo de escritura heredado; el job object
//!   los termina y el EOF llega entonces. El drenaje final acotado cubre este
//!   caso sin esperas infinitas.
//! - El drenaje final está acotado **por tiempo**, no por vaciado: si al
//!   vencer el tope quedan datos en el conducto (p. ej. un hijo aún vivo que
//!   emite sin parar tras una cancelación), se abandonan. La terminación del
//!   hijo asociada a la parada hace irrelevante ese resto.
//! - La creación de los dos hilos lectores usa `std::thread::Builder::spawn`
//!   y `start_capture` devuelve el error de creación: si el sistema no puede
//!   crear un hilo (agotamiento de recursos) no hay pánico ni hilos huérfanos
//!   —si el segundo fallo, el lector ya creado se cancela y une (acotado)
//!   antes de devolver el error, y sus conductos se cierran por RAII—.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::logs::{AssembledLine, LineAssembler, LogBuffer, LogSource};
use super::{LogPipes, PipeReadHandle};

/// Bytes que cada lector pide al conducto en cada lectura.
pub const DEFAULT_CHUNK_BYTES: usize = 8 * 1024;
/// Pausa entre sondeos cuando el conducto no tiene datos disponibles.
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_millis(5);
/// Tope de tiempo del drenaje final tras EOF o cancelación.
pub const DEFAULT_FINAL_DRAIN: Duration = Duration::from_millis(300);

/// Parámetros de un lector de canal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureConfig {
    /// Bytes pedidos por lectura no bloqueante (mínimo 1).
    pub chunk_bytes: usize,
    /// Límite de bytes de una línea física en ensamblado (mínimo 1).
    pub max_line_bytes: usize,
    /// Pausa entre sondeos con el conducto vacío.
    pub poll_interval: Duration,
    /// Tope del drenaje final tras cancelarse o confirmarse EOF.
    pub final_drain: Duration,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            chunk_bytes: DEFAULT_CHUNK_BYTES,
            max_line_bytes: super::logs::DEFAULT_MAX_LINE_BYTES,
            poll_interval: DEFAULT_POLL_INTERVAL,
            final_drain: DEFAULT_FINAL_DRAIN,
        }
    }
}

impl CaptureConfig {
    /// Elimina valores degenerados (0 bytes) que harían imposible avanzar.
    fn normalized(self) -> Self {
        Self {
            chunk_bytes: self.chunk_bytes.max(1),
            max_line_bytes: self.max_line_bytes.max(1),
            ..self
        }
    }
}

/// Lector de un canal con su palanca de cancelación y su hilo.
///
/// Al perderse de alcance solicita la cancelación y espera la salida del hilo
/// (acotada por diseño, ver el encabezado del módulo). También puede
/// cancelarse y unirse explícitamente antes.
pub struct ChannelReader {
    cancel: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl ChannelReader {
    /// Solicita la terminación del lector. Idempotente y sin bloqueos.
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// `true` si ya se pidió la cancelación (o se perdió de alcance).
    pub fn cancel_requested(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Espera a que el hilo termine. Acotado: el hilo no bloquea nunca en
    /// lecturas y su drenaje final tiene tope de tiempo.
    pub fn join(&mut self) {
        if let Some(handle) = self.join.take() {
            self.request_cancel();
            let _ = handle.join();
        }
    }

    /// Pide cancelación y espera la salida del hilo.
    pub fn cancel_and_join(&mut self) {
        self.request_cancel();
        self.join();
    }
}

impl Drop for ChannelReader {
    fn drop(&mut self) {
        // Sin esto, un lector olvidado viviría hasta el EOF del conducto.
        self.cancel_and_join();
    }
}

/// Los dos lectores (stdout y stderr) de una captura en marcha.
pub struct CaptureRunning {
    stdout: ChannelReader,
    stderr: ChannelReader,
}

impl CaptureRunning {
    /// Solicita la cancelación de ambos lectores (sin esperarlos).
    pub fn request_cancel(&self) {
        self.stdout.request_cancel();
        self.stderr.request_cancel();
    }

    /// Espera a que ambos hilos terminen (acotado). Tras esto, cada lector
    /// ya emitió su última línea pendiente.
    pub fn join_all(&mut self) {
        self.stdout.join();
        self.stderr.join();
    }

    /// Cancela y espera a ambos lectores.
    pub fn cancel_and_join_all(&mut self) {
        self.stdout.cancel_and_join();
        self.stderr.cancel_and_join();
    }

    /// Acceso al lector de stdout (cancelación selectiva, sondeo de estado).
    pub fn stdout_mut(&mut self) -> &mut ChannelReader {
        &mut self.stdout
    }

    /// Acceso al lector de stderr.
    pub fn stderr_mut(&mut self) -> &mut ChannelReader {
        &mut self.stderr
    }
}

/// Lanza un lector por canal sobre los conductos del proceso ya lanzado con
/// [`super::spawn_captured`].
///
/// - `generation`: generación de ejecución que se anotará en todos los
///   registros de ambos canales (el llamante —futuro supervisor— es el único
///   que conoce la numeración; este módulo solo la conserva).
/// - `buffer`: el buffer compartido; ambos lectores lo comparten bajo su
///   mutex. Las inserciones aplican saneado, redacción y límites.
///
/// Posee los conductos desde este instante: al unirse cada lector, sus
/// handles se cierran por RAII.
///
/// Si la creación de un hilo lector falla (p. ej. agotamiento de recursos
/// del sistema), devuelve el error **sin pánico**: si el primer lector ya se
/// había lanzado, se cancela y une (acotado) antes de devolver, y ambos
/// conductos quedan cerrados. El llamante conserva la propiedad del proceso.
pub fn start_capture(
    pipes: LogPipes,
    buffer: Arc<Mutex<LogBuffer>>,
    generation: u64,
    config: CaptureConfig,
) -> std::io::Result<CaptureRunning> {
    let config = config.normalized();
    let stdout = match spawn_reader(
        pipes.stdout,
        LogSource::Stdout,
        buffer.clone(),
        generation,
        config,
    ) {
        Ok(reader) => reader,
        Err(error) => {
            // El primer conducto ya se cerró dentro de `spawn_reader`; queda
            // cerrar el segundo (nunca hubo hilo que lo atendiera).
            drop(pipes.stderr);
            return Err(error);
        }
    };
    match spawn_reader(pipes.stderr, LogSource::Stderr, buffer, generation, config) {
        Ok(stderr) => Ok(CaptureRunning { stdout, stderr }),
        Err(error) => {
            // `Drop` de `ChannelReader` cancela y une al lector ya lanzado
            // (acotado) y su hilo cierra el conducto por RAII.
            drop(stdout);
            Err(error)
        }
    }
}

fn spawn_reader(
    pipe: PipeReadHandle,
    source: LogSource,
    buffer: Arc<Mutex<LogBuffer>>,
    generation: u64,
    config: CaptureConfig,
) -> std::io::Result<ChannelReader> {
    #[cfg(test)]
    {
        // El punto de fallo corresponde al canal: stdout = primer lector,
        // stderr = segundo lector (los dos únicos lanzamientos de `start_capture`).
        let point = if source == LogSource::Stdout {
            super::windows::FailPoint::ReaderThread
        } else {
            super::windows::FailPoint::ReaderThreadSecond
        };
        if super::windows::consume_fail_point(point) {
            drop(pipe); // el conducto se cierra aquí: nunca hubo hilo que lo poseyera
            return Err(std::io::Error::other(
                "fallo inyectado de creación del hilo lector",
            ));
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let channel = if source == LogSource::Stdout {
        "out"
    } else {
        "err"
    };
    let handle = std::thread::Builder::new()
        .name(format!("law-capture-gen{generation}-{channel}"))
        .spawn(move || {
            reader_loop(pipe, source, buffer, generation, config, flag);
        })?;
    Ok(ChannelReader {
        cancel,
        join: Some(handle),
    })
}

/// Añade la marca de cancelación solicitada (poison tolerado: el mutex solo
/// protege un buffer, y un buffer consistentemente envenenado sigue siendo
/// utilizable; si el envenenó por pánico durante `push`, el registro afectado
/// simplemente no se insertó).
fn lock_shared(buffer: &Arc<Mutex<LogBuffer>>) -> MutexGuard<'_, LogBuffer> {
    buffer
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Ensambla y publica las líneas completas de un fragmento.
fn emit_lines(
    assembler: &mut LineAssembler,
    chunk: &[u8],
    buffer: &Arc<Mutex<LogBuffer>>,
    generation: u64,
    source: LogSource,
) {
    for line in assembler.push(chunk) {
        publish_line(&line, buffer, generation, source);
    }
}

/// Publica una línea ensamblada como registro, propagando su marca
/// `truncated` (línea física recortada por el límite de ensamblado).
fn publish_line(
    line: &AssembledLine,
    buffer: &Arc<Mutex<LogBuffer>>,
    generation: u64,
    source: LogSource,
) {
    // `push_line` re-sanea y redacta (idempotente sobre texto ya saneado),
    // deduce severidad, aplica límites y marca el registro como truncado si
    // la línea física llegó truncada o si el mensaje excede el límite propio.
    lock_shared(buffer).push_line(generation, source, line);
}

/// Bucle de un lector. Todos sus pasos son no bloqueantes; termina por EOF,
/// por cancelación, o por error del conducto, y siempre drena en acotado.
fn reader_loop(
    pipe: PipeReadHandle,
    source: LogSource,
    buffer: Arc<Mutex<LogBuffer>>,
    generation: u64,
    config: CaptureConfig,
    cancel: Arc<AtomicBool>,
) {
    let mut assembler = LineAssembler::with_max_line_bytes(config.max_line_bytes);
    let mut chunk = vec![0u8; config.chunk_bytes];
    // Fase normal: sondeo hasta EOF o cancelación.
    while !cancel.load(Ordering::Relaxed) {
        match pipe.read_available(&mut chunk) {
            Ok(0) => {
                // Sin datos ahora. ¿Es ya EOF definitivo?
                if matches!(pipe.is_eof(), Ok(true)) {
                    break;
                }
                std::thread::sleep(config.poll_interval);
            }
            Ok(n) => emit_lines(&mut assembler, &chunk[..n], &buffer, generation, source),
            Err(_) => break, // conducto en fallo: nada más se puede leer
        }
    }
    // Drenaje final acotado: puede haber datos escritos justo tras el último
    // sondeo, o llegar mientras el hijo muere. El tope de tiempo se comprueba
    // en CADA iteración: con un hijo aún vivo que emite sin parar, leer sin
    // pausa sería una espera potencialmente infinita (rama `Ok(n)`). No se
    // espera nunca más allá del tope, ni siquiera si quedan datos por leer.
    let start = Instant::now();
    loop {
        if start.elapsed() >= config.final_drain {
            break;
        }
        match pipe.read_available(&mut chunk) {
            Ok(0) => {
                if matches!(pipe.is_eof(), Ok(true)) {
                    break;
                }
                std::thread::sleep(config.poll_interval);
            }
            Ok(n) => {
                // Tras EOF/cancelación se drena por tiempo; en la fase
                // cancelada el bucle normal ya no vuelve: se prosigue hasta
                // el tope de tiempo (comprobado arriba).
                emit_lines(&mut assembler, &chunk[..n], &buffer, generation, source);
            }
            Err(_) => break,
        }
    }
    // La última línea, sin salto de línea final, se emite siempre: en EOF se
    // perdió el último `\n` del hijo; en cancelación, el pendiente hasta ese
    // instante no llegará más.
    for line in assembler.finish() {
        publish_line(&line, &buffer, generation, source);
    }
    // El conducto se cierra aquí por RAII al consumirse `pipe`.
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod tests;
