//! Los resúmenes de lo que ya no le cabe al modelo (T10, fase 2).
//!
//! Cada uno va con un mensaje y cuenta la conversación hasta él, incluido: vale para
//! cualquier versión de la conversación que pase por ahí, y se va con él. La conversación
//! entera sigue guardada; esto es solo lo que lee el modelo en su lugar.

use rusqlite::params;
use serde::Serialize;

use super::store::{ConversationStore, map_db_error, validate_chars, validate_id};
use super::types::StorageError;

/// Un resumen no pasa de 2.000 tokens. Uno muy por encima no lo ha hecho ForJalAI.
const MAX_CHARS: usize = 60_000;
const MAX_MODEL_CHARS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSummary {
    /// El último mensaje que resume.
    pub message_id: String,
    pub content: String,
    pub model_id: Option<String>,
    pub created_at_ms: i64,
}

impl ConversationStore {
    /// Guarda el resumen de una conversación hasta un mensaje. Si ya había uno hasta ahí, lo
    /// sustituye.
    pub fn save_summary(&self, summary: &StoredSummary) -> Result<(), StorageError> {
        validate_id("message id", &summary.message_id)?;
        validate_chars("summary", &summary.content, MAX_CHARS)?;
        if let Some(model) = &summary.model_id {
            validate_chars("model id", model, MAX_MODEL_CHARS)?;
        }
        let saved = self
            .conn()
            .execute(
                "INSERT INTO message_summaries (message_id, content, model_id, created_at_ms) \
                 SELECT ?1, ?2, ?3, ?4 FROM messages WHERE id = ?1 \
                 ON CONFLICT (message_id) DO UPDATE SET content = excluded.content, \
                    model_id = excluded.model_id, created_at_ms = excluded.created_at_ms",
                params![
                    summary.message_id,
                    summary.content,
                    summary.model_id,
                    summary.created_at_ms
                ],
            )
            .map_err(|err| map_db_error(&err))?;
        if saved == 0 {
            return Err(StorageError::MessageNotFound(summary.message_id.clone()));
        }
        Ok(())
    }

    /// El modelo vuelve a leer esa parte entera, si le cabe.
    pub fn delete_summary(&self, message_id: &str) -> Result<(), StorageError> {
        validate_id("message id", message_id)?;
        self.conn()
            .execute(
                "DELETE FROM message_summaries WHERE message_id = ?1",
                params![message_id],
            )
            .map_err(|err| map_db_error(&err))?;
        Ok(())
    }

    /// Los de una conversación, por orden de sus mensajes, también los de otras versiones.
    pub fn summaries_of(&self, conversation_id: &str) -> Result<Vec<StoredSummary>, StorageError> {
        validate_id("conversation id", conversation_id)?;
        let conn = self.conn();
        let mut statement = conn
            .prepare(
                "SELECT s.message_id, s.content, s.model_id, s.created_at_ms \
                 FROM message_summaries s JOIN messages m ON m.id = s.message_id \
                 WHERE m.conversation_id = ?1 ORDER BY m.seq",
            )
            .map_err(|err| map_db_error(&err))?;
        let rows = statement
            .query_map(params![conversation_id], |row| {
                Ok(StoredSummary {
                    message_id: row.get(0)?,
                    content: row.get(1)?,
                    model_id: row.get(2)?,
                    created_at_ms: row.get(3)?,
                })
            })
            .map_err(|err| map_db_error(&err))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|err| map_db_error(&err))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::types::{Follows, MessageRole, NewConversation, NewMessage};

    fn with_messages(tag: &str) -> (std::path::PathBuf, ConversationStore) {
        let dir = std::env::temp_dir().join(format!("forjal-resumen-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = ConversationStore::open(&dir.join("conversations.sqlite3")).unwrap();
        for id in ["c", "d"] {
            store
                .create_conversation(NewConversation {
                    id: id.to_string(),
                    title: id.to_string(),
                    system_prompt: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: 1,
                    updated_at_ms: 1,
                })
                .unwrap();
        }
        (dir, store)
    }

    fn ask(store: &ConversationStore, id: &str, follows: Follows) {
        let message = NewMessage {
            id: id.to_string(),
            role: MessageRole::User,
            content: "x".to_string(),
            created_at_ms: 1,
            follows,
            ..NewMessage::default()
        };
        store.append_message("c", message).unwrap();
    }

    fn summary(message_id: &str, content: &str) -> StoredSummary {
        StoredSummary {
            message_id: message_id.to_string(),
            content: content.to_string(),
            model_id: Some("modelo".to_string()),
            created_at_ms: 7,
        }
    }

    #[test]
    fn se_guarda_se_cambia_y_se_va_con_su_mensaje() {
        let (dir, store) = with_messages("guarda");
        ask(&store, "p1", Follows::Visible);
        ask(&store, "p2", Follows::Visible);
        store.save_summary(&summary("p2", "dos")).unwrap();
        store.save_summary(&summary("p1", "uno")).unwrap();
        store.save_summary(&summary("p2", "dos, mejor")).unwrap();
        let expected = vec![summary("p1", "uno"), summary("p2", "dos, mejor")];
        assert_eq!(store.summaries_of("c").unwrap(), expected);
        assert_eq!(store.summaries_of("d").unwrap(), []);
        let seen = store.get_conversation_with_messages("c").unwrap().unwrap();
        assert_eq!(seen.summaries, expected);

        store.delete_summary("p1").unwrap();
        store.delete_summary("no está").unwrap();
        assert_eq!(store.summaries_of("c").unwrap(), expected[1..]);
        assert_eq!(
            store.save_summary(&summary("no está", "x")),
            Err(StorageError::MessageNotFound("no está".to_string()))
        );
        assert!(
            store
                .save_summary(&summary("p1", &"x".repeat(MAX_CHARS + 1)))
                .is_err()
        );
        store.delete_conversation("c").unwrap();
        let left: i64 = store
            .conn()
            .query_row("SELECT COUNT(*) FROM message_summaries", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Si se vuelve atrás y se pregunta otra cosa, el resumen de lo que ya no se ve no vale.
    #[test]
    fn solo_se_ven_los_de_la_version_que_se_ve() {
        let (dir, store) = with_messages("versiones");
        ask(&store, "p1", Follows::Visible);
        ask(&store, "p2", Follows::Visible);
        store.save_summary(&summary("p1", "uno")).unwrap();
        store.save_summary(&summary("p2", "dos")).unwrap();
        ask(&store, "p2b", Follows::Message("p1".to_string()));
        let seen = store.get_conversation_with_messages("c").unwrap().unwrap();
        assert_eq!(seen.summaries, [summary("p1", "uno")]);
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }
}
