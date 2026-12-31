//! Persistencia incremental del progreso de un turno (T0.I3.3-D; compartido
//! entre la ruta experimental y la ruta protegida oficial en T0.I6).
//!
//! # Objeto y aislamiento (ámbito declarado)
//!
//! [`TurnProgressPersister`] es un [`ChatEventSink`] envolvente de la ruta que
//! cablea un turno: el consumidor del turno (el
//! [`Channel`](tauri::ipc::Channel) del frontend) y este persister reciben los
//! MISMOS eventos en el MISMO orden.
//! El persister acumula el progreso observado (contenido, razonamiento,
//! identificadores, métricas) y lo persiste de forma incremental en el mensaje
//! asistente del turno, reutilizando los mecanismos existentes:
//!
//! - [`GuardedMutations::message_progress`] (la MISMA mutación protegida que
//!   usa el gateway para sus escrituras): autoridad interna compartida + store
//!   bajo la misma toma de bloqueo. No se crea ninguna ruta de escritura
//!   nueva: cada escritura pasa por la guardia (autoridad) y por el store
//!   (integridad). El persister es el DUEÑO ÚNICO del progreso de un turno:
//!   ninguna ruta expone un comando de progreso al frontend (T0.I4 eliminó
//!   `experimental_message_progress` precisamente para impedir que un
//!   segundo escritor interfiriera con estas escrituras; la ruta protegida
//!   de T0.I6 no crea ninguno).
//! - Las garantías del gateway se conservan intactas: el rastreo del par
//!   `(requestId, messageId)` lo sigue administrando el gateway; el persister
//!   sólo enlaza el `requestId` que el propio manager emitió en su evento
//!   `started` (la correlación la aporta el backend, no el frontend).
//!
//! # Defecto que corrige (T0.I3.3-D)
//!
//! Antes (T0.I3.3), la ruta NO persistía el progreso durante el streaming:
//! los eventos delta llegaban sólo al consumidor (el `Channel`), y la base
//! sólo recibía la escritura terminal (confirmación) o ninguna (abandono /
//! reconciliación). Tras cancelar y abandonar, el registro persistido quedaba
//! con `content` vacío, `reasoningContent` nulo y `requestId` nulo, y la
//! reconciliación —que preserva estructuralmente lo almacenado— no podía
//! recuperar lo que nunca se almacenó. El persister cierra ese hueco: el
//! progreso queda almacenado ANTES del terminal.
//!
//! # Contrato de escrituras (todas verificables en el código)
//!
//! - **Snapshot completo, sin duplicación**: cada escritura envía el valor
//!   ACUMULADO completo de contenido y razonamiento (el store los sustituye:
//!   nunca se añade un fragmento al persistido). Lo que el motor no envió
//!   (`None`) se conserva almacenado: no se rellena ni se estima.
//! - **Agrupación razonable**: la primera escritura es inmediata (asocia el
//!   `requestId` cuanto antes) y las siguientes se agrupan con un intervalo
//!   mínimo ([`PROGRESS_WRITE_INTERVAL`]); el terminal fuerza un último
//!   asentamiento sin esperar el intervalo.
//! - **Orden coherente**: como máximo UNA escritura en vuelo por turno
//!   (bandera `writing`); cada escritura lleva el snapshot acumulado en el
//!   momento de programarla y, si llegaron datos nuevos mientras volaba, el
//!   asentamiento los reprograma (versión monotónica de snapshot).
//! - **SQLite en el pool de bloqueo**: cada escritura se ejecuta en
//!   `tauri::async_runtime::spawn_blocking` (mismo patrón que `storage::ipc`
//!   y los comandos de la ruta); el hilo del runtime nunca toca disco.
//! - **Progreso tardío no modifica un registro terminal**: el store ya lo
//!   garantiza estructuralmente (`save_message_progress` responde
//!   `terminalConflict` sobre un mensaje terminal y deja el estado anterior
//!   intacto). El persister detiene además las escrituras ante ese rechazo (y
//!   ante un fallo de autoridad): un progreso retrasado no reintenta contra un
//!   turno ya cerrado.
//! - **Coordinación con confirmación/abandono/invalidación**: las escrituras
//!   del persister y las del gateway comparten las mismas cerraduras (orden de
//!   bloqueo declarado del gateway: autoridad → store; el estado del manager y
//!   el mutex `tracked` nunca se sostienen dentro de una escritura del
//!   persister). Una confirmación que escriba el terminal entre dos escrituras
//!   del persister hace que la siguiente reciba `terminalConflict` (cero
//!   corrupción); una invalidación de autoridad detiene el persister (las
//!   escrituras posteriores se rechazan con `authorityInvalidated` y se
//!   declaran).
//! - **Errores de escritura tratados explícitamente** (tres categorías,
//!   ninguna silenciada):
//!   1. `terminalConflict` del store → el turno cerró primero: se DETIENE el
//!      persister y se declara (la protección del store quedó demostrada).
//!   2. Fallo de autoridad (invalidación/revocación) → se DETIENE el persister
//!      y se declara (la ruta cerró; reintentar no tiene sentido).
//!   3. Cualquier otro fallo (almacén indisponible, límite superado…) → se
//!      declara y se CONTABILIZA; el progreso pendiente se reintenta en la
//!      siguiente escritura (hasta el terminal, con un límite acotado de
//!      reintentos del asentamiento final). Ningún fallo se traga:
//!      [`TurnProgressStats`] hace observable el recuento y el último error
//!      declarado.
//! - **El terminal no se escribe aquí**: el persister nunca establece un estado
//!   terminal (responsabilidad del gateway: `confirm`/`abandon`/`reconcile`).
//!   Sólo escribe progreso NO terminal (estado ausente: conserva el almacenado).
//!
//! # Observabilidad (solo compilaciones de prueba)
//!
//! [`TurnProgressStats`] expone escrituras, fallos, último error declarado y
//! los bands de programación (`pending`/`writing`/`finished`/`halted`). Es
//! infraestructura de observación de la propia ruta (mismo patrón que
//! `ManagerStateSnapshot` del manager de inferencias): las pruebas la consumen
//! para sincronizarse con las escrituras asíncronas sin sleeps; no es
//! contrato IPC y no existe en las compilaciones sin prueba.
//!
//! # Limitaciones declaradas
//!
//! - Un turno cuyo consumidor muera antes del terminal y cuya última escritura
//!   fallara de forma reintentable puede quedar con el último snapshot
//!   escrito con éxito: la recuperación (reconciliación) preserva lo
//!   almacenado; no se promete persistencia de fragmentos no confirmados por
//!   SQLite.
//! - Una respuesta larga se guarda más de tarde en tarde (hasta cada 5 s): es lo
//!   que se perdería si el equipo se apagara a mitad.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::authority::SessionId;
use crate::engines::chat::ChatTimings;
use crate::engines::chat_ipc::{ChatEventSink, InferenceEventDto, SinkClosed};
use crate::storage::guarded::{GuardedMutationError, GuardedMutations};
use crate::storage::ipc::MessageProgressInputDto;
use crate::storage::{MessageRecord, StoredTimings, StoredUsage};

