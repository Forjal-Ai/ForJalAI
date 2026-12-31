//! Capa interna de protección de las mutaciones del almacenamiento
//! (T0.I3.2-A).
//!
//! # Objeto y aislamiento (ámbito declarado)
//!
//! [`GuardedMutations`] envuelve las **ocho mutaciones** que el puente IPC
//! expone sobre [`StorageState`] (`conversation_create`,
//! `conversation_rename`, `conversation_set_instructions`,
//! `conversation_show_version`, `conversation_delete`, `message_append`,
//! `message_progress`, `message_finish`) con la autoridad de sesión
//! ([`SessionAuthority::with_authority`]): la credencial se valida y la
//! mutación se ejecuta **bajo la misma toma de bloqueo**, de modo que no
//! existe ventana entre «comprobar» y «escribir» (sin TOCTOU).
//!
//! - **Capa interna, sin cablear**: no registra comandos IPC, no modifica
//!   [`StorageState`] ni el puente existente, no toca TypeScript, el
//!   esquema SQLite, las capacidades Tauri ni la configuración. La
//!   persistencia sigue desactivada; su consumidor futuro (el cableado IPC)
//!   decidirá cómo se instancia y desde dónde se invoca.
//! - **Sin duplicar lógica de negocio**: cada método delega en el método
//!   homónimo de [`StorageState`]; la validación de límites, ids, roles y
//!   transiciones la hace el store y no se re-implementa aquí.
//! - **Una autoridad compartida**: el guard guarda **una**
//!   [`SessionAuthority`] (`Arc`) para todas sus operaciones; no crea una
//!   autoridad por operación.
//! - Las **lecturas** (`status`, `conversations_list`,
//!   `conversation_get`) no pasan por esta capa: la tarea protege
//!   mutaciones.
//!
//! # Orden de adquisición de bloqueos (obligatorio y único)
//!
//! 1. **Mutex de la autoridad** (`SessionAuthority::inner`), tomado dentro
//!    de [`SessionAuthority::with_authority`] y sostenido durante toda la
//!    clausura.
//! 2. **Mutex interno del store** (`ConversationStore`), tomado dentro de la
//!    clausura (métodos de [`StorageState`] → store).
//!
//! Nunca al revés: esta capa jamás toma el mutex del store antes que el de
//! la autoridad, y la clausura **nunca vuelve a llamar a la autoridad** (el
//! mutex de `std` no es reentrante; una llamada reentrante sería un
//! deadlock). El bloqueo del sistema operativo sobre `<base>.lock` (módulo
//! `lock`) no participa del orden por operación: se toma al abrir el store
//! y se conserva mientras vive.
//!
//! Consecuencia directa: una revocación o invalidación concurrente **no
//! puede intercalarse** en mitad de una escritura en vuelo (espera a que
//! termine); una operación que llegue después de invalidar se rechaza
//! ([`AuthorityError::AuthorityInvalidated`]) sin tocar SQLite.
//!
//! # Reglas de subprocesos (hilos)
//!
//! - Los métodos del guard son **síncronos**: la clausura hace trabajo
//!   SQLite acotado y el mutex de autoridad se sostiene solo durante ese
//!   trabajo. Dentro de esta capa no hay `await` en ningún punto: el
//!   bloqueo jamás se sostiene a través de una suspensión.
//! - El consumidor futuro debe invocar los métodos del guard desde el pool
//!   de bloqueo (`tauri::async_runtime::spawn_blocking`, el mismo patrón
//!   que el helper `blocking` de `super::ipc`): SQLite corre en hilo de
//!   bloqueo, jamás en el hilo UI ni a través de HTTP. Esta capa no lanza
//!   ni gestiona hilos.
//!
//! # Errores distinguibles
//!
//! [`GuardedMutationError`] separa los dos dominios: [`AuthorityError`]
//! (rechazo de credencial o de autoridad: **cero efectos** sobre SQLite) y
//! el **error original del almacenamiento** ([`StorageCommandError`], sin
//! transformar: mismos `code` y `message` que sin la capa de guarda).
//!
//! # Limitaciones declaradas
//!
//! - Una credencial con formato inválido no puede alcanzar esta capa: el
//!   tipo [`SessionId`] solo se construye por conversión estricta
//!   (`std::str::FromStr`, que rechaza toda representación no canónica con
//!   [`AuthorityError::InvalidIdentity`]). La futura capa IPC traduce ese
//!   rechazo **antes** de invocar el guard.
//! - Un pánico dentro de la clausura envenena el mutex de autoridad: las
//!   operaciones posteriores fallan de forma cerrada con
//!   [`AuthorityError::Internal`] (fail-closed, decisión de la autoridad).
//! - La protección cubre mutaciones, no lecturas, y no prueba la legitimidad
//!   del solicitante: mientras la autoridad no esté revocada ni invalidada,
//!   quien posea la credencial vigente puede operar (mismo contrato de
//!   posesión que declara `crate::authority`).

