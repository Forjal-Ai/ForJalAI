//! Recuperación de arranque de turnos interrumpidos (T0.I5; compartido entre
//! la ruta experimental y la ruta protegida oficial en T0.I6).
//!
//! # Objeto y aislamiento (ámbito declarado)
//!
//! Al iniciar una nueva ejecución, la ruta detecta los mensajes asistente
//! **no terminales** que la base declara y los reconcilia automáticamente
//! (desenlace local declarado, datos almacenados preservados
//! estructuralmente por el gateway). Es la recuperación de T0.I4 —que el
//! usuario ejecutaba a mano sobre candidatos declarados— llevada al arranque:
//! el usuario no tiene que hacer nada para recuperar su historial. El
//! desenlace declarado (código, mensaje y motivo de fin) lo aporta la ruta
//! ([`RecoveryOutcome`]): la causa REAL de la interrupción la declara cada
//! ruta con sus propias palabras, no este módulo.
//!
//! # Por qué la interrupción es DEMOSTRABLE (no se infiere)
//!
//! Dos hechos combinados prueban que un registro no terminal al abrir la base
//! pertenece a una ejecución anterior:
//!
//! 1. **Exclusividad del almacenamiento**: el bloqueo exclusivo del sistema
//!    operativo sobre `<base>.lock` (módulo `storage::lock`, tomado por
//!    [`StorageState::open`] ANTES de abrir la base) garantiza que ESTA
//!    ejecución es la única que puede escribir en la base. Ningún proceso vivo
//!    más está generando contra ella.
//! 2. **Ciclo de vida del backend**: la recuperación se dispara al enlazar el
//!    documento legítimo (adquisición de autoridad: el enlace del documento
//!    de cada ruta —la navegación al documento legítimo en la experimental;
//!    el arranque de la ruta protegida en la oficial—), instante en que el
//!    manager de inferencias de esta ejecución está VIRGEN: cero admisiones,
//!    cero workers, cero pares rastreados por el gateway. Un mensaje no
//!    terminal en la base no puede ser de esta ejecución porque esta ejecución
//!    aún no ha admitido ningún turno.
//!
//! Por eso NO se necesita (ni se usa) una marca de interrupción: un
//! `requestId` nulo por sí solo NO demuestra nada (un turno recién admitido
//! también puede tenerlo hasta que el persister lo enlaza), así que la
//! recuperación ni lo mira. Lo que demuestra la interrupción es la
//! combinación exclusividad + ciclo de vida virgen.
//!
//! # Contrato de la reconciliación automática
//!
//! - Reutiliza el gateway existente (`SessionMutationGateway::
//!   reconcile_interrupted_turn`): reserva de reconciliación, preservación
//!   estructural de los datos almacenados (contenido, razonamiento,
//!   `requestId`, perfil, modelo, métricas, tiempos y fechas se toman DEL
//!   REGISTRO) y tolerancia del conflicto terminal (éxito idempotente si
//!   alguien cerró el mensaje entre la lectura y la escritura). No se crea
//!   ningún segundo controlador de reconciliación.
//! - El desenlace declarado lo aporta la ruta ([`RecoveryOutcome`]):
//!   `failed` + motivo `interrupted` + un error que declara la causa REAL
//!   (la ejecución anterior terminó sin cerrar el turno). El motor nunca
//!   emitió esos valores: el cierre es local y así se declara.
//! - **No se reenvía nada al motor**: la reconciliación cierra el registro;
//!   reenviar la petición sería inventar una continuación que el usuario no
//!   pidió.
//! - **No se toca ningún mensaje terminal**: la enumeración sólo devuelve
//!   estados no terminales (`submitting`/`streaming`/`cancelling`); los
//!   terminales ni se leen ni se modifican.
//! - **No se reconcilian inferencias activas de la ejecución actual**: la
//!   reserva de reconciliación del gateway está excluida globalmente mientras
//!   exista un worker activo, una admisión en preparación o una escritura sin
//!   confirmar (`inferenceActive` et al.): si una inferencia de ESTA ejecución
//!   estuviera en vuelo, la reconciliación de un registro ajeno se rechazaría
//!   y la recuperación lo DECLARARÍA (falla) en vez de forzar un cierre.
//!   Además, el disparo ocurre al enlazar el documento —antes de que la
//!   ejecución pueda admitir ningún turno—, así que la carrera es estructural
//!   y no sólo teórica.
//! - **Idempotente y seguro ante interrupciones del propio proceso**: cada
//!   reconciliación es un cierre atómico del store; si ESTA ejecución muere a
//!   mitad de la recuperación, la siguiente la re-ejecuta desde el inicio: lo
//!   que ya quedó terminal es un éxito idempotente (no se reescribe) y lo que
//!   quedó no terminal se cierra de nuevo. No hay estado intermedio en disco
//!   que pudiera quedar a medias.
//! - **Sin bucles ni reintentos a ciegas**: el primer rechazo se DECLARA
//!   (código + mensaje del gateway/almacén, íntegros) y la recuperación se da
//!   por fallida; los registros restantes quedan no terminales y la
//!   recuperación MANUAL del frontend (T0.I4) los trata. Un fallo persistente
//!   no puede loop-escribir contra la base.
//!
//! # Linearización con las operaciones de la ruta
//!
//! [`StartupRecovery::wait_if_settled`] es el punto de linearización: las
//! operaciones de la ruta que tocan la base (listado, lecturas, admisiones y
//! mutaciones) esperan a que la recuperación se ASENTE —desenlace publicado
//! (`done`/`failed`)— ANTES de su propia operación. Así el primer listado del
//! frontend nunca lee un estado previo a la recuperación (hidrata una base ya
//! reconciliada) y una admisión nunca compite con la reserva de
//! reconciliación. La espera ocurre en el pool de bloqueo (nunca en el hilo
//! del runtime) y tiene un límite de seguridad declarado. MIENTRAS la
//! recuperación siga `pending` (aún no disparada: el documento legítimo no ha
//! enlazado) o `running` NO se considera asentada y la operación espera. Si el
//! límite venciera sin desenlace publicado, la operación se RECHAZA con un
//! rechazo tipado ([`RECOVERY_WAIT_REJECTION_CODE`]) y NO se ejecuta: nunca se
//! permite una operación incompatible sobre una base no reconciliada. El
//! estado de la recuperación queda publicado en el estado de la ruta.
//!
//! # Estado declarado
//!
//! [`StartupRecoverySnapshot`] lo publica el estado declarado de cada ruta
//! (`startupRecovery`): `pending` (autoridad aún no adquirida: la
//! recuperación no ha empezado), `running`, `done` (con el recuento de
//! registros procesados) o `failed` (con el rechazo íntegro). La UI lo
//! exhibe tal cual: nunca se afirma una recuperación que no ocurrió.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::authority::SessionId;
use crate::engines::chat_ipc::ChatIpcError;
use crate::engines::chat_ipc::session_gateway::{
    ReconcileInput, RecoveredFinish, SessionMutationGateway,
};
use crate::storage::ipc::StorageCommandError;
use crate::storage::{MessageStatus, StorageState, StoredError};
use serde::Serialize;

