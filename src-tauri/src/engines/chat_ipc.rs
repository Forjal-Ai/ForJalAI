//! Conector IPC de inferencia: streaming y cancelación (Fase 2.1E.3B.3).
//!
//! Une el cliente de inferencia [`chat`], el supervisor de servicios
//! gestionados (`processes`) y el almacén de perfiles ([`store`]) con el
//! puente de eventos de Tauri. Decisiones del contrato, todas verificables:
//!
//! - **Destino verificado**: la URL se compone SOLO desde el servicio
//!   gestionado en ejecución ([`Supervisor::service_binding`]) anclado al
//!   perfil del store, siempre por el cliente loopback (127.0.0.1, sin
//!   redirecciones). El frontend nunca aporta URL, puerto ni PID.
//! - **Una sola inferencia activa**: un segundo `basalt_chat_send` sobre la
//!   misma generación se rechaza con el código estable `inferenceActive`;
//!   el único modo de reemplazar la activa es un cambio de generación: se
//!   cancela la antigua (su terminal `cancelled` se emite antes de aceptar
//!   la nueva) y se acepta la petición nueva.
//! - **Terminal único por petición**: el terminal (`completed`, `cancelled`,
//!   `failed` o `disconnected`) se reclama con un intercambio atómico, y
//!   ningún emisor emite tras él.
//! - **Evidencia positiva del ciclo de vida (T0.I3.2-E)**: el terminal REAL
//!   que el worker emitió queda registrado en el momento de la emisión
//!   ([`RequestEmitter::terminal`]) y se consolida en el estado del manager
//!   cuando la petición sale del slot activo (`finish()` o reemplazo por
//!   cambio de generación). [`InferenceManager::recorded_terminal_outcome`]
//!   sólo concede cierre con esa evidencia: la AUSENCIA de la petición del
//!   slot activo (worker retrasado, sustituido o muerto sin terminal) no
//!   demuestra por sí sola que su worker haya terminado.
//! - **Cancelación rápida**: el flag de [`super::chat::ChatStream`] se observa entre
//!   lecturas y además se cancela la tarea del worker, lo que dropea el
//!   futuro HTTP (socket cerrado) incluso bloqueado en una lectura. Basalt
//!   no confirma cancelaciones, así que el backend clasifica: `cancelled`
//!   (local) o `alreadyCompleted`. Idempotente y sin hilos huérfanos.
//! - **La emisión del terminal NO es la finalización efectiva del worker
//!   (T0.I3.3-C)**: el terminal se RECLAMA (evidencia positiva) y su entrega
//!   al consumidor se DIFIERE hasta el desmontaje del worker
//!   ([`WorkerGuard::drop`]: `finish()` libera el slot activo y consolida la
//!   evidencia ANTES de entregar el terminal). El consumidor nunca observa
//!   un terminal antes de que la exclusión de admisión refleje la verdad, de
//!   modo que una nueva inferencia tras un terminal observado siempre
//!   encuentra el estado real (la ruta no queda bloqueada con
//!   `inferenceActive` hasta reiniciar). Una entrada activa cuyo terminal ya
//!   fue reclamado no bloquea la admisión de la misma generación: su worker
//!   ya no genera, sólo queda su desmontaje (el slot se recupera con la
//!   evidencia consolidada).
//! - **Sin métricas inventadas**: si el motor no reporta `usage`/`timings`,
//!   esos campos no se emiten.
//! - **Razón y contenido separados (2.1E.3B.4.1)**: los fragmentos del motor
//!   viajan por el canal con `text` y `reasoningContent` como campos
//!   independientes (un mismo evento puede traer ambos); el razonamiento nunca
//!   se fusiona con la respuesta ni entre sí.
//! - **Historial validado antes de la red (2.1E.3B.4.1)**: el input admite el
//!   contrato nuevo `messages` (historial multi-turno en orden, con el turno
//!   actual como último `user`) y el legacy `prompt`/`system`; las
//!   combinaciones ambiguas y los historiales inválidos se rechazan con
//!   `invalidRequest` sin tocar el motor.
//! - **Modelo real resuelto contra el motor (2.1E.3B.5.1)**: no existe ningún
//!   id de modelo fijo. Antes de cada envío se consulta `/v1/models` viva en
//!   el puerto verificado, se revalida el destino, y el id enviado es el que
//!   el motor reporta: auto-select solo si hay exactamente un modelo
//!   elegible; con varios se exige elección (`modelSelectionRequired`); un id
//!   pedido se revalida siempre (`modelNotAvailable`, `modelUnavailable`,
//!   `modelIncompatible`).
//! - **Exclusión con la reconciliación (T0.I3.2-B, primitiva aislada)**: el
//!   submódulo [`reconciliation`] comparte el estado de este manager para que
//!   la reconciliación de conversaciones interrumpidas y la admisión de
//!   inferencias se excluyan de forma atómica y conservadora. Sin consumidor
//!   de producción todavía: ninguna reserva puede existir hoy, así que el
//!   comportamiento de los comandos IPC no cambia.
//!
//! Los eventos viajan por un único canal [`EVENT_CHANNEL`] con payloads
//! camelCase tipados. La salida es inyectable ([`ChatEventSink`]) para
//! probar todo el ciclo sin app Tauri real.
//!
//! **T0.I3.3-B (separación de compilaciones)**: con la feature
//! `experimental-ipc` activa, los comandos `basalt_chat_send`/
//! `basalt_chat_cancel` NO se registran en el `invoke_handler` (solo lo
//! hacen los `experimental_*`); Tauri rechaza su invocación con «Command …
//! not found» desde cualquier ventana —el motor de producción no es
//! alcanzable desde la ruta experimental—. El cuerpo sigue compilado (el
//! resto del módulo —manager, gateway, DTOs y helpers de resolución— lo
//! consume, incluida la ruta experimental) y
//! `#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]` declara la
//! exclusión deliberada del registro sin tocar la compilación normal.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use super::basalt;
use super::chat::{
    ChatHttpClient, ChatMessage, ChatRequest, ChatRole, ChatStreamEnd, ChatStreamEvent,
    ChatTimings, ChatUsage, Thinking,
};
use super::context_window::{self, ContextReport, Room};
use super::disk_memory::Watch;
use super::error::EngineError;
use super::http::LocalHttpClient;
use super::store::{ProfileStore, StoreError};
use super::tool_loop::{Progress, Stage, Step};
use super::types::EngineModel;
use crate::apps::turn::PermissionDto;
use crate::processes::Supervisor;
use crate::storage::{MAX_CONTENT_CHARS, StoredChange};

/// Canal único de eventos de inferencia hacia el frontend.
pub const EVENT_CHANNEL: &str = "basalt://inference";

/// Ventana durante la que una petición ya terminada sigue conocida, para
/// que un cancel tardío reciba `alreadyCompleted` y no `requestUnknown`.
const FINISHED_WINDOW: Duration = Duration::from_secs(60);

/// Máximo de peticiones terminadas recordadas; al superarlo se descarta la
/// más antigua.
const FINISHED_MEMORY: usize = 32;

/// Mensaje del historial que el frontend envía a `basalt_chat_send` desde
/// la Fase 2.1E.3B.4.1. El rol es el enum del dominio: un valor desconocido
/// (p. ej. `"tool"`) se rechaza ya en la deserialización.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageInputDto {
    /// El de la interfaz, para poder decirle desde cuál se ha enviado.
    #[serde(default)]
    pub id: Option<String>,
    pub role: ChatRole,
    pub content: String,
    /// Los archivos que lleva, ya como texto. Lo pone Rust: de la interfaz no se acepta (T13).
    #[serde(skip)]
    pub attached: String,
    /// Y las imágenes, igual.
    #[serde(skip)]
    pub pictures: Vec<super::chat::Picture>,
}

impl From<ChatMessageInputDto> for ChatMessage {
    fn from(message: ChatMessageInputDto) -> Self {
        Self {
            role: message.role,
            content: message.content,
            attached: message.attached,
            pictures: message.pictures,
        }
    }
}

/// El frontend aporta exactamente esto: qué perfil usar y qué contenido
/// enviar. Nunca URL, puerto, PID ni destino alguno.
///
/// Dos contratos conviven (Fase 2.1E.3B.4.1), distinguibles sin ambigüedad:
/// - **Nuevo**: `messages` con el historial completo en orden cronológico
///   (system solo en cabeza + turnos anteriores + el turno actual, que ya
///   está incluido como último mensaje `user`). Prohíbe `prompt` y `system`.
/// - **Legacy**: `prompt` (± `system`) sin `messages`. Compatibilidad con el
///   contrato 3B.3, intacta.
///   Cualquier mezcla de ambos se rechaza con `invalidRequest`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSendInput {
    /// Perfil gestionado que debe estar corriendo; el destino se deriva de él.
    pub profile_id: String,
    /// Contrato legacy: mensaje final del usuario. Ausente cuando llega
    /// `messages`; nunca ambos.
    #[serde(default)]
    pub prompt: Option<String>,
    /// Contrato legacy: instrucción de sistema opcional. Nunca con `messages`.
    #[serde(default)]
    pub system: Option<String>,
    /// Contrato nuevo: historial completo en orden cronológico.
    #[serde(default)]
    pub messages: Option<Vec<ChatMessageInputDto>>,
    /// Modelo pedido explícitamente por el frontend (Fase 2.1E.3B.5.1).
    /// `None` o cadena vacía/blanca = que el backend resuelva contra la
    /// lista **viva** de `/v1/models` del momento del envío (auto solo si
    /// hay exactamente un modelo elegible; si hay varios, se exige elección
    /// con `modelSelectionRequired`). El valor pedido se revalida siempre
    /// contra el motor: el frontend no puede imponer un id inexistente.
    #[serde(default)]
    pub model: Option<String>,
    /// Temperatura; `None` usa el defecto del motor.
    #[serde(default)]
    pub temperature: Option<f64>,
    /// Tokens máximo; `None` deja decidir al motor.
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// Cuánto piensa; ausente = lo que el modelo haga por su cuenta. Solo con
    /// llama.cpp.
    #[serde(default)]
    pub thinking: Option<Thinking>,
    /// `true` (defecto): eventos incrementales; `false`: respuesta única.
    #[serde(default = "default_true")]
    pub stream: bool,
}

fn default_true() -> bool {
    true
}

/// Identificador único de petición generado por el backend, para que el
/// frontend correlacione los eventos y pueda cancelar.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSendAck {
    /// Identificador de la petición aceptada.
    pub request_id: String,
    /// Qué se ha enviado de la conversación. Ausente = no se sabe cuánto cabe en
    /// ese modelo y ha viajado entera.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextReport>,
}

/// Error devuelto por ambos comandos IPC con un `code` estable para el
/// frontend. `Serialize` para que Tauri pueda convertirlo en `InvokeError`
/// conservando el código.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatIpcError {
    /// Código estable en camelCase (p. ej. `inferenceActive`).
    pub code: String,
    /// Mensaje legible en español.
    pub message: String,
}

