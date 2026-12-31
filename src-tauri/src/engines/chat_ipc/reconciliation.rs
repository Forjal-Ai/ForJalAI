//! Primitiva aislada de coordinación entre inferencias y reconciliación de
//! conversaciones interrumpidas (T0.I3.2-B).
//!
//! La reconciliación (cierre de recuperación de turnos interrumpidos) solo
//! puede operar cuando el estado real de inferencias lo permita. Esta
//! primitiva implementa la **exclusión conservadora global** entre esa
//! operación y la admisión de inferencias, reutilizando el estado vivo de
//! [`super::InferenceManager`]: no existe ningún registro paralelo que pueda
//! desincronizarse del estado real de inferencias.
//!
//! ## Política conservadora (todo pendiente incompatible rechaza)
//!
//! [`InferenceManager::reserve_reconciliation`] rechaza la reserva si:
//!
//! 1. Ya hay una reserva vigente: solo se admite una reconciliación a la
//!    vez (exclusión global).
//! 2. Hay una admisión en preparación (T0.I3.2-C): un ticket de admisión
//!    reservado pero no confirmado excluye hasta su confirmación o abort
//!    (`admissionPending`).
//! 3. Hay una inferencia activa:
//!    - su terminal ya se emitió pero el guard del worker aún no la
//!      desmonta → `terminalWritePending` (la escritura terminal puede estar
//!      en vuelo);
//!    - se pidió cancelarla → `cancellationPending`: **una cancelación
//!      pedida no es una inferencia terminada**; el slot solo se libera
//!      cuando el guard la desmonta;
//!    - en cualquier otro caso → `inferenceActive`.
//! 4. Hay escrituras terminales SIN confirmar de turnos persistidos
//!    (T0.I3.2-C): la lista `unconfirmed` del manager sólo la olvida la
//!    confirmación verificada del gateway (`forget_terminal_write`). Ni la
//!    expiración de la ventana de 60 s ni un cancel tardío la retiran:
//!    ambas acciones demuestran conocimiento del evento terminal, no de la
//!    escritura SQLite → `terminalWritePending`.
//! 5. Hay una petición terminada reciente en la ventana de finalizados
//!    (`FINISHED_WINDOW`): su terminal procedió de un cierre legítimo
//!    (`finish()` del guard), pero el backend **no sabe** si el consumidor
//!    ya persistió el mensaje terminal → `terminalWritePending`. La política
//!    conservadora espera a que la ventana expire.
//!
//! ## Atomicidad (check-and-reserve sin TOCTOU)
//!
//! La comprobación y la reserva ocurren en una única sección crítica del
//! mismo mutex que guarda `active`/`finished`, y [`InferenceManager::start`]
//! lee la reserva en la sección crítica en la que ocupa el slot activo. Por
//! eso:
//!
//! - Una consulta previa de inferencias activas nunca es la única garantía:
//!   entre consulta y reserva (o admisión) no puede intercalarse nada.
//! - Un `requestId` desconocido o ausente **no prueba seguridad**: la
//!   exclusión es global y solo lee estado real; el identificador que el
//!   consumidor aporta es diagnóstico y nunca relaja la comprobación.
//!
//! ## Orden de bloqueos (declarado)
//!
//! - La única llave que adquiere esta primitiva es `InferenceManager::state`
//!   (la que guarda `active`/`finished`). El orden existente
//!   `state` → `next_request_id` → `entry.task` no se toca: aquí no se
//!   adquieren las dos últimas dentro de `state`.
//! - Ningún método sostiene un mutex sincronizado a través de un `await`,
//!   una llamada HTTP o una generación de credenciales: todas las secciones
//!   críticas son cortas y sincronizadas, y no hay `spawn` dentro de una.
//! - [`ReconciliationReservation::drop`] bloquea `state`: el consumidor no
//!   debe soltar el identificador mientras sostiene otra llave que `state`
//!   pudiera estar esperando (en particular, nunca dentro de su propia
//!   sección crítica).
//!
//! ## Aislamiento y garantías que exigen integración posterior
//!
//! - Sin IPC de producción y sin conexión a `crate::authority`: la primitiva
//!   solo decide exclusión. Su consumidor (I3.2-C, `session_gateway`) cablea
//!   la reconciliación real y la confirmación de escrituras.
//! - El backend no puede saber por sí solo si el consumidor ya persistió un
//!   mensaje terminal. Desde T0.I3.2-C la exclusión de los turnos persistidos
//!   no depende de la ventana de 60 s sino de la lista `unconfirmed`, que
//!   sólo olvida la confirmación verificada de escritura terminal
//!   ([`InferenceManager::forget_terminal_write`]). La ventana de
//!   finalizados sigue siendo el límite conservador para peticiones crudas
//!   (sin turno persistido).
//! - Un cancel tardío que clasifica una petición ya terminada como
//!   `alreadyCompleted` retira su registro de la ventana de CLASIFICACIÓN,
//!   pero **no equivale a escritura terminal confirmada**: la lista
//!   `unconfirmed` (T0.I3.2-C) no la retira. Decisión de I3.2-C:
//!   `alreadyCompleted` sólo prueba conocimiento del evento terminal; que
//!   SQLite lo recibió es un acto aparte que el backend no puede observar.
//! - El cierre legítimo (el `finish()` del worker) y el cierre de
//!   recuperación (consumidor con reserva) nunca se confunden: una entrada
//!   en la ventana jamás concede reserva, y una reserva jamás fabrica un
//!   cierre.
//!
//! Aviso acotado a este módulo: la API espera a su consumidor IPC futuro
//! (cableado de la reconciliación), igual que el patrón ya usado en
//! `crate::authority` y `storage::guarded`. No debe confundirse con código
//! muerto, pero tampoco usarse «porque sí».
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::InferenceManager;

