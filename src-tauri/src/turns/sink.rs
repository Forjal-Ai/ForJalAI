//! Sink de eventos compartido de las rutas de turnos (T0.I6).
//!
//! # Objeto (ámbito declarado)
//!
//! [`ChannelSink`] es el adaptador de [`ChatEventSink`] sobre el
//! [`Channel`](tauri::ipc::Channel) del consumidor de un turno: cada evento
//! viaja DIRECTO al contexto JS que invocó el comando de admisión del turno
//! (el canal lo crea ese contexto y se lo pasa en la petición). Decisiones
//! verificadas en la pila instalada (tauri 2.12.7 / @tauri-apps/api 2.12.5):
//!
//! - **Sin ampliación de permisos**: la entrega del canal no pasa por el
//!   control ACL (`webview.eval` + callbacks locales del documento; el
//!   comando de fetch de payloads grandes está EXCLUIDO de la comprobación
//!   ACL de forma explícita en tauri). Ninguna capability nueva.
//! - **Vinculación al consumidor**: el canal se resuelve sobre el webview
//!   que invocó el comando; ningún otro contexto recibe estos eventos. Un
//!   canal de una generación JS anterior muere con su documento
//!   (`runCallback` sobre un id inexistente no entrega nada): la entrega es
//!   por petición, no por canal global.
//! - **Orden**: los mensajes se entregan en el orden emitidos (índice
//!   monotónico por canal, lo preserva la clase JS `Channel`).
//! - **Integración con `ChatEventSink`**: un fallo de entrega se traduce a
//!   `SinkClosed`; el emisor de producción lo suprime sin perder la evidencia
//!   del terminal (el ciclo de vida del turno sobrevive a la muerte del
//!   consumidor: la confirmación/abandono/reconciliación siguen siendo
//!   legítimos).
//!
//! Lo usan las DOS rutas (experimental y protegida oficial): el persister de
//! progreso de [`crate::turns::progress`] envuelve este sink, de modo que el
//! consumidor y el persister reciben los mismos eventos en el mismo orden.

use crate::engines::chat_ipc::{ChatEventSink, InferenceEventDto, SinkClosed};

/// Sink de eventos sobre el [`Channel`](tauri::ipc::Channel) del consumidor
/// del turno.
pub(crate) struct ChannelSink {
    pub channel: tauri::ipc::Channel<InferenceEventDto>,
}

impl ChatEventSink for ChannelSink {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        // `InferenceEventDto: Serialize` ⇒ `IpcResponse` (impl blanket de
        // tauri). Un canal cerrado/muerto es `SinkClosed` para el emisor.
        self.channel.send(event.clone()).map_err(|_| SinkClosed)
    }
}