/// Intervalo mínimo entre dos escrituras de progreso del mismo turno (la
/// primera es inmediata y el terminal fuerza la suya). Agrupa los fragmentos
/// del motor sin saturar SQLite.
const PROGRESS_WRITE_INTERVAL: Duration = Duration::from_millis(250);

/// Cada escritura lleva el texto ENTERO. A 40 tokens por segundo, y con el mismo
/// intervalo para todas, una respuesta de 60.000 (0,25 MB) son unos 780 MB de disco;
/// así, menos de 100. El intervalo de arriba vale hasta este tamaño, y de ahí en
/// adelante crece con el texto, hasta [`PROGRESS_LONGEST_INTERVAL`].
const PROGRESS_BYTES_PER_INTERVAL: usize = 16 * 1024;
const PROGRESS_LONGEST_INTERVAL: Duration = Duration::from_secs(5);

/// Reintentos acotados del asentamiento final (la escritura forzada por el
/// terminal) cuando falla de forma reintentable: tras este límite se declara y
/// se detiene (no se reintenta indefinidamente contra un fallo persistente).
const TERMINAL_WRITE_RETRIES: u8 = 1;

/// Snapshot del progreso acumulado de un turno: el valor COMPLETO de cada
/// campo observable hasta el momento (nunca un fragmento). `version` es
/// monotónica: se incrementa con cada cambio acumulado y cada escritura la
/// lleva para que el asentamiento sepa si llegaron datos nuevos mientras
/// volaba.
#[derive(Clone, Default)]
struct ProgressSnapshot {
    version: u64,
    request_id: Option<String>,
    profile_id: Option<String>,
    model_id: Option<String>,
    content: Option<String>,
    reasoning: Option<String>,
    usage: Option<StoredUsage>,
    timings: Option<StoredTimings>,
}

