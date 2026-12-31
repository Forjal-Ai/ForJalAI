//! Tipos de dominio del almacenamiento de conversaciones (Fase 2.1E.3B.6.1).
//!
//! Son el espejo de persistencia de los contratos que el frontend ya maneja
//! (`src/lib/inferenceController.ts`): `TurnPhase` → [`MessageStatus`],
//! `ChatUsageDto`/`ChatTimingsDto` → [`StoredUsage`]/[`StoredTimings`],
//! `ChatIpcErrorDto` → [`StoredError`]. Se definen aquí, y **no se importan**
//! de `engines::chat`, a propósito: la capa de almacenamiento es independiente
//! del motor y del puente IPC (docs/ARCHITECTURE.md decisión 36). La futura
//! capa IPC traduce entre ambos sin que ningún dominio conozca al otro.
//!
//! Reglas de honestidad de datos (proyectadas de la 3B.3–3B.5.2):
//! - Lo que no existió se guarda `NULL`: razonamiento ausente, métricas que
//!   el motor no envió, modelo no informado, error inexistente. Nunca se
//!   rellena ni se estima.
//! - El `request_id` del proceso Rust es metadato opcional de diagnóstico:
//!   **nunca** identificador persistente (lo asigna `ConversationStore`).
//! - El razonamiento se almacena separado del contenido y nunca viaja al
//!   historial del modelo (eso lo decide la capa que construye la petición).
//!
//! Fase 2.1E.3B.6.2 (`storage/ipc.rs`): los tipos de salida exportan
//! Serialize con campos ya en camelCase (contrato IPC de la decisión 37) y
//! los tipos hoja derivan también Deserialize porque los DTO de entrada del
//! IPC los componen.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Identificadores opacos (conversaciones, mensajes): no vacíos, sin
/// caracteres de control y de longitud acotada. El almacén los trata como
/// cadenas exactas y sensibles a mayúsculas; no inventa normalizaciones.
pub const MAX_ID_CHARS: usize = 128;

/// Longitud máxima de un título de conversación (puntos Unicode).
pub const MAX_TITLE_CHARS: usize = 512;

/// Longitud máxima del contenido visible y del razonamiento de un mensaje
/// (puntos Unicode). Un mensaje más largo se declara, no se trunca. Qué parte
/// de la conversación viaja al motor lo decide el contexto del modelo
/// (`engines::context_window`), no este límite.
pub const MAX_CONTENT_CHARS: usize = 262_144;

/// Longitud máxima del contenido (visible o de razonamiento) **parcial** de un
/// mensaje del asistente mientras el turno está en curso. No puede superar el
/// límite del mensaje completo, así que comparten techo: el límite existe
/// porque se declara explícitamente por categoría de escritura, no para
/// permitir un contenido parcial mayor que el final.
pub const MAX_ASSISTANT_PROGRESS_CHARS: usize = MAX_CONTENT_CHARS;

/// Longitud máxima del mensaje de error asociado a un turno (el código del
/// error viaja aparte y se limita a [`MAX_ID_CHARS`]).
pub const MAX_ERROR_MESSAGE_CHARS: usize = 2048;

/// Longitud máxima de los identificadores de modelo/perfil procedentes del
/// motor o del almacén de perfiles (el id de modelo real de Basalt puede ser
/// largo: «Qwen3.8-Flash-Next UD-IQ2_XS»).
pub const MAX_MODEL_ID_CHARS: usize = 256;

/// Longitud máxima de las instrucciones de una conversación (T8, fase 1b).
/// Viajan con cada pregunta y ocupan contexto: en Qwen3.8 27B, 4.000
/// caracteres son unos 1.000 de sus 8.192 tokens.
pub const MAX_INSTRUCTIONS_CHARS: usize = 4_000;

/// Tope de mensajes por conversación. Al motor puede viajar la conversación
/// entera si cabe en su contexto (`MAX_MESSAGES`, `engines::chat`); a los
/// 1.000 mensajes la interfaz lo dice y ofrece seguir en una nueva.
pub const MAX_MESSAGES_PER_CONVERSATION: i64 = 1000;