/// Rechazo de una operación de reconciliación. El `code` es una cadena estable
/// en camelCase para que la futura capa IPC traduzca el fallo sin depender del
/// texto; la primitiva jamás escribe SQLite ni toca la autoridad de sesión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconciliationError {
    /// Código estable en camelCase (p. ej. `inferenceActive`).
    code: &'static str,
    /// Mensaje legible en español.
    message: String,
}

impl ReconciliationError {
    /// Código estable (camelCase) del rechazo.
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// Mensaje legible en español.
    pub fn message(&self) -> &str {
        &self.message
    }

    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Hay una inferencia en curso. El identificador que el consumidor
    /// aportara (desconocido, ausente o el activo) nunca cambia el veredicto:
    /// la exclusión es global.
    fn inference_active(hint: Option<&str>) -> Self {
        let mut message =
            String::from("Hay una inferencia en curso; la reconciliación no puede reservarse");
        if let Some(id) = hint {
            message.push_str(&format!(
                "; la petición «{id}» que el consumidor indica no hace seguro el estado: la exclusión es global"
            ));
        }
        Self::new("inferenceActive", message)
    }

    /// Se pidió cancelar, pero la inferencia aún no ha terminado: cancelar es
    /// una petición, no un cierre.
    fn cancellation_pending(hint: Option<&str>) -> Self {
        let mut message = String::from(
            "Hay una cancelación pedida que aún no ha terminado la inferencia; pedir cancelar no es lo mismo que terminar",
        );
        if let Some(id) = hint {
            message.push_str(&format!(
                "; la petición «{id}» que el consumidor indica no hace seguro el estado: la exclusión es global"
            ));
        }
        Self::new("cancellationPending", message)
    }

    /// Un terminal se emitió (o quedó registrado como terminado) pero su
    /// escritura terminal puede seguir pendiente de persistencia.
    fn terminal_write_pending(motivo: &str) -> Self {
        Self::new(
            "terminalWritePending",
            format!(
                "La inferencia terminó hace poco pero su escritura terminal puede seguir pendiente ({motivo})"
            ),
        )
    }