impl ProgressSnapshot {
    fn is_empty(&self) -> bool {
        self.version == 0
    }

    /// Cada cuánto toca guardarlo, según lo que ocupa.
    fn interval(&self) -> Duration {
        let bytes: usize = [&self.content, &self.reasoning]
            .into_iter()
            .flatten()
            .map(String::len)
            .sum();
        let times = u32::try_from(bytes / PROGRESS_BYTES_PER_INTERVAL).unwrap_or(u32::MAX);
        PROGRESS_WRITE_INTERVAL
            .saturating_mul(times.max(1))
            .min(PROGRESS_LONGEST_INTERVAL)
    }
}

/// Estado interno del persister, protegido por su mutex (hoja: sus secciones
/// críticas son cortas y NUNCA se sostienen durante una escritura —el
/// `spawn_blocking` se programa fuera del bloqueo—).
#[derive(Default)]
struct ProgressState {
    /// Snapshot acumulado (versión monotónica incluida).
    snapshot: ProgressSnapshot,
    /// Versión del último snapshot ESCRITO con éxito (`0` = ninguna).
    written_version: u64,
    /// Hay una escritura en vuelo (como máximo una por turno).
    writing: bool,
    /// El terminal ya se observó: el asentamiento final se fuerza.
    finished: bool,
    /// El asentamiento final ignora el intervalo (lo fuerza el terminal).
    forced: bool,
    /// Detenido por un rechazo fatal (`terminalConflict` o autoridad): ya no
    /// se programa ninguna escritura.
    halted: bool,
    /// Hay una escritura RETRASADA programada (la agrupación por intervalo se
    /// hará con el motor en silencio: el progreso pendiente se escribe aun
    /// sin nuevos eventos). Como máximo una por turno.
    delay_scheduled: bool,
    /// Reintentos del asentamiento final ya gastados.
    terminal_retries: u8,
    /// Momento de la última escritura exitosa (para el intervalo).
    last_write: Option<Instant>,
    // --- Declaración explícita (observable para las pruebas de la ruta) ---
    /// Escrituras completadas con éxito.
    writes: u64,
    /// Escrituras fallidas (todas las categorías, declaradas).
    failures: u64,
    /// Último error declarado (`code: message` del rechazo original).
    last_error: Option<String>,
}

impl ProgressState {
    /// ¿Hay progreso pendiente de escribir (algo acumulado que no está
    /// almacenado)?
    fn pending(&self) -> bool {
        !self.snapshot.is_empty() && self.snapshot.version > self.written_version
    }

    /// ¿Puede programarse una escritura ahora (no fatal, no en vuelo,
    /// pendiente y —salvo lo forzado— fuera del intervalo)?
    fn should_write(&self) -> bool {
        if self.halted || self.writing || !self.pending() {
            return false;
        }
        if self.forced {
            return true;
        }
        match self.last_write {
            Some(last) => last.elapsed() >= self.snapshot.interval(),
            None => true,
        }
    }

    /// Tiempo que falta para que el intervalo desde la última escritura
    /// permita la siguiente (0 si ya puede o no hay referencia).
    fn write_delay(&self) -> Duration {
        match self.last_write {
            Some(last) => self.snapshot.interval().saturating_sub(last.elapsed()),
            None => Duration::ZERO,
        }
    }
}

/// Instantánea de solo lectura del estado del persister (observación de la
/// ruta: la consumen las pruebas para sincronizarse con las escrituras
/// asíncronas sin sleeps; no es contrato IPC —mismo patrón que
/// `ManagerStateSnapshot` del manager—). Solo existe en compilaciones de
/// prueba (ningún consumidor de producción lo lee).
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TurnProgressStats {
    /// Escrituras completadas con éxito.
    pub writes: u64,
    /// Escrituras fallidas declaradas (todas las categorías).
    pub failures: u64,
    /// Último error declarado (`code: message`).
    pub last_error: Option<String>,
    /// Hay progreso acumulado sin escribir.
    pub pending: bool,
    /// Hay una escritura en vuelo.
    pub writing: bool,
    /// El terminal del turno ya se observó.
    pub finished: bool,
    /// El persister se detuvo por un rechazo fatal.
    pub halted: bool,
}