/// Rol de un mensaje persistido. No existe rol `system`: el prompt de
/// sistema es un atributo de la conversación (espejo de `ConversationDto`
/// del controlador), no un mensaje.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    #[default]
    User,
    Assistant,
}

impl MessageRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            _ => None,
        }
    }
}

/// Estado de inferencia de un mensaje asistente. Espejo exacto de `TurnPhase`
/// (`inferenceController.ts`): los tres primeros no son terminales y los
/// cuatro últimos sí. Los nombres serializados son idénticos en Rust y TS
/// (una sola palabra en minúscula), así que el contrato no depende de la
/// convención de renombrado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageStatus {
    Submitting,
    Streaming,
    Cancelling,
    Completed,
    Cancelled,
    Failed,
    Disconnected,
}

impl MessageStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Submitting => "submitting",
            Self::Streaming => "streaming",
            Self::Cancelling => "cancelling",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Disconnected => "disconnected",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "submitting" => Some(Self::Submitting),
            "streaming" => Some(Self::Streaming),
            "cancelling" => Some(Self::Cancelling),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            "failed" => Some(Self::Failed),
            "disconnected" => Some(Self::Disconnected),
            _ => None,
        }
    }

    /// Un turno cerrado no admite ya transiciones de contenido ni de estado
    /// incompatibles (la única excepción es reafirmar el mismo estado).
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Cancelled | Self::Failed | Self::Disconnected
        )
    }
}

/// Métricas de tokens del motor. Espejo campo a campo de `ChatUsage`
/// (`engines/chat.rs`) sin importarlo: lo que el motor no envió no existe
/// aquí (`NULL` en las tres columnas, o el registro completo ausente).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

/// Métricas de tiempo del motor. Espejo de `ChatTimings`: cada campo existe
/// solo si el motor lo incluyó; `None` nunca se rellena ni se estima.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredTimings {
    pub prompt_ms: Option<f64>,
    pub prompt_per_second: Option<f64>,
    pub prompt_per_token_ms: Option<f64>,
    pub predicted_ms: Option<f64>,
    pub predicted_per_second: Option<f64>,
    pub predicted_per_token_ms: Option<f64>,
}

impl StoredTimings {
    /// true si ningún campo llegó: entonces el registro guarda `NULL` en las
    /// seis columnas en lugar de una fila vacía sin información.
    pub fn is_empty(&self) -> bool {
        self.prompt_ms.is_none()
            && self.prompt_per_second.is_none()
            && self.prompt_per_token_ms.is_none()
            && self.predicted_ms.is_none()
            && self.predicted_per_second.is_none()
            && self.predicted_per_token_ms.is_none()
    }
}

/// Error terminal de un turno. Espejo de `ChatIpcErrorDto`: código estable +
/// mensaje legible. Los turnos sin error lo tienen ausente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredError {
    pub code: String,
    pub message: String,
}

/// Conversación completa tal como se lee del almacén. `system_prompt`,
/// `profile_id` y `model_id` son metadatos cuando proceden: `None` = nunca
/// se informó (no «se eligió ninguno»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationRecord {
    pub id: String,
    pub title: String,
    pub system_prompt: Option<String>,
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Entrada de `create_conversation`. El identificador lo aporta el llamador
/// (estable desde el primer instante) y `create` **no es idempotente**: un
/// `id` repetido es un conflicto declarado, no una actualización.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewConversation {
    pub id: String,
    pub title: String,
    pub system_prompt: Option<String>,
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Resumen para el listado (ordenación determinista: `updated_at_ms`
/// descendente, `id` ascendente como desempate). `message_count` permite a
/// la UI mostrar el tamaño sin cargar los mensajes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub message_count: i64,
}

