//! Comandos IPC de la ruta protegida oficial (T0.I6).
//!
//! Superficie de la compilación NORMAL (solo existe sin la feature
//! `experimental-ipc`: las dos arquitecturas nunca se registran a la vez).
//! Reglas de la capa (espejo de las de la ruta experimental, sobre los
//! componentes COMPARTIDOS de producción):
//!
//! - **Procedencia verificada en CADA comando**: todos reciben la ventana
//!   invocante como argumento especial de Tauri (resuelto por la pila desde
//!   el webview EMISOR del mensaje IPC, NO desde el payload del frontend) y
//!   rechazan con `forbiddenWindow` cualquier ventana que no sea la de
//!   producción ([`PRODUCTION_WINDOW_LABEL`](super::PRODUCTION_WINDOW_LABEL)).
//! - **Modo protegido exigido**: con la ruta inactiva (reversión temporal
//!   explícita, T0.I6-C: `LAWA_PROTECTED_WORKSPACE=0`) los comandos se
//!   rechazan con `protectedModeInactive`.
//! - **La credencial de sesión nunca viaja por IPC**: ni se recibe ni se
//!   devuelve. Todos los comandos de mutación usan la autoridad interna del
//!   runtime ([`ProtectedWorkspace::session`], fail-closed).
//! - **Destino resuelto DESDE EL BACKEND** contra el supervisor de motores y
//!   el almacén de perfiles COMPARTIDOS (mismo contrato que
//!   `basalt_chat_send`: perfil pedido ↔ perfil del store ↔ vinculación viva
//!   del supervisor; revalidación tras la consulta de modelos). El frontend
//!   jamás aporta puerto, PID ni URL.
//! - **Toda mutación está protegida**: las mutaciones de conversación usan
//!   [`GuardedMutations`] (autoridad + store bajo la misma toma de bloqueo);
//!   las operaciones de turno usan el gateway (`SessionMutationGateway`). No
//!   existe ninguna escritura sin guardia sobre la base de producción.
//! - **El progreso lo persiste solo el backend**: el sink del turno se
//!   envuelve con [`TurnProgressPersister`]
//!   ([`crate::turns::progress`]) bajo la autoridad interna; ningún comando
//!   de progreso existe en esta superficie.
//! - **Linearización con la recuperación de arranque**: toda operación que
//!   toca la base espera el desenlace de la recuperación
//!   ([`StartupRecovery::wait_if_settled`](crate::turns::recovery::StartupRecovery::wait_if_settled));
//!   el vencimiento del límite de seguridad rechaza con `recoveryPending`.
//! - **Cancelación atómica**: `protected_turn_cancel` valida la autoridad y
//!   cancela bajo la MISMA toma de bloqueo del ciclo de vida del documento
//!   ([`ProtectedWorkspace::cancel`]); el límite del contrato heredado de
//!   cancelación (local, sin confirmación del motor) está declarado en el
//!   cabecero del módulo.
//! - **SQLite en el pool de bloqueo**: toda operación que toca disco se
//!   ejecuta en `spawn_blocking` (mismo patrón que `storage::ipc`).
//! - **Errores tipados**: los rechazos del gateway/almacén/admisión conservan
//!   su `code` estable original; la ruta añade los suyos
//!   (`protectedModeInactive`, `protectedModeActive`, `authorityInvalidated`,
//!   `forbiddenWindow`, `recoveryPending`).
//! - **Los eventos viajan por `tauri::ipc::Channel`** por petición (sin canal
//!   global, sin ACL): el sink compartido de la infraestructura de turnos
//!   ([`crate::turns::sink`]) los entrega DIRECTO al consumidor de cada turno.

use std::sync::Arc;

use serde::Deserialize;
use tauri::State;

use crate::conversation_export::{self, ExportRequestDto};
use crate::engines::chat::Thinking;
use crate::engines::chat_ipc::language;
use crate::engines::chat_ipc::session_gateway::{
    BeginTurnInput, ReconcileInput, RecoveredFinish, SessionGatewayError,
};
use crate::engines::chat_ipc::{
    ChatCancelResult, ChatEventSink, ChatIpcError, ChatMessageInputDto, ChatSendAck, ChatSendInput,
    Extra, InferenceEventDto, Prepared, ToolTurn, prepare_request_in, query_target_models,
};
use crate::engines::context_window::{ContextReport, Counter, Room};
use crate::engines::disk_memory::DiskMemory;
use crate::engines::store::ProfileStore;
use crate::processes::Supervisor;
use crate::storage::guarded::GuardedMutationError;
use crate::storage::ipc::{
    MessageFinishInputDto, NewConversationInputDto, NewMessageInputDto, StorageCommandError,
};
use crate::storage::{
    ConversationRecord, ConversationWithMessages, MessageRecord, Place, StorageState,
};
pub(crate) use crate::turns::recovery::StartupRecoveryDto;
use crate::turns::sink::ChannelSink;
use crate::ui_text::UiText;

use super::projects::{ProjectTurn, brief, looked_at, turn_for};
use super::{PRODUCTION_WINDOW_LABEL, ProtectedWorkspace};
use crate::projects::open::Projects;

// ---------------------------------------------------------------------------
// DTOs de entrada (camelCase espejo del contrato TS)
// ---------------------------------------------------------------------------