/// Núcleo compartido del persister: las dependencias de escritura + el estado.
/// Vive en un `Arc` para que la escritura asíncrona (pool de bloqueo) y los
/// eventos del worker compartan ownership sin ciclos.
struct ProgressCore {
    /// Autoridad interna bajo la que se escribe (la misma del gateway).
    session: SessionId,
    /// Mutaciones protegidas (la misma ruta que el gateway y el comando de
    /// progreso): autoridad + store en la misma toma de bloqueo.
    guarded: Arc<GuardedMutations>,
    /// Mensaje asistente del turno (el que se cierra con el terminal).
    message_id: String,
    state: Mutex<ProgressState>,
}

impl ProgressCore {
    fn lock(&self) -> MutexGuard<'_, ProgressState> {
        // Un mutex envenenado es un estado ambiguo: se recupera (mismo
        // patrón que el resto de la infraestructura de turnos: las cerraduras
        // de los runtimes se recuperan ante pánico).
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Lanza una escritura ya reclamada en el pool de bloqueo (SQLite jamás
    /// corre en el hilo del runtime; mismo patrón que `storage::ipc`).
    fn spawn_write(self: &Arc<Self>, snapshot: ProgressSnapshot) {
        let core = Arc::clone(self);
        tauri::async_runtime::spawn_blocking(move || core.run_write(snapshot));
    }

    /// Programa la escritura RETRASADA de la agrupación por intervalo: duerme
    /// el tiempo restante en el pool de bloqueo (nunca en el hilo del runtime)
    /// y reevalúa la decisión completa. Cubre el caso del motor en silencio:
    /// el progreso agrupado se almacena aunque no lleguen más eventos (p. ej.
    /// el escenario `stall`). Como máximo una programada por turno
    /// (`delay_scheduled`).
    fn spawn_delayed_write(self: &Arc<Self>, delay: Duration) {
        let core = Arc::clone(self);
        tauri::async_runtime::spawn_blocking(move || {
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
            {
                let mut state = core.lock();
                state.delay_scheduled = false;
            }
            // Reevaluación honesta: algo puede haber escrito entre medio
            // (evento nuevo, asentamiento, detención fatal) y el progreso
            // puede seguir retenido por el intervalo (se reprograma otra
            // retrasada con el tiempo restante: converge hacia la ventana).
            core.ensure_write_scheduled();
        });
    }

    /// Punto ÚNICO de decisión de escritura, invocado tras todo cambio que
    /// puede dejar progreso pendiente (evento acumulado, asentamiento de una
    /// escritura, reevaluación de una retrasada). Bajo una sola toma del
    /// estado decide:
    ///
    /// - `Ahora`: reclama la escritura (marca `writing` y entrega el snapshot)
    ///   —intervalo vencido, sin última escritura o forzado por el terminal—;
    /// - `Retrasada`: programa la escritura de la agrupación con el tiempo
    ///   restante del intervalo (como máximo una por turno);
    /// - `Nada`: detenido por rechazo fatal, escritura en vuelo (su
    ///   asentamiento reevaluará), nada pendiente o retrasada ya programada.
    ///
    /// Los `spawn` se lanzan FUERA de todo bloqueo (SQLite jamás corre en el
    /// hilo del runtime; la reclamación de `writing` es atómica: varias
    /// tareas compiten sin poder programar doblemente la misma escritura).
    fn ensure_write_scheduled(self: &Arc<Self>) {
        enum Plan {
            Now(ProgressSnapshot),
            Delayed(Duration),
            Nothing,
        }
        let plan = {
            let mut state = self.lock();
            if state.halted || state.writing || !state.pending() {
                Plan::Nothing
            } else if state.should_write() {
                state.writing = true;
                Plan::Now(state.snapshot.clone())
            } else if !state.delay_scheduled {
                state.delay_scheduled = true;
                Plan::Delayed(state.write_delay())
            } else {
                Plan::Nothing
            }
        };
        match plan {
            Plan::Now(snapshot) => self.spawn_write(snapshot),
            Plan::Delayed(delay) => self.spawn_delayed_write(delay),
            Plan::Nothing => {}
        }
    }

    /// Escritura de un snapshot (se ejecuta en el pool de bloqueo).
    fn run_write(self: &Arc<Self>, snapshot: ProgressSnapshot) {
        let input = MessageProgressInputDto {
            content: snapshot.content,
            reasoning_content: snapshot.reasoning,
            // El progreso nunca establece estado (conserva el almacenado); el
            // terminal es responsabilidad del gateway.
            status: None,
            request_id: snapshot.request_id,
            profile_id: snapshot.profile_id,
            model_id: snapshot.model_id,
            usage: snapshot.usage,
            timings: snapshot.timings,
        };
        let outcome = self
            .guarded
            .message_progress(&self.session, &self.message_id, input);
        self.complete_write(snapshot.version, outcome);
    }

    /// Asentamiento de una escritura terminada: actualiza la declaración y
    /// decide si hay que reprogramar (datos nuevos mientras volaba /
    /// reintentos acotados del asentamiento final).
    fn complete_write(
        self: &Arc<Self>,
        version: u64,
        outcome: Result<MessageRecord, GuardedMutationError>,
    ) {
        let mut state = self.lock();
        state.writing = false;
        let failed_retryable = match outcome {
            Ok(_) => {
                state.writes += 1;
                state.written_version = version;
                state.last_write = Some(Instant::now());
                state.last_error = None;
                false
            }
            Err(err) => {
                state.failures += 1;
                let (code, message) = match &err {
                    GuardedMutationError::Authority(authority) => {
                        (authority.code().to_string(), authority.to_string())
                    }
                    GuardedMutationError::Storage(storage) => {
                        (storage.code.clone(), storage.message.clone())
                    }
                };
                state.last_error = Some(format!("{code}: {message}"));
                match &err {
                    // Categoría 1: el turno cerró primero —la protección del
                    // store quedó demostrada—: se detiene (el progreso
                    // retrasado no reintenta contra un registro terminal).
                    // Categoría 2: la autoridad murió —reintentar no tiene
                    // sentido—: se detiene.
                    GuardedMutationError::Authority(_) => {
                        state.halted = true;
                        false
                    }
                    GuardedMutationError::Storage(storage)
                        if storage.code == "terminalConflict" =>
                    {
                        state.halted = true;
                        false
                    }
                    // Categoría 3: reintentable —se declara y se contabiliza;
                    // el reintento lo decide el flujo inferior.
                    _ => true,
                }
            }
        };

        if state.halted {
            return;
        }
        if !state.pending() {
            // Todo almacenado: el asentamiento final (si lo había) se da por
            // cumplido.
            state.forced = false;
            drop(state);
            return;
        }
        if failed_retryable {
            // Fallo reintentable con progreso pendiente: NO se auto-reintenta
            // desde aquí (un fallo persistente no puede loop-escribir). El
            // siguiente evento reevalúa la agrupación; si el turno YA llegó a
            // su terminal, el asentamiento final se reintenta con límite
            // acotado (no se reintenta indefinidamente contra un fallo
            // persistente).
            if state.finished {
                if state.terminal_retries >= TERMINAL_WRITE_RETRIES {
                    return;
                }
                state.terminal_retries += 1;
                drop(state);
                self.ensure_write_scheduled();
            }
            // Sin terminal: se espera al siguiente evento (el terminal fuerza
            // el asentamiento final con su límite de reintentos).
            return;
        }
        // Éxito con progreso pendiente (datos que llegaron mientras volaba):
        // el punto único de decisión reevalúa —la escritura retrasada cubre el
        // motor en silencio—; sin datos nuevos, `pending` ya es falso y no se
        // programa nada.
        drop(state);
        self.ensure_write_scheduled();
    }
}

/// Persistidor de progreso de un turno: envolvente del sink del consumidor
/// que acumula el progreso observado y lo persiste de forma incremental
/// (contrato completo en el cabecero del módulo).
pub(crate) struct TurnProgressPersister {
    /// El sink real del consumidor (el `Channel` del frontend): recibe los
    /// MISMOS eventos en el MISMO orden.
    inner: Arc<dyn ChatEventSink>,
    core: Arc<ProgressCore>,
}

impl TurnProgressPersister {
    /// Construye el persister (devuelve `Arc` para que el consumidor y las
    /// escrituras asíncronas compartan ownership).
    pub(crate) fn new(
        inner: Arc<dyn ChatEventSink>,
        session: SessionId,
        guarded: Arc<GuardedMutations>,
        message_id: String,
    ) -> Arc<Self> {
        Arc::new(Self {
            inner,
            core: Arc::new(ProgressCore {
                session,
                guarded,
                message_id,
                state: Mutex::new(ProgressState::default()),
            }),
        })
    }