/// Estado declarado de la recuperación de arranque: lo que la ruta hizo con
/// los turnos interrumpidos de ejecuciones anteriores. Se exhibe tal cual:
/// nunca se afirma una recuperación que no ocurrió. Compartido por las dos
/// rutas (T0.I6): cada una lo publica en su estado declarado
/// (`startupRecovery`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupRecoveryDto {
    /// `pending` (autoridad aún no adquirida: la recuperación no ha
    /// empezado) · `running` (en curso) · `done` (terminada) · `failed`
    /// (rechazo declarado).
    pub state: String,
    /// Registros procesados por la recuperación (cerrados o ya terminales:
    /// éxito idempotente).
    pub reconciled_count: u64,
    /// Rechazo declarado (sólo en `failed`): código + mensaje íntegros del
    /// gateway/almacén.
    pub error: Option<StorageCommandError>,
}

impl StartupRecoveryDto {
    pub(crate) fn from_snapshot(snapshot: &StartupRecoverySnapshot) -> Self {
        Self {
            state: snapshot.phase.as_str().to_string(),
            reconciled_count: snapshot.reconciled_count,
            error: snapshot
                .error
                .as_ref()
                .map(|(code, message)| StorageCommandError {
                    code: code.clone(),
                    message: message.clone(),
                }),
        }
    }
}