/// Entrada de `protected_turn_begin`: el par de mensajes del turno + el
/// contenido de la petición + el perfil gestionado que debe atender. El
/// destino (puerto, generación) lo resuelve Rust contra el supervisor
/// verificado; el frontend nunca aporta puerto ni destino. Reutiliza los
/// contratos existentes (`NewMessageInputDto`, `ChatMessageInputDto`): no se
/// duplica validación.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedTurnBeginInput {
    /// Conversación destino (debe existir; si no, el store lo declara).
    pub conversation_id: String,
    /// Mensaje de usuario del turno (`status` ausente por contrato del store).
    pub user_message: NewMessageInputDto,
    /// Mensaje asistente placeholder: `status` presente y NO terminal.
    pub assistant_message: NewMessageInputDto,
    /// Perfil gestionado que debe atender (el del servicio en ejecución: la
    /// resolución lo verifica contra el store y la vinculación viva del
    /// supervisor). Vacío/ausente → `invalidProfile` explícito: esta ruta no
    /// reenvía a ningún destino sin perfil.
    #[serde(default)]
    pub profile_id: Option<String>,
    /// Contrato nuevo: historial completo en orden cronológico.
    #[serde(default)]
    pub messages: Option<Vec<ChatMessageInputDto>>,
    /// Contrato legacy: mensaje final del usuario.
    #[serde(default)]
    pub prompt: Option<String>,
    /// Contrato legacy: instrucción de sistema opcional.
    #[serde(default)]
    pub system: Option<String>,
    /// Modelo pedido (se revalida siempre contra la lista viva del destino).
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// Cuánto piensa (T8, fase 1a); ausente = lo normal.
    #[serde(default)]
    pub thinking: Option<Thinking>,
    /// Las habilidades que se encienden con la primera pregunta, y las que llama el
    /// usuario por su nombre (T9, fase 1b).
    #[serde(default)]
    pub skills: super::skills::TurnSkillsDto,
    /// Las aplicaciones que se encienden con la primera pregunta, y la que el usuario
    /// elige para esta (T9, fase 2c).
    #[serde(default)]
    pub apps: super::apps::TurnAppsDto,
    /// Los archivos que lleva la pregunta, por su identificador (T13).
    #[serde(default)]
    pub attachments: Vec<String>,
    /// `true` (defecto): eventos incrementales; `false`: respuesta única.
    #[serde(default = "default_true")]
    pub stream: bool,
}

fn default_true() -> bool {
    true
}

/// Entrada de `protected_turn_confirm` (espejo del parámetro de la ruta
/// experimental sin `sessionId`: la autoridad es interna).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedTurnConfirmInput {
    pub conversation_id: String,
    pub request_id: String,
    pub message_id: String,
    pub finish: MessageFinishInputDto,
}

/// Entrada de `protected_turn_abandon`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedTurnAbandonInput {
    pub conversation_id: String,
    pub request_id: String,
    pub message_id: String,
}

/// Entrada de `protected_turn_reconcile`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedTurnReconcileInput {
    pub conversation_id: String,
    pub message_id: String,
    #[serde(default)]
    pub interrupted_request_id: Option<String>,
    pub outcome: RecoveredFinish,
}

// ---------------------------------------------------------------------------
// DTOs de salida
// ---------------------------------------------------------------------------

/// Estado declarado de la ruta protegida (`protected_status`). Nunca falla:
/// declara la situación entera (modo activo, documento, almacenamiento de
/// producción y recuperación de arranque).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedStatusDto {
    /// Identificador de la ruta protegida.
    pub route: String,
    /// ¿El modo protegido está activo en esta ejecución? Desde T0.I6-C es el
    /// comportamiento PREDDETERMINADO de la compilación normal (arranque sin
    /// variables de entorno); la reversión temporal explícita
    /// (`LAWA_PROTECTED_WORKSPACE=0`) lo declara inactivo.
    pub active: bool,
    /// Etiqueta de la ventana de producción (instancia de ventana, NO prueba
    /// de identidad de generación JS —ver el cabecero del módulo—).
    pub window_label: String,
    /// Mecanismo de entrega de eventos: `ipc-channel` (streaming por
    /// `tauri::ipc::Channel` al consumidor de cada turno; sin canal global
    /// ni ampliación de permisos).
    pub event_delivery: String,
    /// Estado del documento: `inactive` (reversión temporal explícita,
    /// T0.I6-C) · `active` (autoridad vigente) · `invalidated` (terminal:
    /// reinicio completo de la aplicación).
    pub document: String,
    /// La destrucción de la ventana invalida la autoridad.
    pub webview_destroyed_invalidates: bool,
    /// ¿Una recarga del documento invalida la autoridad? `true` (DECLARADO,
    /// no ocultable; T0.I6-B): el hook global de carga de página
    /// `tauri::Builder::on_page_load` (alcance de app; aplicado a la ventana
    /// de configuración en su creación) observa las cargas de página de la
    /// ventana de producción —en WebView2, los canales `ContentLoading`/
    /// `NavigationCompleted`, verificado en la pila instalada: tauri 2.12.7 +
    /// wry 0.57.4— y toda carga posterior a la generación inicial legítima
    /// invalida la autoridad terminalmente (`ProtectedDocumentWatcher`; sin
    /// re-adquisición: exige reiniciar la aplicación). Límites declarados: no
    /// hay veto previo de la recarga y el orden efectivo frente al despacho
    /// IPC no es demostrable desde la app (la contención la aporta el mutex
    /// del ciclo de vida del documento). La etiqueta de la ventana
    /// (`window_label`) identifica la INSTANCIA de ventana, no una generación
    /// JavaScript: no se asume lo contrario.
    pub reload_invalidates_authority: bool,
    /// Disponibilidad de la base de producción.
    pub storage_available: bool,
    pub storage_schema_version: Option<i64>,
    pub storage_error: Option<StorageCommandError>,
    /// Camino de la base de producción (la fija el backend; se declara).
    pub db_path: String,
    /// Modo de almacenamiento declarado: `production` (la base de producción
    /// existente; el frontend jamás aporta rutas).
    pub storage_mode: String,
    /// Estado de la recuperación de arranque: turnos interrumpidos de
    /// ejecuciones anteriores reconciliados automáticamente.
    pub startup_recovery: StartupRecoveryDto,
}

