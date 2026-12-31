//! Qué está encendido, y dónde (T9, fases 1c y 2c): una habilidad o una aplicación en
//! una conversación del Chat o en un proyecto entero de Programar.
//!
//! De cada cosa se guarda la huella de lo que el usuario vio al encenderla. Si deja
//! de ser esa, ya no cuenta como encendida.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::store::{ConversationStore, map_db_error, validate_chars, validate_id};
use super::types::StorageError;

/// El de una herramienta lleva delante el de su aplicación.
const MAX_NAME_CHARS: usize = 200;
/// Cosas encendidas a la vez en un sitio.
const MAX_ON: i64 = 500;

/// Dónde se enciende.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "camelCase")]
pub enum Place {
    Conversation(String),
    Project(String),
}

impl Place {
    fn columns(&self) -> (Option<&str>, Option<&str>) {
        match self {
            Self::Conversation(id) => (Some(id), None),
            Self::Project(id) => (None, Some(id)),
        }
    }

    fn check(&self) -> Result<(), StorageError> {
        match self {
            Self::Conversation(id) => validate_id("conversation id", id),
            Self::Project(id) => validate_id("project id", id),
        }
    }
}

/// Una cosa encendida.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Switch {
    /// `skill`, una habilidad de ForJalAI; `projectSkill`, una que trae el proyecto;
    /// `app`, una aplicación; `appTool`, una herramienta suya que el modelo puede usar
    /// sin preguntar en esta conversación (T9, fase 2).
    pub kind: String,
    pub name: String,
    pub fingerprint: String,
}

/// Las clases en las que no puede haber dos con el mismo nombre. El modelo distingue las
/// habilidades solo por él, vengan de donde vengan; una aplicación es otra cosa, y puede
/// llamarse como una habilidad.
fn rivals(kind: &str) -> [&str; 2] {
    match kind {
        "skill" | "projectSkill" => ["skill", "projectSkill"],
        kind => [kind, kind],
    }
}

/// Dos `NULL` no son iguales para SQLite: con esto se compara el sitio entero.
const HERE: &str = "conversation_id IS ?1 AND project_id IS ?2";

impl ConversationStore {
    /// Lo que hay encendido en un sitio, por el orden en que se encendió.
    pub fn switches(&self, place: &Place) -> Result<Vec<Switch>, StorageError> {
        place.check()?;
        let (conversation, project) = place.columns();
        let conn = self.conn();
        let mut statement = conn
            .prepare(&format!(
                "SELECT kind, name, fingerprint FROM switched_on WHERE {HERE} ORDER BY rowid"
            ))
            .map_err(|err| map_db_error(&err))?;
        let rows = statement
            .query_map(params![conversation, project], |row| {
                Ok(Switch {
                    kind: row.get(0)?,
                    name: row.get(1)?,
                    fingerprint: row.get(2)?,
                })
            })
            .map_err(|err| map_db_error(&err))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|err| map_db_error(&err))
    }

    /// Enciende algo. Lo que hubiera con el mismo nombre en ese sitio se apaga, si el
    /// modelo no podría distinguirlos ([`rivals`]).
    pub fn switch_on(&self, place: &Place, switch: &Switch) -> Result<(), StorageError> {
        place.check()?;
        for text in [&switch.kind, &switch.name, &switch.fingerprint] {
            validate_chars("switch", text, MAX_NAME_CHARS)?;
        }
        let (conversation, project) = place.columns();
        let [one, other] = rivals(&switch.kind);
        let conn = self.conn();
        let tx = conn
            .unchecked_transaction()
            .map_err(|err| map_db_error(&err))?;
        tx.execute(
            &format!("DELETE FROM switched_on WHERE {HERE} AND name = ?3 AND kind IN (?4, ?5)"),
            params![conversation, project, switch.name, one, other],
        )
        .map_err(|err| map_db_error(&err))?;
        let on: i64 = tx
            .query_row(
                &format!("SELECT COUNT(*) FROM switched_on WHERE {HERE}"),
                params![conversation, project],
                |row| row.get(0),
            )
            .map_err(|err| map_db_error(&err))?;
        if on >= MAX_ON {
            return Err(StorageError::InvalidInput(
                "demasiadas cosas encendidas".to_string(),
            ));
        }
        tx.execute(
            "INSERT INTO switched_on (conversation_id, project_id, kind, name, fingerprint) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                conversation,
                project,
                switch.kind,
                switch.name,
                switch.fingerprint
            ],
        )
        .map_err(|err| map_db_error(&err))?;
        tx.commit().map_err(|err| map_db_error(&err))
    }

    pub fn switch_off(&self, place: &Place, kind: &str, name: &str) -> Result<(), StorageError> {
        place.check()?;
        let (conversation, project) = place.columns();
        let [one, other] = rivals(kind);
        self.conn()
            .execute(
                &format!("DELETE FROM switched_on WHERE {HERE} AND name = ?3 AND kind IN (?4, ?5)"),
                params![conversation, project, name, one, other],
            )
            .map_err(|err| map_db_error(&err))?;
        Ok(())
    }

    /// En cuántas conversaciones y en cuántos proyectos está encendida.
    pub fn switched_places(&self, kind: &str, name: &str) -> Result<(i64, i64), StorageError> {
        self.conn()
            .query_row(
                "SELECT COUNT(conversation_id), COUNT(project_id) FROM switched_on \
                 WHERE kind = ?1 AND name = ?2",
                params![kind, name],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|err| map_db_error(&err))
    }

    /// La habilidad es otra versión y el usuario la acaba de ver: donde estaba
    /// encendida, sigue. Con `None` se quita de todas partes.
    pub fn switches_follow(
        &self,
        kind: &str,
        name: &str,
        fingerprint: Option<&str>,
    ) -> Result<(), StorageError> {
        let conn = self.conn();
        match fingerprint {
            Some(fingerprint) => conn.execute(
                "UPDATE switched_on SET fingerprint = ?3 WHERE kind = ?1 AND name = ?2",
                params![kind, name, fingerprint],
            ),
            None => conn.execute(
                "DELETE FROM switched_on WHERE kind = ?1 AND name = ?2",
                params![kind, name],
            ),
        }
        .map_err(|err| map_db_error(&err))?;
        Ok(())
    }
}

impl ConversationStore {
    /// Se ha quitado una aplicación: se apaga donde estuviera, y con ella los permisos de
    /// sus herramientas, que se guardan como `aplicación/herramienta` (T9, fase 2).
    pub fn app_forget(&self, app: &str) -> Result<(), StorageError> {
        self.conn()
            .execute(
                "DELETE FROM switched_on WHERE (kind = 'app' AND name = ?1) \
                 OR (kind = 'appTool' AND substr(name, 1, length(?1) + 1) = ?1 || '/')",
                params![app],
            )
            .map_err(|err| map_db_error(&err))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