/// Desenlace declarado que la recuperación aporta a cada reconciliación
/// automática de arranque (T0.I6: lo aporta la ruta cableada, no este
/// módulo): el estado terminal es SIEMPRE `failed` con motivo
/// `interrupted` (el motor nunca emitió esos valores: el cierre es local),
/// pero el código y el mensaje del error declaran la causa REAL con las
/// palabras de cada ruta (la suya propia: la interruptora fue una ejecución
/// anterior de ESA ruta).
#[derive(Debug, Clone, Copy)]
pub(crate) struct RecoveryOutcome {
    /// Código estable del error declarado (lo lee el frontend tal cual).
    pub error_code: &'static str,
    /// Mensaje íntegro del error declarado.
    pub error_message: &'static str,
    /// Motivo de fin declarado (`interrupted` en las dos rutas actuales).
    pub finish_reason: &'static str,
}

/// Límite de seguridad de la espera de linearización (`wait_if_settled`): en
/// el funcionamiento normal nunca se alcanza (cada operación de la
/// recuperación es un cierre atómico acotado; la única espera es la autoridad,
/// que las operaciones de la ruta sostienen sólo durante sus escrituras). Si
/// venciera, la operación que espera se RECHAZA con un rechazo tipado
/// ([`RECOVERY_WAIT_REJECTION_CODE`]) y no se ejecuta: mientras la
/// recuperación siga pendiente o en curso no se permite ninguna operación
/// incompatible sobre la base.
const RECOVERY_WAIT_SAFETY: Duration = Duration::from_secs(60);

/// Código del rechazo tipado que produce el vencimiento de la espera de
/// linearización (T0.I5-A): la recuperación de arranque no se ha asentado
/// (sigue `pending` —aún no disparada— o `running`). El rechazo es DECLARADO
/// (código + mensaje íntegros, propagados por los comandos de la ruta y
/// visibles en el frontend): la operación NO se ejecuta.
pub(crate) const RECOVERY_WAIT_REJECTION_CODE: &str = "recoveryPending";

/// Rechazo tipado del vencimiento de la espera de linearización: declara por
/// qué no se ejecuta la operación (recuperación sin asentar + límite de
/// seguridad vencido) y dónde queda el estado publicado. T0.I6: la espera es
/// compartida por las dos rutas, de modo que el rechazo es el `ChatIpcError`
/// común de la capa IPC (antes lo era el error de ruta experimental).
fn recovery_wait_rejection() -> ChatIpcError {
    ChatIpcError::new(
        RECOVERY_WAIT_REJECTION_CODE,
        "La recuperación de arranque de turnos interrumpidos no se ha asentado \
         (sigue pendiente o en curso) y venció el límite de seguridad de la \
         espera de linearización: la operación no se ejecutó para no operar \
         sobre una base previa a la reconciliación. El estado de la \
         recuperación queda publicado en el estado de la ruta.",
    )
}

/// Fase de la recuperación de arranque (estado declarado).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RecoveryPhase {
    /// La autoridad aún no se ha adquirido: la recuperación no ha empezado
    /// (se dispara al enlazar el documento legítimo).
    #[default]
    Pending,
    /// Enumerando y reconciliando en el pool de bloqueo.
    Running,
    /// Terminó (cero o más registros procesados).
    Done,
    /// Falló con un rechazo declarado (código + mensaje íntegros).
    Failed,
}

impl RecoveryPhase {
    /// Nombre estable para el estado declarado de cada ruta.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }
}

/// Instantánea del estado de la recuperación (lo que publica el estado
/// declarado de cada ruta; referencia estable, sin cerraduras sostenidas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartupRecoverySnapshot {
    pub phase: RecoveryPhase,
    /// Registros procesados por la recuperación (cerrados o ya terminales:
    /// éxito idempotente). Tiene sentido en `Done`/`Failed`: en `Failed`
    /// refleja los registros YA reconciliados antes del rechazo declarado
    /// (T0.I5-A: un fallo no oculta el progreso real de la recuperación).
    pub reconciled_count: u64,
    /// Rechazo declarado (sólo en `Failed`): código + mensaje íntegros del
    /// gateway/almacén.
    pub error: Option<(String, String)>,
}

/// Estado interno, protegido por su mutex (hoja: las secciones críticas son
/// cortas y NUNCA se sostienen durante una reconciliación —el `Condvar` se
/// espera con el mutex SUELTO—).
#[derive(Default)]
struct RecoveryInner {
    phase: RecoveryPhase,
    reconciled_count: u64,
    error: Option<(String, String)>,
}