/// Mensaje persistido. Campos `Option` = columna `NULL` = «no ocurrió / no
/// se informó», nunca «se perdió». `seq` es el orden inequívoco dentro de la
/// conversación (1..=n, asignado por el store bajo transacción): el orden de
/// recuperación es `seq` ascendente, no el reloj (dos mensajes con el mismo
/// `created_at_ms` conservan el orden real de inserción).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRecord {
    pub id: String,
    pub conversation_id: String,
    pub seq: i64,
    pub role: MessageRole,
    pub content: String,
    pub reasoning_content: Option<String>,
    /// `None` solo en mensajes `user` (no tienen turno de inferencia). En
    /// `assistant` siempre hay estado: incluso el parcial más temprano.
    pub status: Option<MessageStatus>,
    /// Metadato de diagnóstico de la petición que lo generó. No es clave ni
    /// identificador: es temporal por diseño (decisiones 30/34).
    pub request_id: Option<String>,
    pub profile_id: Option<String>,
    /// Id **real** del modelo informado por el motor (`meta`/`result`);
    /// `None` = el motor no lo informó.
    pub model_id: Option<String>,
    pub finish_reason: Option<String>,
    pub error: Option<StoredError>,
    pub usage: Option<StoredUsage>,
    pub timings: Option<StoredTimings>,
    pub created_at_ms: i64,
    /// A qué mensaje sigue (T8, fase 1c). No sale del almacén: quien lee recibe
    /// ya la rama que se ve, en orden.
    #[serde(skip)]
    pub parent_id: Option<String>,
    /// Cuántos mensajes anteriores ya no leyó el modelo; `None` = no se sabe.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unread_messages: Option<i64>,
    /// Cuánto se le pidió que pensara (`off`, `deep`); `None` = lo normal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
}

/// Dónde se pone un mensaje nuevo (T8, fase 1c).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Follows {
    /// Detrás del último mensaje que se ve: lo de siempre.
    #[default]
    Visible,
    /// Al principio: es otra versión de la primera pregunta.
    Nothing,
    /// Detrás de ese mensaje, que deja de tener como único camino el que se veía.
    Message(String),
}

/// Entrada de `append_message`. El `seq` lo asigna el store; el `status` es
/// obligatorio en mensajes asistente y **no terminal** (`streaming` si el
/// turno va en vuelo; un turno ya cerrado se persiste con `append_message`
/// + `finish_message`, no naciendo cerrado: un mensaje que nazca cerrado no
/// admitiría las actualizaciones parciales del stream). Debe ausentar el
/// `status` en los mensajes de usuario.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewMessage {
    pub id: String,
    pub role: MessageRole,
    pub content: String,
    pub reasoning_content: Option<String>,
    pub status: Option<MessageStatus>,
    pub request_id: Option<String>,
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    pub created_at_ms: i64,
    pub follows: Follows,
    pub unread_messages: Option<i64>,
    pub thinking: Option<String>,
    /// Solo en una pregunta (T13).
    pub attachments: Vec<super::StoredAttachment>,
}

/// Cierre terminal de un mensaje (`finish_message`). El estado debe ser
/// terminal; sobre un mensaje ya terminal solo se acepta **el mismo** estado
/// (reafirmación idempotente) — cualquier otro es un conflicto declarado.
/// Sin `Eq`: `timings` lleva `f64` (el equality de floats no es congruente y
/// aquí no se compara).
#[derive(Debug, Clone, PartialEq)]
pub struct MessageFinish {
    pub status: MessageStatus,
    pub content: String,
    pub reasoning_content: Option<String>,
    pub request_id: Option<String>,
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    pub finish_reason: Option<String>,
    pub error: Option<StoredError>,
    pub usage: Option<StoredUsage>,
    pub timings: Option<StoredTimings>,
}

/// Progreso parcial de un mensaje del asistente (`save_message_progress`).
///
/// Contracto `None`/`Some`: `None` conserva el valor ya almacenado; `Some` lo
/// sustituye. Solo se acepta sobre un mensaje `assistant` aún no terminal:
/// el contenido de un turno cerrado no se reescribe (el reintento tardero de
/// un stream cancelado no puede corromper un resultado ya persistido).
/// Sin `Eq`: `timings` lleva `f64`.
#[derive(Debug, Clone, PartialEq)]
pub struct MessageProgress {
    pub content: Option<String>,
    pub reasoning_content: Option<String>,
    /// Solo estados no terminales (`completed`/`cancelled`/... se cierran con
    /// `finish_message`).
    pub status: Option<MessageStatus>,
    pub request_id: Option<String>,
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    pub usage: Option<StoredUsage>,
    pub timings: Option<StoredTimings>,
}