impl ChatIpcError {
    /// Construye el error a partir de un código conocido.
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }

    fn invalid_request(message: impl Into<String>) -> Self {
        Self::new("invalidRequest", message)
    }

    fn inference_active() -> Self {
        Self::new(
            "inferenceActive",
            "Ya hay una inferencia en curso; debe cancelarla antes de lanzar otra",
        )
    }

    fn no_managed_service() -> Self {
        Self::new(
            "noManagedService",
            "No hay ningún motor gestionado en ejecución",
        )
    }

    fn invalid_profile(id: &str) -> Self {
        Self::new(
            "invalidProfile",
            format!("El perfil «{id}» no existe o no es legible"),
        )
    }

    fn profile_not_running(id: &str) -> Self {
        Self::new(
            "profileNotRunning",
            format!("El perfil «{id}» no es el servicio gestionado en ejecución"),
        )
    }

    fn generation_changed() -> Self {
        Self::new(
            "generationChanged",
            "El perfil ya no coincide con el servicio en ejecución",
        )
    }

    /// Ningún modelo del motor puede servir el chat (no hay modelos, ninguno
    /// es compatible con texto, o ninguno está cargado y despierto). El
    /// mensaje concreta el motivo real observado en `/v1/models`.
    fn no_model_available(models: &[EngineModel]) -> Self {
        let message = if models.is_empty() {
            "El motor no reporta ningún modelo"
        } else if !models.iter().any(chat_compatible) {
            "Ningún modelo del motor declara modalidades compatibles con chat de texto"
        } else {
            "Ningún modelo compatible del motor está cargado y despierto"
        };
        Self::new("noModelAvailable", message)
    }

    /// Hay varios modelos elegibles y el frontend no indicó cuál: el backend
    /// no elige por su cuenta (decisión 34).
    fn model_selection_required(ids: &[&str]) -> Self {
        Self::new(
            "modelSelectionRequired",
            format!(
                "Hay {} modelos disponibles; debe elegir uno: {}",
                ids.len(),
                ids.join(", ")
            ),
        )
    }

    fn model_not_available(id: &str) -> Self {
        Self::new(
            "modelNotAvailable",
            format!("El modelo «{id}» no existe en el motor"),
        )
    }

    fn model_unavailable(id: &str) -> Self {
        Self::new(
            "modelUnavailable",
            format!("El modelo «{id}» no está disponible ahora (no cargado o dormido)"),
        )
    }

    fn model_incompatible(id: &str) -> Self {
        Self::new(
            "modelIncompatible",
            format!("El modelo «{id}» no declara modalidades compatibles con chat de texto"),
        )
    }

    fn request_unknown() -> Self {
        Self::new(
            "requestUnknown",
            "La petición indicada no existe o ya expiró",
        )
    }

    /// Rechazo de admisión durante una reserva de reconciliación
    /// (T0.I3.2-B). Solo es alcanzable si existe una reserva vigente; la
    /// primitiva aislada de [`reconciliation`] es hoy su único productor y
    /// carece de consumidor de producción, así que el comportamiento IPC
    /// observable no cambia.
    fn reconciliation_pending() -> Self {
        Self::new(
            "reconciliationPending",
            "La reconciliación de conversaciones interrumpidas está en curso; no se admite una inferencia nueva",
        )
    }

    /// Rechazo de admisión mientras hay una admisión en preparación
    /// (T0.I3.2-C): un ticket de admisión reservado ( [`InferenceManager::reserve_admission`]
    /// ) excluye a las demás admisiones hasta confirmarse o abortarse.
    /// Igual que [`Self::reconciliation_pending`], solo es alcanzable con un
    /// productor de reservas (hoy, el gateway de sesión): el comportamiento
    /// del puente IPC existente no cambia.
    fn admission_pending() -> Self {
        Self::new(
            "admissionPending",
            "Hay una admisión de inferencia en preparación; no se admite otra admisión ni una reconciliación",
        )
    }
}

impl From<EngineError> for ChatIpcError {
    fn from(err: EngineError) -> Self {
        // El código camelCase del dominio pasa tal cual.
        Self {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

impl From<&StoreError> for ChatIpcError {
    fn from(err: &StoreError) -> Self {
        // El input es solo un id: cualquier fallo del store se traduce como
        // perfil inexistente o ilegible.
        Self::invalid_profile(&err.to_string())
    }
}

impl From<StoreError> for ChatIpcError {
    fn from(err: StoreError) -> Self {
        Self::from(&err)
    }
}

/// Resultado clasificado de una cancelación (el motor no confirma; ver
/// [`chat::normalize_finish_reason`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatCancelOutcome {
    /// La petición estaba en curso y se canceló localmente.
    Cancelled,
    /// La petición ya había emitido su evento terminal.
    AlreadyCompleted,
}

/// Respuesta de `basalt_chat_cancel`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCancelResult {
    /// Identificador de la petición cancelada.
    pub request_id: String,
    /// Clasificación del resultado.
    pub outcome: ChatCancelOutcome,
}

/// Uso de tokens tal y como lo reportó el motor; nunca se inventa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatUsageDto {
    /// Tokens de entrada.
    pub prompt_tokens: u64,
    /// Tokens de salida.
    pub completion_tokens: u64,
    /// Total.
    pub total_tokens: u64,
}

impl From<&ChatUsage> for ChatUsageDto {
    fn from(usage: &ChatUsage) -> Self {
        Self {
            prompt_tokens: usage.prompt_tokens,
            completion_tokens: usage.completion_tokens,
            total_tokens: usage.total_tokens,
        }
    }
}

/// Cómo va una herramienta que tarda (T10, fase 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkingDto {
    pub(crate) stage: Stage,
    /// Archivos copiados, o bytes bajados.
    pub done: u64,
    /// Los que hay que copiar; `0` si no se sabe.
    pub total: u64,
}

impl WorkingDto {
    /// Cómo va ahora; si aún no hay nada que contar, preparándose.
    pub(crate) fn of(progress: &Progress) -> Self {
        let (stage, done, total) = progress.now().unwrap_or((Stage::Copying, 0, 0));
        Self { stage, done, total }
    }
}

/// Evento de inferencia hacia el frontend. Un solo tipo serializado para
/// todos los eventos; el discriminante `type` va en camelCase y todos los
/// eventos llevan `requestId`. Los de contenido llevan `index` monótono.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum InferenceEventDto {
    /// Aceptación de la petición: a partir de aquí puede llegar cualquier
    /// otro evento de este `requestId`.
    Started {
        /// Identificador de la petición.
        request_id: String,
        /// Perfil gestionado que atiende la petición.
        profile_id: String,
    },
    /// Metadatos del primer fragmento SSE del motor.
    Meta {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        /// Identificador de la conversación reportado por el motor.
        chat_id: Option<String>,
        /// Modelo que respondió.
        model: Option<String>,
        /// Momento de creación reportado por el motor.
        created: Option<i64>,
    },
    /// Fragmento incremental de texto o de razonamiento. Cada campo es
    /// `Option` y al menos uno está presente (nunca ambos ausentes, nunca
    /// vacío): `text` es el contenido visible del motor y `reasoningContent`
    /// su razonamiento, SIEMPRE por separado y sin mezclar entre sí ni con
    /// la respuesta final (Fase 2.1E.3B.4.1). Un mismo evento puede traer
    /// ambos: se emite un solo evento con los dos campos para conservar el
    /// orden que dio el motor.
    Delta {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        /// Texto incremental del contenido visible.
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// Texto incremental del razonamiento, separado del contenido.
        #[serde(rename = "reasoningContent", skip_serializing_if = "Option::is_none")]
        reasoning_content: Option<String>,
    },
    /// Un paso del modelo con una herramienta (T8, fase 2b): qué, dónde y cómo
    /// acabó, nunca lo que ha leído. Llega al empezar, al acabar y, si su
    /// resultado deja de caber, otra vez.
    Step {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        step: Step,
    },
    /// Una aplicación espera permiso (T9, fase 2c): cuál, para qué y todo lo que se le va
    /// a enviar. La respuesta espera, sin caducar, a que el usuario conteste.
    Permission {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        permission: PermissionDto,
    },
    /// Lo que el modelo va escribiendo para una herramienta (T8, fase 3a): en qué
    /// archivo, cuántas líneas lleva y las últimas. Es solo para verlo: lo que vale
    /// llega con `change`.
    Writing {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        tool: String,
        target: Option<String>,
        lines: u64,
        tail: String,
    },
    /// Cómo va el paso que se está haciendo, si tarda (T10, fase 2): preparar los paquetes
    /// de un proyecto, o bajarlos. `None`: ya no hay nada que contar. Es solo para verlo.
    Working {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        working: Option<WorkingDto>,
    },
    /// Lo que el modelo leerá en lugar de lo más antiguo (T10, fase 2), ya guardado.
    Summary {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        summary: crate::storage::StoredSummary,
    },
    /// Un cambio que propone en un archivo (T8, fase 3a), entero. Si propone otro
    /// en el mismo, llega otra vez con la misma `position`.
    Change {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        change: StoredChange,
    },
    /// Cuánto ha leído el modelo de lo que se le ha enviado, en tokens.
    Reading {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        processed: u64,
        total: u64,
    },
    /// Métricas del motor, solo si las reportó.
    Metrics {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        /// Uso de tokens si el motor lo informó.
        usage: Option<ChatUsageDto>,
        /// Tiempos del motor si los informó.
        timings: Option<ChatTimings>,
    },
    /// Motivo de finalización reportado por el motor (normalizado).
    Finish {
        /// Identificador de la petición.
        request_id: String,
        /// Índice monótono del contenido.
        index: u64,
        /// Motivo: `stop`, `length`, `content_filter` o `error`.
        reason: String,
    },
    /// Respuesta completa en modo no streaming (único evento de contenido).
    Result {
        /// Identificador de la petición.
        request_id: String,
        /// Texto completo (puede ser vacío: respuesta legítima).
        content: String,
        /// Razonamiento del motor, separado del contenido; `null` si el
        /// contrato del motor no lo separó (nunca mezclado con `content`).
        #[serde(rename = "reasoningContent")]
        reasoning_content: Option<String>,
        /// Modelo que respondió.
        model: Option<String>,
        /// Motivo de finalización normalizado.
        finish_reason: Option<String>,
        /// Uso de tokens si el motor lo informó.
        usage: Option<ChatUsageDto>,
    },
    /// Terminal: la inferencia terminó correctamente.
    Completed {
        /// Identificador de la petición.
        request_id: String,
    },
    /// Terminal: la inferencia fue cancelada localmente.
    Cancelled {
        /// Identificador de la petición.
        request_id: String,
    },
    /// Terminal: la inferencia terminó con un error del dominio.
    Failed {
        /// Identificador de la petición.
        request_id: String,
        /// Código de error estable (`httpStatus`, `unreachable`, `timeout`,
        /// `streamAborted`, `streamIncomplete`, `invalidJson`...).
        code: String,
        /// Mensaje legible en español.
        message: String,
    },
    /// Terminal: la conexión con el motor se perdió a mitad de inferencia.
    Disconnected {
        /// Identificador de la petición.
        request_id: String,
    },
}
// ---------------------------------------------------------------------------
// Salida de eventos (inyectable para pruebas)
// ---------------------------------------------------------------------------

/// El receptor cerró su canal.
#[derive(Debug)]
pub(crate) struct SinkClosed;

/// Salida de eventos del worker. Se inyecta para probar el ciclo completo
/// sin una app Tauri real. `pub(crate)` desde T0.I3.2-D para que el harness
/// de pruebas ([`crate::harness`]) pueda inyectar su propio sink; la
/// superficie de producción no cambia (ningún comando IPC lo expone).
pub(crate) trait ChatEventSink: Send + Sync + 'static {
    /// Intenta emitir un evento. `Err(SinkClosed)` si el receptor ya no
    /// acepta eventos: desde ese momento el emisor deja de emitir.
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed>;
}

/// Sink real sobre el [`AppHandle`] de Tauri. La emisión puede fallar si el
/// frontend dejó de escuchar o la app se apaga; se trata como receptor
/// cerrado.
struct TauriSink {
    app: AppHandle,
}

impl ChatEventSink for TauriSink {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        self.app.emit(EVENT_CHANNEL, event).map_err(|_| SinkClosed)
    }
}

/// Resultado de intentar emitir contenido.
enum Emitted {
    /// El evento se envió al canal.
    Sent,
    /// No se envió: el canal estaba cerrado o ya se había emitido el
    /// terminal. Por contrato, todo evento tras el terminal se suprime.
    Suppressed,
}

