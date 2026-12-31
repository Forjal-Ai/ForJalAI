//! Comandos IPC de la ruta experimental (T0.I3.3, endurecidos en T0.I3.3-A).
//!
//! Superficie experimental gateada por la feature `experimental-ipc`:
//! ningún comando existe en la compilación normal. Reglas de la capa:
//!
//! - **Procedencia verificada en CADA comando (T0.I3.3-A)**: todos reciben la
//!   ventana invocante como argumento especial de Tauri
//!   (`tauri::WebviewWindow`, resuelto por la pila desde el webview EMISOR del
//!   mensaje IPC —verificado en tauri 2.12.7—, NO desde el payload del
//!   frontend) y rechazan con `forbiddenWindow` cualquier ventana que no sea
//!   la experimental: ninguna otra ventana puede usar la autoridad interna
//!   compartida. Los comandos del contrato antiguo (lecturas, campos legacy)
//!   no eluden la comprobación: TODOS la ejecutan.
//! - **La credencial de sesión nunca viaja por IPC**: ni se recibe ni se
//!   devuelve. Todos los comandos de mutación usan la autoridad interna del
//!   runtime ([`ExperimentalRuntime::session`], fail-closed).
//! - **Aislamiento completo frente a perfiles y motores de producción
//!   (T0.I3.3-A)**: la ruta NO consulta el supervisor ni el almacén de
//!   perfiles y el destino es SIEMPRE el motor de pruebas local (puerto lo
//!   resuelve Rust). Un `profileId` del contrato antiguo se rechaza de forma
//!   explícita (`invalidRequest`): no enruta a producción ni se ignora en
//!   silencio. El frontend jamás aporta puerto ni destino.
//! - **Toda mutación está protegida**: las mutaciones de conversación usan
//!   [`GuardedMutations`] (autoridad + store bajo la misma toma de bloqueo);
//!   las operaciones de turno usan el gateway (`SessionMutationGateway`).
//!   No existe ninguna escritura sin guardia sobre la base experimental.
//! - **Cancelación atómica (T0.I3.3-A)**: `experimental_turn_cancel` valida la
//!   autoridad y cancela bajo la MISMA toma de bloqueo del ciclo de vida del
//!   documento ([`ExperimentalRuntime::cancel`]): una invalidación
//!   concurrente no puede intercalarse entre validar y cancelar.
//! - **SQLite en el pool de bloqueo**: toda operación que toca disco se
//!   ejecuta en `spawn_blocking` (mismo patrón que `storage::ipc`).
//! - **Errores tipados**: los rechazos del gateway/almacén/admisión conservan
//!   su `code` estable original (`SessionGatewayError::code`); la ruta añade
//!   los suyos (`authorityPending`, `authorityInvalidated`,
//!   `forbiddenWindow`, `recoveryPending`). El vencimiento de la espera de
//!   linearización con la recuperación de arranque (T0.I5-A) rechaza con
//!   `recoveryPending`: la operación NO continúa sobre una base no
//!   reconciliada.
//! - **Los eventos viajan por `tauri::ipc::Channel`** (mecanismo de streaming
//!   recomendado por Tauri, verificado en la pila instalada): cada turno
//!   entrega sus eventos DIRECTO al contexto JS que lo invocó, sin canal
//!   global, sin ACL y sin ampliar permisos. El canal de producción
//!   (`basalt://inference`) y su controlador no reciben nada de esta ruta ni
//!   viceversa (cada consumidor aporta su propio canal por petición).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::engines::chat_ipc::session_gateway::{
    BeginTurnInput, ReconcileInput, RecoveredFinish, SessionGatewayError,
};
use crate::engines::chat_ipc::{
    ChatCancelResult, ChatEventSink, ChatIpcError, ChatMessageInputDto, ChatSendAck, ChatSendInput,
    InferenceEventDto, SinkClosed, build_request, query_models, resolve_model,
};
use crate::storage::guarded::GuardedMutationError;
use crate::storage::ipc::{
    MessageFinishInputDto, NewConversationInputDto, NewMessageInputDto, StorageCommandError,
};
use crate::storage::{ConversationRecord, ConversationWithMessages, MessageRecord};

