//! Operaciones del protocolo del harness (T0.I3.2-D): despacho y handlers.
//!
//! Cada operación delega en el componente de producción que le corresponde
//! (gateway, manager, autoridad, almacenamiento) o en el registro de motores
//! de pruebas. El harness no valida reglas de dominio: las declara el código
//! que ya las tiene (store, autoridad, gateway, manager), y sus rechazos
//! viajan con su código estable original.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::Arc;

use super::protocol::{
    AbandonParams, AppendMessageParams, BeginTurnParams, CancelParams, ConfirmParams,
    EngineSpawnParams, FinishParams, ProgressParams, ReconcileParams,
};
use super::{HarnessState, StdoutSink};
use crate::authority::{SessionAuthority, SessionId};
use crate::engines::chat_ipc::{
    ChatEventSink, InferenceManager, build_request,
    session_gateway::{BeginTurnInput, ReconcileInput, SessionMutationGateway},
};
use crate::storage::{
    StorageState,
    ipc::{NewConversationInputDto, StorageCommandError},
};

/// Rechazo de una operación del protocolo: código estable + mensaje. Los
/// códigos del dominio (almacén, autoridad, gateway, manager) viajan con su
/// `code` original; el harness añade los suyos propios (`invalidParams`,
/// `invalidSession`, `invalidProtocol`, `unknownOp`, `unknownEngine`,
/// `engineIdAlreadyExists`, `harnessUninitialized`, `harnessInternal`).
pub(super) struct OpError {
    pub code: String,
    pub message: String,
}

impl OpError {
    fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<String> for OpError {
    fn from(message: String) -> Self {
        Self::new("harnessInternal", message)
    }
}

/// Referencias a los componentes de la generación viva.
struct Parts<'a> {
    #[allow(dead_code)]
    authority: &'a SessionAuthority,
    manager: &'a InferenceManager,
    storage: &'a StorageState,
    gateway: &'a SessionMutationGateway,
    sink: &'a Arc<StdoutSink>,
}

fn harness_uninitialized() -> OpError {
    OpError::new(
        "harnessUninitialized",
        "El harness no tiene una generación viva (demolición en curso o apagado)",
    )
}

fn storage_op_error(err: StorageCommandError) -> OpError {
    OpError::new(err.code, err.message)
}

fn parse_session(raw: &str) -> Result<SessionId, OpError> {
    raw.parse().map_err(|_| {
        OpError::new(
            "invalidSession",
            "«sessionId» no es una identidad canónica de sesión",
        )
    })
}

fn str_param(params: &Value, name: &str) -> Result<String, OpError> {
    params
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            OpError::new(
                "invalidParams",
                format!("falta el parámetro «{name}» (cadena)"),
            )
        })
}

/// Deserializa el objeto `params` COMPLETO como DTO tipado (los parámetros
/// son el DTO, no un campo dentro).
fn from_whole<T: DeserializeOwned>(params: &Value) -> Result<T, OpError> {
    serde_json::from_value(params.clone()).map_err(|err| {
        OpError::new(
            "invalidParams",
            format!("los parámetros no tienen la forma esperada: {err}"),
        )
    })
}

fn to_value<T: serde::Serialize>(value: &T) -> Result<Value, OpError> {
    serde_json::to_value(value)
        .map_err(|err| OpError::from(format!("serialización de la respuesta: {err}")))
}

