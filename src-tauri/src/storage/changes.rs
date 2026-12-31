//! Los cambios que propone el modelo y qué se hizo con cada uno (T8, fase 3c).
//!
//! Se guardan con la respuesta en la que se propusieron y se van con ella. Lo que
//! había antes en el archivo no está aquí: es una copia aparte
//! ([`crate::projects::copies`]).

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use super::store::{ConversationStore, map_db_error, validate_chars, validate_id};
use super::types::{ChangeState, StorageError, StoredChange};

/// Archivos que se cambian en una respuesta. El bucle para bastante antes.
const MAX_CHANGES: i64 = 1_000;
const MAX_PATH_CHARS: usize = 1_024;
/// Un archivo no pasa de 1 MB, y lo que se quita y lo que se pone van dos veces.
const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;

const COLUMNS: &str = "x.position, x.path, x.state, x.base_sha256, x.result_sha256, x.edits, \
     x.hunks, x.added, x.removed, x.moved, x.new_folders";

fn row_to_change(row: &rusqlite::Row<'_>, from: usize) -> rusqlite::Result<StoredChange> {
    let json = |at: usize| -> rusqlite::Result<Value> {
        let text: String = row.get(from + at)?;
        serde_json::from_str(&text).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                from + at,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })
    };
    let state: String = row.get(from + 2)?;
    let base: Option<String> = row.get(from + 3)?;
    Ok(StoredChange {
        position: row.get(from)?,
        path: row.get(from + 1)?,
        state: ChangeState::parse(&state).unwrap_or(ChangeState::Rejected),
        creates: base.is_none(),
        base,
        result: row.get(from + 4)?,
        edits: json(5)?,
        hunks: json(6)?,
        added: row.get(from + 7)?,
        removed: row.get(from + 8)?,
        moved: row.get(from + 9)?,
        new_folders: row.get(from + 10)?,
    })
}

impl ConversationStore {
    /// Guarda un cambio de una respuesta, o lo pone al día si ya estaba. Uno que ya
    /// no cambia nada, y que nadie ha aplicado, se quita.
    pub fn save_change(&self, message_id: &str, change: &StoredChange) -> Result<(), StorageError> {
        validate_id("message id", message_id)?;
        if !(1..=MAX_CHANGES).contains(&change.position) {
            return Err(StorageError::InvalidInput(
                "cambio fuera de rango".to_string(),
            ));
        }
        validate_chars("change path", &change.path, MAX_PATH_CHARS)?;
        let (edits, hunks) = (change.edits.to_string(), change.hunks.to_string());
        if edits.len() + hunks.len() > MAX_TEXT_BYTES {
            return Err(StorageError::TooLarge {
                field: "change".to_string(),
                limit: MAX_TEXT_BYTES,
            });
        }
        let conn = self.conn();
        let empty = change.hunks.as_array().is_none_or(Vec::is_empty);
        if empty && change.state == ChangeState::Proposed {
            conn.execute(
                "DELETE FROM message_changes WHERE message_id = ?1 AND position = ?2",
                params![message_id, change.position],
            )
            .map_err(|err| map_db_error(&err))?;
            return Ok(());
        }
        let saved = conn
            .execute(
                "INSERT INTO message_changes (message_id, position, path, state, base_sha256, \
                    result_sha256, edits, hunks, added, removed, moved, new_folders) \
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12 \
                 FROM messages WHERE id = ?1 AND role = 'assistant' \
                 ON CONFLICT (message_id, position) DO UPDATE SET \
                    path = excluded.path, state = excluded.state, \
                    base_sha256 = excluded.base_sha256, result_sha256 = excluded.result_sha256, \
                    edits = excluded.edits, hunks = excluded.hunks, added = excluded.added, \
                    removed = excluded.removed, moved = excluded.moved, \
                    new_folders = excluded.new_folders",
                params![
                    message_id,
                    change.position,
                    change.path,
                    change.state.as_str(),
                    change.base,
                    change.result,
                    edits,
                    hunks,
                    change.added,
                    change.removed,
                    change.moved,
                    change.new_folders,
                ],
            )
            .map_err(|err| map_db_error(&err))?;
        if saved == 0 {
            return Err(StorageError::MessageNotFound(message_id.to_string()));
        }
        Ok(())
    }

    /// Un cambio y de qué proyecto es.
    pub fn change(
        &self,
        message_id: &str,
        position: i64,
    ) -> Result<Option<(String, StoredChange)>, StorageError> {
        validate_id("message id", message_id)?;
        self.conn()
            .query_row(
                &format!(
                    "SELECT c.project_id, {COLUMNS} FROM message_changes x \
                     JOIN messages m ON m.id = x.message_id \
                     JOIN conversations c ON c.id = m.conversation_id \
                     WHERE x.message_id = ?1 AND x.position = ?2 AND c.project_id IS NOT NULL"
                ),
                params![message_id, position],
                |row| Ok((row.get(0)?, row_to_change(row, 1)?)),
            )
            .optional()
            .map_err(|err| map_db_error(&err))
    }

    /// Los cambios de una conversación, por la respuesta que los propuso.
    pub(super) fn changes_of(
        &self,
        conversation_id: &str,
    ) -> Result<BTreeMap<String, Vec<StoredChange>>, StorageError> {
        let conn = self.conn();
        let mut statement = conn
            .prepare(&format!(
                "SELECT x.message_id, {COLUMNS} FROM message_changes x \
                 JOIN messages m ON m.id = x.message_id \
                 WHERE m.conversation_id = ?1 ORDER BY x.message_id, x.position"
            ))
            .map_err(|err| map_db_error(&err))?;
        let rows = statement
            .query_map(params![conversation_id], |row| {
                Ok((row.get::<_, String>(0)?, row_to_change(row, 1)?))
            })
            .map_err(|err| map_db_error(&err))?;
        let mut changes: BTreeMap<String, Vec<StoredChange>> = BTreeMap::new();
        for row in rows {
            let (message, change) = row.map_err(|err| map_db_error(&err))?;
            changes.entry(message).or_default().push(change);
        }
        Ok(changes)
    }
}

#[cfg(test)]
mod tests;