/// Conversación con los mensajes de la rama que se ve, en orden (`seq`
/// ascendente).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationWithMessages {
    #[serde(flatten)]
    pub conversation: ConversationRecord,
    pub messages: Vec<MessageRecord>,
    /// Los pasos que dio el modelo en cada respuesta, por su identificador (T8,
    /// fase 2c). Vacío en el Chat.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub steps: BTreeMap<String, Vec<StoredStep>>,
    /// Los cambios que propuso el modelo en cada respuesta, y qué se hizo con ellos
    /// (T8, fase 3c).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub changes: BTreeMap<String, Vec<StoredChange>>,
    /// Los archivos que lleva cada pregunta (T13).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attachments: BTreeMap<String, Vec<super::StoredAttachment>>,
    /// Lo que lee el modelo en lugar de lo más antiguo (T10, fase 2), por orden: vale el
    /// último.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub summaries: Vec<super::StoredSummary>,
    /// Las versiones de cada pregunta que tiene más de una, en el orden en que
    /// se escribieron y contando la que se ve (T8, fase 1c).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, Vec<String>>,
    /// Mensajes de la conversación que están en otras ramas. Cuentan para
    /// [`MAX_MESSAGES_PER_CONVERSATION`].
    #[serde(skip_serializing_if = "is_zero")]
    pub hidden_messages: usize,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

/// Error del almacenamiento. Diferencia **entrada inválida** de **recurso no
/// disponible**, y ambos de los estados de negocio (`NotFound`, `AlreadyExists`,
/// `TerminalConflict`). Los mensajes no exponen rutas del sistema ni contenido
/// de conversaciones: solo identificadores y límites numéricos
/// (los contenidos y el razonamiento no se registran nunca).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    /// Un argumento viola la política (vacío, demasiado largo, carácter de
    /// control, o un `status` incompatible con el rol). Incluye el campo y
    /// el límite aplicable para que el llamante pueda reaccionar sin leer
    /// el texto.
    InvalidInput(String),
    /// No existe la conversación indicada.
    ConversationNotFound(String),
    /// No existe el mensaje indicado.
    MessageNotFound(String),
    /// Ya existe una conversación con ese `id` (la creación no es
    /// idempotente deliberadamente: impediría descubrir errores de
    /// correlación en la capa superior).
    ConversationIdAlreadyExists(String),
    /// Ya existe un mensaje con ese `id` (conflicto, no actualización: para
    /// cambiar un mensaje existen `save_message_progress`/`finish_message`).
    MessageIdAlreadyExists(String),
    /// Un mensaje ya estaba en un estado terminal **distinto** del pedido, o
    /// se intentó modificar contenido de un turno ya cerrado. El estado
    /// anterior queda intacto.
    TerminalConflict {
        message_id: String,
        current: MessageStatus,
        attempted: MessageStatus,
    },
    /// Un texto supera el límite declarado del módulo. No se trunca: se
    /// declara (misma política que `MAX_REQUEST_BYTES`, `engines::chat`).
    TooLarge {
        /// Nombre del límite aplicable (`title`, `content`, `reasoning`, …).
        field: String,
        limit: usize,
    },
    /// La base tiene una versión de esquema futura que esta aplicación no
    /// sabe leer. La base **no se modificó** ni se tocará jamás.
    SchemaVersionFuture { found: i64 },
    /// El archivo existe pero no es una base SQLite válida (o está dañada).
    /// No se elimina ni se recrea: el usuario decide.
    Corrupted,
    /// Hay que pasar la base al esquema nuevo y no cabe la copia que se guarda
    /// antes, o el cambio (T8, fase 1c). La base sigue como estaba.
    UpgradeNoSpace,
    /// Lo mismo, por otro motivo.
    UpgradeFailed,
    /// El archivo no pudo abrirse ni escribirse ahora (permisos, disco, o
    /// otra instancia sosteniendo el bloqueo tras agotar `busy_timeout`). La
    /// operación es reintentable sin riesgo de corruptela.
    Unavailable,
    /// Otro **proceso** tiene tomada en exclusiva la base (bloqueo real del
    /// sistema operativo, fase 2.1E.3B.6.4-D): esta instancia **no abrió** la
    /// base ni la creó ni la modificó. La solución es cerrar la otra
    /// instancia, no reintentar a ciegas.
    ///
    /// Se distingue deliberadamente de [`Self::Unavailable`]: ahí el origen es
    /// la propia base; aquí hay otra instancia trabajando y abrirla también
    /// sería corromper entre dos.
    Occupied,
    /// No se pudo **garantizar** la exclusividad antes de abrir la base (no se
    /// pudo crear/abrir el archivo de bloqueo, el sistema rechazó el bloqueo
    /// por otra razón que la posesión de otro proceso, o la plataforma no
    /// ofrece el mecanismo). Conlleve lo que conlleve, **la base no se abrió**:
    /// sin exclusividad verificada no se afirma autoridad de escritura. El
    /// entero es el código del sistema que lo motivó (`-1` = sin llamada
    /// posible, plataforma sin soporte).
    LockProtectionUnavailable(i32),
}