impl HarnessState {
    fn parts(&self) -> Result<Parts<'_>, OpError> {
        Ok(Parts {
            authority: self.authority.as_ref().ok_or_else(harness_uninitialized)?,
            manager: self.manager.as_ref().ok_or_else(harness_uninitialized)?,
            storage: self.storage.as_ref().ok_or_else(harness_uninitialized)?,
            gateway: self.gateway.as_ref().ok_or_else(harness_uninitialized)?,
            sink: self.sink.as_ref().ok_or_else(harness_uninitialized)?,
        })
    }

    /// Atiende UNA línea del protocolo y devuelve la línea de respuesta.
    pub(super) fn dispatch_line(&mut self, line: &str) -> Value {
        let parsed: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(err) => {
                return json!({
                    "id": Value::Null,
                    "ok": false,
                    "error": { "code": "invalidProtocol", "message": format!("JSON no legible: {err}") },
                });
            }
        };
        let id = parsed.get("id").cloned().unwrap_or(Value::Null);
        let op = match parsed.get("op").and_then(Value::as_str) {
            Some(op) => op,
            None => {
                return json!({
                    "id": id,
                    "ok": false,
                    "error": { "code": "invalidProtocol", "message": "falta el campo «op»" },
                });
            }
        };
        let params = parsed.get("params").cloned().unwrap_or_else(|| json!({}));
        match self.dispatch(op, &params) {
            Ok(result) => json!({ "id": id, "ok": true, "result": result }),
            Err(err) => json!({
                "id": id,
                "ok": false,
                "error": { "code": err.code, "message": err.message },
            }),
        }
    }

    fn dispatch(&mut self, op: &str, params: &Value) -> Result<Value, OpError> {
        match op {
            "turn.begin" => self.op_begin_turn(params),
            "turn.confirm" => self.op_confirm(params),
            "turn.reconcile" => self.op_reconcile(params),
            "turn.abandon" => self.op_abandon(params),
            "turn.cancel" => self.op_cancel(params),
            "engine.spawn" => self.op_engine_spawn(params),
            "storage.createConversation" => self.op_storage_create(params),
            "storage.getConversation" => self.op_storage_get(params),
            "storage.appendMessage" => self.op_storage_append(params),
            "storage.progress" => self.op_storage_progress(params),
            "storage.finish" => self.op_storage_finish(params),
            "authority.invalidate" => self.op_authority_invalidate(),
            "harness.snapshot" => self.op_snapshot(),
            "harness.reset" => self.op_reset(),
            other => Err(OpError::new(
                "unknownOp",
                format!("Operación desconocida: «{other}»"),
            )),
        }
    }

    // -- turn.begin ---------------------------------------------------------

    /// Admite un turno por el gateway REAL: reserva → persiste → confirma
    /// bajo autoridad, con el puerto resuelto desde el registro interno de
    /// motores (el consumidor nunca aporta puerto: misma regla que producción
    /// con el supervisor verificado). La petición se valida con
    /// `build_request` (límites, roles y orden del historial: el código de
    /// producción, no una copia).
    fn op_begin_turn(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let BeginTurnParams {
            session_id,
            engine_id,
            generation,
            conversation_id,
            user_message,
            assistant_message,
            send_input,
        } = from_whole::<BeginTurnParams>(params)?;
        let session = parse_session(&session_id)?;
        let port = *self.engines.get(&engine_id).ok_or_else(|| {
            OpError::new(
                "unknownEngine",
                format!("el motor «{engine_id}» no existe en esta generación"),
            )
        })?;
        // El harness no consulta `/v1/models` vivo: el modelo lo aporta el
        // consumidor explícitamente (la resolución contra el motor vivo es
        // responsabilidad del puente IPC de producción, ya probada por su
        // propia suite).
        let model = send_input
            .model
            .as_deref()
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .ok_or_else(|| {
                OpError::new(
                    "invalidRequest",
                    "el harness exige un «model» explícito en «sendInput»",
                )
            })?
            .to_string();
        let request = build_request(&send_input, &model)
            .map_err(|err| OpError::new(err.code.clone(), err.message.clone()))?;
        // Coerción en dos pasos: `Arc::clone` con el tipo objetivo ya
        // unificado inferiría el objeto de traits y rechazaría el
        // `Arc` concreto.
        let sink_arc: Arc<StdoutSink> = Arc::clone(parts.sink);
        let dyn_sink: Arc<dyn ChatEventSink> = sink_arc;
        let turn = BeginTurnInput {
            conversation_id: &conversation_id,
            user_message,
            assistant_message,
            port,
            generation,
            profile_id: &send_input.profile_id,
            request,
            stream: send_input.stream,
            sink: dyn_sink,
        };
        match parts.gateway.begin_turn(&session, turn) {
            Ok(ack) => Ok(json!({ "requestId": ack.request_id })),
            Err(err) => Err(OpError::new(err.code(), err.message())),
        }
    }

    // -- turn.confirm ----------------------------------------------------------

    fn op_confirm(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let input: ConfirmParams = from_whole(params)?;
        let session = parse_session(&input.session_id)?;
        let record = parts
            .gateway
            .confirm_terminal_write(
                &session,
                &input.conversation_id,
                &input.request_id,
                &input.message_id,
                input.finish,
            )
            .map_err(|err| OpError::new(err.code(), err.message()))?;
        to_value(&record)
    }

    // -- turn.reconcile --------------------------------------------------------

    fn op_reconcile(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let input: ReconcileParams = from_whole(params)?;
        let session = parse_session(&input.session_id)?;
        let reconciled = parts
            .gateway
            .reconcile_interrupted_turn(
                &session,
                ReconcileInput {
                    conversation_id: &input.conversation_id,
                    message_id: &input.message_id,
                    interrupted_request_id: input.interrupted_request_id.as_deref(),
                    finish: input.outcome,
                },
            )
            .map_err(|err| OpError::new(err.code(), err.message()))?;
        Ok(json!({
            "record": to_value(&reconciled.record)?,
            "written": reconciled.written,
        }))
    }

    // -- turn.abandon ----------------------------------------------------------

    fn op_abandon(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let input: AbandonParams = from_whole(params)?;
        let session = parse_session(&input.session_id)?;
        let abandoned = parts
            .gateway
            .abandon_terminal_write(
                &session,
                &input.request_id,
                &input.conversation_id,
                &input.message_id,
            )
            .map_err(|err| OpError::new(err.code(), err.message()))?;
        Ok(json!({
            "record": to_value(&abandoned.record)?,
            "confirmed": abandoned.confirmed,
        }))
    }

    // -- turn.cancel -----------------------------------------------------------

    fn op_cancel(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let input: CancelParams = from_whole(params)?;
        let result = parts
            .manager
            .cancel(&input.request_id)
            .map_err(|err| OpError::new(err.code.clone(), err.message.clone()))?;
        to_value(&result)
    }

    // -- engine.spawn ----------------------------------------------------------

    fn op_engine_spawn(&mut self, params: &Value) -> Result<Value, OpError> {
        self.parts()?;
        let input: EngineSpawnParams = from_whole(params)?;
        if self.engines.contains_key(&input.engine_id) {
            return Err(OpError::new(
                "engineIdAlreadyExists",
                format!(
                    "el motor «{}» ya existe en esta generación",
                    input.engine_id
                ),
            ));
        }
        let port = super::engine::spawn(input.scenario);
        self.engines.insert(input.engine_id.clone(), port);
        Ok(json!({ "engineId": input.engine_id, "port": port }))
    }

    // -- storage.* (actos del consumidor de pruebas) ---------------------------

    fn op_storage_create(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let input: NewConversationInputDto = from_whole(params)?;
        let record = parts
            .storage
            .conversation_create(input)
            .map_err(storage_op_error)?;
        to_value(&record)
    }

    fn op_storage_get(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let conversation_id = str_param(params, "conversationId")?;
        let conversation = parts
            .storage
            .conversation_get(&conversation_id)
            .map_err(storage_op_error)?;
        match conversation {
            Some(value) => to_value(&value),
            None => Ok(Value::Null),
        }
    }

    fn op_storage_append(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let input: AppendMessageParams = from_whole(params)?;
        let record = parts
            .storage
            .message_append(&input.conversation_id, input.message)
            .map_err(storage_op_error)?;
        to_value(&record)
    }

    fn op_storage_progress(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let input: ProgressParams = from_whole(params)?;
        let record = parts
            .storage
            .message_progress(&input.message_id, input.progress)
            .map_err(storage_op_error)?;
        to_value(&record)
    }

    fn op_storage_finish(&self, params: &Value) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let input: FinishParams = from_whole(params)?;
        let record = parts
            .storage
            .message_finish(&input.message_id, input.finish)
            .map_err(storage_op_error)?;
        to_value(&record)
    }

    // -- autoridad e inspección -------------------------------------------------

    /// Invalidación terminal de la autoridad de la generación vigente (T0.I3.
    /// 1-C): adquisiciones, operaciones protegidas y revocaciones quedan
    /// bloqueadas de forma permanente.
    fn op_authority_invalidate(&self) -> Result<Value, OpError> {
        let parts = self.parts()?;
        parts
            .authority
            .invalidate()
            .map_err(|err| OpError::new(err.code(), err.to_string()))?;
        Ok(json!({}))
    }

    /// Instantánea de solo lectura del manager (verificación de liberación de
    /// recursos y de la evidencia positiva del terminal real, T0.I3.2-E) +
    /// contexto del harness.
    fn op_snapshot(&self) -> Result<Value, OpError> {
        let parts = self.parts()?;
        let snapshot = parts.manager.state_snapshot();
        Ok(json!({
            "epoch": self.epoch,
            "active": snapshot.active_request_id,
            "pendingAdmission": snapshot.pending_admission_request_id,
            "unconfirmed": snapshot.unconfirmed,
            "reconciliationTicket": snapshot.reconciliation_ticket,
            "finished": snapshot.finished_request_ids,
            "terminalOutcomes": snapshot.terminal_outcomes,
            "engines": self.engines.len(),
        }))
    }

    /// Demolición ordenada de la generación vigente y construcción de una
    /// nueva (misma forma que el arranque). El consumidor recibe la nueva
    /// sesión; los identificadores de motor y de petición de la generación
    /// vieja dejan de ser utilizables.
    fn op_reset(&mut self) -> Result<Value, OpError> {
        self.teardown();
        self.build_generation().map_err(OpError::from)?;
        let session_id = self
            .session_id
            .as_ref()
            .expect("la generación construida concede sesión")
            .as_str()
            .to_string();
        Ok(json!({ "sessionId": session_id, "epoch": self.epoch }))
    }
}