/// Desenlace de `protected_turn_abandon` (espejo del resultado del gateway:
/// registro re-leído + veredicto de la MISMA re-lectura).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbandonedTurnDto {
    pub record: MessageRecord,
    pub confirmed: bool,
}

/// Resultado de `protected_turn_reconcile` (espejo del resultado del
/// gateway: registro + si esta operación escribió el terminal).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconciledTurnDto {
    pub record: MessageRecord,
    pub written: bool,
}

// ---------------------------------------------------------------------------
// Ayudantes comunes
// ---------------------------------------------------------------------------

/// Traduce un rechazo de una mutación protegida: los de autoridad nunca
/// llegan a tocar SQLite y los del store se propagan intactos.
pub(super) fn guarded_error(err: GuardedMutationError) -> ChatIpcError {
    match err {
        GuardedMutationError::Authority(err) => ChatIpcError::new(err.code(), err.to_string()),
        GuardedMutationError::Storage(err) => storage_error(err),
    }
}

/// Verifica la procedencia de la ventana invocante: los comandos de la ruta
/// protegida solo se admiten desde la ventana de producción.
///
/// La etiqueta la resuelve Tauri desde el webview EMISOR del mensaje IPC
/// (argumento especial `tauri::WebviewWindow`, no aportado por el payload del
/// frontend): otra ventana no puede usar la autoridad interna compartida. El
/// rechazo es `forbiddenWindow` (cero efectos: no se toca autoridad, destino,
/// red ni base).
pub(crate) fn require_production_window_label(label: &str) -> Result<(), ChatIpcError> {
    if label == PRODUCTION_WINDOW_LABEL {
        Ok(())
    } else {
        Err(ChatIpcError::new(
            "forbiddenWindow",
            format!(
                "La ventana «{label}» no es la ventana de producción: los comandos de esta ruta solo se admiten desde «{PRODUCTION_WINDOW_LABEL}» (procedencia verificada contra la ventana emisora del IPC)."
            ),
        ))
    }
}

/// Traduce un rechazo del gateway conservando su código estable original.
fn gateway_error(err: SessionGatewayError) -> ChatIpcError {
    ChatIpcError::new(&err.code(), err.message())
}

/// Traduce un rechazo del almacén o del runtime de bloqueo.
pub(super) fn storage_error(err: StorageCommandError) -> ChatIpcError {
    ChatIpcError::new(&err.code, err.message)
}

/// Ejecuta trabajo SQLite en el pool de bloqueo (SQLite jamás corre en el
/// hilo del runtime; mismo patrón que `storage::ipc`).
pub(super) async fn blocking<T: Send + 'static>(
    f: impl (FnOnce() -> Result<T, ChatIpcError>) + Send + 'static,
) -> Result<T, ChatIpcError> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| {
        ChatIpcError::new(
            "storageUnavailable",
            "El runtime de bloqueo no está disponible; la operación no se ejecutó.",
        )
    })?
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

/// Estado de la ruta protegida: siempre responde, nunca falla (la
/// procedencia de ventana sí se verifica: solo la ventana de producción
/// consulta el estado de la ruta). Es además la vía de DETECCIÓN de modo del
/// frontend: `active` declara si el modo protegido rige esta ejecución.
#[tauri::command]
pub fn protected_status(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
) -> Result<ProtectedStatusDto, ChatIpcError> {
    require_production_window_label(window.label())?;
    Ok(runtime.inner().status())
}

/// Crea una conversación en la base de producción bajo la autoridad interna
/// (mutación protegida por [`GuardedMutations`]: validación y escritura bajo
/// la misma toma de bloqueo). Linearizada con la recuperación de arranque.
#[tauri::command]
pub async fn protected_conversation_create(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    input: NewConversationInputDto,
) -> Result<ConversationRecord, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;
    let guarded = runtime.inner().guarded().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        // Linearización con la recuperación de arranque: ninguna mutación de
        // la ruta se adelanta a ella.
        recovery.wait_if_settled()?;
        guarded
            .conversation_create(&session, input)
            .map_err(guarded_error)
    })
    .await
}

/// Listado de las conversaciones almacenadas en la base de producción:
/// resúmenes en el orden del store (`updated_at_ms` desc, `id` asc). Solo
/// lectura (las lecturas no requieren autoridad: la procedencia de ventana y
/// el modo activo sí se verifican). Linearizado con la recuperación de
/// arranque: el primer listado de una ejecución nunca lee un estado previo a
/// la reconciliación automática.
#[tauri::command]
pub async fn protected_conversations_list(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
) -> Result<Vec<crate::storage::ConversationSummary>, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let storage = runtime.inner().storage().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        recovery.wait_if_settled()?;
        storage.conversations_list().map_err(storage_error)
    })
    .await
}

/// Renombrado persistente de una conversación: mutación protegida por
/// [`GuardedMutations`] con la autoridad interna. Devuelve `true` si cambió;
/// una conversación inexistente se rechaza con `conversationNotFound` (el
/// store no aplana el NotFound: la capa superior decide el mensaje).
#[tauri::command]
pub async fn protected_conversation_rename(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    conversation_id: String,
    new_title: String,
) -> Result<bool, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;
    let guarded = runtime.inner().guarded().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        recovery.wait_if_settled()?;
        guarded
            .conversation_rename(&session, &conversation_id, &new_title)
            .map_err(guarded_error)
    })
    .await
}

/// Instrucciones de una conversación (T8, fase 1b): mutación protegida, con
/// las mismas comprobaciones que renombrar. `None` o vacías = las quita. Valen
/// desde la siguiente pregunta: viajan con ella y cuentan en el contexto.
#[tauri::command]
pub async fn protected_conversation_instructions(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    conversation_id: String,
    instructions: Option<String>,
) -> Result<bool, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;
    let guarded = runtime.inner().guarded().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        recovery.wait_if_settled()?;
        guarded
            .conversation_set_instructions(&session, &conversation_id, instructions.as_deref())
            .map_err(guarded_error)
    })
    .await
}

