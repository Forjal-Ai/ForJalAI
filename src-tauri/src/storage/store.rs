//! Acceso a datos de conversaciones sobre SQLite local.
//!
//! El store es el único propietario de la conexión. Va tras un `Mutex` porque
//! el acceso concurrente de varias tareas (varios turnos de chat guardando a
//! la vez) debe serializarse a nivel de aplicación: SQLite gestiona bloqueos
//! entre PROCESOS, pero dos escrituras simultáneas dentro del mismo proceso
//! solo producen ocupación evitable.
//!
//! IMPORTANTE (fase 2.1E.3B.6.4-D): el `Mutex` **no** es exclusividad entre
//! procesos, y `busy_timeout` solo hace esperar. La exclusividad real la
//! impone el sistema operativo mediante [`super::lock::StoreLock`], que el
//! store toma **antes** de abrir la base y conserva mientras vive. Sin ese
//! bloqueo la base no se abre: una segunda instancia de la aplicación queda
//! declarada fuera de juego con un error tipado, en lugar de escribir a la
//! vez sobre el mismo archivo.
//!
//! Este módulo no importa nada de [`super::engines`] ni de
//! [`super::processes`]: espeja los contratos del frontend sin acoplarse a
//! ellos. No registra contenido de conversaciones ni de razonamiento en
//! ningún log: los errores llevan solo identificadores, campos y límites.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use crate::storage::lock::StoreLock;
use crate::storage::schema;
use crate::storage::types::ConversationRecord;
use crate::storage::types::ConversationSummary;
use crate::storage::types::ConversationWithMessages;
use crate::storage::types::Follows;
use crate::storage::types::MAX_ASSISTANT_PROGRESS_CHARS;
use crate::storage::types::MAX_CONTENT_CHARS;
use crate::storage::types::MAX_ERROR_MESSAGE_CHARS;
use crate::storage::types::MAX_ID_CHARS;
use crate::storage::types::MAX_INSTRUCTIONS_CHARS;
use crate::storage::types::MAX_MESSAGES_PER_CONVERSATION;
use crate::storage::types::MAX_MODEL_ID_CHARS;
use crate::storage::types::MAX_TITLE_CHARS;
use crate::storage::types::MessageFinish;
use crate::storage::types::MessageProgress;
use crate::storage::types::MessageRecord;
use crate::storage::types::MessageRole;
use crate::storage::types::MessageStatus;
use crate::storage::types::NewConversation;
use crate::storage::types::NewMessage;
use crate::storage::types::StorageError;
use crate::storage::upgrade;

/// Tiempo de espera por bloqueo por defecto: cubre checkpoints de WAL y el
/// arranque simultáneo de otra ventana de la aplicación sin enmascarar
/// bloqueos reales durante mucho tiempo.
///
/// NO es el mecanismo de exclusividad entre instancias: `busy_timeout` solo
/// hace esperar a SQLite por un bloqueo ya tomado; la exclusividad la impone
/// el sistema operativo en [`super::lock`].
const DEFAULT_BUSY_TIMEOUT_MS: u32 = 5000;

const COLUMNS_CONVERSATION: &str = "id, title, system_prompt, profile_id, model_id, \
    created_at_ms, updated_at_ms";

const COLUMNS_MESSAGE: &str = "id, conversation_id, seq, role, content, reasoning_content, \
    status, request_id, profile_id, model_id, finish_reason, error_code, error_message, \
    prompt_tokens, completion_tokens, total_tokens, prompt_ms, prompt_per_second, \
    prompt_per_token_ms, predicted_ms, predicted_per_second, predicted_per_token_ms, \
    created_at_ms, parent_id, unread_messages, thinking";

/// El último mensaje que se ve de la conversación `?1`; vacío si no tiene.
const VISIBLE_LAST_SQL: &str = "SELECT COALESCE(active_message_id, \
        (SELECT id FROM messages WHERE conversation_id = ?1 ORDER BY seq DESC LIMIT 1)) \
    FROM conversations WHERE id = ?1";

/// Una velocidad guardada (ver [`ConversationStore::list_speed_samples`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SpeedSampleRow {
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    pub tokens_per_second: f64,
    pub completion_tokens: Option<i64>,
    pub created_at_ms: i64,
}

/// Cifras de una respuesta terminada (ver [`ConversationStore::list_answer_metrics`]).
#[derive(Debug, Clone, PartialEq)]
pub struct AnswerMetricsRow {
    pub conversation_id: String,
    pub profile_id: Option<String>,
    pub model_id: Option<String>,
    pub status: MessageStatus,
    pub completion_tokens: Option<i64>,
    pub prompt_ms: Option<f64>,
    pub predicted_ms: Option<f64>,
    pub tokens_per_second: Option<f64>,
    pub created_at_ms: i64,
}

/// Una conversación, sin sus mensajes (ver
/// [`ConversationStore::list_conversation_headers`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationHeaderRow {
    pub id: String,
    pub title: String,
    pub created_at_ms: i64,
    /// Hora de este equipo, `AAAA-MM-DD HH:MM` (la calcula SQLite con el
    /// horario de verano de esa fecha).
    pub created_local: String,
}

/// Consulta de [`ConversationStore::list_answer_metrics`]: solo métricas,
/// nunca `content`, `reasoning_content` ni `error_message`. De una respuesta con
/// pasos no se cuenta lo que tardó en leer: lee varias veces, y no se puede
/// comparar con las del Chat.
pub(crate) const ANSWER_METRICS_SQL: &str = "SELECT conversation_id, profile_id, model_id, status, \
    completion_tokens, \
    CASE WHEN EXISTS (SELECT 1 FROM message_steps WHERE message_id = messages.id) \
        THEN NULL ELSE prompt_ms END, \
    predicted_ms, predicted_per_second, created_at_ms \
    FROM messages WHERE role = 'assistant' \
    AND status IN ('completed', 'cancelled', 'failed', 'disconnected') \
    ORDER BY created_at_ms DESC, id ASC";

/// Capa de persistencia local de conversaciones.
pub struct ConversationStore {
    inner: Mutex<Connection>,
    /// Exclusividad real entre procesos tomada ANTES de abrir la base. Se
    /// conserva mientras el store viva y se suelta al caer: el orden de
    /// campos es obligatorio (`inner` primero), porque los campos se dropean
    /// en orden de declaración y la conexión debe cerrarse **antes** de
    /// liberar el bloqueo. Si fuera al revés, entre la liberación y el cierre
    /// otra instancia podría abrir la misma base teniendo nosotros una
    /// conexión viva.
    ///
    /// Se mantiene sin leerse: su única función es el `Drop`.
    _lock: StoreLock,
}

impl std::fmt::Debug for ConversationStore {
    /// Representación sin contenido: la conexión SQLite no es depurable y las
    /// conversaciones jamás deben aparecer en un volcado de depuración
    /// (privacidad: mismo criterio que los errores del módulo).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConversationStore").finish_non_exhaustive()
    }
}

