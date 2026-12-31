//! Puente IPC del almacenamiento de conversaciones (Fase 2.1E.3B.6.2).
//!
//! Expone el almacén SQLite de [`super::store`] al frontend mediante comandos
//! Tauri, sin que el webview conozca rutas, SQL ni el formato interno.
//! Decisiones del contrato (docs/ARCHITECTURE.md decisión 37):
//!
//! - **Ubicación fija**: el archivo vive en el app-data de Tauri
//!   (`<app-data>/conversations.sqlite3`), decidido por el backend en
//!   `lib.rs`. El frontend jamás aporta rutas ni nombres de archivo.
//! - **Instancia única**: una sola [`StorageState`] en el estado gestionado
//!   de Tauri, compartida como `Arc` (el store interno ya serializa el
//!   acceso con su `Mutex`).
//! - **Fallo declarado, nunca fatal**: si abrir la base falla (archivo
//!   corrupto, esquema futuro, bloqueo), la aplicación arranca igual y
//!   [`StorageState::status`] lo declara con el código estable del dominio.
//!   Un fallo de almacenamiento **no** es un fallo del motor: no toca el
//!   supervisor ni la inferencia. Corrupto o futuro = archivo intacto.
//! - **Sin bloqueo del hilo UI**: toda operación de SQLite se ejecuta en el
//!   thread pool de bloqueo de Tauri (`tauri::async_runtime::spawn_blocking`);
//!   solo [`storage_status`] es síncrono porque no lee la base.
//! - **Errores `{code, message}`**: los códigos estables los aporta
//!   [`StorageError::code`]; el mensaje es legible y jamás contiene rutas
//!   del sistema ni contenido de conversaciones.
//! - **El frontend no inventa orden ni métricas**: el `seq` lo asigna el
//!   store; los timestamps los aporta el frontend (el store no tiene reloj,
//!   decisión 36) y `createdAtMs`/`updatedAtMs` se validan como enteros.
//!
//! Tabla de comandos (todos devuelven `Result<_, StorageCommandError>`):
//! - `storage_status` → [`StorageStatusDto`]: disponibilidad sin tocar el disco.
//! - `storage_conversations_list` → lista de resúmenes (orden del store).
//! - `storage_conversation_get` → conversación + mensajes en orden `seq`, o `null`.
//! - `storage_conversation_create` → registro creado (no idempotente).
//! - `storage_conversation_rename` → `true` si cambió, `false` si no existe.
//! - `storage_conversation_delete` → `true` si había algo que borrar.
//! - `storage_message_append` → mensaje con el `seq` asignado.
//! - `storage_message_progress` → mensaje tras el progreso parcial.
//! - `storage_message_finish` → mensaje tras el cierre terminal.
//!
//! Limitación conocida (se documenta, no se disimula): persistir un turno
//! completo son varias llamadas IPC (`append` → `progress`* → `finish`) y no
//! forman una transacción única. Cada llamada es atómica dentro del store;
//! una caída a mitad deja el turno en el estado que alcanzó (p. ej.
//! `streaming`), recuperable en 2.1E.3B.6.4 (recuperación de turnos
//! interrumpidos).
//!
//! **T0.I3.3-B (separación de compilaciones)**: con la feature
//! `experimental-ipc` activa, estos comandos NO se registran en el
//! `invoke_handler` (solo lo hacen los `experimental_*`); Tauri rechaza su
//! invocación con «Command … not found» desde cualquier ventana —en
//! particular, la base real de producción no es alcanzable desde la ventana
//! experimental—. El cuerpo sigue compilado (las pruebas de este módulo y los
//! DTOs que consume la ruta experimental) y
//! `#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]` declara la
//! exclusión deliberada del registro sin tocar la compilación normal.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use super::CURRENT_SCHEMA_VERSION;
use super::ConversationRecord;
use super::ConversationStore;
use super::ConversationSummary;
use super::ConversationWithMessages;
use super::Follows;
use super::MessageFinish;
use super::MessageProgress;
use super::MessageRecord;
use super::MessageRole;
use super::MessageStatus;
use super::NewConversation;
use super::NewMessage;
use super::Place;
use super::ProjectRecord;
use super::StorageError;
use super::StoredAttachment;
use super::StoredChange;
use super::StoredError;
use super::StoredStep;
use super::StoredSummary;
use super::StoredTimings;
use super::StoredUsage;
use super::Switch;