/// Pone a la vista otra versión de una pregunta (T8, fase 1c): la rama que pasa
/// por `message_id`, hasta lo último que se escribió en ella. Mutación
/// protegida, con las mismas comprobaciones que renombrar. Devuelve lo que se
/// ve entonces.
#[tauri::command]
pub async fn protected_conversation_show_version(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    conversation_id: String,
    message_id: String,
) -> Result<Option<ConversationWithMessages>, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;
    let guarded = runtime.inner().guarded().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        recovery.wait_if_settled()?;
        guarded
            .conversation_show_version(&session, &conversation_id, &message_id)
            .map_err(guarded_error)
    })
    .await
}

/// «Guardar conversación…» (T8, fase 1b): pregunta dónde y escribe el
/// Markdown. `None` = se canceló. La ruta solo puede salir del diálogo
/// nativo, que abre Rust. Solo lectura de la base.
#[tauri::command]
pub async fn protected_conversation_export(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    attachments: State<'_, Arc<super::documents::Attachments>>,
    request: ExportRequestDto,
) -> Result<Option<String>, UiText> {
    use tauri_plugin_dialog::DialogExt;
    let unavailable = |err: ChatIpcError| conversation_export::unavailable(&err.code);
    require_production_window_label(window.label()).map_err(unavailable)?;
    runtime.inner().require_enabled().map_err(unavailable)?;
    let storage = runtime.inner().storage().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    let attachments = Arc::clone(attachments.inner());
    tauri::async_runtime::spawn_blocking(move || {
        recovery.wait_if_settled().map_err(unavailable)?;
        let picture = |id: &str| attachments.picture_bytes(&request.conversation_id, id);
        // Antes de preguntar: si no se puede leer, no se hace elegir en balde.
        let is_kept = |id: &str| picture(id).is_some();
        let file = conversation_export::prepare(&storage, &request, &is_kept)?;
        let Some(chosen) = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(&request.dialog_title)
            .set_file_name(&file.name)
            .add_filter(&request.file_type, &["md"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let path = chosen.into_path().map_err(conversation_export::failed)?;
        conversation_export::write(&path, &file, &picture)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(conversation_export::failed)?
}

/// Borrado persistente de una conversación con sus mensajes: mutación
/// protegida por [`GuardedMutations`] con la autoridad interna. Idempotente a
/// nivel de fila (`true`: había algo que borrar; `false`: ya no existía). La
/// confirmación de la UI es responsabilidad del frontend; aquí sólo se
/// ejecuta el borrado protegido.
#[tauri::command]
pub async fn protected_conversation_delete(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    disk_memory: State<'_, Arc<DiskMemory>>,
    attachments: State<'_, Arc<super::documents::Attachments>>,
    conversation_id: String,
) -> Result<bool, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;
    let guarded = runtime.inner().guarded().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    let disk_memory = Arc::clone(disk_memory.inner());
    let attachments = Arc::clone(attachments.inner());
    blocking(move || {
        recovery.wait_if_settled()?;
        let deleted = guarded
            .conversation_delete(&session, &conversation_id)
            .map_err(guarded_error)?;
        // T12: y lo que el modelo tenía leído de ella.
        disk_memory.forget(&conversation_id);
        // T13: y lo leído de sus archivos.
        attachments.forget(&conversation_id);
        Ok(deleted)
    })
    .await
}

/// Lectura de verificación de una conversación de la base de producción (las
/// lecturas no requieren autoridad: la capa de guarda protege mutaciones; la
/// procedencia de ventana y el modo activo sí se verifican). Linearizada con
/// la recuperación de arranque: una hidratación del frontend nunca lee un
/// estado previo a la reconciliación automática.
#[tauri::command]
pub async fn protected_conversation_get(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    conversation_id: String,
) -> Result<Option<ConversationWithMessages>, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let storage = runtime.inner().storage().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        recovery.wait_if_settled()?;
        storage
            .conversation_get(&conversation_id)
            .map_err(storage_error)
    })
    .await
}