/// El terminal REAL que el worker de una petición emitió (T0.I3.2-E):
/// evidencia positiva del ciclo de vida, espejo uno a uno de las variantes
/// terminales de [`InferenceEventDto`] y de los estados terminales del
/// almacenamiento ([`crate::storage::MessageStatus`]).
///
/// Se registra EN EL MOMENTO DE LA EMISIÓN (el único chokepoint de
/// [`RequestEmitter::terminal`]) y lo acompaña cuando la petición sale del
/// slot activo ([`InferenceManager::finish`] o el reemplazo por cambio de
/// generación de [`InferenceManager::reserve_admission`]): el terminal puede
/// emitirse antes de que la tarea finalice, y la AUSENCIA de la petición del
/// slot activo no demuestra por sí sola que su worker haya terminado.
///
/// Sólo las peticiones RASTREADAS (las de un turno persistido cuya escritura
/// terminal se espera: están en la lista `unconfirmed` del manager) acumulan
/// evidencia; las admisiones crudas no la necesitan y no la registran (su
/// conjunto crecería sin límite). [`InferenceManager::forget_terminal_write`]
/// la olvida junto con las huellas de exclusión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TerminalOutcome {
    Completed,
    Cancelled,
    Failed,
    Disconnected,
}

/// Código del estado «terminado sin desenlace conocido»: lo ocupa un evento
/// no terminal pasado por error a [`RequestEmitter::terminal`] (camino
/// defensivo: la petición queda terminada como siempre, pero sin evidencia
/// positiva que la respalde).
const TERMINATED_WITHOUT_OUTCOME: u8 = u8::MAX;

impl TerminalOutcome {
    /// Código compacto del desenlace para el campo atómico del emisor.
    fn code(self) -> u8 {
        match self {
            Self::Completed => 1,
            Self::Cancelled => 2,
            Self::Failed => 3,
            Self::Disconnected => 4,
        }
    }

    /// Desenlace a partir de un evento DTO: sólo las variantes terminales.
    fn from_event(event: &InferenceEventDto) -> Option<Self> {
        match event {
            InferenceEventDto::Completed { .. } => Some(Self::Completed),
            InferenceEventDto::Cancelled { .. } => Some(Self::Cancelled),
            InferenceEventDto::Failed { .. } => Some(Self::Failed),
            InferenceEventDto::Disconnected { .. } => Some(Self::Disconnected),
            _ => None,
        }
    }

    /// Desenlace a partir de su código atómico (`None` si la petición está
    /// terminada sin desenlace conocido o aún no termina).
    fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Completed),
            2 => Some(Self::Cancelled),
            3 => Some(Self::Failed),
            4 => Some(Self::Disconnected),
            _ => None,
        }
    }

    /// Nombre estable del desenlace (espejo del nombre serializado del
    /// estado terminal del almacenamiento y del tipo del evento DTO).
    fn name(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Disconnected => "disconnected",
        }
    }
}

/// Emisor por petición con las dos garantías del contrato: exactamente un
/// terminal, y ningún evento tras él. El terminal se reclama con un
/// intercambio atómico; solo quien lo reclama lo emite. El campo atómico
/// codifica a la vez «terminado» y el desenlace REAL emitido (T0.I3.2-E):
/// `0` sin terminar, `1..=4` con desenlace y `TERMINATED_WITHOUT_OUTCOME`
/// terminado sin desenlace conocido (camino defensivo).
///
/// **Entrega diferida del terminal (T0.I3.3-C)**: reclamar el terminal NO lo
/// entrega al sink —el evento queda pendiente en [`pending_terminal`]—; lo
/// entrega [`deliver_pending_terminal`](Self::deliver_pending_terminal) el
/// desmontaje del worker ([`WorkerGuard::drop`]), DESPUÉS de liberar el slot
/// activo y consolidar la evidencia (`finish()`). Así la emisión del
/// terminal deja de confundirse con la finalización efectiva del worker: el
/// consumidor nunca observa un terminal antes de que la exclusión de
/// admisión refleje la verdad (slot liberado + evidencia consolidada), y una
/// nueva admisión posterior a un terminal observado siempre encuentra el
/// estado real.
struct RequestEmitter {
    request_id: String,
    sink: Arc<dyn ChatEventSink>,
    terminated: AtomicU8,
    /// Terminal reclamado pero aún no entregado al sink (T0.I3.3-C): lo
    /// entrega el desmontaje del worker tras `finish()`. `None` si todavía
    /// no se reclama ningún terminal o ya fue entregado.
    pending_terminal: Mutex<Option<InferenceEventDto>>,
}

impl RequestEmitter {
    fn new(request_id: String, sink: Arc<dyn ChatEventSink>) -> Self {
        Self {
            request_id,
            sink,
            terminated: AtomicU8::new(0),
            pending_terminal: Mutex::new(None),
        }
    }

    /// Emite un evento de contenido (no terminal).
    fn content(&self, event: InferenceEventDto) -> Emitted {
        if self.terminated.load(Ordering::Acquire) != 0 {
            return Emitted::Suppressed;
        }
        match self.sink.emit(&event) {
            Ok(()) => Emitted::Sent,
            Err(SinkClosed) => Emitted::Suppressed,
        }
    }

    /// Reclama el terminal si nadie lo ha reclamado todavía: registra el
    /// desenlace REAL en el campo atómico y conserva el evento PENDIENTE de
    /// entrega. Devuelve `true` si esta llamada reclamó el terminal.
    ///
    /// Evidencia positiva (T0.I3.2-E): el desenlace REAL queda registrado en
    /// el campo atómico en este momento, de modo que la evidencia existe
    /// desde la reclamación (y la consulta del manager lee el mismo campo).
    ///
    /// Entrega diferida (T0.I3.3-C): el evento NO se entrega al sink aquí —
    /// queda pendiente—; lo entrega [`deliver_pending_terminal`](Self::
    /// deliver_pending_terminal) el desmontaje del worker, después de
    /// liberar el slot activo y consolidar la evidencia. El consumidor no
    /// observa el terminal antes de la finalización efectiva del worker.
    fn terminal(&self, event: InferenceEventDto) -> bool {
        let code =
            TerminalOutcome::from_event(&event).map_or(TERMINATED_WITHOUT_OUTCOME, |o| o.code());
        if self
            .terminated
            .compare_exchange(0, code, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        if let Ok(mut pending) = self.pending_terminal.lock() {
            *pending = Some(event);
        }
        true
    }

    /// Entrega al sink el terminal reclamado y aún no entregado (T0.I3.3-C).
    /// Lo invoca el desmontaje del worker ([`WorkerGuard::drop`]) DESPUÉS de
    /// liberar el slot activo y consolidar la evidencia: el consumidor solo
    /// observa el terminal cuando la exclusión de admisión ya refleja la
    /// finalización efectiva. Un fallo de entrega (canal cerrado) no deshace
    /// la terminal: la petición queda terminada y la evidencia ya está
    /// registrada (el emisor suprime todo evento posterior).
    fn deliver_pending_terminal(&self) {
        let pending = self
            .pending_terminal
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(event) = pending {
            let _ = self.sink.emit(&event);
        }
    }

    /// Si ya se emitió el terminal (lo consulta `cancel` para clasificar).
    fn is_terminated(&self) -> bool {
        self.terminated.load(Ordering::Acquire) != 0
    }

    /// El desenlace REAL que el emisor registró al emitir su terminal (T0.I3.2-E).
    fn outcome(&self) -> Option<TerminalOutcome> {
        TerminalOutcome::from_code(self.terminated.load(Ordering::Acquire))
    }
}

/// Índice monótono de los eventos de contenido de una petición. Lo usa solo
/// el worker, de forma serial.
struct ContentIndex {
    next: u64,
}

impl ContentIndex {
    fn new() -> Self {
        Self { next: 1 }
    }

    fn next(&mut self) -> u64 {
        let value = self.next;
        self.next += 1;
        value
    }
}

// ---------------------------------------------------------------------------
// Manager de inferencias activas
// ---------------------------------------------------------------------------

/// Registro de una petición en curso.
struct ActiveEntry {
    /// Generación del servicio que atiende (para el reemplazo por cambio de
    /// generación).
    generation: u64,
    /// Cancelación local observada por el worker entre lecturas.
    cancel: Arc<AtomicBool>,
    /// Tarea del worker; cancelarla dropea el futuro HTTP en su punto de
    /// await y cierra el socket aunque estuviera bloqueado leyendo. Se
    /// rellena justo tras el spawn (ver [`InferenceManager::start`]).
    task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    /// El cancel ya clasificó esta petición como `alreadyCompleted` mientras
    /// el guard aún no la desmontaba: el guard no debe volver a registrarla
    /// (una petición se clasifica una sola vez).
    consumed: AtomicBool,
    /// Emisor compartido con la tarea que abortó o con el reemplazo.
    emitter: Arc<RequestEmitter>,
}

/// Una petición terminada, recordada un rato para clasificar cancels.
struct FinishedEntry {
    finished_at: Instant,
}

#[derive(Default)]
struct ManagerState {
    active: Option<ActiveEntry>,
    finished: VecDeque<(String, FinishedEntry)>,
    /// Reserva de reconciliación vigente (T0.I3.2-B): `Some(ticket)` mientras
    /// un consumidor aislado sostiene la exclusión frente a la admisión de
    /// inferencias. El único que la concede y la libera es la primitiva de
    /// [`reconciliation`]; la admisión la lee en la misma sección crítica en
    /// que ocupa el slot activo, de modo que ninguna de las dos operaciones
    /// puede solaparse con la otra (sin TOCTOU).
    reconciliation: Option<u64>,
    /// Contador monótono de tickets de reserva, protegido por este mismo
    /// mutex (nunca se adquiere ninguna otra llave aquí dentro).
    next_reservation: u64,
    /// Admisión reservada pero aún no confirmada (T0.I3.2-C): una petición
    /// cuyo turno ya se reservó (check-and-reserve atómico sobre el estado
    /// real) pero cuyo worker todavía no se ha lanzado. Bloquea tanto a otra
    /// admisión como a la reserva de reconciliación: entre reservar y
    /// confirmar no puede intercalarse nada que fabrique una segunda
    /// inferencia o una reconciliación. `None` cuando no hay ninguna en
    /// preparación.
    pending_admission: Option<PendingAdmission>,
    /// Peticiones cuya escritura terminal en SQLite se ESPERA pero no está
    /// confirmada (T0.I3.2-C): las registra [`InferenceManager::reserve_admission`]
    /// cuando la admisión pertenece a un turno persistido y las olvida
    /// únicamente [`InferenceManager::forget_terminal_write`] (la confirmación
    /// terminal verificada del gateway). A diferencia de `finished`, esta
    /// lista NO la purga el tiempo ni la retira un cancel tardío: una
    /// escritura terminal sin confirmar mantiene la exclusión de
    /// reconciliación hasta su confirmación o hasta que la recuperación la
    /// cierre y el consumidor la confirme. Solo crece con turnos admitidos
    /// por el gateway sin confirmar (acotado por el consumidor, no por el
    /// manager).
    unconfirmed: VecDeque<String>,
    /// Evidencia positiva del terminal REAL emitido por el worker de cada
    /// petición RASTREADA (T0.I3.2-E): `request_id` → desenlace. Se registra
    /// en el momento de la emisión (el campo atómico del emisor) y se
    /// consolida aquí cuando la petición sale del slot activo (`finish()` o
    /// reemplazo por cambio de generación); la consulta la hace
    /// [`InferenceManager::recorded_terminal_outcome`]. La olvida
    /// [`InferenceManager::forget_terminal_write`] junto con las huellas de
    /// exclusión: sólo crece con turnos del gateway sin confirmar/abandonar
    /// (acotado por el consumidor, igual que `unconfirmed`). Las admisiones
    /// crudas NO acumulan evidencia (no la necesitan).
    terminal_outcomes: HashMap<String, TerminalOutcome>,
}

/// Admisión reservada pero aún no confirmada (ver [`ManagerState::pending_admission`]).
/// Solo guarda la identidad de la reserva; el resto del estado vive en su
/// [`AdmissionTicket`] (la credencial de confirmar o abortar).
struct PendingAdmission {
    request_id: String,
}

/// Manager de inferencias: sostiene la única inferencia activa y responde a
/// la cancelación. Vive en el estado de la app Tauri como `Arc` para que la
/// tarea del worker pueda desmontarse a sí misma sin bloquear a los
/// comandos.
pub struct InferenceManager {
    state: Mutex<ManagerState>,
    next_request_id: Mutex<u64>,
    client: Arc<ChatHttpClient>,
}

impl Default for InferenceManager {
    fn default() -> Self {
        Self::new()
    }
}

impl InferenceManager {
    /// Crea el manager con el cliente de inferencia de producción.
    pub fn new() -> Self {
        Self {
            state: Mutex::new(ManagerState::default()),
            next_request_id: Mutex::new(1),
            client: Arc::new(ChatHttpClient::new()),
        }
    }

