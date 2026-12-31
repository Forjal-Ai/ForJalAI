//! Capa de persistencia local de conversaciones (Fase 2.1E.3B.6.1).
//!
//! Almacén SQLite gestionado desde Rust, **independiente del motor de
//! inferencia, del supervisor de procesos y del proveedor de modelos**: este
//! módulo no importa nada de [`super::engines`] ni de [`super::processes`].
//! Sus tipos de dominio ([`types`]) espejan campo a campo los contratos que
//! el frontend ya maneja (`TurnPhase`, `usage`, `timings`, errores
//! `{code, message}`, `reasoningContent` separado), de modo que la capa IPC
//! futura (2.1E.3B.6.2) podrá mapearlos sin acoplar dominios.
//!
//! Garantías del módulo (verdocs/ARCHITECTURE.md decisión 36):
//! - Esquema versionado con `PRAGMA user_version`; una base con versión
//!   futura desconocida **se rechaza sin tocarla**.
//! - Integridad referencial activa en cada conexión
//!   (`PRAGMA foreign_keys = ON`), mensajes con `ON DELETE CASCADE` y orden
//!   de mensajes por `seq` asignada por el propio store bajo transacción.
//! - Todas las consultas parametrizadas; jamás se ejecuta SQL procedente
//!   del usuario.
//! - Un turno ya terminal no puede sobrescribirse con otro estado terminal
//!   distinto ([`StorageError::TerminalConflict`]); la reescritura del mismo
//!   estado terminal es idempotente.
//! - Límites explícitos de tamaño por registro: el exceso se declara
//!   ([`StorageError::TooLarge`]), nunca se trunca en silencio.
//! - **Exclusividad real entre procesos** (2.1E.3B.6.4-D, módulo `lock`): se
//!   toma un bloqueo exclusivo del sistema operativo sobre
//!   `<base>.lock` **antes** de abrir la base, se mantiene mientras viva y se
//!   libera al cerrarse la conexión; el sistema lo libera también si el
//!   proceso dueño muere. Otra instancia queda rechazada con
//!   [`StorageError::Occupied`] sin haber tocado el archivo. Sin exclusividad
//!   garantizada la base no se abre ([`StorageError::LockProtectionUnavailable`]).
//! - El almacenamiento es **local y no cifrado**: no protege el archivo
//!   frente a cualquiera que pueda leer el perfil de usuario.
//!
//! - **Ramas** (T8, fase 1c): cada mensaje dice a cuál sigue y la conversación,
//!   qué rama se ve. Leer una conversación devuelve solo esa rama; las demás
//!   versiones de una pregunta siguen guardadas.
//! - **Copia antes de cambiar el esquema** (módulo `upgrade`): si no se puede
//!   guardar, la base no se toca.
//!
//! Ubicación del archivo: la fija el backend en `lib.rs` sobre el app-data
//! de Tauri (`<app-data>/conversations.sqlite3`). Las pruebas usan bases
//! temporales aisladas. Nunca dentro del repositorio ni del directorio de
//! instalación.

mod attachments;
mod changes;
pub mod guarded;
pub mod ipc;
mod lock;
mod projects;
pub mod schema;
pub mod store;
mod summaries;
mod switches;
pub mod types;
mod upgrade;

pub use attachments::{AttachmentKind, MAX_ATTACHMENTS, StoredAttachment};
pub use ipc::{DB_FILE_NAME, StorageState};
pub use schema::CURRENT_SCHEMA_VERSION;
pub use store::ConversationStore;
pub use summaries::StoredSummary;
pub use switches::{Place, Switch};
pub use types::{
    ChangeState, ConversationRecord, ConversationSummary, ConversationWithMessages, Follows,
    MAX_CONTENT_CHARS, MessageFinish, MessageProgress, MessageRecord, MessageRole, MessageStatus,
    NewConversation, NewMessage, ProjectKind, ProjectRecord, StorageError, StoredChange,
    StoredError, StoredStep, StoredTimings, StoredUsage,
};

// Superficie de conveniencia consumida por las pruebas del módulo (`tests.rs`
// e `ipc_tests.rs` importan por `super::*`). No hay consumidores de
// producción para estos límites: los aplica el store internamente.
#[cfg(test)]
pub use types::{
    MAX_ASSISTANT_PROGRESS_CHARS, MAX_ERROR_MESSAGE_CHARS, MAX_ID_CHARS, MAX_INSTRUCTIONS_CHARS,
    MAX_MESSAGES_PER_CONVERSATION, MAX_MODEL_ID_CHARS, MAX_TITLE_CHARS,
};

#[cfg(test)]
mod guarded_tests;
#[cfg(test)]
mod ipc_tests;
#[cfg(test)]
mod tests;
// Auxiliar de las pruebas de exclusividad: solo tiene sentido donde existe
// `LockFileEx` (y solo se lanza a sí mismo, nunca a otro proceso).
// `pub(crate)`: su supervisor (`Auxiliar`) lo reutilizan las pruebas de
// procesos de OTROS módulos (T0.I5: `experimental::xproc`), con su propio
// test auxiliar.
#[cfg(all(test, windows))]
pub(crate) mod lock_xproc;