    /// Ya hay una reserva de reconciliación vigente: solo se admite una a la
    /// vez.
    fn reconciliation_reserved(ticket: u64) -> Self {
        Self::new(
            "reconciliationReserved",
            format!(
                "Ya hay una reserva de reconciliación vigente (ticket {ticket}); solo se admite una reconciliación a la vez"
            ),
        )
    }

    /// Hay una admisión de inferencia en preparación (T0.I3.2-C): un ticket
    /// de admisión reservado excluye a la reconciliación hasta confirmarse o
    /// abortarse. La reserva todavía no es nada que se pueda reemplazar por
    /// estado (no hay worker, ni emisor, ni evento emitido).
    fn admission_pending(hint: Option<&str>) -> Self {
        let mut message = String::from(
            "Hay una admisión de inferencia en preparación; la reconciliación no puede reservarse",
        );
        if let Some(id) = hint {
            message.push_str(&format!(
                "; la petición «{id}» que el consumidor indica no hace seguro el estado: la exclusión es global"
            ));
        }
        Self::new("admissionPending", message)
    }

    /// La credencial de reserva es desconocida, ya fue liberada o fue
    /// invalidada.
    fn invalid_reservation() -> Self {
        Self::new(
            "invalidReservation",
            "La credencial de reserva es desconocida, ya fue liberada o fue invalidada",
        )
    }
}

impl std::fmt::Display for ReconciliationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ReconciliationError {}

/// Credencial de una reserva vigente. Su valor es el par (manager, ticket):
/// liberar solo limpia la reserva si el ticket guardado coincide, de modo que
/// una credencial forjada o reutilizada con otro ticket no puede liberar la
/// reserva ajena. Poseer una credencial válida equivale a autorizar su
/// liberación (semántica de posesión, igual que [`crate::authority`]).
///
/// Sostiene un [`Arc`] del manager: el estado guardado es solo el ticket
/// (un `u64`), así que no se forma ciclo de referencias. Si el consumidor
/// olvida liberar, el `Drop` levanta la exclusión —en la dirección
/// conservadora: la inferencia nunca queda bloqueada para siempre—.
pub struct ReconciliationReservation {
    manager: Arc<InferenceManager>,
    ticket: u64,
}

impl std::fmt::Debug for ReconciliationReservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReconciliationReservation")
            .field("ticket", &self.ticket)
            .finish_non_exhaustive()
    }
}

impl ReconciliationReservation {
    /// Ticket que identifica la reserva (diagnóstico y pruebas).
    pub fn ticket(&self) -> u64 {
        self.ticket
    }

    /// Libera la reserva e invalida la credencial: cualquier uso posterior
    /// (o de un identificador duplicado) se rechaza con
    /// `invalidReservation`.
    pub fn release(self) -> Result<(), ReconciliationError> {
        let mut guard = self
            .manager
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.reconciliation != Some(self.ticket) {
            return Err(ReconciliationError::invalid_reservation());
        }
        guard.reconciliation = None;
        Ok(())
    }
}

impl Drop for ReconciliationReservation {
    fn drop(&mut self) {
        // Red de seguridad: si `release` no se llamó (o fue rechazado), la
        // exclusión se levanta aquí. Solo limpia su propio ticket: jamás
        // toca una reserva ajena.
        let mut guard = self
            .manager
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.reconciliation == Some(self.ticket) {
            guard.reconciliation = None;
        }
    }
}