    /// Instantánea de solo lectura del estado del persister (observación de la
    /// ruta: la consumen las pruebas; no es contrato IPC). Solo existe en
    /// compilaciones de prueba.
    #[cfg(test)]
    pub(crate) fn stats(&self) -> TurnProgressStats {
        let state = self.core.lock();
        TurnProgressStats {
            writes: state.writes,
            failures: state.failures,
            last_error: state.last_error.clone(),
            pending: state.pending(),
            writing: state.writing,
            finished: state.finished,
            halted: state.halted,
        }
    }

    /// Acumula el progreso observado en un evento (snapshot completo; nunca
    /// un fragmento; lo que el motor no envió se conserva almacenado).
    fn accumulate(state: &mut ProgressState, event: &InferenceEventDto) {
        match event {
            InferenceEventDto::Started {
                request_id,
                profile_id,
            } => {
                // Correlación la aporta el backend: el `requestId` es el que el
                // propio manager emitió al admitir (no lo aporta el frontend).
                state
                    .snapshot
                    .request_id
                    .get_or_insert_with(|| request_id.clone());
                state
                    .snapshot
                    .profile_id
                    .get_or_insert_with(|| profile_id.clone());
                state.snapshot.version += 1;
            }
            InferenceEventDto::Meta { model, .. } => {
                if let Some(model) = model {
                    state.snapshot.model_id.get_or_insert_with(|| model.clone());
                    state.snapshot.version += 1;
                }
            }
            InferenceEventDto::Delta {
                text,
                reasoning_content,
                ..
            } => {
                if let Some(text) = text {
                    state
                        .snapshot
                        .content
                        .get_or_insert_with(String::new)
                        .push_str(text);
                    state.snapshot.version += 1;
                }
                if let Some(reasoning) = reasoning_content {
                    state
                        .snapshot
                        .reasoning
                        .get_or_insert_with(String::new)
                        .push_str(reasoning);
                    state.snapshot.version += 1;
                }
            }
            InferenceEventDto::Metrics { usage, timings, .. } => {
                let mut changed = false;
                if let Some(usage) = usage {
                    state.snapshot.usage = Some(StoredUsage {
                        prompt_tokens: usage.prompt_tokens,
                        completion_tokens: usage.completion_tokens,
                        total_tokens: usage.total_tokens,
                    });
                    changed = true;
                }
                if let Some(timings) = timings {
                    state.snapshot.timings = Some(to_stored_timings(timings));
                    changed = true;
                }
                if changed {
                    state.snapshot.version += 1;
                }
            }
            InferenceEventDto::Result {
                content,
                reasoning_content,
                model,
                usage,
                ..
            } => {
                // Respuesta no streaming: el resultado completo sustituye al
                // acumulado (nunca se duplica: es el MISMO turno).
                state.snapshot.content = Some(content.clone());
                if let Some(reasoning) = reasoning_content {
                    state.snapshot.reasoning = Some(reasoning.clone());
                }
                if let Some(model) = model {
                    state.snapshot.model_id = Some(model.clone());
                }
                if let Some(usage) = usage {
                    state.snapshot.usage = Some(StoredUsage {
                        prompt_tokens: usage.prompt_tokens,
                        completion_tokens: usage.completion_tokens,
                        total_tokens: usage.total_tokens,
                    });
                }
                state.snapshot.version += 1;
            }
            // `Finish` (motivo de fin) y los terminales no aportan contenido
            // almacenable en el progreso (el motivo y el error viajan en la
            // escritura terminal del gateway).
            _ => {}
        }
    }
}

/// Espejo campo a campo de los tiempos del motor hacia el tipo almacenado
/// (lo que el motor no incluyó viaja `None`: no se rellena ni se estima).
fn to_stored_timings(timings: &ChatTimings) -> StoredTimings {
    StoredTimings {
        prompt_ms: timings.prompt_ms,
        prompt_per_second: timings.prompt_per_second,
        prompt_per_token_ms: timings.prompt_per_token_ms,
        predicted_ms: timings.predicted_ms,
        predicted_per_second: timings.predicted_per_second,
        predicted_per_token_ms: timings.predicted_per_token_ms,
    }
}

impl ChatEventSink for TurnProgressPersister {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        // 1) Acumular el progreso observado y marcar el terminal (sección
        //    crítica corta del estado; el mutex es hoja).
        {
            let mut state = self.core.lock();
            Self::accumulate(&mut state, event);
            if matches!(
                event,
                InferenceEventDto::Completed { .. }
                    | InferenceEventDto::Cancelled { .. }
                    | InferenceEventDto::Failed { .. }
                    | InferenceEventDto::Disconnected { .. }
            ) {
                // El terminal fuerza el asentamiento final (ignora el
                // intervalo): el progreso completo queda almacenado antes de
                // que el consumidor pueda confirmar/abandonar.
                state.finished = true;
                state.forced = true;
            }
        }
        // 2) Punto único de decisión de escritura (reclamación atómica: las
        //    tareas no programan doblemente; los `spawn` van fuera del
        //    bloqueo y SQLite jamás corre en el hilo del runtime).
        self.core.ensure_write_scheduled();
        // 3) Entregar al consumidor real (mismos eventos, mismo orden). Un
        //    consumidor muerto se propaga como `SinkClosed` (el emisor lo
        //    suprime): las escrituras ya programadas siguen su curso (el
        //    progreso no depende del consumidor).
        self.inner.emit(event)
    }
}