/// Admite un turno por el gateway REAL (reserva → persiste → confirma bajo
/// autoridad) con el destino resuelto por Rust contra el supervisor de
/// motores y el almacén de perfiles COMPARTIDOS (mismo contrato de
/// verificación que `basalt_chat_send`: perfil pedido ↔ perfil del store ↔
/// vinculación viva; revalidación tras la consulta de modelos vivos). El
/// frontend jamás aporta puerto, PID ni URL.
///
/// Los eventos del turno viajan por el [`Channel`](tauri::ipc::Channel)
/// `onEvent` que el consumidor aporta: el canal lo crea el contexto JS que
/// invoca y se entrega solo a ese webview (sin ACL ni canal global). El
/// progreso lo persiste EXCLUSIVAMENTE el persister del backend bajo la
/// autoridad interna (envolvente compartida de la infraestructura de
/// turnos).
#[tauri::command]
pub async fn protected_turn_begin(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    supervisor: State<'_, Arc<Supervisor>>,
    profiles: State<'_, ProfileStore>,
    strata_profiles: State<'_, crate::engines::strata_service::StrataProfileStore>,
    llama_profiles: State<'_, crate::engines::llama::LlamaProfileStore>,
    projects: State<'_, Arc<Projects>>,
    workshop: State<'_, Arc<super::skills::Workshop>>,
    apps: State<'_, Arc<super::apps::Apps>>,
    changes: State<'_, Arc<super::changes::Desk>>,
    courier: State<'_, Arc<super::packages::Courier>>,
    disk_memory: State<'_, Arc<DiskMemory>>,
    attachments: State<'_, Arc<super::documents::Attachments>>,
    mut input: ProtectedTurnBeginInput,
    on_event: tauri::ipc::Channel<InferenceEventDto>,
) -> Result<ChatSendAck, ChatIpcError> {
    // 0) Procedencia de la ventana: solo la ventana de producción puede usar
    //    la autoridad interna compartida (cero efectos en caso de rechazo).
    require_production_window_label(window.label())?;

    // 1) Modo protegido activo + autoridad interna (fail-closed: documento
    //    inactivo o autoridad invalidada rechazan antes de tocar destino, red
    //    ni base).
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;

    // 2) Perfil gestionado exigido (la ruta no reenvía a ningún destino sin
    //    perfil: un cliente que no aporte perfil recibe un rechazo tipado).
    let requested_profile = input.profile_id.as_deref().unwrap_or("").trim();
    if requested_profile.is_empty() {
        return Err(ChatIpcError::new(
            "invalidProfile",
            "La ruta protegida exige el perfil gestionado que debe atender el turno \
             (el del servicio en ejecución): retire la petición o indique un perfil \
             válido.",
        ));
    }

    // 3) Destino resuelto DESDE EL BACKEND contra el supervisor verificado y
    //    los almacenes de perfiles (mismo triángulo de verificación que la
    //    admisión cruda existente; el frontend jamás aporta destino). Desde
    //    T1.7B-2 el perfil puede ser de Basalt o de Strata (decisión 73).
    let target = runtime.inner().resolve_destination(
        supervisor.inner(),
        profiles.inner(),
        strata_profiles.inner(),
        llama_profiles.inner(),
        requested_profile,
    )?;

    // 4) Modelo resuelto contra la lista VIVA del destino (la misma
    //    resolución de producción, no una copia) y revalidación del destino
    //    después de la consulta asíncrona (el servicio pudo pararse o
    //    reiniciarse mientras se leía la lista).
    let models = query_target_models(&target).await?;
    let binding = supervisor.inner().service_binding();
    let current = binding.as_ref().map(|binding| {
        (
            binding.generation,
            binding.profile_id.as_str(),
            binding.port,
        )
    });
    crate::engines::chat_ipc::recheck_binding(&target, current)?;

    // 5) Petición construida y validada con el código de producción (límites,
    //    roles y orden del historial: `invalidRequest` antes de la red) y
    //    recortada a lo que cabe en el contexto del modelo (T8, fase 1a).
    let mut send_input = ChatSendInput {
        profile_id: target.profile_id.clone(),
        prompt: input.prompt.clone(),
        system: input.system.clone(),
        messages: input.messages.clone(),
        model: input.model.clone(),
        temperature: input.temperature,
        max_tokens: input.max_tokens,
        thinking: input.thinking,
        stream: input.stream,
    };
    // T6: desde aquí los registros del motor podrían llevar parte del chat
    // (el informe para soporte los deja fuera). No cambia el turno. Contar los
    // tokens ya le enseña la conversación.
    supervisor.inner().mark_conversation(target.generation);
    // T12: desde aquí, y hasta que acabe la respuesta, no se guarda nada a la vez.
    let watch = disk_memory
        .inner()
        .turn(target.generation, &input.conversation_id);
    // Las instrucciones que ha escrito el usuario, si hay: así se sabe si se añade algo.
    let own = send_input
        .messages
        .as_deref()
        .and_then(language::instructions)
        .map(str::to_string);
    // T8, fase 2b: si la conversación es de un proyecto, el modelo recibe las
    // herramientas para leerlo. Lo decide la base, no la interfaz; con las del
    // Chat no cambia nada de lo que se envía.
    let project = project_turn(
        runtime.inner(),
        &session,
        projects.inner(),
        apps.inner(),
        changes.inner(),
        courier.inner(),
        &attachments.library,
        &models,
        Counter::of(&target),
        &input,
        &mut send_input,
    )
    .await?;
    // T13: los archivos adjuntos. Sin ninguno en la conversación, el turno es el de siempre.
    let project = super::documents::with_documents(
        runtime.inner(),
        &session,
        attachments.inner(),
        &target,
        &models,
        &mut input,
        &mut send_input,
        project,
    )
    .await?;
    if let (Some(watch), Some(messages)) = (&watch, &send_input.messages)
        && super::documents::has_pictures(messages)
    {
        watch.with_images();
    }
    // T9, fase 2c: las aplicaciones. Van antes que las habilidades: el texto de una que se
    // carga se añade al final de las instrucciones, y así el principio no cambia.
    let project = with_apps(
        runtime.inner(),
        &session,
        apps.inner(),
        &target,
        &models,
        &input,
        &mut send_input,
        project,
    )
    .await?;
    // Antes que las habilidades, por lo mismo que las aplicaciones.
    if let Some(messages) = send_input.messages.as_mut() {
        with_language(messages, own.as_deref());
    }
    // T9, fase 1b: lo que haya encendido en la conversación o en el proyecto. Sin
    // ninguna habilidad, el turno es el de siempre.
    let project = with_skills(
        runtime.inner(),
        &session,
        projects.inner(),
        workshop.inner(),
        &target,
        &models,
        &input,
        &mut send_input,
        project,
    )
    .await?;
    // T10, fase 2: lo que ya no cabe lo resume el modelo, y ese resumen se guarda.
    let memory = super::compaction::memory_of(
        runtime.inner(),
        &session,
        &input.conversation_id,
        input.assistant_message.model_id.clone(),
    )
    .await?;
    let (room, mut tools) = match project {
        None => (Room::default(), None),
        Some(ProjectTurn { room, tools, .. }) => (room, Some(tools)),
    };
    let save = Arc::clone(&memory.save);
    let Prepared {
        request,
        context,
        compaction,
        ids,
    } = prepare_request_in(&target, &models, &send_input, room, Some(memory)).await?;
    if let Some(tools) = tools.as_mut() {
        tools.recall = Some(crate::engines::chat_ipc::steps::Recall { ids, save });
    }
    let stream = input.stream;

    // 6) Circuito del gateway en el pool de bloqueo (SQLite bajo autoridad;
    //    el `started` se emite solo con el turno ya persistido). El sink
    //    entrega al canal del consumidor (clone: el canal vive mientras el
    //    worker lo sostenga) a través del persister de progreso compartido:
    //    el consumidor y el persister reciben los mismos eventos y el
    //    persister persiste el progreso acumulado bajo la autoridad interna.
    let sink: Arc<dyn ChatEventSink> = Arc::new(ChannelSink { channel: on_event });
    let assistant_message_id = input.assistant_message.id.clone();
    let sink = crate::turns::progress::wrap_turn_progress(
        runtime.inner().guarded(),
        &session,
        &assistant_message_id,
        sink,
    );
    let gateway = runtime.inner().gateway().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    let conversation_id = input.conversation_id.clone();
    let user_message = input.user_message.clone();
    let mut assistant_message = input.assistant_message.clone();
    let storage = runtime.inner().storage().clone();
    let (attachments, attached) = (Arc::clone(attachments.inner()), input.attachments);
    blocking(move || {
        // Linearización con la recuperación de arranque: la admisión de un
        // turno nunca se adelanta a la reconciliación automática (la reserva
        // de reconciliación y la de admisión se excluyen entre sí: esperar
        // lee una base ya reconciliada).
        recovery.wait_if_settled()?;
        // Lo que se ha enviado de verdad se guarda con la respuesta.
        assistant_message.unread_messages = context
            .as_ref()
            .and_then(|context| unread_messages(&storage, context));
        assistant_message.thinking = input.thinking.map(|level| level.as_str().to_string());
        let turn = BeginTurnInput {
            conversation_id: &conversation_id,
            user_message,
            assistant_message,
            port: target.port,
            generation: target.generation,
            profile_id: &target.profile_id,
            request,
            stream,
            sink,
        };
        let extra = Extra {
            tools,
            compaction,
            memory: watch.map(Arc::new),
        };
        let ack = gateway
            .begin_turn_with(&session, turn, extra)
            .map_err(gateway_error)?;
        attachments.sent(&attached);
        Ok(ChatSendAck { context, ..ack })
    })
    .await
}