// Aviso acotado a este módulo: la API pública espera a su consumidor IPC
// futuro (cableado de la capa de guarda), igual que el patrón ya usado en
// `crate::authority`. No debe confundirse con código muerto, pero tampoco
// usarse «porque sí».
#![allow(dead_code)]

use std::sync::Arc;

use crate::authority::{AuthorityError, SessionAuthority, SessionId};

use super::StoredSummary;
use super::ipc::{
    MessageFinishInputDto, MessageProgressInputDto, NewConversationInputDto, NewMessageInputDto,
    StorageCommandError,
};
use super::{
    ConversationRecord, ConversationWithMessages, MessageRecord, Place, ProjectRecord,
    StorageState, StoredChange, StoredStep, Switch,
};

/// Error de una mutación protegida: los dos dominios permanecen
/// **distinguidos** (variantes separadas). Los errores del store se
/// propagan intactos (mismo `code` y `message` que sin la capa de guarda);
/// los de autoridad nunca llegan a tocar SQLite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardedMutationError {
    /// Rechazo de la autoridad de sesión: credencial ajena o desconocida
    /// ([`AuthorityError::NotOwner`]), autoridad invalidada, o fallo
    /// interno fail-closed. **Cero efectos** sobre el almacenamiento.
    Authority(AuthorityError),
    /// El error original del almacenamiento, sin transformar.
    Storage(StorageCommandError),
}

impl GuardedMutationError {
    /// Código estable (camelCase) para que la futura capa IPC traduzca el
    /// fallo sin depender del texto: los de autoridad aporta
    /// [`AuthorityError::code`] y los del almacen [`StorageCommandError::code`].
    /// La variante además distingue el dominio del fallo.
    pub fn code(&self) -> String {
        match self {
            Self::Authority(err) => err.code().to_string(),
            Self::Storage(err) => err.code.clone(),
        }
    }
}

impl std::fmt::Display for GuardedMutationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Authority(err) => {
                write!(f, "La autoridad de sesión rechazó la mutación: {err}")
            }
            // El DTO del store no implementa `Display`: su parte legible
            // es `message` (el código estable viaja por `code()`).
            Self::Storage(err) => write!(f, "{}", err.message),
        }
    }
}

impl std::error::Error for GuardedMutationError {}

/// Mutaciones del almacenamiento protegidas por una [`SessionAuthority`]
/// compartida. El orden de bloqueos y las reglas de hilos están declarados
/// en el cabecero del módulo.
pub struct GuardedMutations {
    /// Única autoridad compartida por todas las operaciones del guard.
    authority: Arc<SessionAuthority>,
    /// El mismo estado del almacenamiento que usa el puente IPC (compartido
    /// como `Arc`); las mutaciones se delegan en sus métodos, sin duplicar
    /// lógica.
    state: Arc<StorageState>,
}

impl GuardedMutations {
    /// Construye el guard con la autoridad compartida y el estado del
    /// almacenamiento a proteger. No abre la base ni adquiere autoridad:
    /// ambas decisiones corresponden al llamador (en producción, al
    /// cableado futuro).
    pub fn new(authority: Arc<SessionAuthority>, state: Arc<StorageState>) -> Self {
        Self { authority, state }
    }