/// Nombre del archivo de conversaciones dentro del app-data de Tauri. Lo fija
/// el backend; el frontend no participa.
pub const DB_FILE_NAME: &str = "conversations.sqlite3";

/// Error devuelto por los comandos IPC del almacenamiento con un `code`
/// estable para el frontend (misma forma que `ChatIpcError`, decisión 35).
/// `Serialize` para que Tauri lo convierta en `InvokeError` conservando el
/// código.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCommandError {
    /// Código estable en camelCase (p. ej. `conversationNotFound`).
    pub code: String,
    /// Mensaje legible en español, sin rutas ni contenido.
    pub message: String,
}

impl StorageCommandError {
    /// Error fijo para fallos de la infraestructura de tareas (la tarea de
    /// bloqueo se perdió: el runtime de Tauri la abortó o pánico interno).
    /// Se trata como indisponibilidad reintentable, igual que un bloqueo de
    /// base agotado: ningún dato se perdió.
    fn task_unavailable() -> Self {
        Self {
            code: "storageUnavailable".to_string(),
            message: concat!(
                "El almacenamiento de conversaciones no pudo procesar la peticion ahora mismo \
                 (la tarea interna se perdio). Puedes reintentar; ningun dato anterior se perdio."
            )
            .to_string(),
        }
    }
}

impl From<StorageError> for StorageCommandError {
    fn from(err: StorageError) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

/// Estado del almacenamiento para la UI: disponibilidad sin tocar el disco.
/// Nunca un fallo de apertura es un fallo de la aplicación: la UI muestra el
/// código y decide (mismo patrón que los estados del supervisor).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStatusDto {
    /// `true` si la base está abierta y operativa.
    pub available: bool,
    /// Versión de esquema servida por esta aplicación (`Some` solo si está
    /// disponible; `None` = la base no se pudo leer, no «versión cero»).
    pub schema_version: Option<i64>,
    /// Fallo de apertura declarado (corrupto, esquema futuro, no accesible).
    pub error: Option<StorageCommandError>,
}

// ---------------------------------------------------------------------------
// DTO de entrada (camelCase). El frontend aporta solo datos; la conversión al
// tipo de dominio es un espejo campo a campo. La validación de límites, ids,
// roles y transiciones la hace el store (no se duplica aquí).
// ---------------------------------------------------------------------------

/// Entrada de `storage_conversation_create`. Los timestamps los aporta el
/// frontend (el store no tiene reloj, decisión 36).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewConversationInputDto {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl NewConversationInputDto {
    fn to_domain(self) -> NewConversation {
        NewConversation {
            id: self.id,
            title: self.title,
            system_prompt: self.system_prompt,
            profile_id: self.profile_id,
            model_id: self.model_id,
            created_at_ms: self.created_at_ms,
            updated_at_ms: self.updated_at_ms,
        }
    }
}

/// Detrás de qué mensaje va uno nuevo (T8, fase 1c); `null` = de ninguno: es
/// otra versión de la primera pregunta.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowsDto {
    pub after: Option<String>,
}

/// Entrada de `storage_message_append`. `seq` no existe aquí: lo asigna el
/// store bajo transacción.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewMessageInputDto {
    pub id: String,
    pub role: MessageRole,
    pub content: String,
    #[serde(default)]
    pub reasoning_content: Option<String>,
    #[serde(default)]
    pub status: Option<MessageStatus>,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    pub created_at_ms: i64,
    /// Ausente: detrás del último que se ve.
    #[serde(default)]
    pub follows: Option<FollowsDto>,
    /// Estos dos los pone Rust, que es quien sabe lo que ha enviado: de la
    /// interfaz no se aceptan.
    #[serde(skip)]
    pub unread_messages: Option<i64>,
    #[serde(skip)]
    pub thinking: Option<String>,
    /// La interfaz nombra los archivos; lo que son lo pone Rust (T13).
    #[serde(skip)]
    pub attachments: Vec<super::StoredAttachment>,
}

