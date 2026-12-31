//! Errores del dominio de motores, con mensajes legibles en lenguaje natural.
//!
//! Los mensajes van dirigidos al usuario final: explican qué ha pasado y qué
//! puede hacer, sin tecnicismos ni trazas de pila. El frontend nunca recibe
//! errores crudos de `reqwest` ni de `serde_json`.

use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};
use std::fmt;

/// Error del dominio de detección de motores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// Puerto fuera del rango utilizable (1024–65535).
    InvalidPort(String),
    /// No hay ningún servidor escuchando en el puerto indicado.
    Unreachable,
    /// El servidor no respondió dentro del tiempo máximo.
    Timeout,
    /// El servidor devolvió una redirección (prohibido en una API local).
    Redirect,
    /// La respuesta supera el tamaño máximo permitido.
    TooLarge,
    /// La API respondió con un código HTTP de error.
    HttpStatus(u16),
    /// El motor rechazó el mensaje y dijo por qué, con sus palabras.
    Rejected { status: u16, reason: String },
    /// La conversación ya no cabe en el contexto con el que arrancó el modelo.
    ContextFull { tokens: u64, limit: u64 },
    /// La pregunta, ella sola con las instrucciones, no deja sitio para
    /// contestar.
    QuestionTooLong { tokens: u64, limit: u64 },
    /// El cuerpo devuelto no es JSON válido.
    InvalidJson,
    /// El JSON es válido pero no tiene la estructura esperada.
    BadStructure,
    /// La petición de inferencia no cumple los límites o requisitos internos
    /// del cliente (Fase 2.1E.3B.1). Nunca se envía al motor una petición así.
    InvalidRequest(String),
    /// La conexión con el motor se rompió a mitad de la respuesta: el flujo de
    /// datos se interrumpió antes de tiempo (Fase 2.1E.3B.2).
    Disconnected,
    /// La generación fue cancelada por la app antes de enviarla o durante la
    /// lectura del flujo (punto de cancelación preparado para la 2.1E.3B.3).
    Cancelled,
    /// El flujo terminó limpiamente pero sin la señal de finalización
    /// documentada del motor (`data: [DONE]`): la respuesta está incompleta
    /// (Fase 2.1E.3B.2).
    StreamIncomplete,
    /// El motor informó de un error en un evento SSE en mitad de la generación
    /// (Fase 2.1E.3B.2). El texto ya recibido es todo lo que hay.
    StreamAborted(String),
    /// Cualquier otro fallo de comunicación no clasificable.
    Other,
}

impl EngineError {
    /// Identificador estable (camelCase) para que la interfaz diferencie el
    /// tipo de fallo sin depender del texto del mensaje.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidPort(_) => "invalidPort",
            Self::Unreachable => "unreachable",
            Self::Timeout => "timeout",
            Self::Redirect => "redirect",
            Self::TooLarge => "tooLarge",
            Self::HttpStatus(_) => "httpStatus",
            Self::Rejected { .. } => "engineRejected",
            Self::ContextFull { .. } => "contextFull",
            Self::QuestionTooLong { .. } => "questionTooLong",
            Self::InvalidJson => "invalidJson",
            Self::BadStructure => "badStructure",
            Self::InvalidRequest(_) => "invalidRequest",
            Self::Disconnected => "disconnected",
            Self::Cancelled => "cancelled",
            Self::StreamIncomplete => "streamIncomplete",
            Self::StreamAborted(_) => "streamAborted",
            Self::Other => "other",
        }
    }
}