impl ConversationStore {
    /// Abre (o crea) la base de datos local con los ajustes por defecto.
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        Self::open_with_busy_timeout(path, DEFAULT_BUSY_TIMEOUT_MS)
    }

    /// Abre (o crea) la base con un `busy_timeout` explícito. Los límites y
    /// tiempos del módulo se fijan aquí, no dispersos por el código.
    ///
    /// Orden obligatorio (fase 2.1E.3B.6.4-D): se toma la exclusividad del
    /// sistema operativo ANTES de abrir la base. Así, una segunda instancia no
    /// puede crear ni migrar ni escribir en un archivo que ya está en uso: si
    /// el bloqueo no se consigue, aquí se devuelve el error sin haber tocado
    /// SQLite (el archivo de la base ni se crea). Cualquier fallo posterior a
    /// tomar el bloqueo lo libera al devolver `Err` (el guard cae fuera de
    /// alcance).
    ///
    /// Orden deliberado dentro de la apertura: se lee la versión de esquema
    /// ANTES de escribir nada, para rechazar bases corruptas o de versión
    /// futura sin haber tocado el archivo (incluso activar WAL escribe en la
    /// cabecera). Una base con datos de una versión anterior se copia antes de
    /// cambiarla (T8, fase 1c); si no se puede, no se abre.
    pub fn open_with_busy_timeout(path: &Path, busy_timeout_ms: u32) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|_| StorageError::Unavailable)?;
            }
        }
        // Exclusividad real antes que nada: sin ella no hay autoridad para
        // abrir, crear ni migrar la base.
        let lock = StoreLock::acquire(path)?;
        let conn = Connection::open(path).map_err(|_| StorageError::Unavailable)?;
        schema::configure_connection(&conn, busy_timeout_ms)?;
        let version = schema::read_user_version(&conn)?;
        schema::check_version_supported(version)?;
        schema::enable_wal(&conn)?;
        schema::set_synchronous_normal(&conn)?;
        let copy = if schema::needs_backup(version) {
            Some(upgrade::back_up(&conn, path)?)
        } else {
            None
        };
        if let Err(error) = schema::migrate(&conn) {
            // La base sigue como estaba: la copia no aporta nada, y habría una
            // más cada vez que se abriera la aplicación.
            if let Some(copy) = copy {
                let _ = std::fs::remove_file(copy);
            }
            return Err(error);
        }
        upgrade::prune(&conn, path);
        Ok(Self {
            inner: Mutex::new(conn),
            _lock: lock,
        })
    }

    /// Devuelve la conexión.
    ///
    /// Ante un mutex envenenado (panico previo en otra operación) se continúa
    /// con la conexión interior: `rusqlite::Connection` no deja estados
    /// internos inconsistentes observables a través de ella — cada transacción
    /// se completa o se descarta dentro del propio método. Misma política que
    /// el almacén de manifiestos de motores.
    ///
    /// IMPORTANTE: el método devuelve un guardia del mutex. El mutex NO es
    /// reentrante: antes de volver a llamar a `self.conn()` (p. ej. para
    /// releer el registro recién escrito) debe soltarse el guardia.
    pub(super) fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // ------------------------------------------------------------------
    // Conversaciones
    // ------------------------------------------------------------------

    /// Crea una conversación nueva. **No es idempotente**: el identificador
    /// lo aporta la capa superior y una colisión es un error de correlación,
    /// no un reintento benigno → [`StorageError::ConversationIdAlreadyExists`].
    pub fn create_conversation(
        &self,
        input: NewConversation,
    ) -> Result<ConversationRecord, StorageError> {
        self.create_conversation_in(None, input)
    }

    /// Lo mismo, dentro de un proyecto (T8, fase 2c).
    pub fn create_conversation_in(
        &self,
        project_id: Option<&str>,
        input: NewConversation,
    ) -> Result<ConversationRecord, StorageError> {
        validate_id("conversation id", &input.id)?;
        validate_chars("conversation title", &input.title, MAX_TITLE_CHARS)?;
        validate_optional_chars(
            "system prompt",
            input.system_prompt.as_deref(),
            MAX_INSTRUCTIONS_CHARS,
        )?;
        validate_optional_chars("profile id", input.profile_id.as_deref(), MAX_ID_CHARS)?;
        validate_optional_chars("model id", input.model_id.as_deref(), MAX_MODEL_ID_CHARS)?;
        self.conn()
            .execute(
                "INSERT INTO conversations (id, title, system_prompt, profile_id, model_id, \
                    created_at_ms, updated_at_ms, project_id) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    &input.id,
                    &input.title,
                    &input.system_prompt,
                    &input.profile_id,
                    &input.model_id,
                    input.created_at_ms,
                    input.updated_at_ms,
                    project_id,
                ],
            )
            .map_err(|err| {
                // `id` es `TEXT PRIMARY KEY`: SQLite reporta el conflicto con
                // el subtipo PRIMARYKEY, no UNIQUE (comprobado con pruebas).
                match extended_constraint_code(&err) {
                    Some(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE)
                    | Some(rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY) => {
                        StorageError::ConversationIdAlreadyExists(input.id.clone())
                    }
                    _ => map_db_error(&err),
                }
            })?;
        self.get_conversation(&input.id)?.ok_or_else(|| {
            StorageError::InvalidInput("conversacion creada pero ausente en la base".to_string())
        })
    }

    /// Lista las conversaciones del Chat en el orden de presentación:
    /// `updated_at_ms` descendente con `id` ascendente como desempate
    /// determinista (dos bases con el mismo contenido listan igual).
    ///
    /// `message_count` se calcula en la propia consulta (subconsulta escalar):
    /// SQLite no permite columnas generadas con subconsulta, y un contador
    /// almacenado sería un estado derivado con capacidad de desincronizarse.
    /// Así el conteo siempre coincide con los mensajes reales.
    pub fn list_conversations(&self) -> Result<Vec<ConversationSummary>, StorageError> {
        self.list_conversations_of(None)
    }

    /// Las de un proyecto o, sin él, las del Chat: nunca se mezclan.
    pub fn list_conversations_of(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<ConversationSummary>, StorageError> {
        let sql = "SELECT c.id, c.title, c.created_at_ms, c.updated_at_ms, \
                    (SELECT COUNT(*) FROM messages m WHERE m.conversation_id = c.id) \
                   FROM conversations c WHERE c.project_id IS ?1 \
                   ORDER BY c.updated_at_ms DESC, c.id ASC";
        let conn = self.conn();
        let mut stmt = conn.prepare(sql).map_err(|err| map_db_error(&err))?;
        let rows = stmt
            .query_map(params![project_id], |row| {
                Ok(ConversationSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    created_at_ms: row.get(2)?,
                    updated_at_ms: row.get(3)?,
                    message_count: row.get(4)?,
                })
            })
            .map_err(|err| map_db_error(&err))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|err| map_db_error(&err))?);
        }
        Ok(result)
    }

    pub fn get_conversation(&self, id: &str) -> Result<Option<ConversationRecord>, StorageError> {
        validate_id("conversation id", id)?;
        let sql = format!("SELECT {COLUMNS_CONVERSATION} FROM conversations WHERE id = ?1");
        let row = self
            .conn()
            .query_row(&sql, params![id], row_to_conversation)
            .optional()
            .map_err(|err| map_db_error(&err))?;
        Ok(row)
    }

    /// La conversación con los mensajes de la rama que se ve, en orden (`seq`
    /// ascendente), y las versiones que tiene cada una de sus preguntas.
    /// `Ok(None)` si no existe.
    pub fn get_conversation_with_messages(
        &self,
        id: &str,
    ) -> Result<Option<ConversationWithMessages>, StorageError> {
        let Some(conversation) = self.get_conversation(id)? else {
            return Ok(None);
        };
        let last: Option<String> = self
            .conn()
            .query_row(VISIBLE_LAST_SQL, params![id], |row| row.get(0))
            .map_err(|err| map_db_error(&err))?;
        let all = self.list_messages(id)?;

        // De la última hacia atrás, cada una a la que sigue. Una base dañada
        // que diera vueltas se corta sola: nadie entra dos veces.
        let by_id: BTreeMap<&str, &MessageRecord> = all
            .iter()
            .map(|message| (message.id.as_str(), message))
            .collect();
        let mut seen = BTreeSet::new();
        let mut next = last.as_deref();
        while let Some(message) = next.and_then(|id| by_id.get(id)) {
            if !seen.insert(message.id.clone()) {
                break;
            }
            next = message.parent_id.as_deref();
        }

        let mut siblings: BTreeMap<Option<&str>, Vec<&str>> = BTreeMap::new();
        for question in all.iter().filter(|m| m.role == MessageRole::User) {
            siblings
                .entry(question.parent_id.as_deref())
                .or_default()
                .push(&question.id);
        }
        let versions = siblings
            .into_values()
            .filter(|ids| ids.len() > 1)
            .filter_map(|ids| {
                let shown = ids.iter().find(|id| seen.contains(**id))?;
                Some((
                    (*shown).to_string(),
                    ids.iter().map(|id| (*id).to_string()).collect(),
                ))
            })
            .collect();

        let hidden_messages = all.len() - seen.len();
        let mut steps = self.steps_of(id)?;
        steps.retain(|message, _| seen.contains(message));
        let mut changes = self.changes_of(id)?;
        changes.retain(|message, _| seen.contains(message));
        let mut attachments = self.attachments_of(id)?;
        attachments.retain(|message, _| seen.contains(message));
        let mut summaries = self.summaries_of(id)?;
        summaries.retain(|summary| seen.contains(&summary.message_id));
        Ok(Some(ConversationWithMessages {
            steps,
            changes,
            attachments,
            summaries,
            conversation,
            messages: all
                .into_iter()
                .filter(|message| seen.contains(&message.id))
                .collect(),
            versions,
            hidden_messages,
        }))
    }

    /// Pone a la vista la rama que pasa por ese mensaje, hasta el último que se
    /// escribió en ella (T8, fase 1c). No es actividad de chat: no reordena la
    /// lista.
    pub fn show_version(
        &self,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<(), StorageError> {
        validate_id("conversation id", conversation_id)?;
        validate_id("message id", message_id)?;
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT id, parent_id FROM messages WHERE conversation_id = ?1 ORDER BY seq")
            .map_err(|err| map_db_error(&err))?;
        let rows = stmt
            .query_map(params![conversation_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .map_err(|err| map_db_error(&err))?;
        // Lo que cuelga de un mensaje se escribió siempre después que él.
        let mut below = BTreeSet::new();
        let mut last = None;
        for row in rows {
            let (id, parent) = row.map_err(|err| map_db_error(&err))?;
            if id == message_id || parent.is_some_and(|parent| below.contains(&parent)) {
                below.insert(id.clone());
                last = Some(id);
            }
        }
        let last = last.ok_or_else(|| StorageError::MessageNotFound(message_id.to_string()))?;
        conn.execute(
            "UPDATE conversations SET active_message_id = ?1 WHERE id = ?2",
            params![last, conversation_id],
        )
        .map_err(|err| map_db_error(&err))?;
        Ok(())
    }

    /// Cuántos mensajes hay antes de ese en su rama; `None` si no existe.
    pub fn messages_before(&self, message_id: &str) -> Result<Option<i64>, StorageError> {
        validate_id("message id", message_id)?;
        self.conn()
            .query_row(
                "WITH RECURSIVE above(id, parent_id) AS ( \
                    SELECT id, parent_id FROM messages WHERE id = ?1 \
                    UNION \
                    SELECT m.id, m.parent_id FROM messages m JOIN above ON m.id = above.parent_id \
                 ) SELECT COUNT(*) - 1 FROM above",
                params![message_id],
                |row| row.get::<_, i64>(0),
            )
            .map(|count| (count >= 0).then_some(count))
            .map_err(|err| map_db_error(&err))
    }

    /// Cambia el título. No altera `updated_at_ms`: renombrar no es actividad
    /// de chat y no debe reordenar la lista.
    pub fn rename_conversation(&self, id: &str, new_title: &str) -> Result<(), StorageError> {
        validate_id("conversation id", id)?;
        validate_chars("conversation title", new_title, MAX_TITLE_CHARS)?;
        let changed = self
            .conn()
            .execute(
                "UPDATE conversations SET title = ?1 WHERE id = ?2",
                params![new_title, id],
            )
            .map_err(|err| map_db_error(&err))?;
        if changed == 0 {
            return Err(StorageError::ConversationNotFound(id.to_string()));
        }
        Ok(())
    }

    /// Cambia las instrucciones de la conversación (T8, fase 1b); vacías = las
    /// quita. Como renombrar, no es actividad de chat: no reordena la lista.
    pub fn set_instructions(
        &self,
        id: &str,
        instructions: Option<&str>,
    ) -> Result<(), StorageError> {
        validate_id("conversation id", id)?;
        let instructions = instructions.map(str::trim).filter(|text| !text.is_empty());
        validate_optional_chars("system prompt", instructions, MAX_INSTRUCTIONS_CHARS)?;
        let changed = self
            .conn()
            .execute(
                "UPDATE conversations SET system_prompt = ?1 WHERE id = ?2",
                params![instructions, id],
            )
            .map_err(|err| map_db_error(&err))?;
        if changed == 0 {
            return Err(StorageError::ConversationNotFound(id.to_string()));
        }
        Ok(())
    }

    /// La hora de este equipo en ese instante, `AAAA-MM-DD HH:MM` (la calcula
    /// SQLite, con el horario de verano de esa fecha).
    pub fn local_time(&self, ms: i64) -> Result<String, StorageError> {
        self.conn()
            .query_row(
                "SELECT COALESCE(strftime('%Y-%m-%d %H:%M', ?1 / 1000, 'unixepoch', 'localtime'), '')",
                params![ms],
                |row| row.get(0),
            )
            .map_err(|err| map_db_error(&err))
    }

    pub fn has_conversation(&self, id: &str) -> Result<bool, StorageError> {
        validate_id("conversation id", id)?;
        let found: Option<i64> = self
            .conn()
            .query_row(
                "SELECT 1 FROM conversations WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| map_db_error(&err))?;
        Ok(found.is_some())
    }

    /// Borra la conversación y todos sus mensajes (FK `ON DELETE CASCADE`).
    /// Idempotente: `true` si había algo que borrar, `false` si ya no existía.
    pub fn delete_conversation(&self, id: &str) -> Result<bool, StorageError> {
        validate_id("conversation id", id)?;
        let changed = self
            .conn()
            .execute("DELETE FROM conversations WHERE id = ?1", params![id])
            .map_err(|err| map_db_error(&err))?;
        Ok(changed > 0)
    }

    // ------------------------------------------------------------------
    // Mensajes
    // ------------------------------------------------------------------

    /// Inserta un mensaje al final de la conversación.
    ///
    /// El `seq` lo asigna el store (`MAX(seq)+1` dentro de la transacción) y
    /// es la clave de orden de los mensajes; el `request_id` es metadato
    /// diagnóstico y no participa en el orden ni en la identidad.
    ///
    /// Reglas de estado en la creación:
    /// - `assistant`: estado obligatorio y **no terminal** (un turno en vuelo
    ///   podrá progresar o cerrar; uno que nazca cerrado ya no admite las
    ///   actualizaciones parciales del stream — se guarda con `finish_message`).
    /// - `user`: estado ausente (los mensajes de usuario no tienen turno de
    ///   inferencia).
    pub fn append_message(
        &self,
        conversation_id: &str,
        input: NewMessage,
    ) -> Result<MessageRecord, StorageError> {
        validate_id("message id", &input.id)?;
        validate_id("conversation id", conversation_id)?;
        validate_chars("content", &input.content, MAX_CONTENT_CHARS)?;
        validate_optional_chars(
            "reasoning content",
            input.reasoning_content.as_deref(),
            MAX_CONTENT_CHARS,
        )?;
        validate_optional_chars("request id", input.request_id.as_deref(), MAX_ID_CHARS)?;
        validate_optional_chars("profile id", input.profile_id.as_deref(), MAX_ID_CHARS)?;
        validate_optional_chars("model id", input.model_id.as_deref(), MAX_MODEL_ID_CHARS)?;
        match (input.role, input.status) {
            (MessageRole::Assistant, None) => {
                return Err(StorageError::InvalidInput(
                    "un mensaje del asistente requiere estado de inferencia".to_string(),
                ));
            }
            (MessageRole::Assistant, Some(status)) if status.is_terminal() => {
                return Err(StorageError::InvalidInput(
                    "un mensaje del asistente no puede crearse en estado terminal".to_string(),
                ));
            }
            (MessageRole::User, Some(_)) => {
                return Err(StorageError::InvalidInput(
                    "un mensaje del usuario no admite estado de inferencia".to_string(),
                ));
            }
            _ => {}
        }
        if input.role != MessageRole::User && !input.attachments.is_empty() {
            return Err(StorageError::InvalidInput(
                "una respuesta no lleva archivos adjuntos".to_string(),
            ));
        }

        let conn = self.conn();
        let tx = conn
            .unchecked_transaction()
            .map_err(|err| map_db_error(&err))?;

        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM conversations WHERE id = ?1",
                params![conversation_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| map_db_error(&err))?;
        if exists.is_none() {
            return Err(StorageError::ConversationNotFound(
                conversation_id.to_string(),
            ));
        }

        let parent: Option<String> = match &input.follows {
            Follows::Nothing => None,
            Follows::Visible => tx
                .query_row(VISIBLE_LAST_SQL, params![conversation_id], |row| row.get(0))
                .map_err(|err| map_db_error(&err))?,
            Follows::Message(id) => {
                let same_conversation: Option<bool> = tx
                    .query_row(
                        "SELECT conversation_id = ?1 FROM messages WHERE id = ?2",
                        params![conversation_id, id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|err| map_db_error(&err))?;
                if same_conversation != Some(true) {
                    return Err(StorageError::MessageNotFound(id.clone()));
                }
                Some(id.clone())
            }
        };

        let max_seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM messages WHERE conversation_id = ?1",
                params![conversation_id],
                |row| row.get(0),
            )
            .map_err(|err| map_db_error(&err))?;
        if max_seq >= MAX_MESSAGES_PER_CONVERSATION {
            return Err(StorageError::TooLarge {
                field: "messages per conversation".to_string(),
                limit: MAX_MESSAGES_PER_CONVERSATION as usize,
            });
        }
        let seq = max_seq + 1;

        tx.execute(
            "INSERT INTO messages (id, conversation_id, seq, role, content, reasoning_content, \
                status, request_id, profile_id, model_id, finish_reason, error_code, \
                error_message, prompt_tokens, completion_tokens, total_tokens, prompt_ms, \
                prompt_per_second, prompt_per_token_ms, predicted_ms, predicted_per_second, \
                predicted_per_token_ms, created_at_ms, parent_id, unread_messages, thinking) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, \
                 ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
            params![
                &input.id,
                conversation_id,
                seq,
                input.role.as_str(),
                &input.content,
                &input.reasoning_content,
                input.status.map(|status| status.as_str()),
                &input.request_id,
                &input.profile_id,
                &input.model_id,
                // Un mensaje recién creado jamás trae métricas de un turno
                // terminado: usage/timings/finish_reason/error pertenecen al
                // resultado terminal (save_message_progress/finish_message).
                None::<String>,
                None::<String>,
                None::<String>,
                None::<i64>,
                None::<i64>,
                None::<i64>,
                None::<f64>,
                None::<f64>,
                None::<f64>,
                None::<f64>,
                None::<f64>,
                None::<f64>,
                input.created_at_ms,
                &parent,
                input.unread_messages,
                &input.thinking,
            ],
        )
        .map_err(|err| match extended_constraint_code(&err) {
            Some(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE)
            | Some(rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY) => {
                StorageError::MessageIdAlreadyExists(input.id.clone())
            }
            // Carrera improbable: conversación borrada entre la comprobación
            // y el insert.
            Some(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY) => {
                StorageError::ConversationNotFound(conversation_id.to_string())
            }
            _ => map_db_error(&err),
        })?;
        super::attachments::attach(&tx, &input.id, &input.attachments)?;
        // La conversación toca su actividad al recibir un mensaje, y lo que se
        // ve pasa a acabar en él.
        tx.execute(
            "UPDATE conversations SET updated_at_ms = ?1, active_message_id = ?2 WHERE id = ?3",
            params![input.created_at_ms, &input.id, conversation_id],
        )
        .map_err(|err| map_db_error(&err))?;
        // `commit` consume la transacción (fin del préstamo del guardia); solo
        // queda soltar el guardia antes de releer (el mutex no es reentrante).
        tx.commit().map_err(|err| map_db_error(&err))?;
        drop(conn);
        self.get_message(&input.id)?.ok_or_else(|| {
            StorageError::InvalidInput("mensaje insertado pero ausente en la base".to_string())
        })
    }

    /// Devuelve los mensajes de TODAS las ramas de la conversación, `seq`
    /// ascendente — el orden es el que asignó el store, no el reloj de creación
    /// ni el `request_id`. Lo que se ve lo da
    /// [`Self::get_conversation_with_messages`].
    pub fn list_messages(&self, conversation_id: &str) -> Result<Vec<MessageRecord>, StorageError> {
        validate_id("conversation id", conversation_id)?;
        let sql = format!(
            "SELECT {COLUMNS_MESSAGE} FROM messages WHERE conversation_id = ?1 ORDER BY seq ASC"
        );
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql).map_err(|err| map_db_error(&err))?;
        let rows = stmt
            .query_map(params![conversation_id], row_to_message)
            .map_err(|err| map_db_error(&err))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|err| map_db_error(&err))?);
        }
        Ok(result)
    }

    /// T2 — Velocidades guardadas por respuesta (solo lectura): respuestas
    /// del asistente COMPLETADAS con velocidad de escritura, de la más
    /// reciente a la más antigua, como mucho `limit`. Solo columnas de
    /// métricas: nunca el contenido.
    pub fn list_speed_samples(&self, limit: u32) -> Result<Vec<SpeedSampleRow>, StorageError> {
        let sql = "SELECT profile_id, model_id, predicted_per_second, completion_tokens, created_at_ms \
                   FROM messages WHERE role = 'assistant' AND status = 'completed' \
                   AND predicted_per_second IS NOT NULL \
                   ORDER BY created_at_ms DESC, id ASC LIMIT ?1";
        let conn = self.conn();
        let mut stmt = conn.prepare(sql).map_err(|err| map_db_error(&err))?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok(SpeedSampleRow {
                    profile_id: row.get(0)?,
                    model_id: row.get(1)?,
                    tokens_per_second: row.get(2)?,
                    completion_tokens: row.get(3)?,
                    created_at_ms: row.get(4)?,
                })
            })
            .map_err(|err| map_db_error(&err))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|err| map_db_error(&err))?);
        }
        Ok(result)
    }

    /// T2 — Respuestas del asistente COMPLETADAS por `(perfil, modelo)`
    /// (solo lectura, solo recuentos: nunca el contenido).
    pub fn list_answer_counts(
        &self,
    ) -> Result<Vec<(Option<String>, Option<String>, i64)>, StorageError> {
        let sql = "SELECT profile_id, model_id, COUNT(*) FROM messages \
                   WHERE role = 'assistant' AND status = 'completed' \
                   GROUP BY profile_id, model_id ORDER BY profile_id, model_id";
        let conn = self.conn();
        let mut stmt = conn.prepare(sql).map_err(|err| map_db_error(&err))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(|err| map_db_error(&err))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|err| map_db_error(&err))?);
        }
        Ok(result)
    }

    /// T6 — Cifras de TODAS las respuestas terminadas, de la más reciente a
    /// la más antigua (solo lectura; ver [`ANSWER_METRICS_SQL`]).
    pub fn list_answer_metrics(&self) -> Result<Vec<AnswerMetricsRow>, StorageError> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare(ANSWER_METRICS_SQL)
            .map_err(|err| map_db_error(&err))?;
        let rows = stmt
            .query_map([], |row| {
                let status: String = row.get(3)?;
                Ok((
                    status,
                    AnswerMetricsRow {
                        conversation_id: row.get(0)?,
                        profile_id: row.get(1)?,
                        model_id: row.get(2)?,
                        status: MessageStatus::Completed,
                        completion_tokens: row.get(4)?,
                        prompt_ms: row.get(5)?,
                        predicted_ms: row.get(6)?,
                        tokens_per_second: row.get(7)?,
                        created_at_ms: row.get(8)?,
                    },
                ))
            })
            .map_err(|err| map_db_error(&err))?;
        let mut result = Vec::new();
        for row in rows {
            let (status, metrics) = row.map_err(|err| map_db_error(&err))?;
            let status = MessageStatus::parse(&status).ok_or_else(|| {
                StorageError::InvalidInput("estado no reconocido en la base local".to_string())
            })?;
            result.push(AnswerMetricsRow { status, ..metrics });
        }
        Ok(result)
    }

    /// T6 — Título y fecha de cada conversación, de la más nueva a la más
    /// antigua (solo lectura; sin mensajes ni instrucciones del sistema).
    pub fn list_conversation_headers(&self) -> Result<Vec<ConversationHeaderRow>, StorageError> {
        let sql = "SELECT id, title, created_at_ms, \
                    COALESCE(strftime('%Y-%m-%d %H:%M', created_at_ms / 1000, 'unixepoch', 'localtime'), '') \
                   FROM conversations ORDER BY created_at_ms DESC, id ASC";
        let conn = self.conn();
        let mut stmt = conn.prepare(sql).map_err(|err| map_db_error(&err))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ConversationHeaderRow {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    created_at_ms: row.get(2)?,
                    created_local: row.get(3)?,
                })
            })
            .map_err(|err| map_db_error(&err))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|err| map_db_error(&err))?);
        }
        Ok(result)
    }

    pub fn get_message(&self, id: &str) -> Result<Option<MessageRecord>, StorageError> {
        validate_id("message id", id)?;
        let sql = format!("SELECT {COLUMNS_MESSAGE} FROM messages WHERE id = ?1");
        let row = self
            .conn()
            .query_row(&sql, params![id], row_to_message)
            .optional()
            .map_err(|err| map_db_error(&err))?;
        Ok(row)
    }

    /// Mensajes asistente con estado **no terminal** (`submitting`,
    /// `streaming`, `cancelling`), ordenados por conversación y `seq`.
    ///
    /// Solo lectura, sin mutaciones: lo consume la **recuperación de arranque**
    /// de la ruta experimental (T0.I5): un registro no terminal detectado al
    /// abrir la base —cuyo bloqueo exclusivo demuestra que pertenece a una
    /// ejecución anterior— es un turno interrumpido que la recuperación cierra
    /// con el desenlace honesto. Los estados terminales y los mensajes de
    /// usuario nunca aparecen aquí. Una fila de asistente SIN estado (la regla
    /// del store la prohíbe; solo cabe una corrupción externa) tampoco: la
    /// reconciliación la rechazaría (`invalidInput`) y su conversación queda
    /// declarada por la admisión del frontend (`assistantStatusMissing`).
    pub fn list_non_terminal_assistant_messages(&self) -> Result<Vec<MessageRecord>, StorageError> {
        // Los tres estados no terminales del dominio (espejo de
        // `MessageStatus`): la consulta NO los hardcodea como cadena suelta,
        // los deriva del enum para que no puedan divergir.
        let non_terminal = [
            MessageStatus::Submitting,
            MessageStatus::Streaming,
            MessageStatus::Cancelling,
        ];
        let placeholders = non_terminal
            .iter()
            .enumerate()
            .map(|(index, _)| format!("?{}", index + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT {COLUMNS_MESSAGE} FROM messages \
             WHERE role = 'assistant' AND status IN ({placeholders}) \
             ORDER BY conversation_id ASC, seq ASC"
        );
        let statuses = non_terminal
            .iter()
            .map(|status| status.as_str())
            .collect::<Vec<_>>();
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql).map_err(|err| map_db_error(&err))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(statuses), row_to_message)
            .map_err(|err| map_db_error(&err))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|err| map_db_error(&err))?);
        }
        Ok(result)
    }

    /// Guarda progreso parcial de un mensaje del asistente (texto parcial,
    /// razonamiento parcial, fase intermedia, métricas parciales).
    ///
    /// - `None` conserva el valor almacenado; `Some` lo sustituye.
    /// - Solo sobre mensajes `assistant` no terminales. Sobre un mensaje ya
    ///   cerrado se responde [`StorageError::TerminalConflict`] y el estado
    ///   anterior queda intacto: un progreso tardero (stream cancelado que
    ///   sigue emitiendo después del cierre) no puede corromper el resultado
    ///   persistido.
    /// - No altera `updated_at_ms` de la conversación: el avance de un stream
    ///   no reordena la lista. Quien registra la actividad es
    ///   `append_message` (el store no tiene reloj: `finish_message` no puede
    ///   avanzar el timestamp sin un dato que el llamador no aporta, así que
    ///   el orden lo fija el mensaje del turno que inicia la conversación).
    pub fn save_message_progress(
        &self,
        message_id: &str,
        progress: MessageProgress,
    ) -> Result<MessageRecord, StorageError> {
        validate_id("message id", message_id)?;
        validate_optional_chars(
            "content",
            progress.content.as_deref(),
            MAX_ASSISTANT_PROGRESS_CHARS,
        )?;
        validate_optional_chars(
            "reasoning content",
            progress.reasoning_content.as_deref(),
            MAX_ASSISTANT_PROGRESS_CHARS,
        )?;
        validate_optional_chars("request id", progress.request_id.as_deref(), MAX_ID_CHARS)?;
        validate_optional_chars("profile id", progress.profile_id.as_deref(), MAX_ID_CHARS)?;
        validate_optional_chars("model id", progress.model_id.as_deref(), MAX_MODEL_ID_CHARS)?;
        if let Some(status) = progress.status {
            if status.is_terminal() {
                return Err(StorageError::InvalidInput(
                    "el progreso parcial no puede establecer un estado terminal".to_string(),
                ));
            }
        }

        let conn = self.conn();
        let tx = conn
            .unchecked_transaction()
            .map_err(|err| map_db_error(&err))?;
        let stored = read_assistant_status(&tx, message_id)?;
        if stored.is_terminal() {
            return Err(StorageError::TerminalConflict {
                message_id: message_id.to_string(),
                current: stored,
                // El progreso sin estado nuevo también es un intento de
                // escritura sobre turno cerrado; se reporta el estado que hay.
                attempted: progress.status.unwrap_or(stored),
            });
        }

        tx.execute(
            "UPDATE messages SET \
                content = COALESCE(?1, content), \
                reasoning_content = COALESCE(?2, reasoning_content), \
                status = COALESCE(?3, status), \
                request_id = COALESCE(?4, request_id), \
                profile_id = COALESCE(?5, profile_id), \
                model_id = COALESCE(?6, model_id), \
                prompt_tokens = COALESCE(?7, prompt_tokens), \
                completion_tokens = COALESCE(?8, completion_tokens), \
                total_tokens = COALESCE(?9, total_tokens), \
                prompt_ms = COALESCE(?10, prompt_ms), \
                prompt_per_second = COALESCE(?11, prompt_per_second), \
                prompt_per_token_ms = COALESCE(?12, prompt_per_token_ms), \
                predicted_ms = COALESCE(?13, predicted_ms), \
                predicted_per_second = COALESCE(?14, predicted_per_second), \
                predicted_per_token_ms = COALESCE(?15, predicted_per_token_ms) \
             WHERE id = ?16",
            params![
                progress.content,
                progress.reasoning_content,
                progress.status.map(|status| status.as_str()),
                progress.request_id,
                progress.profile_id,
                progress.model_id,
                progress
                    .usage
                    .as_ref()
                    .map(|usage| usage.prompt_tokens as i64),
                progress
                    .usage
                    .as_ref()
                    .map(|usage| usage.completion_tokens as i64),
                progress
                    .usage
                    .as_ref()
                    .map(|usage| usage.total_tokens as i64),
                progress.timings.map(|timings| timings.prompt_ms).flatten(),
                progress
                    .timings
                    .map(|timings| timings.prompt_per_second)
                    .flatten(),
                progress
                    .timings
                    .map(|timings| timings.prompt_per_token_ms)
                    .flatten(),
                progress
                    .timings
                    .map(|timings| timings.predicted_ms)
                    .flatten(),
                progress
                    .timings
                    .map(|timings| timings.predicted_per_second)
                    .flatten(),
                progress
                    .timings
                    .map(|timings| timings.predicted_per_token_ms)
                    .flatten(),
                message_id,
            ],
        )
        .map_err(|err| map_db_error(&err))?;
        tx.commit().map_err(|err| map_db_error(&err))?;
        // Soltar el guardia antes de releer (el mutex no es reentrante).
        drop(conn);
        self.get_message(message_id)?.ok_or_else(|| {
            StorageError::InvalidInput("mensaje actualizado pero ausente en la base".to_string())
        })
    }

    /// Cierra un mensaje del asistente con un estado terminal.
    ///
    /// Protecciones:
    /// - Solo mensajes `assistant`; un `finish` con estado no terminal es un
    ///   error de contrato del llamante.
    /// - Mensaje ya terminal: la **reafirmación idéntica** (mismo estado y
    ///   mismo error) es un no-op tolerado — es el reintento benigno del guard
    ///   del SSE al reescribir el turno completo—; un estado terminal
    ///   DISTINTO es [`StorageError::TerminalConflict`] y el estado anterior
    ///   queda intacto. La reafirmación no reescribe contadores ni toca el
    ///   `updated_at_ms` de la conversación.
    pub fn finish_message(
        &self,
        message_id: &str,
        finish: MessageFinish,
    ) -> Result<MessageRecord, StorageError> {
        validate_id("message id", message_id)?;
        if !finish.status.is_terminal() {
            return Err(StorageError::InvalidInput(
                "la finalizacion de un mensaje exige un estado terminal".to_string(),
            ));
        }
        validate_chars("content", &finish.content, MAX_CONTENT_CHARS)?;
        validate_optional_chars(
            "reasoning content",
            finish.reasoning_content.as_deref(),
            MAX_CONTENT_CHARS,
        )?;
        validate_optional_chars("request id", finish.request_id.as_deref(), MAX_ID_CHARS)?;
        validate_optional_chars("profile id", finish.profile_id.as_deref(), MAX_ID_CHARS)?;
        validate_optional_chars("model id", finish.model_id.as_deref(), MAX_MODEL_ID_CHARS)?;
        validate_optional_chars(
            "finish reason",
            finish.finish_reason.as_deref(),
            MAX_ID_CHARS,
        )?;
        if let Some(error) = finish.error.as_ref() {
            validate_chars("error code", &error.code, MAX_ID_CHARS)?;
            validate_chars("error message", &error.message, MAX_ERROR_MESSAGE_CHARS)?;
        }

        let conn = self.conn();
        let tx = conn
            .unchecked_transaction()
            .map_err(|err| map_db_error(&err))?;
        // El `status` se lee como `Option`: en mensajes `user` es `NULL`, y la
        // lectura estricta fallaría antes de poder declarar el error de rol.
        let stored_row: Option<(String, Option<String>, Option<String>, Option<String>)> = tx
            .query_row(
                "SELECT role, status, error_code, error_message FROM messages WHERE id = ?1",
                params![message_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|err| map_db_error(&err))?;
        let (role, status, stored_error_code, stored_error_message) =
            stored_row.ok_or_else(|| StorageError::MessageNotFound(message_id.to_string()))?;
        if role != "assistant" {
            return Err(StorageError::InvalidInput(
                "solo los mensajes del asistente pueden finalizar".to_string(),
            ));
        }
        let status = status.ok_or_else(|| {
            StorageError::InvalidInput(
                "un mensaje del asistente no puede carecer de estado".to_string(),
            )
        })?;
        let stored_status = MessageStatus::parse(&status).ok_or_else(|| {
            StorageError::InvalidInput("estado no reconocido en la base local".to_string())
        })?;
        if stored_status.is_terminal() {
            let stored_error = match (stored_error_code, stored_error_message) {
                (Some(code), Some(message)) => {
                    Some(crate::storage::types::StoredError { code, message })
                }
                (None, None) => None,
                // Estado guardado con medio error (inconsistencia improbable):
                // cualquier comparación falla y se declara el conflicto.
                (code, message) => Some(crate::storage::types::StoredError {
                    code: code.unwrap_or_default(),
                    message: message.unwrap_or_default(),
                }),
            };
            if stored_status == finish.status && stored_error == finish.error {
                // Reafirmación benigna: no-op. Soltar transacción y guardia
                // antes de releer con `self.get_message` (mutex no reentrante).
                drop(tx);
                drop(conn);
                return self.get_message(message_id)?.ok_or_else(|| {
                    StorageError::InvalidInput("mensaje ausente en la base".to_string())
                });
            }
            return Err(StorageError::TerminalConflict {
                message_id: message_id.to_string(),
                current: stored_status,
                attempted: finish.status,
            });
        }

        tx.execute(
            "UPDATE messages SET \
                content = ?1, \
                reasoning_content = COALESCE(?2, reasoning_content), \
                status = ?3, \
                request_id = COALESCE(?4, request_id), \
                profile_id = COALESCE(?5, profile_id), \
                model_id = COALESCE(?6, model_id), \
                finish_reason = COALESCE(?7, finish_reason), \
                error_code = COALESCE(?8, error_code), \
                error_message = COALESCE(?9, error_message), \
                prompt_tokens = COALESCE(?10, prompt_tokens), \
                completion_tokens = COALESCE(?11, completion_tokens), \
                total_tokens = COALESCE(?12, total_tokens), \
                prompt_ms = COALESCE(?13, prompt_ms), \
                prompt_per_second = COALESCE(?14, prompt_per_second), \
                prompt_per_token_ms = COALESCE(?15, prompt_per_token_ms), \
                predicted_ms = COALESCE(?16, predicted_ms), \
                predicted_per_second = COALESCE(?17, predicted_per_second), \
                predicted_per_token_ms = COALESCE(?18, predicted_per_token_ms) \
             WHERE id = ?19",
            params![
                &finish.content,
                finish.reasoning_content,
                finish.status.as_str(),
                finish.request_id,
                finish.profile_id,
                finish.model_id,
                finish.finish_reason,
                finish.error.as_ref().map(|error| error.code.clone()),
                finish.error.as_ref().map(|error| error.message.clone()),
                finish
                    .usage
                    .as_ref()
                    .map(|usage| usage.prompt_tokens as i64),
                finish
                    .usage
                    .as_ref()
                    .map(|usage| usage.completion_tokens as i64),
                finish.usage.as_ref().map(|usage| usage.total_tokens as i64),
                finish.timings.map(|timings| timings.prompt_ms).flatten(),
                finish
                    .timings
                    .map(|timings| timings.prompt_per_second)
                    .flatten(),
                finish
                    .timings
                    .map(|timings| timings.prompt_per_token_ms)
                    .flatten(),
                finish.timings.map(|timings| timings.predicted_ms).flatten(),
                finish
                    .timings
                    .map(|timings| timings.predicted_per_second)
                    .flatten(),
                finish
                    .timings
                    .map(|timings| timings.predicted_per_token_ms)
                    .flatten(),
                message_id,
            ],
        )
        .map_err(|err| map_db_error(&err))?;
        tx.commit().map_err(|err| map_db_error(&err))?;
        // Soltar el guardia antes de releer (el mutex no es reentrante).
        drop(conn);
        self.get_message(message_id)?.ok_or_else(|| {
            StorageError::InvalidInput("mensaje finalizado pero ausente en la base".to_string())
        })
    }
}