/// Lo que añade Programar a un turno; `None` si la conversación es del Chat.
#[allow(clippy::too_many_arguments)]
async fn project_turn(
    runtime: &Arc<ProtectedWorkspace>,
    session: &crate::authority::SessionId,
    projects: &Arc<Projects>,
    apps: &Arc<super::apps::Apps>,
    changes: &Arc<super::changes::Desk>,
    courier: &Arc<super::packages::Courier>,
    library: &Arc<crate::documents::library::Library>,
    models: &[crate::engines::types::EngineModel],
    counter: Counter,
    input: &ProtectedTurnBeginInput,
    send: &mut ChatSendInput,
) -> Result<Option<ProjectTurn>, ChatIpcError> {
    let storage = runtime.storage().clone();
    let id = input.conversation_id.clone();
    let open = Arc::clone(projects);
    let found = blocking(move || {
        let Some(project) = storage.conversation_project(&id).map_err(storage_error)? else {
            return Ok(None);
        };
        let conversation = storage.conversation_get(&id).map_err(storage_error)?;
        let documents = open
            .get(&project)
            .is_some_and(|open| crate::projects::tools::has_documents(&open.project));
        Ok(conversation.map(|conversation| (project, conversation, documents)))
    })
    .await?;
    let Some((project, conversation, documents)) = found else {
        return Ok(None);
    };
    let answer = &input.assistant_message.id;
    let library = documents.then(|| Arc::clone(library));
    let mut turn = turn_for(
        runtime, session, projects, &project, models, counter, answer, library,
    )?;
    // T10, fase 1: aplicar lo que propone y ejecutarlo.
    turn.tools.ending.after = Some(super::runs::writes_at_the_end(
        runtime,
        session,
        projects,
        changes,
        &project,
        answer,
        &turn.trial,
        apps,
        courier,
    ));
    let (turn, more) = {
        let (runtime, apps) = (Arc::clone(runtime), Arc::clone(apps));
        // La primera vez pregunta su versión a Node.
        blocking(move || {
            let more = super::runs::with_run(&runtime, &apps, &project, &mut turn);
            Ok((turn, more))
        })
        .await?
    };
    let after = input
        .user_message
        .follows
        .as_ref()
        .map(|follows| follows.after.as_deref());
    if let Some(messages) = send.messages.as_mut() {
        brief(messages, more, looked_at(&conversation, after));
    }
    Ok(Some(turn))
}