    /// Inyecta el cliente (los tests usan tiempos cortos).
    pub(crate) fn with_client(client: ChatHttpClient) -> Self {
        Self {
            state: Mutex::new(ManagerState::default()),
            next_request_id: Mutex::new(1),
            client: Arc::new(client),
        }
    }

    /// Identificador único de petición, monótono en la sesión.
    fn new_request_id(&self) -> String {
        let mut guard = self
            .next_request_id
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let value = *guard;
        *guard = value + 1;
        format!("inf-{value}")
    }

    /// Descarta peticiones terminadas fuera de la ventana (o de más).
    fn purge_finished(guard: &mut ManagerState) {
        while let Some((_, entry)) = guard.finished.front() {
            if entry.finished_at.elapsed() >= FINISHED_WINDOW {
                guard.finished.pop_front();
            } else {
                break;
            }
        }
        while guard.finished.len() > FINISHED_MEMORY {
            guard.finished.pop_front();
        }
    }

    /// Reclama la cancelación de una petición. Clasifica el resultado sin
    /// esperar al motor (Basalt no informa de cancelaciones). Idempotente:
    /// un segundo cancel de la misma petición activa devuelve igualmente
    /// `cancelled` (es el mismo resultado), y uno posterior al terminal
    /// devuelve `alreadyCompleted` mientras la petición siga recordada.
    pub fn cancel(&self, request_id: &str) -> Result<ChatCancelResult, ChatIpcError> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::purge_finished(&mut guard);
        if let Some(entry) = &guard.active {
            if entry.emitter.request_id == request_id {
                if entry.emitter.is_terminated() {
                    // El worker ya emitió su terminal pero aún no se
                    // desmontó: el resultado real es "ya terminó". Se marca
                    // como consumida: el guard no la registra (una petición
                    // se clasifica una sola vez) y un segundo cancel recibe
                    // `requestUnknown`, igual que si ya estuviera en la
                    // lista de terminadas.
                    if entry.consumed.swap(true, Ordering::AcqRel) {
                        return Err(ChatIpcError::request_unknown());
                    }
                    return Ok(ChatCancelResult {
                        request_id: request_id.to_string(),
                        outcome: ChatCancelOutcome::AlreadyCompleted,
                    });
                }
                // Flag entre lecturas + cancelación de la tarea (socket al
                // suelo aunque el futuro esté bloqueado en `chunk()`). El
                // terminal `cancelled` lo emite el guard de la tarea al
                // dropearse.
                entry.cancel.store(true, Ordering::Release);
                if let Some(task) = entry
                    .task
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                {
                    task.abort();
                }
                return Ok(ChatCancelResult {
                    request_id: request_id.to_string(),
                    outcome: ChatCancelOutcome::Cancelled,
                });
            }
        }
        if let Some(pos) = guard.finished.iter().position(|(id, _)| id == request_id) {
            guard.finished.remove(pos);
            return Ok(ChatCancelResult {
                request_id: request_id.to_string(),
                outcome: ChatCancelOutcome::AlreadyCompleted,
            });
        }
        Err(ChatIpcError::request_unknown())
    }

    /// Marca una petición como terminada y libera el slot activo si sigue
    /// siendo el suyo. El guard de la tarea la llama en todo camino de
    /// salida, incluidos panic y abort.
    ///
    /// Evidencia positiva (T0.I3.2-E): si la petición era RASTREADA (su
    /// escritura terminal se espera: está en `unconfirmed`) y su emisor
    /// registró un terminal REAL, el desenlace se consolida en
    /// `terminal_outcomes` en esta misma sección crítica en la que sale del
    /// slot activo (sin hueco entre «deja de estar activa» y «deja su
    /// evidencia»). Un worker que murió SIN emitir terminal (pánico, camino
    /// defensivo) no deja evidencia: la ausencia no la fabrica.
    fn finish(&self, request_id: &str) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current_is_mine = guard
            .active
            .as_ref()
            .is_some_and(|entry| entry.emitter.request_id == request_id);
        let (consumed, outcome) = match &guard.active {
            Some(entry) if entry.emitter.request_id == request_id => (
                entry.consumed.load(Ordering::Acquire),
                entry.emitter.outcome(),
            ),
            _ => (false, None),
        };
        if current_is_mine {
            if let Some(outcome) = outcome {
                // Sólo peticiones rastreadas: las crudas no acumulan evidencia.
                if guard.unconfirmed.iter().any(|id| id == request_id) {
                    guard
                        .terminal_outcomes
                        .insert(request_id.to_string(), outcome);
                }
            }
            guard.active = None;
        }
        Self::purge_finished(&mut guard);
        // Si un cancel ya la clasificó (`alreadyCompleted`), el guard no la
        // vuelve a registrar: una petición figura una sola vez.
        if !consumed {
            guard.finished.push_back((
                request_id.to_string(),
                FinishedEntry {
                    finished_at: Instant::now(),
                },
            ));
        }
    }
}
// ---------------------------------------------------------------------------
// Tarea worker
// ---------------------------------------------------------------------------

/// Guard RAII de la tarea del worker: en TODO camino de salida —normal,
/// error, panic o `abort()`— libera el slot activo. Si la cancelación local
/// estaba pedida y el terminal aún no se reclamó (el abort dropea el futuro
/// sin ejecutar código de usuario), reclama él mismo el terminal `cancelled`.
/// Así se mantiene la garantía de terminal único incluso con la tarea
/// abortada a mitad de una lectura bloqueada.
///
/// **Orden del desmontaje (T0.I3.3-C)**: primero la finalización EFECTIVA
/// (`finish()`: libera el slot activo y consolida la evidencia del terminal
/// real) y SOLO DESPUÉS la entrega del terminal al consumidor (diferida por
/// [`RequestEmitter::terminal`]). El consumidor nunca observa un terminal
/// antes de que la exclusión de admisión refleje la finalización efectiva:
/// la emisión de `cancelled` no se confunde con el desmontaje pendiente del
/// worker.
struct WorkerGuard {
    manager: Weak<InferenceManager>,
    request_id: String,
    emitter: Arc<RequestEmitter>,
    cancel: Arc<AtomicBool>,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        if self.cancel.load(Ordering::Acquire) {
            // El terminal de cancelación se RECLAMA aquí (la evidencia real
            // queda registrada en el campo atómico); su entrega al
            // consumidor se difiere hasta que el desmontaje termine
            // (T0.I3.3-C).
            self.emitter.terminal(InferenceEventDto::Cancelled {
                request_id: self.request_id.clone(),
            });
        }
        if let Some(manager) = self.manager.upgrade() {
            // Finalización EFECTIVA primero: libera el slot activo y
            // consolida la evidencia del terminal real (el campo atómico ya
            // registra el desenlace, reclamado por el worker o por este
            // guard).
            manager.finish(&self.request_id);
        }
        // Entrega diferida del terminal (T0.I3.3-C): solo ahora el
        // consumidor puede observarlo, y la exclusión de admisión ya
        // refleja la finalización efectiva del worker.
        self.emitter.deliver_pending_terminal();
    }
}

fn terminal_for_error(emitter: &RequestEmitter, error: &EngineError) {
    match error {
        EngineError::Cancelled => {
            emitter.terminal(InferenceEventDto::Cancelled {
                request_id: emitter.request_id.clone(),
            });
        }
        EngineError::Disconnected => {
            emitter.terminal(InferenceEventDto::Disconnected {
                request_id: emitter.request_id.clone(),
            });
        }
        other => {
            emitter.terminal(InferenceEventDto::Failed {
                request_id: emitter.request_id.clone(),
                code: other.code().to_string(),
                message: other.to_string(),
            });
        }
    }
}

/// Traduce un evento del contrato interno de [`super::chat::ChatStream`] al DTO del
/// frontend. Un `Finish` con métricas emite además su `Metrics`: el motor
/// suele entregar `usage` solo en el último fragmento.
fn emit_stream_event(emitter: &RequestEmitter, index: &mut ContentIndex, event: ChatStreamEvent) {
    let request_id = emitter.request_id.clone();
    match event {
        ChatStreamEvent::Meta { id, model, created } => {
            emitter.content(InferenceEventDto::Meta {
                request_id,
                index: index.next(),
                chat_id: id,
                model,
                created,
            });
        }
        ChatStreamEvent::Delta {
            content,
            reasoning_content,
        } => {
            // Separación estricta (2.1E.3B.4.1): el contenido visible y el
            // razonamiento NUNCA se fusionan. Si el motor trajo ambos en el
            // mismo fragmento, se emite UN solo evento con los dos campos,
            // conservando el orden del canal; si trajo solo uno, el otro se
            // omite (no se inventa ni se representa como vacío).
            let text = content.filter(|value| !value.is_empty());
            let reasoning_content = reasoning_content.filter(|value| !value.is_empty());
            if text.is_some() || reasoning_content.is_some() {
                emitter.content(InferenceEventDto::Delta {
                    request_id,
                    index: index.next(),
                    text,
                    reasoning_content,
                });
            }
        }
        // Solo hay en un turno con herramientas, que los lleva por su cuenta
        // ([`steps`]).
        ChatStreamEvent::ToolCalls { .. } | ChatStreamEvent::Reading { .. } => {}
        ChatStreamEvent::Metrics { usage, timings } => {
            if usage.is_some() || timings.is_some() {
                emitter.content(InferenceEventDto::Metrics {
                    request_id,
                    index: index.next(),
                    usage: usage.as_ref().map(ChatUsageDto::from),
                    timings,
                });
            }
        }
        ChatStreamEvent::Finish {
            finish_reason,
            usage,
            timings,
        } => {
            // El motor siempre trae el motivo en el fragmento final; si no
            // lo trajera se consigna `stop` (el flujo terminó sin error).
            emitter.content(InferenceEventDto::Finish {
                request_id: request_id.clone(),
                index: index.next(),
                reason: finish_reason.unwrap_or_else(|| "stop".to_string()),
            });
            if usage.is_some() || timings.is_some() {
                emitter.content(InferenceEventDto::Metrics {
                    request_id,
                    index: index.next(),
                    usage: usage.as_ref().map(ChatUsageDto::from),
                    timings,
                });
            }
        }
    }
}

/// El motivo del final cuando la respuesta ya no cabe guardada ([`AnswerRoom`]).
const TOO_LONG: &str = "tooLong";

/// Lo que aún cabe guardar de una respuesta: el texto y lo pensado, cada uno hasta
/// [`MAX_CONTENT_CHARS`]. Lo que pasa de ahí la base no lo admite, y se perdería la
/// respuesta entera: antes de llegar se le para, y acaba bien (decisión 139).
struct AnswerRoom {
    text: usize,
    reasoning: usize,
}

impl AnswerRoom {
    fn new() -> Self {
        Self {
            text: MAX_CONTENT_CHARS,
            reasoning: MAX_CONTENT_CHARS,
        }
    }

    /// Deja en `event` lo que cabe. `false` si no cabía todo: hay que acabar.
    fn fit(&mut self, event: &mut ChatStreamEvent) -> bool {
        let ChatStreamEvent::Delta {
            content,
            reasoning_content,
        } = event
        else {
            return true;
        };
        let text = fit_piece(&mut self.text, content);
        let reasoning = fit_piece(&mut self.reasoning, reasoning_content);
        text && reasoning
    }
}