use super::{EXPERIMENTAL_WINDOW_LABEL, ExperimentalRuntime};

/// Generación reservada al motor de pruebas local dentro del manager
/// EXCLUSIVO de la ruta (T0.I3.3-A: el supervisor de producción ya no
/// interviene en esta ruta). Efecto declarado: dos turnos del motor de
/// pruebas se excluyen entre sí (`inferenceActive`) y ninguna inferencia de
/// producción comparte este manager (aislamiento de admisión).
const TEST_ENGINE_GENERATION: u64 = 0;

/// Identificador de perfil declarado para los turnos del motor de pruebas
/// (no es un perfil del almacén: es la etiqueta del destino experimental).
/// `pub(crate)`: lo consume el estado declarado ([`ExperimentalStatusDto`]),
/// que lo publica hacia el frontend para que este no duplique la constante.
pub(crate) const TEST_ENGINE_PROFILE_ID: &str = "experimental-test-engine";

// ---------------------------------------------------------------------------
// DTOs de entrada (camelCase espejo del contrato TS)
// ---------------------------------------------------------------------------

/// Entrada de `experimental_turn_begin`: el par de mensajes del turno + el
/// contenido de la petición. El destino es SIEMPRE el motor de pruebas local
/// (T0.I3.3-A: aislamiento completo frente a perfiles/motores de producción);
/// el puerto lo resuelve Rust siempre. Reutiliza los contratos existentes
/// (`NewMessageInputDto`, `ChatMessageInputDto`): no se duplica validación.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalTurnBeginInput {
    /// Conversación destino (debe existir; si no, el store lo declara).
    pub conversation_id: String,
    /// Mensaje de usuario del turno (`status` ausente por contrato del store).
    pub user_message: NewMessageInputDto,
    /// Mensaje asistente placeholder: `status` presente y NO terminal.
    pub assistant_message: NewMessageInputDto,
    /// Perfil gestionado del contrato antiguo: la ruta experimental NO
    /// resuelve perfiles de producción. `None` o cadena vacía/blanca → motor
    /// de pruebas local; NO vacía → rechazo explícito (`invalidRequest`): el
    /// contrato antiguo no elude el aislamiento ni se reinterpreta a medias.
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
    /// `true` (defecto): eventos incrementales; `false`: respuesta única.
    #[serde(default = "default_true")]
    pub stream: bool,
}

fn default_true() -> bool {
    true
}

/// Entrada de `experimental_turn_confirm` (espejo del parámetro del harness
/// sin `sessionId`: la autoridad es interna).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalTurnConfirmInput {
    pub conversation_id: String,
    pub request_id: String,
    pub message_id: String,
    pub finish: MessageFinishInputDto,
}

/// Entrada de `experimental_turn_abandon`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalTurnAbandonInput {
    pub conversation_id: String,
    pub request_id: String,
    pub message_id: String,
}

/// Entrada de `experimental_turn_reconcile`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalTurnReconcileInput {
    pub conversation_id: String,
    pub message_id: String,
    #[serde(default)]
    pub interrupted_request_id: Option<String>,
    pub outcome: RecoveredFinish,
}

// ---------------------------------------------------------------------------
// DTOs de salida
// ---------------------------------------------------------------------------

/// Estado declarado de la recuperación de arranque (T0.I5): lo que la ruta
/// hizo con los turnos interrumpidos de ejecuciones anteriores. Se exhibe tal
/// cual: nunca se afirma una recuperación que no ocurrió. T0.I6: el DTO es
/// compartido (vive con la recuperación en la infraestructura de turnos); la
/// ruta conserva su nombre histórico en su superficie IPC.
pub(crate) use crate::turns::recovery::StartupRecoveryDto;