impl NewMessageInputDto {
    fn to_domain(self) -> NewMessage {
        NewMessage {
            id: self.id,
            role: self.role,
            content: self.content,
            reasoning_content: self.reasoning_content,
            status: self.status,
            request_id: self.request_id,
            profile_id: self.profile_id,
            model_id: self.model_id,
            created_at_ms: self.created_at_ms,
            follows: match self.follows {
                None => Follows::Visible,
                Some(FollowsDto { after: None }) => Follows::Nothing,
                Some(FollowsDto { after: Some(id) }) => Follows::Message(id),
            },
            unread_messages: self.unread_messages,
            thinking: self.thinking,
            attachments: self.attachments,
        }
    }
}

/// Entrada de `storage_message_progress`: progreso parcial de un turno en
/// curso. `None` conserva el valor almacenado (contracto del store).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageProgressInputDto {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub reasoning_content: Option<String>,
    #[serde(default)]
    pub status: Option<MessageStatus>,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub usage: Option<StoredUsage>,
    #[serde(default)]
    pub timings: Option<StoredTimings>,
}

impl MessageProgressInputDto {
    fn to_domain(self) -> MessageProgress {
        MessageProgress {
            content: self.content,
            reasoning_content: self.reasoning_content,
            status: self.status,
            request_id: self.request_id,
            profile_id: self.profile_id,
            model_id: self.model_id,
            usage: self.usage,
            timings: self.timings,
        }
    }
}

/// Entrada de `storage_message_finish`: cierre terminal del turno con las
/// métricas reales del motor (o `None` si no las informó, decisión 36).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageFinishInputDto {
    pub status: MessageStatus,
    pub content: String,
    #[serde(default)]
    pub reasoning_content: Option<String>,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub error: Option<StoredError>,
    #[serde(default)]
    pub usage: Option<StoredUsage>,
    #[serde(default)]
    pub timings: Option<StoredTimings>,
}

impl MessageFinishInputDto {
    fn to_domain(self) -> MessageFinish {
        MessageFinish {
            status: self.status,
            content: self.content,
            reasoning_content: self.reasoning_content,
            request_id: self.request_id,
            profile_id: self.profile_id,
            model_id: self.model_id,
            finish_reason: self.finish_reason,
            error: self.error,
            usage: self.usage,
            timings: self.timings,
        }
    }
}

// ---------------------------------------------------------------------------
// Estado gestionado
// ---------------------------------------------------------------------------

/// Filas de [`StorageState::performance_rows`].
#[derive(Debug, Clone, Default)]
pub struct PerformanceRows {
    pub answers: Vec<super::store::AnswerMetricsRow>,
    pub conversations: Vec<super::store::ConversationHeaderRow>,
    pub speeds: Vec<super::store::SpeedSampleRow>,
}

/// Estado del almacenamiento en Tauri: o el store abierto, o el fallo de
/// apertura declarado de forma permanente hasta la próxima apertura (nunca
/// se reintenta a escondidas: el usuario decide). Los métodos son puros (sin
/// tipos de Tauri) para poder probarse con bases temporales sin app real.
pub struct StorageState {
    opened: Result<ConversationStore, StorageCommandError>,
}

impl StorageState {
    /// Abre (o crea) la base en la ruta indicada (el llamador de producción
    /// pasa `<app-data>/conversations.sqlite3`; las pruebas, temporales).
    /// Un fallo de apertura NO se propaga: queda declarado en el estado.
    pub fn open(path: &Path) -> Self {
        let opened = ConversationStore::open(path).map_err(StorageCommandError::from);
        Self { opened }
    }