/// Lee rol+estado de un mensaje, exigiendo que sea del asistente.
///
/// El `status` se lee como `Option` a propósito: los mensajes `user` lo tienen
/// `NULL`, y la lectura como `String` fallaría antes de poder responder con el
/// error de contrato correcto («solo assistant admite progreso»).
fn read_assistant_status(
    tx: &rusqlite::Transaction<'_>,
    message_id: &str,
) -> Result<MessageStatus, StorageError> {
    let stored: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT role, status FROM messages WHERE id = ?1",
            params![message_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|err| map_db_error(&err))?;
    let (role, status) =
        stored.ok_or_else(|| StorageError::MessageNotFound(message_id.to_string()))?;
    if role != "assistant" {
        return Err(StorageError::InvalidInput(
            "solo los mensajes del asistente admiten progreso parcial".to_string(),
        ));
    }
    let status = status.ok_or_else(|| {
        StorageError::InvalidInput(
            "un mensaje del asistente no puede carecer de estado".to_string(),
        )
    })?;
    MessageStatus::parse(&status).ok_or_else(|| {
        StorageError::InvalidInput("estado no reconocido en la base local".to_string())
    })
}

/// Código de restricción extendido (UNIQUE, FOREIGN KEY, …) de un error de
/// constraint, o `None` si el error no es una violación de constraint. La
/// enum `ErrorCode` de rusqlite no expone los subtipos de constraint; el
/// código extendido de SQLite sí.
fn extended_constraint_code(err: &rusqlite::Error) -> Option<i32> {
    match err {
        rusqlite::Error::SqliteFailure(detail, _)
            if detail.code == rusqlite::ffi::ErrorCode::ConstraintViolation =>
        {
            Some(detail.extended_code)
        }
        _ => None,
    }
}