/// Estado declarado de la ruta experimental (`experimental_status`). Nunca
/// falla: declara la situación entera, incluido el camino de la base
/// (nunca la base real del usuario).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalStatusDto {
    /// Identificador de la ruta experimental.
    pub route: String,
    /// Etiqueta de la ventana experimental (instancia de ventana, NO prueba
    /// de identidad de generación JS).
    pub window_label: String,
    /// Mecanismo de entrega de eventos: `ipc-channel` (streaming por
    /// `tauri::ipc::Channel` al consumidor de cada turno; sin canal global
    /// ni ampliación de permisos).
    pub event_delivery: String,
    /// Estado del documento legítimo: `pending` (adquisición cerrada) ·
    /// `active` (autoridad vigente) · `invalidated` (terminal: reinicio
    /// completo de la aplicación).
    pub document: String,
    /// URL del documento legítimo (la construye Rust).
    pub legitimate_url: String,
    /// La destrucción del WebView invalida la autoridad.
    pub webview_destroyed_invalidates: bool,
    /// Disponibilidad de la base experimental.
    pub storage_available: bool,
    pub storage_schema_version: Option<i64>,
    pub storage_error: Option<StorageCommandError>,
    /// Camino de la base experimental (se declara: nunca la base real del
    /// usuario).
    pub db_path: String,
    /// `true`: la base es temporal del sistema operativo (espejo de
    /// `storageMode`, conservado por compatibilidad del contrato).
    pub db_is_temporary: bool,
    /// Modo de almacenamiento (T0.I5): `temporary` (base exclusiva por
    /// instancia en `<temp>`) · `persistent` (base estable en
    /// `<app-data>/experimental/`, los datos sobreviven entre ejecuciones).
    pub storage_mode: String,
    /// Estado de la recuperación de arranque (T0.I5): turnos interrumpidos
    /// de ejecuciones anteriores reconciliados automáticamente.
    pub startup_recovery: StartupRecoveryDto,
    /// `true`: la persistencia de producción sigue desactivada.
    pub production_persistence_disabled: bool,
    /// Perfil que la ruta estampa en los turnos del motor de pruebas
    /// ([`TEST_ENGINE_PROFILE_ID`]): la ruta lo DECLARA para que el frontend
    /// lo presente sin duplicar la constante de Rust (la atribución que el
    /// persister enlaza vía el evento `started` es exactamente esta).
    pub turn_profile_id: String,
    /// Motor de pruebas local (puerto efímero + escenario declarado).
    pub test_engine: super::engine::ExperimentalEngineStatus,
}

/// Desenlace de `experimental_turn_abandon` (espejo del resultado del
/// gateway: registro re-leído + veredicto de la MISMA re-lectura).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbandonedTurnDto {
    pub record: MessageRecord,
    pub confirmed: bool,
}

/// Resultado de `experimental_turn_reconcile` (espejo del resultado del
/// gateway: registro + si esta operación escribió el terminal).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconciledTurnDto {
    pub record: MessageRecord,
    pub written: bool,
}

/// Traduce un rechazo de una mutación protegida: los de autoridad nunca
/// llegan a tocar SQLite y los del store se propagan intactos.
fn guarded_error(err: GuardedMutationError) -> ChatIpcError {
    match err {
        GuardedMutationError::Authority(err) => ChatIpcError::new(err.code(), err.to_string()),
        GuardedMutationError::Storage(err) => storage_error(err),
    }
}

// ---------------------------------------------------------------------------
// Sink de eventos: Channel de Tauri (streaming recomendado, sin ACL)
// ---------------------------------------------------------------------------

// T0.I6: el adaptador del `Channel` por petición es compartido por las dos
// rutas de turnos (vive en la infraestructura compartida); la ruta
// experimental conserva su uso histórico.
use crate::turns::sink::ChannelSink;

// ---------------------------------------------------------------------------
// Ayudantes comunes
// ---------------------------------------------------------------------------

/// Verifica la procedencia de la ventana invocante (T0.I3.3-A): los comandos
/// de la ruta experimental solo se admiten desde la ventana experimental.
///
/// La etiqueta la resuelve Tauri desde el webview EMISOR del mensaje IPC
/// (argumento especial `tauri::WebviewWindow`, no aportado por el payload del
/// frontend): otra ventana —p. ej. la de producción— no puede invocar los
/// comandos experimentales usando la autoridad interna compartida. El rechazo
/// es `forbiddenWindow` (cero efectos: no se toca autoridad, destino, red ni
/// base).
pub(crate) fn require_experimental_window_label(label: &str) -> Result<(), ChatIpcError> {
    if label == EXPERIMENTAL_WINDOW_LABEL {
        Ok(())
    } else {
        Err(ChatIpcError::new(
            "forbiddenWindow",
            format!(
                "La ventana «{label}» no es la ventana experimental: los comandos de esta ruta solo se admiten desde «{EXPERIMENTAL_WINDOW_LABEL}» (procedencia verificada contra la ventana emisora del IPC)."
            ),
        ))
    }
}