/// Recuperación de arranque: dispara una sola vez (al enlazar el documento) y
/// lineariza las operaciones de la ruta con su desenlace.
pub(crate) struct StartupRecovery {
    /// Garantía de disparo único por ejecución (el enlace de autoridad sólo
    /// ocurre una vez por proceso, pero la garantía es explícita y barata).
    spawned: AtomicBool,
    inner: Mutex<RecoveryInner>,
    /// Señal de desenlace para los que esperan la linearización.
    settled: Condvar,
}

impl StartupRecovery {
    pub(crate) fn new() -> Self {
        Self {
            spawned: AtomicBool::new(false),
            inner: Mutex::new(RecoveryInner::default()),
            settled: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, RecoveryInner> {
        // Un mutex envenenado es un estado ambiguo: se recupera (mismo
        // patrón que el resto de la infraestructura de turnos).
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Instantánea para el estado declarado (sección crítica corta).
    pub(crate) fn snapshot(&self) -> StartupRecoverySnapshot {
        let inner = self.lock();
        StartupRecoverySnapshot {
            phase: inner.phase,
            reconciled_count: inner.reconciled_count,
            error: inner.error.clone(),
        }
    }

    /// Dispara la recuperación UNA sola vez (al enlazar el documento
    /// legítimo). El trabajo se lanza en el pool de bloqueo (SQLite jamás
    /// corre en el hilo del runtime; mismo patrón que `progress.rs`). El
    /// desenlace declarado lo aporta la ruta ([`RecoveryOutcome`]).
    pub(crate) fn spawn_once(
        self: &Arc<Self>,
        gateway: Arc<SessionMutationGateway>,
        storage: Arc<StorageState>,
        session: SessionId,
        outcome: RecoveryOutcome,
    ) {
        if self.spawned.swap(true, Ordering::SeqCst) {
            return;
        }
        {
            let mut inner = self.lock();
            inner.phase = RecoveryPhase::Running;
        }
        // Transición observable: quien esté esperando la linearización
        // reevalúa el estado de inmediato (el `Condvar` se notifica con el
        // mutex SUELTO, igual que los desenlaces).
        self.settled.notify_all();
        let recovery = Arc::clone(self);
        tauri::async_runtime::spawn_blocking(move || {
            run_recovery(&gateway, &storage, &session, &recovery, outcome);
        });
    }

    /// Punto de linearización: espera (con límite de seguridad declarado) a
    /// que la recuperación se ASENTE —desenlace publicado (`done`/`failed`)—
    /// antes de que el llamador toque la base. Mientras la recuperación siga
    /// `pending` (aún no disparada: el documento legítimo no ha enlazado) o
    /// `running` NO está asentada y la espera bloquea (Condvar, con el mutex
    /// suelto). Desenlaces:
    ///
    /// - `Ok(())`: la recuperación quedó asentada (o ya lo estaba: `done` /
    ///   `failed` son desenlaces publicados; el rechazo de una recuperación
    ///   FALLIDA se declara en el estado y la operación puede continuar).
    /// - `Err`: venció el límite de seguridad sin desenlace publicado —
    ///   rechazo tipado ([`RECOVERY_WAIT_REJECTION_CODE`]): la operación NO
    ///   se ejecuta (nunca se permite una operación incompatible sobre una
    ///   base no reconciliada).
    pub(crate) fn wait_if_settled(&self) -> Result<(), ChatIpcError> {
        self.wait_within(RECOVERY_WAIT_SAFETY)
    }

    /// Núcleo de la espera con límite EXPLÍCITO: la producción lo fija en
    /// [`RECOVERY_WAIT_SAFETY`] ([`Self::wait_if_settled`]) y las pruebas
    /// usan límites CORTOS sobre los mismos estados para ejercitar el
    /// vencimiento de forma determinista (el límite de producción no se
    /// toca: las pruebas no lo amplían, lo acortan).
    pub(crate) fn wait_within(&self, limit: Duration) -> Result<(), ChatIpcError> {
        let deadline = Instant::now() + limit;
        let mut inner = self.lock();
        // `pending` NO es asentado (la recuperación aún no se ha disparado) y
        // `running` tampoco: se espera el desenlace publicado. La condición
        // se reevalúa en cada despertar (notificación o vencimiento parcial)
        // bajo el mutex: el rechazo sólo se produce si el desenlace SIGUE sin
        // publicarse cuando vence el límite (sin carrera con un asentamiento
        // simultáneo).
        while matches!(inner.phase, RecoveryPhase::Pending | RecoveryPhase::Running) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(recovery_wait_rejection());
            }
            inner = self
                .settled
                .wait_timeout(inner, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        Ok(())
    }

    /// Sello exclusivo de pruebas (T0.I5-A): fija la fase para ejercitar de
    /// forma determinista los estados de la espera de linearización (la
    /// recuperación real avanza sola en el pool de bloqueo; las pruebas
    /// necesitan sostener un estado concreto y declararlo). Sólo compila con
    /// `cfg(test)`: la superficie de producción no se toca.
    #[cfg(test)]
    pub(crate) fn set_phase_for_test(&self, phase: RecoveryPhase) {
        {
            let mut inner = self.lock();
            inner.phase = phase;
        }
        self.settled.notify_all();
    }
}

/// Cuerpo de la recuperación (pool de bloqueo): enumeración + reconciliación
/// una a una + declaración del desenlace. Contrato completo en el cabecero.
fn run_recovery(
    gateway: &SessionMutationGateway,
    storage: &StorageState,
    session: &SessionId,
    recovery: &Arc<StartupRecovery>,
    outcome: RecoveryOutcome,
) {
    // 1) Enumeración: asistentes NO terminales de toda la base (las lecturas
    //    no requieren autoridad; la exclusividad del almacenamiento ya fue
    //    demostrada por la apertura de la base). Un fallo de lectura se
    //    DECLARA (código del almacén íntegro) y termina la recuperación.
    let interrupted = match storage.non_terminal_assistant_messages() {
        Ok(records) => records,
        Err(err) => {
            // Nada reconciliado todavía: el contador en 0 es el real.
            set_failed(recovery, err.code, err.message, 0);
            return;
        }
    };
    // 2) Reconciliación una a una bajo el gateway existente (reserva +
    //    preservación estructural + tolerancia de conflicto terminal). El
    //    primer rechazo se declara y termina: sin reintentos a ciegas.
    let mut reconciled = 0u64;
    for record in interrupted {
        let result = gateway.reconcile_interrupted_turn(
            session,
            ReconcileInput {
                conversation_id: &record.conversation_id,
                message_id: &record.id,
                // Pista de la petición interrumpida: el registro puede llevar
                // el `requestId` enlazado por el persister; se lo pasa al
                // gateway COMO PISTA (nunca autoriza ni relaja la exclusión —
                // contrato de `ReconcileInput`—). Un `requestId` ausente no
                // demuestra nada por sí solo (cabecero): la prueba de
                // interrupción es la exclusividad + el ciclo de vida.
                interrupted_request_id: record.request_id.as_deref(),
                finish: RecoveredFinish {
                    status: MessageStatus::Failed,
                    finish_reason: Some(outcome.finish_reason.to_string()),
                    error: Some(StoredError {
                        code: outcome.error_code.to_string(),
                        message: outcome.error_message.to_string(),
                    }),
                },
            },
        );
        match result {
            Ok(_) => reconciled += 1,
            Err(err) => {
                // T0.I5-A: el rechazo se declara CON el recuento real de lo
                // ya reconciliados antes del fallo (un 0 ocultaría el
                // progreso de la recuperación interrumpida).
                set_failed(recovery, err.code(), err.message(), reconciled);
                return;
            }
        }
    }
    // 3) Desenlace declarado.
    {
        let mut inner = recovery.lock();
        inner.phase = RecoveryPhase::Done;
        inner.reconciled_count = reconciled;
    }
    recovery.settled.notify_all();
}

fn set_failed(
    recovery: &Arc<StartupRecovery>,
    code: String,
    message: String,
    reconciled_count: u64,
) {
    {
        let mut inner = recovery.lock();
        inner.phase = RecoveryPhase::Failed;
        inner.error = Some((code, message));
        // T0.I5-A: el contador refleja los registros YA reconciliados cuando
        // el fallo interrumpe la recuperación (no se oculta el progreso).
        inner.reconciled_count = reconciled_count;
    }
    recovery.settled.notify_all();
}