impl InferenceManager {
    /// Reserva la reconciliación de conversaciones interrumpidas (T0.I3.2-B).
    ///
    /// El check-and-reserve es atómico: la verificación y la reserva son una
    /// única sección crítica del mismo mutex que guarda `active`/`finished`,
    /// y [`InferenceManager::start`] lee la reserva en la sección crítica en
    /// la que ocupa el slot activo. Ninguna consulta previa es la única
    /// garantía: entre comprobar y reservar (o admitir) nada puede
    /// intercalarse.
    ///
    /// `interrupted_request_id` es el identificador de la petición interrumpida
    /// que el consumidor quiere reconciliar, si lo conoce. **Nunca autoriza ni
    /// bloquea por sí solo**: la exclusión es global y solo lee estado real.
    /// Un id desconocido o `None` no prueba que la reconciliación sea segura.
    ///
    /// Política conservadora: todo estado pendiente incompatible rechaza la
    /// reserva con un código estable (ver la cabecera del módulo). No se toca
    /// SQLite ni la autoridad de sesión.
    pub(crate) fn reserve_reconciliation(
        self: &Arc<Self>,
        interrupted_request_id: Option<&str>,
    ) -> Result<ReconciliationReservation, ReconciliationError> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::purge_finished(&mut guard);

        // 1) Exclusión global: solo una reconciliación a la vez.
        if let Some(ticket) = guard.reconciliation {
            return Err(ReconciliationError::reconciliation_reserved(ticket));
        }

        // 2) Admisión en preparación (T0.I3.2-C): un ticket de admisión
        //    reservado excluye a la reconciliación hasta confirmarse o
        //    abortarse. Sin comparación de generación: la reserva todavía no
        //    es nada que se pueda reemplazar por estado.
        if guard.pending_admission.is_some() {
            return Err(ReconciliationError::admission_pending(
                interrupted_request_id,
            ));
        }

        // 3) Inferencia activa. Tres casos, todos rechazan:
        if let Some(active) = &guard.active {
            if active.emitter.is_terminated() {
                // El worker ya emitió su terminal pero el guard aún no la
                // desmonta: la escritura terminal puede estar en vuelo.
                return Err(ReconciliationError::terminal_write_pending(
                    "la inferencia activa ya emitió su terminal y aún no se desmonta",
                ));
            }
            if active.cancel.load(Ordering::Acquire) {
                // Una cancelación pedida no es una inferencia terminada: el
                // slot solo se libera cuando el guard la desmonta.
                return Err(ReconciliationError::cancellation_pending(
                    interrupted_request_id,
                ));
            }
            return Err(ReconciliationError::inference_active(
                interrupted_request_id,
            ));
        }

        // 4) Escrituras terminales sin confirmar (T0.I3.2-C): turnos
        //    persistidos cuya escritura terminal el backend espera pero no
        //    ha sido confirmada. A diferencia de la ventana de finalizados,
        //    esta lista NO la purga el tiempo ni la retira un cancel tardío:
        //    sólo la confirmación verificada del gateway la olvida. Una
        //    reconciliación concedida aquí podría cerrar un turno cuyo
        //    terminal legítimo el consumidor todavía está a punto de
        //    escribir (y el terminal ajeno ganaría por `terminalConflict`).
        if !guard.unconfirmed.is_empty() {
            return Err(ReconciliationError::terminal_write_pending(
                "quedan escrituras terminales de turnos persistidos sin confirmar",
            ));
        }

        // 5) Inferencia terminada reciente: cierre legítimo cuya escritura
        //    terminal el backend no puede confirmar. Límite conservador:
        //    esperar a que la ventana expire.
        if !guard.finished.is_empty() {
            return Err(ReconciliationError::terminal_write_pending(
                "quedan peticiones terminadas sin confirmar en la ventana",
            ));
        }

        // 6) Estado global claro: se concede en esta misma sección crítica
        //    (no hay hueco entre comprobar y reservar).
        let ticket = guard.next_reservation;
        guard.next_reservation += 1;
        guard.reconciliation = Some(ticket);
        Ok(ReconciliationReservation {
            manager: Arc::clone(self),
            ticket,
        })
    }
}

#[cfg(test)]
mod tests;