impl EngineError {
    /// Texto del error para la interfaz (código y datos; lo redacta el
    /// front). `Display` conserva la frase en español: es la que viaja en los
    /// eventos del chat, cuyo contrato `{code, message}` se guarda con cada
    /// conversación (el front redacta esos errores por su código).
    pub fn text(&self) -> UiText {
        match self {
            Self::InvalidPort(port) => {
                UiText::new("engine.error.invalidPort").text("port", port.clone())
            }
            Self::Unreachable => UiText::new("engine.error.unreachable"),
            Self::Timeout => UiText::new("engine.error.timeout"),
            Self::Redirect => UiText::new("engine.error.redirect"),
            Self::TooLarge => UiText::new("engine.error.tooLarge"),
            Self::HttpStatus(code) => UiText::new("engine.error.httpStatus").int("code", *code),
            Self::InvalidJson => UiText::new("engine.error.invalidJson"),
            Self::BadStructure => UiText::new("engine.error.badStructure"),
            // Errores de una conversación: no salen de una comprobación del
            // motor, así que viajan solo por el contrato del chat.
            Self::InvalidRequest(_)
            | Self::Rejected { .. }
            | Self::ContextFull { .. }
            | Self::QuestionTooLong { .. }
            | Self::Disconnected
            | Self::Cancelled
            | Self::StreamIncomplete
            | Self::StreamAborted(_)
            | Self::Other => UiText::new("engine.error.other"),
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidPort(port) => {
                format!("El puerto «{port}» no es válido. Utiliza un número entre 1024 y 65535.")
            }
            Self::Unreachable => concat!(
                "No se ha encontrado ningún motor en ese puerto. ",
                "Comprueba que el motor está en ejecución y que el puerto es el correcto."
            )
            .to_string(),
            Self::Timeout => concat!(
                "El motor no ha respondido a tiempo. ",
                "Puede estar iniciándose o muy saturado; inténtalo de nuevo."
            )
            .to_string(),
            Self::Redirect => concat!(
                "El servidor ha devuelto una redirección. ",
                "Una API local no debería redirigir, así que la respuesta se ha rechazado."
            )
            .to_string(),
            Self::TooLarge => concat!(
                "La respuesta del servidor es demasiado grande para procesarse con seguridad. ",
                "Se ha descartado para proteger la aplicación."
            )
            .to_string(),
            Self::HttpStatus(code) => {
                format!("La API del motor ha respondido con un error HTTP {code}. ")
            }
            // Solo datos: la frase la pone el front en su idioma.
            Self::Rejected { status, reason } => format!("HTTP {status}: {reason}"),
            Self::StreamAborted(reason) => reason.clone(),
            Self::ContextFull { tokens, limit } | Self::QuestionTooLong { tokens, limit } => {
                format!("{tokens} / {limit} tokens")
            }
            Self::InvalidJson => concat!(
                "La API del motor ha devuelto datos que no son un JSON válido. ",
                "El servidor podría estar averiado o no ser la API esperada."
            )
            .to_string(),
            Self::BadStructure => concat!(
                "La API ha respondido, pero con una estructura inesperada: ",
                "no parece una lista de modelos. Puede que ese servicio no sea Basalt."
            )
            .to_string(),
            Self::InvalidRequest(reason) => {
                format!("La petición de conversación no se ha enviado por seguridad: {reason}.")
            }
            Self::Disconnected => concat!(
                "La conexión con el motor se interrumpió a mitad de la respuesta. ",
                "El texto recibido hasta ese momento es todo lo que hay."
            )
            .to_string(),
            Self::Cancelled => {
                "La generación se ha cancelado. El texto recibido se ha conservado.".to_string()
            }
            Self::StreamIncomplete => concat!(
                "El motor cerró la respuesta sin confirmar la finalización. ",
                "El texto recibido podría estar incompleto."
            )
            .to_string(),
            Self::Other => concat!(
                "No ha sido posible completar la comunicación con el motor. ",
                "Vuelve a intentarlo."
            )
            .to_string(),
        };
        f.write_str(&message)
    }
}

impl std::error::Error for EngineError {}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("engine.error.invalidPort", &[("port", ParamKind::Text)]),
    UiCode::new("engine.error.unreachable", &[]),
    UiCode::new("engine.error.timeout", &[]),
    UiCode::new("engine.error.redirect", &[]),
    UiCode::new("engine.error.tooLarge", &[]),
    UiCode::new("engine.error.httpStatus", &[("code", ParamKind::Int)]),
    UiCode::new("engine.error.invalidJson", &[]),
    UiCode::new("engine.error.badStructure", &[]),
    UiCode::new("engine.error.other", &[]),
];