    /// Núcleo común de las ocho mutaciones: [`SessionAuthority::with_authority`]
    /// valida la credencial y ejecuta `op` **bajo la misma toma de
    /// bloqueo** (sin TOCTOU). Los errores de autoridad se marcan como
    /// [`GuardedMutationError::Authority`] (cero efectos sobre SQLite) y
    /// los errores del store se propagan **intactos** como
    /// [`GuardedMutationError::Storage`].
    ///
    /// La clausura `op` es síncrona (SQLite en el hilo de bloqueo del
    /// llamador, ver el cabecero) y nunca vuelve a llamar a la autoridad.
    fn guarded<T>(
        &self,
        session: &SessionId,
        op: impl FnOnce() -> Result<T, StorageCommandError>,
    ) -> Result<T, GuardedMutationError> {
        self.authority
            .with_authority(session, op)
            .map_err(GuardedMutationError::Authority)?
            .map_err(GuardedMutationError::Storage)
    }

    /// Creación de conversación protegida: delega en
    /// [`StorageState::conversation_create`].
    pub fn conversation_create(
        &self,
        session: &SessionId,
        input: NewConversationInputDto,
    ) -> Result<ConversationRecord, GuardedMutationError> {
        self.guarded(session, || self.state.conversation_create(input))
    }

    /// Conversación de un proyecto (T8, fase 2c): delega en
    /// [`StorageState::conversation_create_in`].
    pub fn conversation_create_in(
        &self,
        session: &SessionId,
        project_id: &str,
        input: NewConversationInputDto,
    ) -> Result<ConversationRecord, GuardedMutationError> {
        self.guarded(session, || {
            self.state.conversation_create_in(project_id, input)
        })
    }

    /// Proyecto abierto (T8, fase 2c): delega en [`StorageState::project_opened`].
    pub fn project_opened(
        &self,
        session: &SessionId,
        project: ProjectRecord,
    ) -> Result<ProjectRecord, GuardedMutationError> {
        self.guarded(session, || self.state.project_opened(project))
    }

    /// Proyecto que pasa a otro sitio (T8, fase 3b): delega en
    /// [`StorageState::project_moved`].
    pub fn project_moved(
        &self,
        session: &SessionId,
        project: &ProjectRecord,
    ) -> Result<(), GuardedMutationError> {
        self.guarded(session, || self.state.project_moved(project))
    }

    /// Paso de una respuesta (T8, fase 2c): delega en
    /// [`StorageState::step_save`].
    pub fn step_save(
        &self,
        session: &SessionId,
        message_id: &str,
        step: &StoredStep,
    ) -> Result<(), GuardedMutationError> {
        self.guarded(session, || self.state.step_save(message_id, step))
    }

    /// Resumen de lo que ya no cabe (T10, fase 2): delega en
    /// [`StorageState::summary_save`].
    pub fn summary_save(
        &self,
        session: &SessionId,
        summary: &StoredSummary,
    ) -> Result<(), GuardedMutationError> {
        self.guarded(session, || self.state.summary_save(summary))
    }

    /// El modelo vuelve a leer esa parte: delega en [`StorageState::summary_delete`].
    pub fn summary_delete(
        &self,
        session: &SessionId,
        message_id: &str,
    ) -> Result<(), GuardedMutationError> {
        self.guarded(session, || self.state.summary_delete(message_id))
    }

    /// Proyecto quitado de la lista (T9, fase 1c): delega en
    /// [`StorageState::project_unlist`].
    pub fn project_unlist(
        &self,
        session: &SessionId,
        id: &str,
    ) -> Result<i64, GuardedMutationError> {
        self.guarded(session, || self.state.project_unlist(id))
    }

    /// Algo que se enciende (T9, fase 1c): delega en [`StorageState::switch_on`].
    pub fn switch_on(
        &self,
        session: &SessionId,
        place: &Place,
        switch: &Switch,
    ) -> Result<(), GuardedMutationError> {
        self.guarded(session, || self.state.switch_on(place, switch))
    }

