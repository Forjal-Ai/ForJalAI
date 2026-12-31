//! Los proyectos de Programar y los pasos de cada respuesta (T8, fase 2c).

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, params};

use super::store::{ConversationStore, map_db_error, validate_chars, validate_id};
use super::types::{MAX_TITLE_CHARS, ProjectKind, ProjectRecord, StorageError, StoredStep};

/// La ruta más larga que da Windows.
const MAX_PATH_CHARS: usize = 32_768;
/// Lo que se guarda de una ruta o de un texto buscado: los escribe el modelo.
const MAX_STEP_TEXT_CHARS: usize = 1_024;
/// Lo que se envía a una aplicación. El bucle no deja pasar ni la cuarta parte.
const MAX_ARGUMENTS_CHARS: usize = 1024 * 1024;
/// Pasos de una respuesta. El bucle para bastante antes.
const MAX_STEPS: i64 = 1_000;

const COLUMNS: &str = "id, name, kind, path, created_at_ms, opened_at_ms";

fn row_to_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectRecord> {
    Ok(ProjectRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: match row.get::<_, String>(2)?.as_str() {
            "zip" => ProjectKind::Zip,
            _ => ProjectKind::Folder,
        },
        path: row.get(3)?,
        created_at_ms: row.get(4)?,
        opened_at_ms: row.get(5)?,
    })
}

impl ConversationStore {
    /// Los de la lista, el último abierto primero.
    pub fn projects(&self) -> Result<Vec<ProjectRecord>, StorageError> {
        self.projects_where("WHERE unlisted = 0")
    }

