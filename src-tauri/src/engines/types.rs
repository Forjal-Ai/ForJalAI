//! Tipos del dominio de motores, serializados hacia el frontend.

use super::chat::Thinking;
use crate::ui_text::UiText;
use serde::Serialize;

/// Modelo devuelto por la API `/v1/models` del motor.
///
/// Solo se exponen campos que la API devuelve realmente; todo lo desconocido
/// queda en `None` y la interfaz lo muestra como «no disponible».
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EngineModel {
    pub id: String,
    pub created: Option<i64>,
    /// Autorreporte del servidor (`owned_by`); no verifica la identidad.
    pub owned_by: Option<String>,
    /// Estado declarado por el motor (p. ej. `loaded`); no comprueba que pueda generar.
    pub status: Option<String>,
    pub asleep: Option<bool>,
    /// Contexto en tokens declarado por el motor (`meta.n_ctx`).
    pub context_tokens: Option<i64>,
    /// Modalidades de entrada declaradas por el motor
    /// (`architecture.input_modalities`). `None` = el motor no las reporta:
    /// se desconocen, nunca se interpretan como incompatibilidad.
    pub input_modalities: Option<Vec<String>>,
    /// Modalidades de salida declaradas por el motor
    /// (`architecture.output_modalities`). `None` = no reportadas.
    pub output_modalities: Option<Vec<String>>,
    /// Qué se le puede pedir al pensar, aparte de lo normal (T8, fase 1a).
    /// Vacío = nada, o no se sabe.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub thinking: Vec<Thinking>,
    /// ¿Sabe usar herramientas, según la plantilla que ha cargado el motor (T8,
    /// fase 2b)? `None` = el motor no lo dice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
}

/// Identidad del servidor que responde en el puerto, según lo verificable.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ServerIdentity {
    /// No se pudo consultar `/health` para verificar la identidad.
    NotChecked,
    /// `/health` confirmó `service == "basalt"`.
    Verified,
    /// El servidor respondió pero no se identificó como Basalt.
    Mismatch,
}

/// Resultado de una comprobación de conexión. Nunca representa un error de IPC:
/// los fallos viajan dentro de la estructura para que la interfaz los muestre.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EngineCheckResult {
    /// Motor configurado en la aplicación (lo que el usuario indicó, no lo verificado).
    pub engine: String,
    /// URL real consultada, construida internamente. Vacía si el puerto era inválido.
    pub url: String,
    /// El servidor respondió al menos con una respuesta HTTP.
    pub reachable: bool,
    pub http_status: Option<u16>,
    pub identity: ServerIdentity,
    pub models: Vec<EngineModel>,
    /// Momento de la comprobación (epoch en milisegundos).
    pub checked_at_ms: u64,
    /// Código estable del fallo, si lo hubo (p. ej. `unreachable`).
    pub error_code: Option<String>,
    /// Mensaje legible del fallo, si lo hubo.
    pub error: Option<UiText>,
}