/// Rechaza el `profileId` del contrato antiguo (T0.I3.3-A): la ruta
/// experimental NO resuelve perfiles ni motores de producción (aislamiento
/// completo). Ausente o vacío → motor de pruebas local declarado; no vacío →
/// `invalidRequest` explícito: el contrato antiguo no elude el aislamiento ni
/// se ignora en silencio (un cliente antiguo recibe un rechazo tipado, no una
/// reinterpretación ambigua).
pub(crate) fn ensure_no_managed_profile(profile_id: Option<&str>) -> Result<(), ChatIpcError> {
    match profile_id.map(str::trim) {
        None | Some("") => Ok(()),
        Some(_) => Err(ChatIpcError::new(
            "invalidRequest",
            "La ruta experimental no resuelve perfiles de producción: el destino es siempre el motor de pruebas local. Retire «profileId» de la petición.",
        )),
    }
}

/// Traduce un rechazo del gateway conservando su código estable original.
fn gateway_error(err: SessionGatewayError) -> ChatIpcError {
    ChatIpcError::new(&err.code(), err.message())
}

/// Traduce un rechazo del almacén o del runtime de bloqueo.
fn storage_error(err: StorageCommandError) -> ChatIpcError {
    ChatIpcError::new(&err.code, err.message)
}

/// Ejecuta trabajo SQLite en el pool de bloqueo (SQLite jamás corre en el
/// hilo del runtime; mismo patrón que `storage::ipc`).
async fn blocking<T: Send + 'static>(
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

/// Estado de la ruta experimental: siempre responde, nunca falla (la
/// procedencia de ventana sí se verifica: solo la ventana experimental
/// consulta el estado de la ruta).
#[tauri::command]
pub fn experimental_status(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
) -> Result<ExperimentalStatusDto, ChatIpcError> {
    require_experimental_window_label(window.label())?;
    Ok(runtime.inner().status())
}

/// Crea una conversación en la base experimental bajo la autoridad interna
/// (mutación protegida por [`GuardedMutations`]: validación y escritura bajo
/// la misma toma de bloqueo).
#[tauri::command]
pub async fn experimental_conversation_create(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    input: NewConversationInputDto,
) -> Result<ConversationRecord, ChatIpcError> {
    require_experimental_window_label(window.label())?;
    let session = runtime.inner().session()?;
    let guarded = runtime.inner().guarded().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        // Linearización con la recuperación de arranque (T0.I5): ninguna
        // mutación de la ruta se adelanta a ella.
        recovery.wait_if_settled()?;
        guarded
            .conversation_create(&session, input)
            .map_err(guarded_error)
    })
    .await
}

/// Listado de las conversaciones almacenadas (T0.I5): resúmenes en el orden
/// del store (`updated_at_ms` desc, `id` asc). Solo lectura (las lecturas no
/// requieren autoridad: la procedencia de ventana sí se verifica, T0.I3.3-A).
/// Linearizado con la recuperación de arranque: el primer listado de una
/// ejecución nunca lee un estado previo a la reconciliación automática.
#[tauri::command]
pub async fn experimental_conversations_list(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
) -> Result<Vec<crate::storage::ConversationSummary>, ChatIpcError> {
    require_experimental_window_label(window.label())?;
    let storage = runtime.inner().storage().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        recovery.wait_if_settled()?;
        storage.conversations_list().map_err(storage_error)
    })
    .await
}