    /// T2 — Velocidades guardadas por respuesta (solo lectura; ver
    /// [`ConversationStore::list_speed_samples`]). Base no disponible =
    /// lista vacía (el recomendador sigue con la regla relativa).
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    pub fn speed_samples(&self, limit: u32) -> Vec<super::store::SpeedSampleRow> {
        self.store()
            .ok()
            .and_then(|store| store.list_speed_samples(limit).ok())
            .unwrap_or_default()
    }

    /// T2 — Respuestas completas por `(perfil, modelo)` (solo lectura).
    /// Base no disponible = lista vacía.
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    pub fn answer_counts(&self) -> Vec<(Option<String>, Option<String>, i64)> {
        self.store()
            .ok()
            .and_then(|store| store.list_answer_counts().ok())
            .unwrap_or_default()
    }

    /// T6 — Lo que lee Rendimiento (solo lectura, solo cifras y títulos). Las
    /// velocidades son las MISMAS que lee el recomendador
    /// ([`Self::speed_samples`]), pero aquí un fallo se declara: una lista
    /// vacía se confundiría con «no hay respuestas».
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    pub fn performance_rows(
        &self,
        speed_limit: u32,
    ) -> Result<PerformanceRows, StorageCommandError> {
        let store = self.store()?;
        Ok(PerformanceRows {
            answers: store.list_answer_metrics()?,
            conversations: store.list_conversation_headers()?,
            speeds: store.list_speed_samples(speed_limit)?,
        })
    }

    /// Referencia al store, o el fallo de apertura declarado.
    fn store(&self) -> Result<&ConversationStore, StorageCommandError> {
        self.opened.as_ref().map_err(Clone::clone)
    }

    /// Disponibilidad sin tocar el disco: `available` refleja la apertura
    /// inicial; `schemaVersion` es la que esta aplicación sirve cuando la
    /// base está operativa.
    pub fn status(&self) -> StorageStatusDto {
        match &self.opened {
            Ok(_) => StorageStatusDto {
                available: true,
                schema_version: Some(CURRENT_SCHEMA_VERSION),
                error: None,
            },
            Err(error) => StorageStatusDto {
                available: false,
                schema_version: None,
                error: Some(error.clone()),
            },
        }
    }

    pub fn conversations_list(&self) -> Result<Vec<ConversationSummary>, StorageCommandError> {
        self.store()?
            .list_conversations()
            .map_err(StorageCommandError::from)
    }

    pub fn conversation_get(
        &self,
        conversation_id: &str,
    ) -> Result<Option<ConversationWithMessages>, StorageCommandError> {
        self.store()?
            .get_conversation_with_messages(conversation_id)
            .map_err(StorageCommandError::from)
    }

    pub fn conversation_create(
        &self,
        input: NewConversationInputDto,
    ) -> Result<ConversationRecord, StorageCommandError> {
        self.store()?
            .create_conversation(input.to_domain())
            .map_err(StorageCommandError::from)
    }

    /// Los proyectos de Programar, el último abierto primero (T8, fase 2c).
    pub fn projects_list(&self) -> Result<Vec<ProjectRecord>, StorageCommandError> {
        Ok(self.store()?.projects()?)
    }

    /// Apunta que se ha abierto ese sitio: el mismo proyecto si ya se conocía.
    pub fn project_opened(&self, new: ProjectRecord) -> Result<ProjectRecord, StorageCommandError> {
        Ok(self.store()?.project_opened(new)?)
    }

    /// El proyecto que hay en una ruta, aunque se haya quitado de la lista.
    pub fn project_at(&self, path: &str) -> Result<Option<ProjectRecord>, StorageCommandError> {
        Ok(self.store()?.project_at(path)?)
    }

    /// El mismo proyecto, en otro sitio.
    pub fn project_moved(&self, project: &ProjectRecord) -> Result<(), StorageCommandError> {
        Ok(self.store()?.project_moved(project)?)
    }

    pub fn project_conversations(
        &self,
        project_id: &str,
    ) -> Result<Vec<ConversationSummary>, StorageCommandError> {
        Ok(self.store()?.list_conversations_of(Some(project_id))?)
    }