/// Envuelve el sink del consumidor de un turno con el persister de progreso
/// (T0.I3.3-D): el consumidor y el persister reciben los mismos eventos; el
/// persister los persiste incrementalmente bajo la autoridad interna de la
/// ruta que cablea el turno. Es la única vía de cableado (la usan los
/// comandos de admisión de turno de cada ruta: `experimental_turn_begin` y
/// `protected_turn_begin`). T0.I6: la firma recibe las piezas compartidas
/// (guardia + sesión) en vez del runtime de una ruta concreta.
pub(crate) fn wrap_turn_progress(
    guarded: &Arc<GuardedMutations>,
    session: &SessionId,
    assistant_message_id: &str,
    sink: Arc<dyn ChatEventSink>,
) -> Arc<dyn ChatEventSink> {
    TurnProgressPersister::new(
        sink,
        session.clone(),
        Arc::clone(guarded),
        assistant_message_id.to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(bytes: usize) -> ProgressSnapshot {
        ProgressSnapshot {
            version: 1,
            content: Some("a".repeat(bytes / 2)),
            reasoning: Some("b".repeat(bytes / 2)),
            ..ProgressSnapshot::default()
        }
    }

    #[test]
    fn cuanto_mas_larga_la_respuesta_mas_de_tarde_en_tarde_se_guarda() {
        let every = |kib: usize| long(kib * 1024).interval().as_millis();
        assert_eq!(ProgressSnapshot::default().interval().as_millis(), 250);
        assert_eq!([every(1), every(16), every(31)], [250, 250, 250]);
        assert_eq!([every(32), every(160)], [500, 2_500]);
        assert_eq!([every(320), every(1_024)], [5_000, 5_000]);
    }

    #[test]
    fn una_larga_espera_lo_suyo_y_al_acabar_se_guarda_ya() {
        let ago = Duration::from_millis(400);
        let at = |snapshot| ProgressState {
            snapshot,
            last_write: Instant::now().checked_sub(ago),
            ..ProgressState::default()
        };
        assert!(at(long(1_024)).should_write(), "una corta ya toca");
        let mut state = at(long(64 * 1024));
        assert!(!state.should_write());
        let left = state.write_delay();
        assert!(
            left > Duration::from_millis(400) && left <= Duration::from_millis(600),
            "{left:?}"
        );
        state.forced = true;
        assert!(state.should_write(), "el final no espera");
    }
}