fn fit_piece(left: &mut usize, piece: &mut Option<String>) -> bool {
    let Some(piece) = piece else {
        return true;
    };
    match piece.char_indices().nth(*left) {
        Some((end, _)) => {
            piece.truncate(end);
            *left = 0;
            false
        }
        None => {
            *left -= piece.chars().count();
            true
        }
    }
}

/// Las cifras de una petición, para la memoria en disco.
fn note(watch: Option<&Watch>, event: &ChatStreamEvent) {
    if let Some(watch) = watch
        && let ChatStreamEvent::Metrics { usage, timings }
        | ChatStreamEvent::Finish { usage, timings, .. } = event
    {
        watch.answered(usage.as_ref(), timings.as_ref());
    }
}

async fn run_stream(
    client: Arc<ChatHttpClient>,
    emitter: Arc<RequestEmitter>,
    mut index: ContentIndex,
    port: u16,
    request: ChatRequest,
    watch: Option<&Watch>,
    cancel: Arc<AtomicBool>,
) {
    let mut stream = match client.stream(port, &request, Arc::clone(&cancel)).await {
        Ok(stream) => stream,
        Err(error) => {
            terminal_for_error(&emitter, &error);
            return;
        }
    };
    let mut room = AnswerRoom::new();
    loop {
        match stream.next().await {
            Ok(Some(mut event)) => {
                note(watch, &event);
                let fits = room.fit(&mut event);
                emit_stream_event(&emitter, &mut index, event);
                if !fits {
                    // Al soltar el flujo se cierra la conexión, y el motor para.
                    let end = ChatStreamEvent::Finish {
                        finish_reason: Some(TOO_LONG.to_string()),
                        usage: None,
                        timings: None,
                    };
                    emit_stream_event(&emitter, &mut index, end);
                    emitter.terminal(InferenceEventDto::Completed {
                        request_id: emitter.request_id.clone(),
                    });
                    return;
                }
            }
            Ok(None) => {
                // `Ok(None)` tras `[DONE]`: finalización normal confirmada.
                match stream.end() {
                    ChatStreamEnd::Cancelled => emitter.terminal(InferenceEventDto::Cancelled {
                        request_id: emitter.request_id.clone(),
                    }),
                    _ => emitter.terminal(InferenceEventDto::Completed {
                        request_id: emitter.request_id.clone(),
                    }),
                };
                return;
            }
            Err(error) => {
                terminal_for_error(&emitter, &error);
                return;
            }
        }
    }
}

async fn run_sync(
    client: Arc<ChatHttpClient>,
    emitter: Arc<RequestEmitter>,
    port: u16,
    request: ChatRequest,
) {
    match client.send(port, &request).await {
        Ok(completion) => {
            emitter.content(InferenceEventDto::Result {
                request_id: emitter.request_id.clone(),
                content: completion.content,
                reasoning_content: completion.reasoning_content,
                model: completion.model,
                finish_reason: completion.finish_reason,
                usage: completion.usage.as_ref().map(ChatUsageDto::from),
            });
            emitter.terminal(InferenceEventDto::Completed {
                request_id: emitter.request_id.clone(),
            });
        }
        Err(error) => terminal_for_error(&emitter, &error),
    }
}

// ---------------------------------------------------------------------------
// Registro de la petición y resolución del destino
// ---------------------------------------------------------------------------

/// El único destino posible de una inferencia: el servicio gestionado, ya
/// verificado contra el perfil del store.
#[derive(Debug)]
pub(crate) struct ResolvedTarget {
    pub profile_id: String,
    pub port: u16,
    pub generation: u64,
}

/// Comprueba el triángulo petición ↔ perfil ↔ lanzamiento real. Sin esto, un
/// perfil editado con el motor vivo o un perfil distinto del que corre
/// desviarían la inferencia a un destino no verificado. Separado de
/// [`resolve_managed`] para poder probar todas sus ramas sin procesos.
pub(crate) fn resolve_binding(
    profile_id: &str,
    binding_profile_id: &str,
    binding_port: u16,
    binding_generation: u64,
    stored_port: u16,
) -> Result<ResolvedTarget, ChatIpcError> {
    if profile_id != binding_profile_id {
        return Err(ChatIpcError::profile_not_running(profile_id));
    }
    if stored_port != binding_port {
        // El perfil se editó con el motor vivo: el puerto del lanzamiento ya
        // no es el del perfil.
        return Err(ChatIpcError::generation_changed());
    }
    Ok(ResolvedTarget {
        profile_id: binding_profile_id.to_string(),
        port: binding_port,
        generation: binding_generation,
    })
}

/// Resuelve el destino SOLO desde el servicio gestionado verificado: el
/// perfil pedido debe existir en el store, debe ser el que lanzó el
/// supervisor ([`Supervisor::service_binding`]) y su puerto debe coincidir
/// con el del lanzamiento. Códigos estables: perfil ausente/ilegible →
/// `invalidProfile`; sin servicio → `noManagedService`; perfil distinto del
/// que corre → `profileNotRunning`; puerto divergido → `generationChanged`.
pub(crate) fn resolve_managed(
    supervisor: &Supervisor,
    store: &ProfileStore,
    profile_id: &str,
) -> Result<ResolvedTarget, ChatIpcError> {
    let stored = store.get(profile_id).map_err(ChatIpcError::from)?;
    let binding = supervisor
        .service_binding()
        .ok_or_else(ChatIpcError::no_managed_service)?;
    resolve_binding(
        profile_id,
        &binding.profile_id,
        binding.port,
        binding.generation,
        stored.profile.port,
    )
}

/// Resuelve el destino aceptando LOS DOS motores gestionados (T1.7B-2,
/// decisión 73): la costura de resolución de la ruta protegida. Regla
/// exacta:
///
/// * el perfil pedido vive en el almacén de Basalt → el camino de Basalt
///   BYTE A BYTE (triángulo petición ↔ perfil ↔ lanzamiento real, intacto);
/// * el perfil pedido NO está en el de Basalt pero SÍ en el de Strata (y su
///   puerto coincide con el del lanzamiento vivo) → el destino es ese
///   servicio gestionado de Strata, con el MISMO triángulo de verificación;
/// * si no está en ninguno de los dos pero sí en el de llama.cpp (T7), lo
///   mismo con el suyo;
/// * cualquier otro caso (en ningún almacén, ilegible en ambos, perfil
///   distinto del que corre, puerto divergido, sin servicio) conserva los
///   códigos estables del camino de Basalt.
///
/// Los identificadores de Strata no colisionan con los de Basalt (política
/// de ids + almacenes separados, decisión 73): Basalt se consulta primero y
/// su camino no cambia en ningún caso.
pub(crate) fn resolve_managed_engines(
    supervisor: &Supervisor,
    basalt_store: &ProfileStore,
    strata_store: &super::strata_service::StrataProfileStore,
    llama_store: &super::llama::LlamaProfileStore,
    profile_id: &str,
) -> Result<ResolvedTarget, ChatIpcError> {
    match basalt_store.get(profile_id) {
        // Camino de Basalt: byte a byte el existente.
        Ok(stored) => {
            let binding = supervisor
                .service_binding()
                .ok_or_else(ChatIpcError::no_managed_service)?;
            resolve_binding(
                profile_id,
                &binding.profile_id,
                binding.port,
                binding.generation,
                stored.profile.port,
            )
        }
        // Perfil inexistente en Basalt: puede ser un perfil de Strata
        // (decisión 73). Cualquier OTRO fallo del almacén de Basalt se
        // propaga tal cual (camino byte a byte).
        Err(ref err) if matches!(err, StoreError::ProfileNotFound(_)) => {
            let stored_port = strata_store
                .get(profile_id)
                .map(|stored| stored.profile.port)
                .or_else(|_| {
                    llama_store
                        .get(profile_id)
                        .map(|stored| stored.profile.port)
                });
            match stored_port {
                Ok(stored_port) => {
                    let binding = supervisor
                        .service_binding()
                        .ok_or_else(ChatIpcError::no_managed_service)?;
                    resolve_binding(
                        profile_id,
                        &binding.profile_id,
                        binding.port,
                        binding.generation,
                        stored_port,
                    )
                }
                // Tampoco en los otros (o ilegible): el mismo rechazo que el
                // camino de Basalt daría para un perfil inexistente.
                Err(_) => Err(ChatIpcError::invalid_profile(&err.to_string())),
            }
        }
        Err(ref err) => Err(ChatIpcError::from(err)),
    }
}

/// Consulta la lista **viva** de modelos del motor en el puerto ya verificado
/// por [`resolve_managed`] (Fase 2.1E.3B.5.1). Es la única fuente para
/// resolver el modelo del envío: el frontend nunca aporta una lista válida
/// por sí misma y una lista leída minutos antes puede haber quedado obsoleta
/// (descarga, parada, `asleep`). Errores: los del transporte HTTP tal cual
/// (`unreachable`, `timeout`, `httpStatus`…) y `badStructure` si el cuerpo no
/// es la lista esperada.
pub(crate) async fn query_models(port: u16) -> Result<Vec<EngineModel>, ChatIpcError> {
    let http = LocalHttpClient::new();
    let response = http
        .get_json(port, basalt::MODELS_PATH)
        .await
        .map_err(ChatIpcError::from)?;
    basalt::parse_models(&response.json).map_err(ChatIpcError::from)
}

/// [`query_models`] del motor que lanzó el destino, con lo que el modelo sabe hacer: llama.cpp
/// contesta con otra forma.
pub(crate) async fn query_target_models(
    target: &ResolvedTarget,
) -> Result<Vec<EngineModel>, ChatIpcError> {
    if super::llama::owns(&target.profile_id) {
        return super::llama::live_models(target.port)
            .await
            .map_err(ChatIpcError::from);
    }
    let mut models = query_models(target.port).await?;
    if let Some(props) = super::abilities::props(&LocalHttpClient::new(), target.port).await {
        super::abilities::declare(&mut models, &props, &[]);
    }
    Ok(models)
}

/// Revalida el destino después de la consulta asíncrona de modelos: si el
/// servicio se paró o reinició (otra generación/perfil/puerto) mientras se
/// leía `/v1/models`, el resultado ya no pertenece a esta ejecución y el
/// envío se aborta con el código estable correspondiente. `current` es la
/// vinculación viva del supervisor en el momento de la revalidación
/// (`Some((generación, perfil, puerto))`), desglosada para poder probarse
/// sin procesos reales.
pub(crate) fn recheck_binding(
    target: &ResolvedTarget,
    current: Option<(u64, &str, u16)>,
) -> Result<(), ChatIpcError> {
    let (generation, profile_id, port) = current.ok_or_else(ChatIpcError::no_managed_service)?;
    if generation != target.generation || profile_id != target.profile_id || port != target.port {
        return Err(ChatIpcError::generation_changed());
    }
    Ok(())
}

/// `true` si las modalidades declaradas por el motor admiten chat de texto.
/// `None` = el motor no las reporta: se desconocen, **nunca** se declaran
/// incompatibles (muchas versiones de Basalt no exponen `architecture`).
fn declares_text(modalities: &Option<Vec<String>>) -> bool {
    match modalities {
        None => true,
        Some(list) => list.iter().any(|modality| modality == "text"),
    }
}

/// Compatible con chat según lo declarado: si el motor reporta modalidades,
/// tanto la entrada como la salida deben incluir `text`.
pub(crate) fn chat_compatible(model: &EngineModel) -> bool {
    declares_text(&model.input_modalities) && declares_text(&model.output_modalities)
}

/// Modelo que puede generar **ahora**: cargado (`status.value == "loaded"`)
/// y despierto (`asleep != true`). Un `asleep` ausente se trata como
/// despierto: solo `true` declarado prova que está dormido.
pub(crate) fn model_ready_now(model: &EngineModel) -> bool {
    model.status.as_deref() == Some("loaded") && model.asleep != Some(true)
}