impl StorageError {
    /// Identificador estable (camelCase) para que la capa IPC futura traduzca
    /// el fallo sin depender del texto (misma política que `StoreError::code`).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "invalidInput",
            Self::ConversationNotFound(_) => "conversationNotFound",
            Self::MessageNotFound(_) => "messageNotFound",
            Self::ConversationIdAlreadyExists(_) => "conversationIdAlreadyExists",
            Self::MessageIdAlreadyExists(_) => "messageIdAlreadyExists",
            Self::TerminalConflict { .. } => "terminalConflict",
            Self::TooLarge { .. } => "tooLarge",
            Self::SchemaVersionFuture { .. } => "incompatibleSchema",
            Self::Corrupted => "corrupted",
            Self::UpgradeNoSpace => "upgradeNoSpace",
            Self::UpgradeFailed => "upgradeFailed",
            Self::Unavailable => "storageUnavailable",
            Self::Occupied => "storageOccupied",
            Self::LockProtectionUnavailable(_) => "storageLockUnavailable",
        }
    }
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::InvalidInput(reason) => format!("El almacenamiento rechazó el dato: {reason}."),
            Self::ConversationNotFound(id) => {
                format!("No existe la conversación «{id}».")
            }
            Self::MessageNotFound(id) => {
                format!("No existe el mensaje «{id}».")
            }
            Self::ConversationIdAlreadyExists(id) => {
                format!("Ya existe una conversación con el identificador «{id}».")
            }
            Self::MessageIdAlreadyExists(id) => {
                format!("Ya existe un mensaje con el identificador «{id}».")
            }
            Self::TerminalConflict {
                message_id,
                current,
                attempted,
            } => format!(
                "El mensaje «{message_id}» ya cerró como «{}» y no puede reabrirse como «{}». \
                 El estado anterior se mantiene intacto.",
                current.as_str(),
                attempted.as_str()
            ),
            Self::TooLarge { field, limit } => format!(
                "El campo «{field}» supera el máximo de {limit} caracteres; no se ha guardado \
                 nada (el contenido no se trunca)."
            ),
            Self::SchemaVersionFuture { found } => format!(
                "La base de conversaciones usa la versión de esquema {found}, que esta versión \
                 de la aplicación no sabe leer. Actualiza la aplicación; la base no se ha tocado."
            ),
            Self::Corrupted => concat!(
                "El archivo de conversaciones existe pero no es una base de datos válida. \
                 No se ha modificado ni eliminado; decide desde la aplicación qué hacer con él."
            )
            .to_string(),
            Self::UpgradeNoSpace => concat!(
                "Hay que actualizar la base de conversaciones y no queda sitio en el disco para \
                 guardar antes una copia. La base no se ha tocado: libera espacio y vuelve a abrir \
                 la aplicación."
            )
            .to_string(),
            Self::UpgradeFailed => concat!(
                "Hay que actualizar la base de conversaciones y no se ha podido guardar antes una \
                 copia, o el cambio ha fallado. La base sigue como estaba."
            )
            .to_string(),
            Self::Unavailable => concat!(
                "El almacenamiento de conversaciones no está disponible ahora mismo (archivo \
                 ocupado o no accesible). Puedes reintentar; ningún dato anterior se perdió."
            )
            .to_string(),
            Self::Occupied => concat!(
                "Otra instancia de la aplicación tiene el almacén de conversaciones abierto en \
                 exclusiva. Ciérrala y vuelve a intentarlo; esta instancia no ha abierto ni \
                 modificado la base."
            )
            .to_string(),
            // El número es un código del sistema, no una ruta ni contenido.
            Self::LockProtectionUnavailable(code) if *code >= 0 => format!(
                "No ha sido posible garantizar la exclusividad sobre el almacén de \
                 conversaciones (bloqueo de archivo rechazado por el sistema, código {code}). \
                 Esta instancia no ha abierto la base para no escribir sin exclusividad; \
                 revisa los permisos del directorio de datos."
            ),
            Self::LockProtectionUnavailable(_) => concat!(
                "Esta plataforma no ofrece un bloqueo de archivo que garantice la exclusividad \
                 sobre el almacén de conversaciones, así que esta instancia no lo ha abierto. \
                 Ningún dato anterior se perdió."
            )
            .to_string(),
        };
        f.write_str(&message)
    }
}