    /// Algo que se apaga: delega en [`StorageState::switch_off`].
    pub fn switch_off(
        &self,
        session: &SessionId,
        place: &Place,
        kind: &str,
        name: &str,
    ) -> Result<(), GuardedMutationError> {
        self.guarded(session, || self.state.switch_off(place, kind, name))
    }

    /// Lo encendido pasa a otra versión, o se quita: delega en
    /// [`StorageState::switches_follow`].
    pub fn switches_follow(
        &self,
        session: &SessionId,
        kind: &str,
        name: &str,
        fingerprint: Option<&str>,
    ) -> Result<(), GuardedMutationError> {
        self.guarded(session, || {
            self.state.switches_follow(kind, name, fingerprint)
        })
    }

    /// Una aplicación que se quita (T9, fase 2b): delega en
    /// [`StorageState::app_forget`].
    pub fn app_forget(&self, session: &SessionId, app: &str) -> Result<(), GuardedMutationError> {
        self.guarded(session, || self.state.app_forget(app))
    }

    /// Cambio propuesto en una respuesta (T8, fase 3c): delega en
    /// [`StorageState::change_save`].
    pub fn change_save(
        &self,
        session: &SessionId,
        message_id: &str,
        change: &StoredChange,
    ) -> Result<(), GuardedMutationError> {
        self.guarded(session, || self.state.change_save(message_id, change))
    }

    /// Renombrado protegido: delega en
    /// [`StorageState::conversation_rename`].
    pub fn conversation_rename(
        &self,
        session: &SessionId,
        conversation_id: &str,
        new_title: &str,
    ) -> Result<bool, GuardedMutationError> {
        self.guarded(session, || {
            self.state.conversation_rename(conversation_id, new_title)
        })
    }

    /// Instrucciones protegidas: delega en
    /// [`StorageState::conversation_set_instructions`].
    pub fn conversation_set_instructions(
        &self,
        session: &SessionId,
        conversation_id: &str,
        instructions: Option<&str>,
    ) -> Result<bool, GuardedMutationError> {
        self.guarded(session, || {
            self.state
                .conversation_set_instructions(conversation_id, instructions)
        })
    }

    /// Cambio de versión protegido: delega en
    /// [`StorageState::conversation_show_version`].
    pub fn conversation_show_version(
        &self,
        session: &SessionId,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<Option<ConversationWithMessages>, GuardedMutationError> {
        self.guarded(session, || {
            self.state
                .conversation_show_version(conversation_id, message_id)
        })
    }

    /// Borrado protegido: delega en [`StorageState::conversation_delete`].
    pub fn conversation_delete(
        &self,
        session: &SessionId,
        conversation_id: &str,
    ) -> Result<bool, GuardedMutationError> {
        self.guarded(session, || self.state.conversation_delete(conversation_id))
    }

    /// Inserción de mensaje protegida: delega en
    /// [`StorageState::message_append`].
    pub fn message_append(
        &self,
        session: &SessionId,
        conversation_id: &str,
        input: NewMessageInputDto,
    ) -> Result<MessageRecord, GuardedMutationError> {
        self.guarded(session, || {
            self.state.message_append(conversation_id, input)
        })
    }

    /// Progreso parcial protegido: delega en
    /// [`StorageState::message_progress`].
    pub fn message_progress(
        &self,
        session: &SessionId,
        message_id: &str,
        input: MessageProgressInputDto,
    ) -> Result<MessageRecord, GuardedMutationError> {
        self.guarded(session, || self.state.message_progress(message_id, input))
    }

    /// Cierre terminal protegido: delega en
    /// [`StorageState::message_finish`].
    pub fn message_finish(
        &self,
        session: &SessionId,
        message_id: &str,
        input: MessageFinishInputDto,
    ) -> Result<MessageRecord, GuardedMutationError> {
        self.guarded(session, || self.state.message_finish(message_id, input))
    }
}