/// Resuelve el identificador real de modelo para la petición HTTP a partir
/// de la lista viva de `/v1/models` (Fase 2.1E.3B.5.1). Reglas:
/// - Elección explícita (`requested` no vacío tras recortar): el id debe
///   existir en la lista viva (`modelNotAvailable`), declarar chat si el
///   motor reporta modalidades (`modelIncompatible`) y estar cargado y
///   despierto (`modelUnavailable`). El frontend no puede imponer un id.
/// - Sin elección: si hay **exactamente un** modelo elegible se usa ese
///   (auto-select honesto); si hay varios se exige elección explícita
///   (`modelSelectionRequired`, el backend no elige por su cuenta); si no
///   hay ninguno, `noModelAvailable` con el motivo real.
pub(crate) fn resolve_model(
    models: &[EngineModel],
    requested: Option<&str>,
) -> Result<String, ChatIpcError> {
    let requested = requested.map(str::trim).filter(|id| !id.is_empty());
    if let Some(id) = requested {
        let model = models
            .iter()
            .find(|model| model.id == id)
            .ok_or_else(|| ChatIpcError::model_not_available(id))?;
        if !chat_compatible(model) {
            return Err(ChatIpcError::model_incompatible(id));
        }
        if !model_ready_now(model) {
            return Err(ChatIpcError::model_unavailable(id));
        }
        return Ok(id.to_string());
    }
    let available: Vec<&EngineModel> = models
        .iter()
        .filter(|model| chat_compatible(model) && model_ready_now(model))
        .collect();
    match available.as_slice() {
        [] => Err(ChatIpcError::no_model_available(models)),
        [only] => Ok(only.id.clone()),
        many => Err(ChatIpcError::model_selection_required(
            &many
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
        )),
    }
}

/// Construye la petición del dominio a partir del input del frontend y del
/// identificador de modelo **ya resuelto** contra la lista viva de
/// `/v1/models` (Fase 2.1E.3B.5.1: aquí ya no existe ningún id fijo). Los
/// límites se validan aquí (con el código `invalidRequest`) antes de tocar
/// la red.
///
/// Contrato nuevo (2.1E.3B.4.1) — con `messages` presente:
/// - Prohibido mezclar con los campos legacy `prompt`/`system` (combinación
///   ambigua → rechazo, nunca "gana" uno en silencio).
/// - Historial no vacío; el último mensaje debe ser `user` (el turno actual
///   ya va incluido, exactamente una vez, al final).
/// - `system` solo admite uno, y solo en la primera posición.
/// - Ningún mensaje con contenido vacío (en blanco).
/// - El número, el tamaño por mensaje y el cuerpo total se validan contra los
///   límites del cliente de inferencia antes de tocar la red.
///
/// Contrato legacy — sin `messages`: `prompt` obligatorio (no vacío) ±
/// `system`, igual que en 3B.3.
pub(crate) fn build_request(
    input: &ChatSendInput,
    model: &str,
) -> Result<ChatRequest, ChatIpcError> {
    let messages = match &input.messages {
        Some(messages) => {
            if input.prompt.is_some() {
                return Err(ChatIpcError::invalid_request(
                    "`prompt` y `messages` no pueden combinarse",
                ));
            }
            if input.system.is_some() {
                return Err(ChatIpcError::invalid_request(
                    "`system` y `messages` no pueden combinarse",
                ));
            }
            if messages.is_empty() {
                return Err(ChatIpcError::invalid_request("el historial está vacío"));
            }
            for (position, message) in messages.iter().enumerate() {
                let has_files = !message.attached.is_empty() || !message.pictures.is_empty();
                if message.content.trim().is_empty() && !has_files {
                    return Err(ChatIpcError::invalid_request(format!(
                        "el mensaje {position} del historial está vacío"
                    )));
                }
                if message.role == ChatRole::System && position != 0 {
                    return Err(ChatIpcError::invalid_request(
                        "`system` solo puede ser el primer mensaje del historial",
                    ));
                }
            }
            if messages.last().expect("no vacío").role != ChatRole::User {
                return Err(ChatIpcError::invalid_request(
                    "el último mensaje del historial debe ser del usuario",
                ));
            }
            messages
                .iter()
                .map(|message| message.clone().into())
                .collect()
        }
        None => {
            let prompt = input.prompt.as_ref().ok_or_else(|| {
                ChatIpcError::invalid_request("falta el mensaje (`prompt` o `messages`)")
            })?;
            if prompt.trim().is_empty() {
                return Err(ChatIpcError::invalid_request("el mensaje está vacío"));
            }
            let mut messages = Vec::new();
            if let Some(system) = input
                .system
                .as_deref()
                .filter(|system| !system.trim().is_empty())
            {
                messages.push(ChatMessage::new(ChatRole::System, system.to_string()));
            }
            messages.push(ChatMessage::new(ChatRole::User, prompt.clone()));
            messages
        }
    };
    let request = ChatRequest {
        model: model.to_string(),
        messages,
        temperature: input.temperature,
        max_tokens: input.max_tokens,
        thinking: input.thinking,
    };
    request.validate()?;
    Ok(request)
}

/// La petición lista para salir hacia un motor de verdad: modelo resuelto,
/// límites comprobados y la conversación recortada a lo que cabe en su contexto
/// ([`context_window`]).
pub(crate) async fn prepare_request(
    target: &ResolvedTarget,
    models: &[EngineModel],
    input: &ChatSendInput,
) -> Result<(ChatRequest, Option<ContextReport>), ChatIpcError> {
    let ready = prepare_request_in(target, models, input, Room::default(), None).await?;
    Ok((ready.request, ready.context))
}