/// Une al turno las aplicaciones. `turn` es lo que añade Programar. Sin ninguna, el turno
/// queda como estaba.
#[allow(clippy::too_many_arguments)]
pub(super) async fn with_apps(
    runtime: &Arc<ProtectedWorkspace>,
    session: &crate::authority::SessionId,
    apps: &Arc<super::apps::Apps>,
    target: &crate::engines::chat_ipc::ResolvedTarget,
    models: &[crate::engines::types::EngineModel],
    input: &ProtectedTurnBeginInput,
    send: &mut ChatSendInput,
    turn: Option<ProjectTurn>,
) -> Result<Option<ProjectTurn>, ChatIpcError> {
    let model = models
        .iter()
        .find(|model| send.model.as_deref().is_none_or(|id| id == model.id));
    if !model.is_some_and(|model| model.tools == Some(true)) {
        // Encendidas con otro modelo: con este no se pueden usar, y el panel lo dice.
        return match &input.apps.call {
            Some(id) => Err(ChatIpcError::new(
                "appNoTools",
                format!("Este modelo no puede usar «{id}»."),
            )),
            None => Ok(turn),
        };
    }
    let context = model
        .and_then(|model| u64::try_from(model.context_tokens?).ok())
        .filter(|tokens| *tokens > 0)
        .unwrap_or(crate::skills::turn::UNKNOWN_CONTEXT);
    let mut taken: Vec<String> = ["activate_skill", "read_skill_file"]
        .map(str::to_string)
        .to_vec();
    if let Some(turn) = &turn {
        taken.extend(turn.tools.tools.iter().map(|tool| tool.name.to_string()));
    }
    let question = send
        .messages
        .as_ref()
        .and_then(|messages| messages.last())
        .map(|last| last.content.clone());
    let (conversation, in_project) = (input.conversation_id.clone(), turn.is_some());
    let asked = input.apps.clone();
    let with_files = !input.attachments.is_empty();
    let work = {
        let (runtime, session) = (Arc::clone(runtime), session.clone());
        let apps = Arc::clone(apps);
        move || {
            let read = runtime
                .storage()
                .conversation_get(&conversation)
                .map_err(storage_error)?
                .is_some_and(|all| super::apps::has_read(&all, question.as_deref()));
            let facts = super::apps::AppFacts {
                has_read: in_project || read || with_files,
                conversation,
                in_project,
                context,
            };
            apps.turn(&runtime, &session, &facts, &asked, taken)
        }
    };
    let Some(on) = blocking(work).await? else {
        return Ok(turn);
    };
    if let Some(messages) = send.messages.as_mut() {
        super::skills::brief(messages, &on.system);
        if let (Some(id), Some(question)) = (&input.apps.call, messages.last_mut()) {
            question
                .content
                .push_str(&crate::apps::turn::chosen(id, in_project));
        }
    }
    Ok(Some(match turn {
        Some(mut turn) => {
            turn.tools.tools.extend(on.tools);
            turn.tools.first = on.first;
            turn.room.fields = crate::engines::chat_ipc::steps::tool_fields(&turn.tools.tools);
            turn
        }
        None => {
            let (guarded, session) = (Arc::clone(runtime.guarded()), session.clone());
            let answer_id = input.assistant_message.id.clone();
            ProjectTurn {
                room: Room {
                    fields: crate::engines::chat_ipc::steps::tool_fields(&on.tools),
                    spare: on.spare,
                    ..Room::default()
                },
                tools: ToolTurn {
                    tools: on.tools,
                    context,
                    counter: Some(Counter::of(target)),
                    given: Vec::new(),
                    ask_first: None,
                    first: on.first,
                    record: super::projects::recorder(guarded, session, answer_id),
                    ending: crate::engines::chat_ipc::steps::Ending::default(),
                    recall: None,
                },
                draft: None,
                trial: Arc::default(),
                keep: None,
            }
        }
    }))
}

/// Lo que se le explica al modelo va en español: si se le ha explicado algo, se le dice también en
/// qué idioma contestar (decisión 201). `own` = las instrucciones que ha escrito el usuario.
pub(super) fn with_language(messages: &mut Vec<ChatMessageInputDto>, own: Option<&str>) {
    let now = language::instructions(messages);
    if now != own {
        let line = language::line(messages, now);
        super::skills::brief(messages, line);
    }
}

/// Une al turno las habilidades encendidas. `turn` es lo que añade Programar y las
/// aplicaciones.
#[allow(clippy::too_many_arguments)]
pub(super) async fn with_skills(
    runtime: &Arc<ProtectedWorkspace>,
    session: &crate::authority::SessionId,
    projects: &Arc<Projects>,
    workshop: &Arc<super::skills::Workshop>,
    target: &crate::engines::chat_ipc::ResolvedTarget,
    models: &[crate::engines::types::EngineModel],
    input: &ProtectedTurnBeginInput,
    send: &mut ChatSendInput,
    turn: Option<ProjectTurn>,
) -> Result<Option<ProjectTurn>, ChatIpcError> {
    let model = models
        .iter()
        .find(|model| send.model.as_deref().is_none_or(|id| id == model.id));
    let context = model
        .and_then(|model| u64::try_from(model.context_tokens?).ok())
        .filter(|tokens| *tokens > 0);
    let can_use_tools = model.is_some_and(|model| model.tools == Some(true));
    let can_run = turn.as_ref().is_some_and(|turn| {
        let mut tools = turn.tools.tools.iter();
        tools.any(|tool| tool.source == crate::runs::run::SOURCE)
    });
    let answer_id = input.assistant_message.id.clone();
    let after = input
        .user_message
        .follows
        .as_ref()
        .map(|follows| follows.after.clone());
    let (conversation_id, asked) = (input.conversation_id.clone(), input.skills.clone());
    let work = {
        let (runtime, session) = (Arc::clone(runtime), session.clone());
        let (projects, workshop) = (Arc::clone(projects), Arc::clone(workshop));
        move || {
            let storage = runtime.storage();
            let place = match storage
                .conversation_project(&conversation_id)
                .map_err(storage_error)?
            {
                Some(project) => Place::Project(project),
                None => Place::Conversation(conversation_id.clone()),
            };
            // Lo normal es que no haya ninguna: no se lee nada más.
            if asked.switch_on.is_empty()
                && asked.call.is_empty()
                && storage.switches(&place).map_err(storage_error)?.is_empty()
            {
                return Ok(None);
            }
            let conversation = storage
                .conversation_get(&conversation_id)
                .map_err(storage_error)?;
            let before = conversation.map_or_else(Vec::new, |conversation| {
                let after = after.as_ref().map(|after| after.as_deref());
                super::skills::loaded_before(&conversation, after)
            });
            let facts = super::skills::TurnFacts {
                place,
                context,
                can_use_tools,
                can_run,
            };
            super::skills::turn_for(
                &runtime, &session, &projects, &workshop, &facts, &asked, &before,
            )
        }
    };
    let Some(skills) = blocking(work).await? else {
        return Ok(turn);
    };
    if let Some(messages) = send.messages.as_mut() {
        if !skills.system.is_empty() {
            let line = language::line(messages, language::instructions(messages));
            super::skills::brief(messages, line);
        }
        super::skills::brief(messages, &skills.system);
        super::skills::chosen(messages, &input.skills.call);
    }
    Ok(Some(match turn {
        Some(mut turn) => {
            turn.tools.tools.extend(skills.tools);
            turn.tools.given = skills.steps;
            // Si el usuario ha elegido una aplicación, ya ha dicho qué quiere.
            turn.tools.ask_first = skills.ask_first.filter(|_| turn.tools.first.is_none());
            turn.room.spare = turn.room.spare.max(skills.spare);
            turn.room.fields = crate::engines::chat_ipc::steps::tool_fields(&turn.tools.tools);
            turn
        }
        None => {
            let (guarded, session) = (Arc::clone(runtime.guarded()), session.clone());
            ProjectTurn {
                room: Room {
                    fields: crate::engines::chat_ipc::steps::tool_fields(&skills.tools),
                    spare: skills.spare,
                    ..Room::default()
                },
                tools: ToolTurn {
                    tools: skills.tools,
                    context: context.unwrap_or(crate::skills::turn::UNKNOWN_CONTEXT),
                    counter: Some(Counter::of(target)),
                    given: skills.steps,
                    ask_first: skills.ask_first,
                    first: None,
                    record: super::projects::recorder(guarded, session, answer_id),
                    ending: crate::engines::chat_ipc::steps::Ending::default(),
                    recall: None,
                },
                draft: None,
                trial: Arc::default(),
                keep: None,
            }
        }
    }))
}