/// Mapeo genérico de errores SQLite: nunca se exponen rutas del sistema ni
/// contenido de conversaciones; busy y corrupción se distinguen porque tienen
/// tratamientos distintos (reintentar vs. informar sin tocar el archivo).
pub(super) fn map_db_error(err: &rusqlite::Error) -> StorageError {
    if schema::is_busy_error(err) {
        return StorageError::Unavailable;
    }
    if schema::is_corruption_error(err) {
        return StorageError::Corrupted;
    }
    StorageError::Unavailable
}

/// Identificadores: no vacíos, sin caracteres de control y de longitud
/// acotada. Se comparan como cadenas exactas y sensibles a mayúsculas; el
/// almacén no inventa normalizaciones.
pub(super) fn validate_id(field: &str, value: &str) -> Result<(), StorageError> {
    if value.trim().is_empty() {
        return Err(StorageError::InvalidInput(format!(
            "el campo {field} esta vacio"
        )));
    }
    if value.chars().any(|ch| ch.is_control()) {
        return Err(StorageError::InvalidInput(format!(
            "el campo {field} contiene caracteres de control"
        )));
    }
    if value.chars().count() > MAX_ID_CHARS {
        return Err(StorageError::TooLarge {
            field: field.to_string(),
            limit: MAX_ID_CHARS,
        });
    }
    Ok(())
}