/// Una conversación para resumirla, sin ninguna pregunta detrás: la petición, de qué mensaje
/// es cada uno y lo que le cabe al modelo.
pub(crate) fn request_to_compact(
    models: &[EngineModel],
    model: Option<&str>,
    messages: Vec<ChatMessageInputDto>,
) -> Result<(ChatRequest, Vec<Option<String>>, u64), ChatIpcError> {
    let model = resolve_model(models, model)?;
    let context = models
        .iter()
        .find(|candidate| candidate.id == model)
        .and_then(|found| u64::try_from(found.context_tokens?).ok())
        .filter(|tokens| *tokens > 0)
        .ok_or_else(|| {
            ChatIpcError::new("compactUnknown", "No se sabe cuánto le cabe a este modelo.")
        })?;
    let ids = messages.iter().map(|message| message.id.clone()).collect();
    let messages = messages.into_iter().map(ChatMessage::from).collect();
    let request = ChatRequest {
        model,
        messages,
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    Ok((request, ids, context))
}

/// Una petición lista para salir.
pub(crate) struct Prepared {
    pub request: ChatRequest,
    pub context: Option<ContextReport>,
    /// Lo que hay que resumir antes de contestar.
    pub compaction: Option<compact::Job>,
    /// Los identificadores de sus mensajes, en el mismo orden.
    pub ids: Vec<Option<String>>,
}

/// Los resúmenes que ya tiene una conversación, y dónde se guardan los nuevos (T10, fase 2).
pub(crate) struct Memory {
    pub known: Vec<crate::storage::StoredSummary>,
    pub save: Arc<compact::Save>,
}

/// [`prepare_request`] de un turno con herramientas (T8, fase 2b).
pub(crate) async fn prepare_request_in(
    target: &ResolvedTarget,
    models: &[EngineModel],
    input: &ChatSendInput,
    mut room: Room,
    memory: Option<Memory>,
) -> Result<Prepared, ChatIpcError> {
    let model = resolve_model(models, input.model.as_deref())?;
    let mut request = build_request(input, &model)?;
    let context = models
        .iter()
        .find(|candidate| candidate.id == model)
        .and_then(|found| u64::try_from(found.context_tokens?).ok())
        .filter(|tokens| *tokens > 0);
    let mut ids: Vec<Option<String>> = input
        .messages
        .iter()
        .flatten()
        .map(|message| message.id.clone())
        .collect();
    let Some(context) = context else {
        return Ok(Prepared {
            request,
            context: None,
            compaction: None,
            ids,
        });
    };
    let counter = Some(context_window::Counter::of(target));
    let known = memory.as_ref().map_or(&[][..], |memory| &memory.known);
    if memory.is_some() {
        room.summary = compact::room_for(context);
    }
    let fitted = context_window::fit_in(&mut request, &ids, context, counter, &room, known);
    let (report, left) = fitted.await?;
    // Los que no viajan son siempre los primeros, detrás de las instrucciones.
    let gone = ids.len().saturating_sub(request.messages.len());
    let first = context_window::first_turn(&request.messages);
    if gone > 0 {
        ids.drain(first..first + gone);
    }
    let compaction = memory.zip(left).map(|(memory, left)| compact::Job {
        scribe: compact::Scribe {
            context,
            fields: room.fields,
            save: memory.save,
        },
        left,
    });
    Ok(Prepared {
        request,
        context: Some(report),
        compaction,
        ids,
    })
}

impl InferenceManager {
    /// Acepta y lanza una petición por el puente IPC existente (admisión cruda:
    /// sin turno persistido, así que no se espera escritura terminal).
    /// Garantías: una sola activa por generación (el concurrente se rechaza
    /// con `inferenceActive`); un cambio de generación reemplaza a la activa
    /// emitiendo antes su terminal `cancelled`; el evento `started` se emite
    /// al confirmar la admisión, antes de devolver el `requestId`. Desde
    /// T0.I3.2-C la admisión pasa por el mismo circuito que el gateway de
    /// sesión: reserva atómica ([`Self::reserve_admission`]) + confirmación
    /// ([`AdmissionTicket::commit`]), de modo que una admisión en preparación
    /// excluye a las demás (código `admissionPending`).
    pub fn start(
        self: &Arc<Self>,
        port: u16,
        generation: u64,
        profile_id: &str,
        request: ChatRequest,
        stream: bool,
        sink: Arc<dyn ChatEventSink>,
    ) -> Result<ChatSendAck, ChatIpcError> {
        // Admisión cruda: `terminal_write_expected = false` (ningún turno
        // persistido cuya escritura terminal esperar y confirmar).
        let ticket = self.reserve_admission(generation, false)?;
        ticket.commit(profile_id, port, request, stream, sink)
    }

    /// Reserva la admisión de una inferencia (T0.I3.2-C): comprobación
    /// atómica contra el estado real de inferencias y ocupación de la
    /// reserva, SIN lanzar worker ni emitir evento alguno. El check-and-
    /// reserve ocurre en una única sección crítica del mutex que guarda
    /// `active`/`finished`/`pending_admission`/`unconfirmed`: entre comprobar
    /// y reservar no se intercala nada (sin TOCTOU), y una reserva vigente
    /// excluye a la reconciliación ([`super::reconciliation`]) y a las demás
    /// admisiones.
    ///
    /// Rechazos (estado real, fail-closed): reserva de reconciliación
    /// vigente → `reconciliationPending`; admisión en preparación →
    /// `admissionPending`; activa de la misma generación QUE SIGUE GENERANDO
    /// (terminal sin reclamar) → `inferenceActive`; activa de otra generación
    /// → la reemplaza (cancela, aborta la tarea y reclama su terminal
    /// `cancelled` antes de reservar, igual que el puente histórico).
    ///
    /// Una activa de la MISMA generación cuyo terminal YA fue reclamado no
    /// rechaza (T0.I3.3-C): su worker ya no genera —só su desmontaje queda
    /// pendiente—, así que el slot se recupera en esta misma sección crítica
    /// (con consolidación en línea de su evidencia) y la reserva continúa.
    /// Esto evita que la emisión de un terminal (p. ej. `cancelled` tras una
    /// cancelación) confunda con la disponibilidad para una nueva inferencia.
    ///
    /// `terminal_write_expected`: `true` cuando la admisión pertenece a un
    /// turno persistido (lo decide el consumidor del gateway): la petición
    /// se registra en la lista de escrituras terminales SIN confirmar, que
    /// bloquea la reserva de reconciliación hasta su confirmación
    /// ([`Self::forget_terminal_write`]). Ni el tiempo (ventana de 60 s) ni
    /// un cancel tardío la retiran: sólo la confirmación verificada.
    pub(crate) fn reserve_admission(
        self: &Arc<Self>,
        generation: u64,
        terminal_write_expected: bool,
    ) -> Result<AdmissionTicket, ChatIpcError> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::purge_finished(&mut guard);
        // Exclusión con la reconciliación (T0.I3.2-B): mientras exista una
        // reserva vigente no se admite ninguna inferencia.
        if guard.reconciliation.is_some() {
            return Err(ChatIpcError::reconciliation_pending());
        }
        // Exclusión con admisiones en preparación (T0.I3.2-C): un ticket
        // reservado excluye a las demás admisiones Y a la reconciliación.
        // Sin comparación de generación: una reserva todavía no es nada que
        // reemplazar (no hay worker, ni emisor, ni `started` emitido, ni
        // `requestId` conocido por el consumidor).
        if guard.pending_admission.is_some() {
            return Err(ChatIpcError::admission_pending());
        }
        if let Some(active) = &guard.active {
            if active.generation == generation {
                if !active.emitter.is_terminated() {
                    return Err(ChatIpcError::inference_active());
                }
                // Misma generación pero el worker YA reclamó su terminal
                // (T0.I3.3-C): ya no genera —su desmontaje (`finish()` +
                // entrega diferida del terminal) está en curso o pendiente—.
                // El slot se recupera aquí para que una petición muerta no
                // bloquee una admisión nueva: la evidencia se consolida en
                // línea (mismo patrón que el reemplazo por cambio de
                // generación) y el `finish()` del worker —que corre
                // después— encontrará el slot ya no suyo y NO limpiará la
                // entrada nueva. No hace falta cancelar ni abortar: el
                // terminal ya está reclamado y la tarea termina por sí sola.
                // Una entrada realmente generadora (terminal sin reclamar)
                // sigue rechazando con `inferenceActive`: ninguna
                // inferencia simultánea incompatible.
                let reclaimed_id = active.emitter.request_id.clone();
                if let Some(outcome) = active.emitter.outcome() {
                    if guard.unconfirmed.iter().any(|id| id == &reclaimed_id) {
                        guard.terminal_outcomes.insert(reclaimed_id, outcome);
                    }
                }
                guard.active = None;
                // Continúa hacia la reserva (sin retorno).
            } else {
                // Cambio de generación: se cancela la antigua y su terminal
                // se reclama ANTES de reservar la nueva (el frontend nunca
                // ve dos inferencias vivas del mismo canal). La entrega del
                // terminal se difiere hasta el desmontaje del worker
                // reemplazado (T0.I3.3-C): su `WorkerGuard` la entrega al
                // soltar la tarea.
                active.cancel.store(true, Ordering::Release);
                if let Some(task) = active
                    .task
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                {
                    task.abort();
                }
                let replaced_id = active.emitter.request_id.clone();
                active.emitter.terminal(InferenceEventDto::Cancelled {
                    request_id: replaced_id.clone(),
                });
                // Evidencia positiva (T0.I3.2-E): la petición reemplazada
                // sale del ciclo de vida con su terminal REAL (`cancelled`,
                // reclamado arriba en esta misma sección crítica). Sólo si
                // era rastreada: las admisiones crudas no acumulan evidencia.
                if guard.unconfirmed.iter().any(|id| id == &replaced_id) {
                    guard
                        .terminal_outcomes
                        .insert(replaced_id, TerminalOutcome::Cancelled);
                }
                guard.active = None;
            }
        }
        let request_id = self.new_request_id();
        if terminal_write_expected {
            // Escritura terminal esperada desde la reserva: la exclusión de
            // reconciliación ya la sostiene antes de que exista worker.
            guard.unconfirmed.push_back(request_id.clone());
        }
        guard.pending_admission = Some(PendingAdmission {
            request_id: request_id.clone(),
        });
        Ok(AdmissionTicket {
            manager: Arc::clone(self),
            request_id,
            generation,
            terminal_write_expected,
            spent: false,
        })
    }

    /// Olvida una petición de la ventana de finalizados, de la lista de
    /// escrituras terminales sin confirmar Y de la evidencia positiva de su
    /// terminal (T0.I3.2-C; la tercera huella desde T0.I3.2-E). Es la única
    /// vía que levanta la exclusión de reconciliación de un turno persistido:
    /// la llama el gateway sólo con la escritura terminal verificada (o con
    /// el abandono declarado). Sección crítica corta de `state` (no adquiere
    /// ninguna otra cerradura dentro). Idempotente: olvidar una petición
    /// ausente no tiene efecto.
    pub(crate) fn forget_terminal_write(&self, request_id: &str) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.finished.retain(|(id, _)| id != request_id);
        guard.unconfirmed.retain(|id| id != request_id);
        guard.terminal_outcomes.remove(request_id);
    }

    /// Evidencia positiva del ciclo de vida REAL de una petición (T0.I3.2-E,
    /// revisión de `worker_allows_closure` de I3.2-D): el terminal que el
    /// worker emitió de verdad, o `None` si NO existe evidencia. La ausencia
    /// de la petición del slot activo NO es evidencia: un worker retrasado,
    /// sustituido, cancelado o muerto sin emitir terminal debe dejar huella
    /// positiva antes de que cualquier cierre lo admita.
    ///
    /// - Admisión en preparación (`pending_admission`): todavía no hay worker
    ///   ni terminal posible → `None`.
    /// - Worker activo de ESTA petición: el desenlace que su emisor ya
    ///   registró al emitir (la evidencia existe desde el momento de la
    ///   emisión, aunque la tarea aún no haya finalizado) → si no, `None`
    ///   (cierre prematuro: la inferencia sigue generando).
    /// - Petición que salió del slot activo: el desenlace consolidado por
    ///   [`InferenceManager::finish`] (desmontaje normal/cancelado) o por el
    ///   reemplazo de generación de [`InferenceManager::reserve_admission`].
    /// - Cualquier otro caso (nunca admitida, o worker muerto sin emitir
    ///   terminal): `None`. **La ausencia no es evidencia** (fail-closed):
    ///   el cierre que se apoye en ella se rechaza.
    ///
    /// La ventana de finalizados NO se consulta: ni su expiración de 60 s ni
    /// su eviction prueban nada sobre el terminal (son límite conservador de
    /// CLASIFICACIÓN de cancels, no evidencia de cierre).
    ///
    /// Sección crítica corta de `state` (no adquiere ninguna otra cerradura
    /// dentro). Consulta pura: no modifica estado ni emite eventos.
    pub(crate) fn recorded_terminal_outcome(&self, request_id: &str) -> Option<TerminalOutcome> {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard
            .pending_admission
            .as_ref()
            .is_some_and(|pending| pending.request_id == request_id)
        {
            return None;
        }
        if let Some(outcome) = guard.terminal_outcomes.get(request_id) {
            return Some(*outcome);
        }
        match &guard.active {
            Some(active) if active.emitter.request_id == request_id => active.emitter.outcome(),
            _ => None,
        }
    }

    /// ¿El worker de esta petición sigue GENERANDO (T0.I3.2-E)? Sólo el slot
    /// activo con el terminal aún sin emitir genera: el abandono de la
    /// escritura terminal se rechaza únicamente por este estado, porque
    /// liberar la exclusión mientras la inferencia sigue produciendo sería
    /// una liberación indebida. Un worker que salió del slot (emitió su
    /// terminal o murió sin emitirlo —error real—) ya no genera: el abandono
    /// se admite y la re-lectura de la base decide el desenlace (recuperación
    /// sin bloqueos permanentes).
    ///
    /// Sección crítica corta de `state` (no adquiere ninguna otra cerradura
    /// dentro). Consulta pura: no modifica estado ni emite eventos.
    pub(crate) fn worker_still_generating(&self, request_id: &str) -> bool {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match &guard.active {
            Some(active) if active.emitter.request_id == request_id => {
                active.emitter.outcome().is_none()
            }
            _ => false,
        }
    }

    /// Instantánea de solo lectura del estado del manager (T0.I3.2-D). La
    /// consume el harness de pruebas integrado para verificar la liberación
    /// de recursos tras errores (huellas de exclusión, reservas y workers) y
    /// la evidencia positiva del terminal real de cada turno rastreado
    /// (T0.I3.2-E). NO es una API de consumidor de producción: el contrato
    /// observable del manager son sus eventos y el resultado de sus comandos.
    pub(crate) fn state_snapshot(&self) -> ManagerStateSnapshot {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Orden estable por `requestId` (la inspección no depende del orden
        // interno del mapa).
        let mut terminal_outcomes: Vec<TerminalOutcomeRecord> = guard
            .terminal_outcomes
            .iter()
            .map(|(id, outcome)| TerminalOutcomeRecord {
                request_id: id.clone(),
                outcome: outcome.name(),
            })
            .collect();
        terminal_outcomes.sort_by(|a, b| a.request_id.cmp(&b.request_id));
        ManagerStateSnapshot {
            active_request_id: guard
                .active
                .as_ref()
                .map(|entry| entry.emitter.request_id.clone()),
            pending_admission_request_id: guard
                .pending_admission
                .as_ref()
                .map(|pending| pending.request_id.clone()),
            unconfirmed: guard.unconfirmed.iter().cloned().collect(),
            reconciliation_ticket: guard.reconciliation,
            finished_request_ids: guard.finished.iter().map(|(id, _)| id.clone()).collect(),
            terminal_outcomes,
        }
    }
}

/// Instantánea de solo lectura del estado interno de [`InferenceManager`]
/// (T0.I3.2-D). Ver [`InferenceManager::state_snapshot`]: infraestructura de
/// pruebas, no contrato de producción.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManagerStateSnapshot {
    /// `requestId` del worker activo (si lo hay).
    pub active_request_id: Option<String>,
    /// `requestId` de una admisión en preparación (si la hay).
    pub pending_admission_request_id: Option<String>,
    /// Escrituras terminales esperadas sin confirmar (lista `unconfirmed`).
    pub unconfirmed: Vec<String>,
    /// Ticket de la reserva de reconciliación vigente (si la hay).
    pub reconciliation_ticket: Option<u64>,
    /// Peticiones recordadas en la ventana de finalizados.
    pub finished_request_ids: Vec<String>,
    /// Evidencia positiva del terminal real de cada turno rastreado
    /// (T0.I3.2-E), ordenada por `requestId`.
    pub terminal_outcomes: Vec<TerminalOutcomeRecord>,
}

/// Evidencia positiva registrada para una petición (T0.I3.2-E). Ver
/// [`ManagerStateSnapshot::terminal_outcomes`]: infraestructura de pruebas.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TerminalOutcomeRecord {
    /// Petición rastreada cuya evidencia se registró.
    pub request_id: String,
    /// Desenlace real emitido (nombre estable).
    pub outcome: &'static str,
}

/// Credencial de una admisión reservada (T0.I3.2-C). Dos desenlaces, uno:
/// [`AdmissionTicket::commit`] (confirma: ocupa el slot activo, emite
/// `started` y lanza el worker) o [`AdmissionTicket::abort`] (libera la
/// reserva sin efecto alguno sobre la admisión). Poseer el ticket equivale
/// a autorizar su desenlace (semántica de posesión, igual que
/// [`super::reconciliation::ReconciliationReservation`] y
/// [`crate::authority`]).
///
/// Red de seguridad: si el consumidor olvida ambos desenlaces (pánico en
/// medio, camino de error sin limpieza), el `Drop` aborta la reserva —la
/// exclusión nunca queda colgada y la inferencia no se bloquea para siempre—.
///
/// El ticket sostiene un [`Arc`] del manager; el estado guardado es solo la
/// identidad de la reserva, así que no se forma ciclo de referencias.
pub(crate) struct AdmissionTicket {
    manager: Arc<InferenceManager>,
    request_id: String,
    generation: u64,
    terminal_write_expected: bool,
    /// El ticket ya gastó su reserva (commit o abort explícito): el `Drop`
    /// no debe volver a liberar nada.
    spent: bool,
}