    pub fn conversation_exists(&self, conversation_id: &str) -> Result<bool, StorageCommandError> {
        Ok(self.store()?.has_conversation(conversation_id)?)
    }

    /// De qué proyecto es una conversación; `None` = del Chat, o no existe.
    pub fn conversation_project(
        &self,
        conversation_id: &str,
    ) -> Result<Option<String>, StorageCommandError> {
        Ok(self.store()?.project_of(conversation_id)?)
    }

    pub fn conversation_create_in(
        &self,
        project_id: &str,
        input: NewConversationInputDto,
    ) -> Result<ConversationRecord, StorageCommandError> {
        Ok(self
            .store()?
            .create_conversation_in(Some(project_id), input.to_domain())?)
    }

    pub fn step_save(
        &self,
        message_id: &str,
        step: &StoredStep,
    ) -> Result<(), StorageCommandError> {
        Ok(self.store()?.save_step(message_id, step)?)
    }

    /// Los archivos adjuntos de una conversación, por la pregunta a la que van (T13).
    pub fn attachments(
        &self,
        conversation_id: &str,
    ) -> Result<BTreeMap<String, Vec<StoredAttachment>>, StorageCommandError> {
        Ok(self.store()?.attachments_of(conversation_id)?)
    }

    /// Todos los adjuntos, con la conversación de cada uno (T13).
    pub fn attachment_ids(&self) -> Result<Vec<(String, String)>, StorageCommandError> {
        Ok(self.store()?.attachment_ids()?)
    }

