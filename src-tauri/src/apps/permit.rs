//! La mesa de permisos (T9, fase 2c): cada llamada a una aplicación espera aquí a que el
//! usuario conteste. No caduca, y «Detener» la corta.
//!
//! La respuesta vuelve con el número de esa llamada y solo vale para ella: ni para la
//! siguiente, ni dos veces.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Deserialize;

use crate::storage::Place;

/// Cada cuánto se mira si se ha detenido la respuesta.
const LOOK: Duration = Duration::from_millis(150);

/// Lo que contesta el usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reply {
    Once,
    /// En esta conversación, o en este proyecto si es de ejecutar, no hace falta volver a
    /// preguntarlo.
    Conversation,
    No,
}

/// De qué es el permiso, y dónde vale si lo da para siempre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Subject {
    pub place: Place,
    /// Con qué clase se apunta: la de una herramienta de una aplicación o la de ejecutar.
    pub kind: &'static str,
    /// `aplicación/herramienta`, o lo que se puede hacer.
    pub tool: String,
    /// Lo que el usuario miró de ella. Si cambia, hay que volver a preguntar.
    pub fingerprint: String,
}

struct Waiting {
    subject: Subject,
    /// Se le ha ofrecido «En esta conversación».
    can_last: bool,
    answer: Sender<Reply>,
}

#[derive(Default)]
pub(crate) struct Desk {
    waiting: Mutex<HashMap<String, Waiting>>,
    next: AtomicU64,
}

/// Una llamada que espera. Al soltarla, ya no se puede contestar.
pub(crate) struct Ticket {
    pub id: String,
    answer: Receiver<Reply>,
    desk: Arc<Desk>,
}

impl Desk {
    fn locked(&self) -> MutexGuard<'_, HashMap<String, Waiting>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn ask(self: &Arc<Self>, subject: Subject, can_last: bool) -> Ticket {
        let id = format!("llamada-{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let (answer, heard) = channel();
        self.locked().insert(
            id.clone(),
            Waiting {
                subject,
                can_last,
                answer,
            },
        );
        Ticket {
            id,
            answer: heard,
            desk: Arc::clone(self),
        }
    }

    /// El usuario contesta. Devuelve de qué era, para apuntarlo si vale para toda la
    /// conversación; `None` si ya no esperaba nadie.
    pub(crate) fn answer(&self, id: &str, reply: Reply) -> Option<Subject> {
        let waiting = self.locked().remove(id)?;
        // Si no se le ofreció, no puede venir de su botón: vale una vez.
        let reply = match reply {
            Reply::Conversation if !waiting.can_last => Reply::Once,
            reply => reply,
        };
        waiting.answer.send(reply).ok()?;
        Some(waiting.subject)
    }

    /// Lo que se apunta si contesta que sí para toda la conversación. Antes de
    /// contestar: si no se puede guardar, que lo sepa.
    pub(crate) fn lasting(&self, id: &str) -> Option<Subject> {
        let waiting = self.locked();
        let one = waiting.get(id).filter(|one| one.can_last)?;
        Some(one.subject.clone())
    }
}

impl Ticket {
    /// Espera lo que haga falta. `None` = se ha detenido la respuesta.
    pub(crate) fn wait(self, cancel: &AtomicBool) -> Option<Reply> {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            match self.answer.recv_timeout(LOOK) {
                Ok(reply) => return Some(reply),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.desk.locked().remove(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn subject(tool: &str) -> Subject {
        Subject {
            place: Place::Conversation("c".to_string()),
            kind: "appTool",
            tool: tool.to_string(),
            fingerprint: "1".to_string(),
        }
    }

    const NEVER: AtomicBool = AtomicBool::new(false);

    #[test]
    fn cada_respuesta_vale_para_su_llamada_y_una_vez() {
        let desk = Arc::new(Desk::default());
        let one = desk.ask(subject("a/uno"), true);
        let other = desk.ask(subject("a/dos"), true);
        assert_ne!(one.id, other.id);
        let id = one.id.clone();
        assert_eq!(desk.answer(&id, Reply::Once), Some(subject("a/uno")));
        assert_eq!(desk.answer(&id, Reply::Once), None, "ya se contestó");
        assert_eq!(desk.answer("llamada-99", Reply::Once), None);
        assert_eq!(one.wait(&NEVER), Some(Reply::Once));
        // La otra sigue esperando.
        assert_eq!(
            desk.answer(&other.id.clone(), Reply::No),
            Some(subject("a/dos"))
        );
        assert_eq!(other.wait(&NEVER), Some(Reply::No));
    }

    #[test]
    fn lo_que_no_se_ofrece_no_se_puede_conceder() {
        let desk = Arc::new(Desk::default());
        let ticket = desk.ask(subject("a/uno"), false);
        assert_eq!(desk.lasting(&ticket.id), None);
        desk.answer(&ticket.id.clone(), Reply::Conversation)
            .unwrap();
        assert_eq!(ticket.wait(&NEVER), Some(Reply::Once));
        let ticket = desk.ask(subject("a/uno"), true);
        assert_eq!(desk.lasting(&ticket.id), Some(subject("a/uno")));
        desk.answer(&ticket.id.clone(), Reply::Conversation)
            .unwrap();
        assert_eq!(ticket.wait(&NEVER), Some(Reply::Conversation));
    }

    #[test]
    fn detener_corta_la_espera_y_despues_no_se_puede_contestar() {
        let desk = Arc::new(Desk::default());
        let ticket = desk.ask(subject("a/uno"), true);
        let id = ticket.id.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            stop.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        assert_eq!(ticket.wait(&cancel), None);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(desk.answer(&id, Reply::Once), None);
    }
}