/// Cuántos mensajes de la conversación ya no lee el modelo; `None` si no se
/// puede saber.
pub(super) fn unread_messages(storage: &StorageState, context: &ContextReport) -> Option<i64> {
    if context.omitted == 0 {
        return Some(0);
    }
    let first = context.first_read_id.as_deref()?;
    storage.messages_before(first).ok().flatten()
}

/// Confirma la escritura terminal de un par rastreado (gateway): levanta la
/// exclusión solo con la escritura verificada y el desenlace REAL emitido.
#[tauri::command]
pub async fn protected_turn_confirm(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    input: ProtectedTurnConfirmInput,
) -> Result<MessageRecord, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;
    let gateway = runtime.inner().gateway().clone();
    blocking(move || {
        gateway
            .confirm_terminal_write(
                &session,
                &input.conversation_id,
                &input.request_id,
                &input.message_id,
                input.finish,
            )
            .map_err(gateway_error)
    })
    .await
}

/// Declara fallida y no reintentada la escritura terminal de un par rastreado
/// (gateway): re-lectura honesta contra la base, cero escrituras.
#[tauri::command]
pub async fn protected_turn_abandon(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    input: ProtectedTurnAbandonInput,
) -> Result<AbandonedTurnDto, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;
    let gateway = runtime.inner().gateway().clone();
    blocking(move || {
        gateway
            .abandon_terminal_write(
                &session,
                &input.request_id,
                &input.conversation_id,
                &input.message_id,
            )
            .map(|abandoned| AbandonedTurnDto {
                record: abandoned.record,
                confirmed: abandoned.confirmed,
            })
            .map_err(gateway_error)
    })
    .await
}

/// Recupera un turno interrumpido bajo reserva de reconciliación (gateway):
/// el consumidor solo aporta el desenlace; los datos almacenados se
/// preservan estructuralmente.
#[tauri::command]
pub async fn protected_turn_reconcile(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    input: ProtectedTurnReconcileInput,
) -> Result<ReconciledTurnDto, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.inner().require_enabled()?;
    let session = runtime.inner().session()?;
    let gateway = runtime.inner().gateway().clone();
    blocking(move || {
        gateway
            .reconcile_interrupted_turn(
                &session,
                ReconcileInput {
                    conversation_id: &input.conversation_id,
                    message_id: &input.message_id,
                    interrupted_request_id: input.interrupted_request_id.as_deref(),
                    finish: input.outcome,
                },
            )
            .map(|reconciled| ReconciledTurnDto {
                record: reconciled.record,
                written: reconciled.written,
            })
            .map_err(gateway_error)
    })
    .await
}

/// Cancela una petición de la ruta protegida (admisión del manager COMPARTIDO
/// de producción, gateada por la autoridad interna ATÓMICA frente a
/// invalidaciones concurrentes: la validación y la cancelación comparten la
/// misma toma de bloqueo del ciclo de vida del documento,
/// [`ProtectedWorkspace::cancel`]; tras la invalidación no se admite cancelar
/// y los workers en vuelo terminan por sí mismos).
///
/// LÍMITE DEL CONTRATO HEREDADO (declarado en el cabecero del módulo): la
/// cancelación es local y Basalt no la confirma —cancelar aquí no demuestra
/// que el motor remoto haya terminado efectivamente su generación—.
#[tauri::command]
pub fn protected_turn_cancel(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    request_id: String,
) -> Result<ChatCancelResult, ChatIpcError> {
    // Procedencia de la ventana: ninguna otra ventana puede usar la autoridad
    // interna compartida para cancelar (cero efectos).
    require_production_window_label(window.label())?;
    // Autoridad interna + cancelación bajo la misma toma de bloqueo
    // (fail-closed y sin ventana entre validar y cancelar).
    runtime.inner().cancel(&request_id)
}