/// Renombrado persistente de una conversación (T0.I5): mutación protegida por
/// [`GuardedMutations`] con la autoridad interna. Devuelve `true` si cambió;
/// una conversación inexistente se rechaza con `conversationNotFound` (el
/// store no aplana el NotFound: la capa superior decide el mensaje).
#[tauri::command]
pub async fn experimental_conversation_rename(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    conversation_id: String,
    new_title: String,
) -> Result<bool, ChatIpcError> {
    require_experimental_window_label(window.label())?;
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

/// Borrado persistente de una conversación con sus mensajes (T0.I5):
/// mutación protegida por [`GuardedMutations`] con la autoridad interna.
/// Idempotente a nivel de fila (`true`: había algo que borrar; `false`: ya no
/// existía). La confirmación de la UI es responsabilidad del frontend; aquí
/// sólo se ejecuta el borrado protegido.
#[tauri::command]
pub async fn experimental_conversation_delete(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    conversation_id: String,
) -> Result<bool, ChatIpcError> {
    require_experimental_window_label(window.label())?;
    let session = runtime.inner().session()?;
    let guarded = runtime.inner().guarded().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    blocking(move || {
        recovery.wait_if_settled()?;
        guarded
            .conversation_delete(&session, &conversation_id)
            .map_err(guarded_error)
    })
    .await
}

/// Lectura de verificación de una conversación experimental (las lecturas no
/// requieren autoridad: la capa de guarda protege mutaciones; la procedencia
/// de ventana sí se verifica en todos los comandos, T0.I3.3-A). Linearizada
/// con la recuperación de arranque (T0.I5): una hidratación del frontend
/// nunca lee un estado previo a la reconciliación automática.
#[tauri::command]
pub async fn experimental_conversation_get(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    conversation_id: String,
) -> Result<Option<ConversationWithMessages>, ChatIpcError> {
    require_experimental_window_label(window.label())?;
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
/// autoridad) con el destino resuelto por Rust: SIEMPRE el motor de pruebas
/// local (T0.I3.3-A: aislamiento completo frente a perfiles/motores de
/// producción —la ruta no consulta el supervisor ni el almacén de perfiles—).
/// Un `profileId` del contrato antiguo se rechaza de forma explícita
/// (`invalidRequest`): no enruta a producción ni se ignora en silencio.
///
/// Los eventos del turno viajan por el [`Channel`](tauri::ipc::Channel)
/// `onEvent` que el consumidor aporta: el canal lo crea el contexto JS que
/// invoca y se entrega solo a ese webview (sin ACL ni canal global).
#[tauri::command]
pub async fn experimental_turn_begin(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    input: ExperimentalTurnBeginInput,
    on_event: tauri::ipc::Channel<InferenceEventDto>,
) -> Result<ChatSendAck, ChatIpcError> {
    // 0) Procedencia de la ventana (T0.I3.3-A): solo la ventana experimental
    //    puede usar la autoridad interna compartida (cero efectos en caso de
    //    rechazo).
    require_experimental_window_label(window.label())?;

    // 1) Autoridad interna (fail-closed: documento pendiente o autoridad
    //    invalidada rechazan antes de tocar destino, red ni base).
    let session = runtime.inner().session()?;

    // 2) Aislamiento (T0.I3.3-A): el contrato antiguo con `profileId` no
    //    vacío se rechaza de forma explícita; el destino es siempre el motor
    //    de pruebas local (puerto lo resuelve Rust; el frontend jamás aporta
    //    puerto ni destino).
    ensure_no_managed_profile(input.profile_id.as_deref())?;
    let port = runtime.inner().test_engine_port();
    let generation = TEST_ENGINE_GENERATION;
    let resolved_profile = TEST_ENGINE_PROFILE_ID.to_string();

    // 3) Modelo resuelto contra la lista VIVA del destino (la misma
    //    resolución de producción, no una copia).
    let models = query_models(port).await?;
    let model = resolve_model(&models, input.model.as_deref())?;

    // 4) Petición construida y validada con el código de producción
    //    (límites, roles y orden del historial: `invalidRequest` antes de la
    //    red).
    let send_input = ChatSendInput {
        profile_id: resolved_profile.clone(),
        prompt: input.prompt.clone(),
        system: input.system.clone(),
        messages: input.messages.clone(),
        model: input.model.clone(),
        temperature: input.temperature,
        max_tokens: input.max_tokens,
        thinking: None,
        stream: input.stream,
    };
    let request = build_request(&send_input, &model)?;
    let stream = input.stream;

    // 5) Circuito del gateway en el pool de bloqueo (SQLite bajo autoridad;
    //    el `started` se emite solo con el turno ya persistido). El sink
    //    entrega al canal del consumidor (clone: el canal vive mientras el
    //    worker lo sostenga) a través del persister de progreso (T0.I3.3-D):
    //    el consumidor y el persister reciben los mismos eventos y el
    //    persister persiste el progreso acumulado bajo la autoridad interna
    //    (ver el cabecero de `progress`).
    let sink: Arc<dyn ChatEventSink> = Arc::new(ChannelSink { channel: on_event });
    let assistant_message_id = input.assistant_message.id.clone();
    // T0.I6: el persister es infraestructura compartida; la ruta aporta sus
    // piezas (guardia + sesión interna).
    let sink = super::progress::wrap_turn_progress(
        runtime.inner().guarded(),
        &session,
        &assistant_message_id,
        sink,
    );
    let gateway = runtime.inner().gateway().clone();
    let recovery = runtime.inner().startup_recovery().clone();
    let conversation_id = input.conversation_id.clone();
    let user_message = input.user_message.clone();
    let assistant_message = input.assistant_message.clone();
    blocking(move || {
        // Linearización con la recuperación de arranque (T0.I5): la admisión
        // de un turno nunca se adelanta a la reconciliación automática (la
        // reserva de reconciliación y la de admisión se excluyen entre sí:
        // esperar lee una base ya reconciliada). Si venciera el límite de
        // seguridad sin desenlace publicado, el rechazo es tipado
        // (`recoveryPending`): la admisión NO se ejecuta.
        recovery.wait_if_settled()?;
        let turn = BeginTurnInput {
            conversation_id: &conversation_id,
            user_message,
            assistant_message,
            port,
            generation,
            profile_id: &resolved_profile,
            request,
            stream,
            sink,
        };
        gateway.begin_turn(&session, turn).map_err(gateway_error)
    })
    .await
}

/// Confirma la escritura terminal de un par rastreado (gateway): levanta la
/// exclusión solo con la escritura verificada y el desenlace REAL emitido.
#[tauri::command]
pub async fn experimental_turn_confirm(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    input: ExperimentalTurnConfirmInput,
) -> Result<MessageRecord, ChatIpcError> {
    require_experimental_window_label(window.label())?;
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

/// Declara fallida y no reintentada la escritura terminal de un par
/// rastreado (gateway): re-lectura honesta contra la base, cero escrituras.
#[tauri::command]
pub async fn experimental_turn_abandon(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    input: ExperimentalTurnAbandonInput,
) -> Result<AbandonedTurnDto, ChatIpcError> {
    require_experimental_window_label(window.label())?;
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
pub async fn experimental_turn_reconcile(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    input: ExperimentalTurnReconcileInput,
) -> Result<ReconciledTurnDto, ChatIpcError> {
    require_experimental_window_label(window.label())?;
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

/// Cancela una petición de la ruta experimental (admisión del manager,
/// gateada por la autoridad interna ATÓMICA frente a invalidaciones
/// concurrentes —T0.I3.3-A—: la validación y la cancelación comparten la
/// misma toma de bloqueo del ciclo de vida del documento,
/// [`ExperimentalRuntime::cancel`]; tras la invalidación no se admite
/// cancelar y los workers en vuelo terminan por sí mismos).
#[tauri::command]
pub fn experimental_turn_cancel(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ExperimentalRuntime>>,
    request_id: String,
) -> Result<ChatCancelResult, ChatIpcError> {
    // Procedencia de la ventana (T0.I3.3-A): ninguna otra ventana puede usar
    // la autoridad interna compartida para cancelar (cero efectos).
    require_experimental_window_label(window.label())?;
    // Autoridad interna + cancelación bajo la misma toma de bloqueo
    // (fail-closed y sin ventana entre validar y cancelar).
    runtime.inner().cancel(&request_id)
}
