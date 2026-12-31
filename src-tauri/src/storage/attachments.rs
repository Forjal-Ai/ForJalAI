//! Los archivos adjuntos a cada pregunta (T13): cuáles son y qué tienen.
//!
//! Aquí va la ficha. Lo que se ha leído de cada uno está fuera de la base, en una carpeta por
//! conversación ([`crate::documents::shelf`]): un Excel grande ocupa más que todas las
//! conversaciones juntas.

use std::collections::BTreeMap;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::store::{ConversationStore, map_db_error, validate_chars, validate_id};
use super::types::StorageError;

/// Archivos en una pregunta.
pub const MAX_ATTACHMENTS: usize = 20;
const MAX_NAME_CHARS: usize = 400;
const MAX_FORMAT_CHARS: usize = 16;
/// Lo que se cuenta de uno: con un `.zip`, de cada archivo que lleve dentro.
const MAX_FACTS_CHARS: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttachmentKind {
    Document,
    Image,
}

impl AttachmentKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Image => "image",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAttachment {
    /// Con él se encuentra lo que se leyó. La misma pregunta hecha otra vez lleva el mismo.
    pub id: String,
    pub kind: AttachmentKind,
    pub name: String,
    /// `pdf`, `word`, `sheet`, `slides`, `text`, `zip`; o el de la imagen.
    pub format: String,
    /// Lo que pesaba el archivo.
    pub bytes: i64,
    /// Lo que tiene: páginas, hojas, filas. Lo escribe y lo entiende quien lo leyó.
    pub facts: serde_json::Value,
}

/// Apunta los de una pregunta, en la misma operación que la guarda.
pub(super) fn attach(
    conn: &Connection,
    message_id: &str,
    attachments: &[StoredAttachment],
) -> Result<(), StorageError> {
    if attachments.len() > MAX_ATTACHMENTS {
        return Err(StorageError::TooLarge {
            field: "attachments".to_string(),
            limit: MAX_ATTACHMENTS,
        });
    }
    for (at, one) in attachments.iter().enumerate() {
        validate_id("attachment id", &one.id)?;
        validate_chars("attachment name", &one.name, MAX_NAME_CHARS)?;
        validate_chars("attachment format", &one.format, MAX_FORMAT_CHARS)?;
        let facts = one.facts.to_string();
        validate_chars("attachment facts", &facts, MAX_FACTS_CHARS)?;
        conn.execute(
            "INSERT INTO message_attachments \
                (message_id, position, id, kind, name, format, bytes, facts) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                message_id,
                at as i64 + 1,
                one.id,
                one.kind.as_str(),
                one.name,
                one.format,
                one.bytes,
                facts
            ],
        )
        .map_err(|err| map_db_error(&err))?;
    }
    Ok(())
}

impl ConversationStore {
    /// Los de una conversación, por la pregunta a la que van. También los de otras versiones.
    pub fn attachments_of(
        &self,
        conversation_id: &str,
    ) -> Result<BTreeMap<String, Vec<StoredAttachment>>, StorageError> {
        validate_id("conversation id", conversation_id)?;
        let conn = self.conn();
        let mut statement = conn
            .prepare(
                "SELECT a.message_id, a.id, a.kind, a.name, a.format, a.bytes, a.facts \
                 FROM message_attachments a JOIN messages m ON m.id = a.message_id \
                 WHERE m.conversation_id = ?1 ORDER BY a.message_id, a.position",
            )
            .map_err(|err| map_db_error(&err))?;
        let rows = statement
            .query_map(params![conversation_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    StoredAttachment {
                        id: row.get(1)?,
                        kind: match row.get::<_, String>(2)?.as_str() {
                            "image" => AttachmentKind::Image,
                            _ => AttachmentKind::Document,
                        },
                        name: row.get(3)?,
                        format: row.get(4)?,
                        bytes: row.get(5)?,
                        // Una ficha dañada no impide ver la conversación.
                        facts: serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or_default(),
                    },
                ))
            })
            .map_err(|err| map_db_error(&err))?;
        let mut all: BTreeMap<String, Vec<StoredAttachment>> = BTreeMap::new();
        for row in rows {
            let (message, one) = row.map_err(|err| map_db_error(&err))?;
            all.entry(message).or_default().push(one);
        }
        Ok(all)
    }

    /// Todos, con la conversación de cada uno: lo que haya en las carpetas y no esté aquí, sobra.
    pub fn attachment_ids(&self) -> Result<Vec<(String, String)>, StorageError> {
        let conn = self.conn();
        let mut statement = conn
            .prepare(
                "SELECT DISTINCT m.conversation_id, a.id \
                 FROM message_attachments a JOIN messages m ON m.id = a.message_id",
            )
            .map_err(|err| map_db_error(&err))?;
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|err| map_db_error(&err))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|err| map_db_error(&err))
    }
}

#[cfg(test)]
mod tests;
