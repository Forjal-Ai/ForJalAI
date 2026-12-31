//! DTOs del protocolo de comunicación de pruebas del harness integrado
//! (T0.I3.2-D).
//!
//! Este módulo NO es contrato de producción: define la forma JSON de los
//! parámetros que el consumidor de pruebas (TypeScript, vía stdio) aporta a
//! cada operación del gateway. Los tipos de dominio de entrada reutilizan los
//! DTOs existentes (`NewMessageInputDto`, `MessageFinishInputDto`,
//! `ChatSendInput`, `RecoveredFinish`…): el protocolo no duplica validaciones,
//! las delega en el código de producción que ya las tiene.
//!
//! Convención: `camelCase` en el cable (heredada de los DTOs existentes),
//! `snake_case` interno de Rust.

use serde::Deserialize;

use crate::engines::chat_ipc::ChatSendInput;
use crate::engines::chat_ipc::session_gateway::RecoveredFinish;
use crate::storage::ipc::{MessageFinishInputDto, MessageProgressInputDto, NewMessageInputDto};

/// Parámetros de `turn.begin`: el par de mensajes del turno + la petición de
/// chat ya construida + la identidad del servicio que atiende. El puerto NO
/// lo aporta el consumidor: lo resuelve el harness desde su registro interno
/// de motores (`engineId`), igual que producción lo deriva del supervisor
/// verificado.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginTurnParams {
    pub session_id: String,
    pub engine_id: String,
    pub generation: u64,
    pub conversation_id: String,
    pub user_message: NewMessageInputDto,
    pub assistant_message: NewMessageInputDto,
    pub send_input: ChatSendInput,
}

/// Parámetros de `turn.confirm`: el par rastreado + el cierre terminal.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmParams {
    pub session_id: String,
    pub conversation_id: String,
    pub request_id: String,
    pub message_id: String,
    pub finish: MessageFinishInputDto,
}

/// Parámetros de `turn.reconcile`: el mensaje interrumpido + el desenlace
/// honesto (sólo el desenlace: la preservación de los datos almacenados es
/// estructural en el gateway).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileParams {
    pub session_id: String,
    pub conversation_id: String,
    pub message_id: String,
    #[serde(default)]
    pub interrupted_request_id: Option<String>,
    pub outcome: RecoveredFinish,
}

/// Parámetros de `turn.abandon`: el par rastreado cuya escritura terminal
/// fallida se declara y no se va a reintentar.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbandonParams {
    pub session_id: String,
    pub request_id: String,
    pub conversation_id: String,
    pub message_id: String,
}

/// Parámetros de `turn.cancel` (cancelación de admisión cruda o de turno:
/// el manager la clasifica sin tocar la base).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelParams {
    pub request_id: String,
}

/// Parámetros de `engine.spawn`: identidad del motor de pruebas + escenario.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSpawnParams {
    pub engine_id: String,
    pub scenario: EngineScenario,
}

/// Parámetros de las operaciones de almacén del harness (siembra, lecturas y
/// escrituras directas que simulan al consumidor/escritor ajeno). El puerto
/// de producción NO expone estas rutas sin autoridad; el harness las usa como
/// actos del propio consumidor de pruebas (ver el cabecero de `harness.rs`).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendMessageParams {
    pub conversation_id: String,
    pub message: NewMessageInputDto,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressParams {
    pub message_id: String,
    pub progress: MessageProgressInputDto,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishParams {
    pub message_id: String,
    pub finish: MessageFinishInputDto,
}

/// Escenario guionizado del motor de pruebas (ver `super::engine`).
#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EngineScenario {
    /// Flujo SSE: meta (opcional) + fragmentos + cierre + `[DONE]`.
    Stream {
        #[serde(default)]
        meta: bool,
        chunks: Vec<EngineChunk>,
        #[serde(default)]
        finish_reason: Option<String>,
        #[serde(default)]
        usage: Option<EngineUsage>,
    },
    /// Flujo SSE que emite los `stall_after` primeros fragmentos y luego se
    /// queda bloqueado (conexión viva sin más datos) hasta que el cliente lo
    /// cierre (cancelación/abort).
    Stall {
        chunks: Vec<EngineChunk>,
        stall_after: usize,
    },
    /// Flujo SSE con un evento de error en mitad del flujo (el worker falla
    /// con `streamAborted`).
    StreamError {
        chunks: Vec<EngineChunk>,
        message: String,
    },
    /// Error HTTP sin SSE, con su explicación (el worker falla con
    /// `engineRejected`).
    Fail { status: u16, message: String },
    /// Finalización no streaming (`stream: false`).
    Completion {
        content: String,
        #[serde(default)]
        reasoning: Option<String>,
        #[serde(default)]
        finish_reason: Option<String>,
        #[serde(default)]
        usage: Option<EngineUsage>,
    },
}

/// Fragmento guionizado de un flujo SSE.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineChunk {
    /// Texto incremental del contenido visible.
    #[serde(default)]
    pub text: Option<String>,
    /// Texto incremental del razonamiento (siempre separado del contenido).
    #[serde(default)]
    pub reasoning: Option<String>,
    /// Retardo previo al fragmento (milisegundos).
    #[serde(default)]
    pub delay_ms: u64,
}

/// Métricas que el motor de pruebas informa (nunca se inventan: sólo viajan
/// si el escenario las incluye).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}