/// Límites de longitud en puntos Unicode (lo que el usuario ve como
/// caracteres), no bytes: el contenido admite texto completo en UTF-8.
pub(super) fn validate_chars(
    field: &str,
    value: &str,
    max_chars: usize,
) -> Result<(), StorageError> {
    if value.chars().count() > max_chars {
        return Err(StorageError::TooLarge {
            field: field.to_string(),
            limit: max_chars,
        });
    }
    Ok(())
}

fn validate_optional_chars(
    field: &str,
    value: Option<&str>,
    max_chars: usize,
) -> Result<(), StorageError> {
    if let Some(value) = value {
        validate_chars(field, value, max_chars)?;
    }
    Ok(())
}

fn row_to_conversation(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationRecord> {
    Ok(ConversationRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        system_prompt: row.get(2)?,
        profile_id: row.get(3)?,
        model_id: row.get(4)?,
        created_at_ms: row.get(5)?,
        updated_at_ms: row.get(6)?,
    })
}

fn row_to_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRecord> {
    let role =
        MessageRole::parse(&row.get::<_, String>(3)?).ok_or_else(|| invalid_stored_value(3))?;
    let status: Option<String> = row.get(6)?;
    let status = status
        .map(|status| MessageStatus::parse(&status).ok_or_else(|| invalid_stored_value(6)))
        .transpose()?;
    let error_code: Option<String> = row.get(11)?;
    let error_message: Option<String> = row.get(12)?;
    let error = match (error_code, error_message) {
        (None, None) => None,
        // Medio error guardado (solo cabe vía escritura externa): se
        // representa tal cual, sin inventar el campo ausente.
        (code, message) => Some(crate::storage::types::StoredError {
            code: code.unwrap_or_default(),
            message: message.unwrap_or_default(),
        }),
    };
    let prompt_tokens: Option<i64> = row.get(13)?;
    let completion_tokens: Option<i64> = row.get(14)?;
    let total_tokens: Option<i64> = row.get(15)?;
    let usage = match (prompt_tokens, completion_tokens, total_tokens) {
        (Some(prompt_tokens), Some(completion_tokens), Some(total_tokens)) => {
            // SQLite solo almacena enteros con signo de 64 bits; un contador
            // negativo sería un archivo manipulado (el motor jamás produce
            // números de tokens negativos). Se declara ilegible, no se
            // reconstruye a la fuerza.
            Some(crate::storage::types::StoredUsage {
                prompt_tokens: u64::try_from(prompt_tokens)
                    .map_err(|_| invalid_stored_value(13))?,
                completion_tokens: u64::try_from(completion_tokens)
                    .map_err(|_| invalid_stored_value(14))?,
                total_tokens: u64::try_from(total_tokens).map_err(|_| invalid_stored_value(15))?,
            })
        }
        // Uso parcialmente guardado (imposible por el store; solo escritura
        // externa): se representa el registro completo como ausente.
        _ => None,
    };
    let timings = crate::storage::types::StoredTimings {
        prompt_ms: row.get(16)?,
        prompt_per_second: row.get(17)?,
        prompt_per_token_ms: row.get(18)?,
        predicted_ms: row.get(19)?,
        predicted_per_second: row.get(20)?,
        predicted_per_token_ms: row.get(21)?,
    };
    let timings = if timings.is_empty() {
        None
    } else {
        Some(timings)
    };
    Ok(MessageRecord {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        seq: row.get(2)?,
        role,
        content: row.get(4)?,
        reasoning_content: row.get(5)?,
        status,
        request_id: row.get(7)?,
        profile_id: row.get(8)?,
        model_id: row.get(9)?,
        finish_reason: row.get(10)?,
        error,
        usage,
        timings,
        created_at_ms: row.get(22)?,
        parent_id: row.get(23)?,
        unread_messages: row.get(24)?,
        thinking: row.get(25)?,
    })
}

/// Un valor almacenado que no parsea indica archivo manipulado o corrupto de
/// forma localizada; se declara sin propagar el valor ilegible.
fn invalid_stored_value(column: usize) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        Box::new(std::fmt::Error),
    )
}