impl std::error::Error for StorageError {}

/// Un proyecto de Programar (T8, fase 2c).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub kind: ProjectKind,
    /// Dónde está, para enseñarla. El modelo no la ve.
    pub path: String,
    pub created_at_ms: i64,
    pub opened_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectKind {
    Folder,
    Zip,
}

impl ProjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Zip => "zip",
        }
    }
}

/// Un cambio que propone el modelo en un archivo, y qué se ha hecho con él (T8,
/// fase 3). Lleva las líneas que cambian: son parte de la respuesta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredChange {
    /// Su número dentro de la respuesta, desde 1.
    pub position: i64,
    /// Ruta dentro del proyecto.
    pub path: String,
    pub state: ChangeState,
    /// El archivo es nuevo.
    pub creates: bool,
    /// Líneas que se ponen y que se quitan.
    pub added: i64,
    pub removed: i64,
    /// Los trozos que cambian, para enseñarlos ([`crate::projects::diff::Hunk`]).
    pub hunks: serde_json::Value,
    /// SHA-256 de cómo queda el archivo: es lo que se acepta al aplicarlo.
    pub result: String,
    /// El archivo cambió después de leerlo el modelo, y esto se ha rehecho sobre lo
    /// que hay ahora.
    pub moved: bool,
    /// SHA-256 de lo que había; `None` si el archivo es nuevo.
    #[serde(skip)]
    pub base: Option<String>,
    /// Qué texto se quita y cuál se pone ([`crate::projects::draft::Edit`]).
    #[serde(skip)]
    pub edits: serde_json::Value,
    /// Carpetas que se crearon al aplicarlo: al deshacer se quitan si están vacías.
    #[serde(skip)]
    pub new_folders: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeState {
    /// Lo propone el modelo y nadie ha decidido.
    Proposed,
    /// El usuario lo ha escrito en el archivo.
    Applied,
    /// El usuario no lo quiere.
    Rejected,
    /// Se aplicó y después se deshizo.
    Undone,
}

impl ChangeState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Applied => "applied",
            Self::Rejected => "rejected",
            Self::Undone => "undone",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Proposed, Self::Applied, Self::Rejected, Self::Undone]
            .into_iter()
            .find(|state| state.as_str() == text)
    }
}

/// Un paso del modelo, tal como se guarda: qué, dónde y cómo acabó. Nunca lo
/// que leyó.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredStep {
    pub position: i64,
    pub source: String,
    pub tool: String,
    pub target: Option<String>,
    pub query: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub first_line: Option<i64>,
    pub last_line: Option<i64>,
    pub total: Option<i64>,
    pub cut: bool,
    pub dropped: bool,
    pub elapsed_ms: Option<i64>,
    /// Lo que se envió a una aplicación, en JSON (T9, fase 2d).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    /// Qué decidió el usuario sobre esa llamada.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
}