    fn projects_where(&self, which: &str) -> Result<Vec<ProjectRecord>, StorageError> {
        let conn = self.conn();
        let mut statement = conn
            .prepare(&format!(
                "SELECT {COLUMNS} FROM projects {which} ORDER BY opened_at_ms DESC, id ASC"
            ))
            .map_err(|err| map_db_error(&err))?;
        let rows = statement
            .query_map([], row_to_project)
            .map_err(|err| map_db_error(&err))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|err| map_db_error(&err))
    }

    /// El que está en esa ruta, aunque se haya quitado de la lista.
    pub fn project_at(&self, path: &str) -> Result<Option<ProjectRecord>, StorageError> {
        let path = path.to_lowercase();
        Ok(self
            .projects_where("")?
            .into_iter()
            .find(|project| project.path.to_lowercase() == path))
    }

    /// Apunta que se ha abierto. Una carpeta que ya se conocía sigue siendo el
    /// mismo proyecto, con sus conversaciones: Windows no distingue mayúsculas. Si se
    /// había quitado de la lista, vuelve.
    pub fn project_opened(&self, new: ProjectRecord) -> Result<ProjectRecord, StorageError> {
        validate_id("project id", &new.id)?;
        validate_chars("project name", &new.name, MAX_TITLE_CHARS)?;
        validate_chars("project path", &new.path, MAX_PATH_CHARS)?;
        let known = self.project_at(&new.path)?;
        let conn = self.conn();
        if let Some(known) = known {
            conn.execute(
                "UPDATE projects SET opened_at_ms = ?1, kind = ?2, path = ?3, unlisted = 0 \
                 WHERE id = ?4",
                params![new.opened_at_ms, new.kind.as_str(), new.path, known.id],
            )
            .map_err(|err| map_db_error(&err))?;
            return Ok(ProjectRecord {
                id: known.id,
                name: known.name,
                created_at_ms: known.created_at_ms,
                ..new
            });
        }
        conn.execute(
            &format!("INSERT INTO projects ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"),
            params![
                new.id,
                new.name,
                new.kind.as_str(),
                new.path,
                new.created_at_ms,
                new.opened_at_ms
            ],
        )
        .map_err(|err| map_db_error(&err))?;
        Ok(new)
    }

    /// Quita un proyecto de la lista. Ni la carpeta ni sus conversaciones se tocan.
    /// Devuelve cuántas guarda (T9, fase 1c).
    pub fn project_unlist(&self, id: &str) -> Result<i64, StorageError> {
        validate_id("project id", id)?;
        let conn = self.conn();
        conn.execute(
            "UPDATE projects SET unlisted = 1 WHERE id = ?1",
            params![id],
        )
        .map_err(|err| map_db_error(&err))?;
        conn.query_row(
            "SELECT COUNT(*) FROM conversations WHERE project_id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|err| map_db_error(&err))
    }

    /// Lo que era un `.zip` está ahora en una carpeta: es el mismo proyecto, con sus
    /// conversaciones (T8, fase 3b).
    pub fn project_moved(&self, project: &ProjectRecord) -> Result<(), StorageError> {
        validate_id("project id", &project.id)?;
        validate_chars("project path", &project.path, MAX_PATH_CHARS)?;
        let moved = self
            .conn()
            .execute(
                "UPDATE projects SET kind = ?1, path = ?2 WHERE id = ?3",
                params![project.kind.as_str(), project.path, project.id],
            )
            .map_err(|err| map_db_error(&err))?;
        if moved == 0 {
            return Err(StorageError::InvalidInput("no existe ese proyecto".into()));
        }
        Ok(())
    }

    /// De qué proyecto es una conversación; `None` = del Chat, o no existe.
    pub fn project_of(&self, conversation_id: &str) -> Result<Option<String>, StorageError> {
        validate_id("conversation id", conversation_id)?;
        Ok(self
            .conn()
            .query_row(
                "SELECT project_id FROM conversations WHERE id = ?1",
                params![conversation_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(|err| map_db_error(&err))?
            .flatten())
    }

    /// Guarda un paso, o lo cambia si ya estaba (cuando su resultado deja de
    /// caber). Solo de una respuesta.
    pub fn save_step(&self, message_id: &str, step: &StoredStep) -> Result<(), StorageError> {
        validate_id("message id", message_id)?;
        if !(1..=MAX_STEPS).contains(&step.position) {
            return Err(StorageError::InvalidInput(
                "paso fuera de rango".to_string(),
            ));
        }
        for text in [&step.target, &step.query, &step.error]
            .into_iter()
            .flatten()
        {
            validate_chars("step", text, MAX_STEP_TEXT_CHARS)?;
        }
        if let Some(sent) = &step.arguments {
            validate_chars("step arguments", sent, MAX_ARGUMENTS_CHARS)?;
        }
        let saved = self
            .conn()
            .execute(
                "INSERT INTO message_steps (message_id, position, source, tool, target, query, \
                    status, error, first_line, last_line, total, cut, dropped, elapsed_ms, \
                    arguments, decision) \
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16 \
                 FROM messages WHERE id = ?1 AND role = 'assistant' \
                 ON CONFLICT (message_id, position) DO UPDATE SET \
                    status = excluded.status, error = excluded.error, \
                    dropped = excluded.dropped",
                params![
                    message_id,
                    step.position,
                    step.source,
                    step.tool,
                    step.target,
                    step.query,
                    step.status,
                    step.error,
                    step.first_line,
                    step.last_line,
                    step.total,
                    step.cut,
                    step.dropped,
                    step.elapsed_ms,
                    step.arguments,
                    step.decision,
                ],
            )
            .map_err(|err| map_db_error(&err))?;
        if saved == 0 {
            return Err(StorageError::MessageNotFound(message_id.to_string()));
        }
        Ok(())
    }

    /// Los pasos de una conversación, por la respuesta en la que se dieron.
    pub(super) fn steps_of(
        &self,
        conversation_id: &str,
    ) -> Result<BTreeMap<String, Vec<StoredStep>>, StorageError> {
        let conn = self.conn();
        let mut statement = conn
            .prepare(
                "SELECT s.message_id, s.position, s.source, s.tool, s.target, s.query, s.status, \
                    s.error, s.first_line, s.last_line, s.total, s.cut, s.dropped, s.elapsed_ms, \
                    s.arguments, s.decision \
                 FROM message_steps s JOIN messages m ON m.id = s.message_id \
                 WHERE m.conversation_id = ?1 ORDER BY s.message_id, s.position",
            )
            .map_err(|err| map_db_error(&err))?;
        let rows = statement
            .query_map(params![conversation_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    StoredStep {
                        position: row.get(1)?,
                        source: row.get(2)?,
                        tool: row.get(3)?,
                        target: row.get(4)?,
                        query: row.get(5)?,
                        status: row.get(6)?,
                        error: row.get(7)?,
                        first_line: row.get(8)?,
                        last_line: row.get(9)?,
                        total: row.get(10)?,
                        cut: row.get(11)?,
                        dropped: row.get(12)?,
                        elapsed_ms: row.get(13)?,
                        arguments: row.get(14)?,
                        decision: row.get(15)?,
                    },
                ))
            })
            .map_err(|err| map_db_error(&err))?;
        let mut steps: BTreeMap<String, Vec<StoredStep>> = BTreeMap::new();
        for row in rows {
            let (message, step) = row.map_err(|err| map_db_error(&err))?;
            steps.entry(message).or_default().push(step);
        }
        Ok(steps)
    }
}

#[cfg(test)]
mod tests;