    /// Los resúmenes de una conversación, también los de otras versiones (T10, fase 2).
    pub fn summaries(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<StoredSummary>, StorageCommandError> {
        Ok(self.store()?.summaries_of(conversation_id)?)
    }

    /// El resumen de una conversación hasta un mensaje (T10, fase 2).
    pub fn summary_save(&self, summary: &StoredSummary) -> Result<(), StorageCommandError> {
        Ok(self.store()?.save_summary(summary)?)
    }

    pub fn summary_delete(&self, message_id: &str) -> Result<(), StorageCommandError> {
        Ok(self.store()?.delete_summary(message_id)?)
    }

    /// Quita un proyecto de la lista; devuelve cuántas conversaciones guarda.
    pub fn project_unlist(&self, id: &str) -> Result<i64, StorageCommandError> {
        Ok(self.store()?.project_unlist(id)?)
    }

    /// Lo que hay encendido en una conversación o en un proyecto (T9, fase 1c).
    pub fn switches(&self, place: &Place) -> Result<Vec<Switch>, StorageCommandError> {
        Ok(self.store()?.switches(place)?)
    }

    pub fn switch_on(&self, place: &Place, switch: &Switch) -> Result<(), StorageCommandError> {
        Ok(self.store()?.switch_on(place, switch)?)
    }

    pub fn switch_off(
        &self,
        place: &Place,
        kind: &str,
        name: &str,
    ) -> Result<(), StorageCommandError> {
        Ok(self.store()?.switch_off(place, kind, name)?)
    }

    /// Se ha quitado una aplicación: fuera lo encendido y lo permitido.
    pub fn app_forget(&self, app: &str) -> Result<(), StorageCommandError> {
        Ok(self.store()?.app_forget(app)?)
    }

    /// En cuántas conversaciones y proyectos está encendida.
    pub fn switched_places(
        &self,
        kind: &str,
        name: &str,
    ) -> Result<(i64, i64), StorageCommandError> {
        Ok(self.store()?.switched_places(kind, name)?)
    }

    pub fn switches_follow(
        &self,
        kind: &str,
        name: &str,
        fingerprint: Option<&str>,
    ) -> Result<(), StorageCommandError> {
        Ok(self.store()?.switches_follow(kind, name, fingerprint)?)
    }

    pub fn change_save(
        &self,
        message_id: &str,
        change: &StoredChange,
    ) -> Result<(), StorageCommandError> {
        Ok(self.store()?.save_change(message_id, change)?)
    }

    /// Un cambio propuesto y de qué proyecto es.
    pub fn change_get(
        &self,
        message_id: &str,
        position: i64,
    ) -> Result<Option<(String, StoredChange)>, StorageCommandError> {
        Ok(self.store()?.change(message_id, position)?)
    }

    pub fn conversation_rename(
        &self,
        conversation_id: &str,
        new_title: &str,
    ) -> Result<bool, StorageCommandError> {
        // El store responde NotFound si la conversación no existe; `true`
        // siempre aquí es "hubo cambio". La capa de negocio (2.1E.3B.6.3)
        // decide el mensaje de UI; no se aplana el NotFound a `false`.
        self.store()?
            .rename_conversation(conversation_id, new_title)
            .map(|()| true)
            .map_err(StorageCommandError::from)
    }

    /// Instrucciones de la conversación (T8, fase 1b); `None` o vacías = las
    /// quita. Mismas reglas que [`Self::conversation_rename`].
    pub fn conversation_set_instructions(
        &self,
        conversation_id: &str,
        instructions: Option<&str>,
    ) -> Result<bool, StorageCommandError> {
        self.store()?
            .set_instructions(conversation_id, instructions)
            .map(|()| true)
            .map_err(StorageCommandError::from)
    }

    /// Pone a la vista la rama que pasa por un mensaje y devuelve lo que se ve
    /// (T8, fase 1c; ver [`ConversationStore::show_version`]).
    pub fn conversation_show_version(
        &self,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<Option<ConversationWithMessages>, StorageCommandError> {
        self.store()?.show_version(conversation_id, message_id)?;
        self.conversation_get(conversation_id)
    }

    /// Un mensaje, esté o no en la rama que se ve.
    pub fn message_get(&self, id: &str) -> Result<Option<MessageRecord>, StorageCommandError> {
        self.store()?
            .get_message(id)
            .map_err(StorageCommandError::from)
    }

    /// Cuántos mensajes hay antes de ese en su rama.
    pub fn messages_before(&self, id: &str) -> Result<Option<i64>, StorageCommandError> {
        self.store()?
            .messages_before(id)
            .map_err(StorageCommandError::from)
    }

    /// Hora de este equipo (ver [`ConversationStore::local_time`]).
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    pub fn local_time(&self, ms: i64) -> Result<String, StorageCommandError> {
        self.store()?
            .local_time(ms)
            .map_err(StorageCommandError::from)
    }

    pub fn conversation_delete(&self, conversation_id: &str) -> Result<bool, StorageCommandError> {
        self.store()?
            .delete_conversation(conversation_id)
            .map_err(StorageCommandError::from)
    }

    pub fn message_append(
        &self,
        conversation_id: &str,
        input: NewMessageInputDto,
    ) -> Result<MessageRecord, StorageCommandError> {
        self.store()?
            .append_message(conversation_id, input.to_domain())
            .map_err(StorageCommandError::from)
    }

    pub fn message_progress(
        &self,
        message_id: &str,
        input: MessageProgressInputDto,
    ) -> Result<MessageRecord, StorageCommandError> {
        self.store()?
            .save_message_progress(message_id, input.to_domain())
            .map_err(StorageCommandError::from)
    }

    pub fn message_finish(
        &self,
        message_id: &str,
        input: MessageFinishInputDto,
    ) -> Result<MessageRecord, StorageCommandError> {
        self.store()?
            .finish_message(message_id, input.to_domain())
            .map_err(StorageCommandError::from)
    }

    /// Mensajes asistente NO terminales de toda la base (T0.I5): solo lectura,
    /// sin guardia (las lecturas no mutan). Lo consume la recuperación de
    /// arranque de la ruta experimental: bajo el bloqueo exclusivo del
    /// sistema operativo, un registro no terminal al abrir la base pertenece
    /// de forma demostrable a una ejecución anterior. Ningún comando de
    /// producción lo expone (la recuperación es de la ruta experimental).
    pub fn non_terminal_assistant_messages(
        &self,
    ) -> Result<Vec<MessageRecord>, StorageCommandError> {
        self.store()?
            .list_non_terminal_assistant_messages()
            .map_err(StorageCommandError::from)
    }
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

// T0.I6 — Guardia del modo protegido: con la ruta protegida activa, TODA la
// superficie `storage_*` queda retirada (rechazo declarado
// `protectedModeActive`): las mutaciones sin autoridad, el progreso sin
// linearización y las lecturas sin linealización con la recuperación
// eludirían las garantías de la ruta protegida, y la persistencia pasa
// exclusivamente por sus comandos `protected_*`. Con la ruta inactiva
// (predeterminado) cada comando conserva su comportamiento íntegro. El
// guardia solo compila en la compilación normal (en la experimental estos
// comandos ni siquiera se registran).

/// Ejecuta `f` en el pool de bloqueo de Tauri y traduce la pérdida de la
/// tarea a indisponibilidad reintentable. El cierre de `f` se mueve al pool:
/// SQLite jamás corre en el hilo del runtime (y menos en el UI).
async fn blocking<T: Send + 'static>(
    state: Arc<StorageState>,
    f: impl (FnOnce(&StorageState) -> Result<T, StorageCommandError>) + Send + 'static,
) -> Result<T, StorageCommandError> {
    tauri::async_runtime::spawn_blocking(move || f(state.as_ref()))
        .await
        .map_err(|_| StorageCommandError::task_unavailable())?
}

/// Estado del almacenamiento: siempre responde, nunca falla (fuera del modo
/// protegido, que lo retira con rechazo declarado). La UI consulta esto para
/// declarar la disponibilidad antes de ofrecer el historial.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn storage_status(
    state: State<'_, Arc<StorageState>>,
) -> Result<StorageStatusDto, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_status")?;
    Ok(state.inner().status())
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn storage_conversations_list(
    state: State<'_, Arc<StorageState>>,
) -> Result<Vec<ConversationSummary>, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_conversations_list")?;
    let state = state.inner().clone();
    blocking(state, |state| state.conversations_list()).await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn storage_conversation_get(
    state: State<'_, Arc<StorageState>>,
    conversation_id: String,
) -> Result<Option<ConversationWithMessages>, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_conversation_get")?;
    let state = state.inner().clone();
    blocking(state, move |state| state.conversation_get(&conversation_id)).await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn storage_conversation_create(
    state: State<'_, Arc<StorageState>>,
    input: NewConversationInputDto,
) -> Result<ConversationRecord, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_conversation_create")?;
    let state = state.inner().clone();
    blocking(state, move |state| state.conversation_create(input)).await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn storage_conversation_rename(
    state: State<'_, Arc<StorageState>>,
    conversation_id: String,
    new_title: String,
) -> Result<bool, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_conversation_rename")?;
    let state = state.inner().clone();
    blocking(state, move |state| {
        state.conversation_rename(&conversation_id, &new_title)
    })
    .await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn storage_conversation_delete(
    state: State<'_, Arc<StorageState>>,
    conversation_id: String,
) -> Result<bool, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_conversation_delete")?;
    let state = state.inner().clone();
    blocking(state, move |state| {
        state.conversation_delete(&conversation_id)
    })
    .await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn storage_message_append(
    state: State<'_, Arc<StorageState>>,
    conversation_id: String,
    input: NewMessageInputDto,
) -> Result<MessageRecord, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_message_append")?;
    let state = state.inner().clone();
    blocking(state, move |state| {
        state.message_append(&conversation_id, input)
    })
    .await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn storage_message_progress(
    state: State<'_, Arc<StorageState>>,
    message_id: String,
    input: MessageProgressInputDto,
) -> Result<MessageRecord, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_message_progress")?;
    let state = state.inner().clone();
    blocking(state, move |state| {
        state.message_progress(&message_id, input)
    })
    .await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn storage_message_finish(
    state: State<'_, Arc<StorageState>>,
    message_id: String,
    input: MessageFinishInputDto,
) -> Result<MessageRecord, StorageCommandError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_storage("storage_message_finish")?;
    let state = state.inner().clone();
    blocking(state, move |state| state.message_finish(&message_id, input)).await
}