impl std::fmt::Debug for AdmissionTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdmissionTicket")
            .field("request_id", &self.request_id)
            .field("generation", &self.generation)
            .field("terminal_write_expected", &self.terminal_write_expected)
            .finish_non_exhaustive()
    }
}

/// Lo que una respuesta lleva además de la conversación.
#[derive(Default)]
pub(crate) struct Extra {
    pub tools: Option<ToolTurn>,
    /// Lo que hay que resumir antes de contestar.
    pub compaction: Option<compact::Job>,
    /// Guardar en el disco lo leído, y recuperarlo (T12).
    pub memory: Option<Arc<Watch>>,
}

impl AdmissionTicket {
    /// Identificador de la petición reservada.
    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    /// Confirma la admisión reservada: ocupa el slot activo, crea el emisor,
    /// emite `started` y lanza el worker. Garantías heredadas del puente
    /// histórico: el `started` se emite dentro de la confirmación, antes de
    /// devolver el `requestId`, y el spawn va fuera del bloqueo (el worker
    /// puede terminar de inmediato y su guard necesita el mutex libre).
    ///
    /// Fail-closed defensivo: si la reserva ya no es de este ticket (solo el
    /// propio ticket la termina, así que el camino es inalcanzable por
    /// diseño) o el slot activo está ocupado (todas las vías de admisión
    /// están gateadas por `pending_admission`, así que tampoco), la
    /// confirmación rechaza sin emitir nada y libera la reserva.
    pub(crate) fn commit(
        self,
        profile_id: &str,
        port: u16,
        request: ChatRequest,
        stream: bool,
        sink: Arc<dyn ChatEventSink>,
    ) -> Result<ChatSendAck, ChatIpcError> {
        let extra = Extra::default();
        self.commit_with(profile_id, port, request, stream, sink, extra)
    }

    /// [`Self::commit`], con las herramientas que el modelo puede usar (T8, fase
    /// 2b) y lo que haya que resumir antes (T10, fase 2). Sin nada de eso, el worker es
    /// el de siempre.
    pub(crate) fn commit_with(
        mut self,
        profile_id: &str,
        port: u16,
        request: ChatRequest,
        stream: bool,
        sink: Arc<dyn ChatEventSink>,
        extra: Extra,
    ) -> Result<ChatSendAck, ChatIpcError> {
        let manager = Arc::clone(&self.manager);
        let mut guard = manager
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let reservation_mine = guard
            .pending_admission
            .as_ref()
            .is_some_and(|pending| pending.request_id == self.request_id);
        if !reservation_mine {
            self.spent = true;
            return Err(ChatIpcError::request_unknown());
        }
        if let Some(active) = &guard.active {
            // Camino defensivo (inalcanzable por diseño: nada ocupa el slot
            // entre reservar y confirmar porque toda admisión pasa por la
            // reserva). Si llegara a ocurrir, la reserva se libera y el
            // rechazo dice la verdad del estado.
            let error = if active.generation == self.generation {
                ChatIpcError::inference_active()
            } else {
                ChatIpcError::generation_changed()
            };
            guard.pending_admission = None;
            if self.terminal_write_expected {
                guard.unconfirmed.retain(|id| id != &self.request_id);
            }
            self.spent = true;
            return Err(error);
        }
        // Confirmación: la reserva se consume y el slot activo se ocupa en
        // esta misma sección crítica (sin hueco entre comprobar y ocupar).
        guard.pending_admission = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let emitter = Arc::new(RequestEmitter::new(self.request_id.clone(), sink));
        guard.active = Some(ActiveEntry {
            generation: self.generation,
            cancel: Arc::clone(&cancel),
            task: Mutex::new(None),
            consumed: AtomicBool::new(false),
            emitter: Arc::clone(&emitter),
        });
        emitter.content(InferenceEventDto::Started {
            request_id: self.request_id.clone(),
            profile_id: profile_id.to_string(),
        });
        drop(guard);

        let client = Arc::clone(&manager.client);
        let worker_guard = WorkerGuard {
            manager: Arc::downgrade(&manager),
            request_id: self.request_id.clone(),
            emitter: Arc::clone(&emitter),
            cancel: Arc::clone(&cancel),
        };
        let handle = tauri::async_runtime::spawn(async move {
            let _worker_guard = worker_guard;
            // Se suelta antes que el guardián: quien vea acabada la respuesta ya puede guardarla.
            let watch = extra.memory;
            if let Some(watch) = &watch {
                watch.prepare().await;
            }
            let mut request = request;
            let mut index = ContentIndex::new();
            if let Some(job) = extra.compaction {
                let mut line = compact::Line {
                    client: &client,
                    emitter: &emitter,
                    index: &mut index,
                    port,
                    cancel: &cancel,
                };
                // Lo ha detenido el usuario.
                if let Err(error) = job.run(&mut line, &mut request).await {
                    terminal_for_error(&emitter, &error);
                    return;
                }
            }
            if let Some(tools) = extra.tools {
                let watch = watch.clone();
                steps::run(client, emitter, index, port, request, tools, watch, cancel).await;
            } else if stream {
                let watch = watch.as_deref();
                run_stream(client, emitter, index, port, request, watch, cancel).await;
            } else {
                run_sync(client, emitter, port, request).await;
            }
        });

        // Se guarda el handle para poder abortar la tarea. Si la tarea ya
        // terminó (el slot está libre u ocupa otro), el handle se descarta.
        let guard = manager
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = &guard.active {
            if entry.emitter.request_id == self.request_id {
                *entry.task.lock().unwrap_or_else(|p| p.into_inner()) = Some(handle);
            }
        }
        drop(guard);
        self.spent = true;
        Ok(ChatSendAck {
            request_id: self.request_id.clone(),
            context: None,
        })
    }

    /// Aborta la reserva: la libera sin efecto alguno sobre la admisión (no
    /// se emitió ningún evento, no hay worker que cancelar). Si la reserva
    /// esperaba escritura terminal, también se retira de la lista de no
    /// confirmadas: la petición nunca llegó a admitirse. Idempotente por
    /// posesión: un ticket que no sea el de la reserva vigente no toca nada.
    pub(crate) fn abort(mut self) {
        self.release_reservation();
        self.spent = true;
    }

    /// Núcleo de liberación de la reserva (lo usan `abort` y el `Drop`).
    fn release_reservation(&mut self) {
        let mut guard = self
            .manager
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let reservation_mine = guard
            .pending_admission
            .as_ref()
            .is_some_and(|pending| pending.request_id == self.request_id);
        if !reservation_mine {
            return;
        }
        guard.pending_admission = None;
        if self.terminal_write_expected {
            guard.unconfirmed.retain(|id| id != &self.request_id);
        }
    }
}

impl Drop for AdmissionTicket {
    fn drop(&mut self) {
        // Red de seguridad: si `commit`/`abort` no se llamó (o el flujo del
        // consumidor cayó por un camino que no la limpia), la reserva se
        // libera aquí. Solo toca su propia reserva: jamás una ajena.
        if !self.spent {
            self.release_reservation();
        }
    }
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

/// Lanza una inferencia contra el servicio gestionado. Nunca recibe destino:
/// solo el perfil y el contenido (y, desde 2.1E.3B.5.1, el modelo pedido, que
/// se revalida siempre contra la lista viva del motor). Secuencia, en este
/// orden y sin acortar:
/// 1. resolver y validar el destino gestionado contra el store;
/// 2. consultar `/v1/models` **viva** en ese puerto verificado;
/// 3. revalidar que el destino sigue siendo el mismo (el servicio pudo
///    pararse o reiniciar-se mientras se leía la lista);
/// 4. resolver el id real del modelo (auto solo si hay exactamente un
///    elegible; con varios se exige elección);
/// 5. construir la petición y aceptarla.
/// Devuelve el `requestId` con el que el frontend correlaciona los eventos
/// de [`EVENT_CHANNEL`] y puede cancelar.
///
/// T0.I6 — con el modo protegido activo este comando queda RETIRADO
/// (rechazo declarado `protectedModeActive`): la admisión cruda (sin turno
/// persistido ni autoridad de sesión) eludiría las garantías de la ruta
/// protegida, que admite turnos exclusivamente por su gateway. Con la ruta
/// inactiva (predeterminado) el comando conserva su comportamiento íntegro.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn basalt_chat_send(
    app: AppHandle,
    manager: State<'_, Arc<InferenceManager>>,
    supervisor: State<'_, Arc<Supervisor>>,
    store: State<'_, ProfileStore>,
    input: ChatSendInput,
) -> Result<ChatSendAck, ChatIpcError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_chat("basalt_chat_send")?;
    let stream = input.stream;
    let target = resolve_managed(
        supervisor.inner().as_ref(),
        store.inner(),
        &input.profile_id,
    )?;
    let models = query_models(target.port).await?;
    // El supervisor pudo cambiar de ejecución durante la consulta HTTP: se
    // vuelve a leer la vinculación viva y se compara con el destino resuelto.
    let binding = supervisor.inner().service_binding();
    let current = binding.as_ref().map(|binding| {
        (
            binding.generation,
            binding.profile_id.as_str(),
            binding.port,
        )
    });
    recheck_binding(&target, current)?;
    // T6: desde aquí los registros del motor podrían llevar parte del chat
    // (contar sus tokens ya se la enseña).
    supervisor.inner().mark_conversation(target.generation);
    let (request, context) = prepare_request(&target, &models, &input).await?;
    let ack = manager.inner().start(
        target.port,
        target.generation,
        &target.profile_id,
        request,
        stream,
        Arc::new(TauriSink { app }),
    )?;
    Ok(ChatSendAck { context, ..ack })
}

/// Cancela una inferencia en curso. Sincrónico para que su latencia no
/// dependa de la cola de comandos async. La cancelación es local: Basalt no
/// expone un endpoint de cancelación ni confirma las que acepta, así que el
/// resultado (`cancelled` / `alreadyCompleted`) lo fija el backend en el
/// momento. Idempotente mientras la petición siga recordada.
///
/// T0.I6 — con el modo protegido activo este comando queda RETIRADO
/// (rechazo declarado `protectedModeActive`): la cancelación de la ruta
/// protegida pasa por `protected_turn_cancel`, gateada por la autoridad
/// interna (misma política de cancelación local, sin confirmación del
/// motor). Con la ruta inactiva (predeterminado) conserva su comportamiento
/// íntegro.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn basalt_chat_cancel(
    manager: State<'_, Arc<InferenceManager>>,
    request_id: String,
) -> Result<ChatCancelResult, ChatIpcError> {
    #[cfg(not(feature = "experimental-ipc"))]
    crate::protected::ensure_legacy_chat("basalt_chat_cancel")?;
    manager.cancel(&request_id)
}

// Primitiva aislada de coordinación entre la admisión de inferencias y la
// reconciliación de conversaciones interrumpidas (T0.I3.2-B). Sin consumidor
// de producción todavía: su API espera al cableado futuro (I3.2-C), igual que
// el patrón ya usado en `crate::authority` y `storage::guarded`.
//
// `pub` (no `pub(crate)`) desde T0.I3.2-D para que el harness de pruebas
// integrado (`crate::harness`) nombre sus tipos públicos: la superficie
// restante sigue siendo la de siempre (la primitiva no registra IPC).
pub mod reconciliation;

// Capa de coordinación integrada (T0.I3.2-C): autoridad de sesión, admisión
// de inferencias, persistencia y recuperación. Sigue sin consumidor de
// producción: la persistencia no se activa aquí y no se registra ningún
// comando IPC nuevo. Ver el cabecero del módulo.
//
// `pub` (no `pub(crate)`) desde T0.I3.2-D por el mismo motivo del módulo
// anterior: el harness de pruebas necesita nombrar `SessionMutationGateway`,
// `BeginTurnInput`, `RecoveredFinish`, etc. (todos ya `pub` dentro del
// módulo).
pub mod session_gateway;

/// El turno en el que el modelo usa herramientas (T8, fase 2b).
pub(crate) mod compact;
pub(crate) mod language;
pub(crate) mod steps;
pub(crate) use steps::ToolTurn;

#[cfg(test)]
mod tests;
