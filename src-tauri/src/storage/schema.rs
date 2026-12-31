//! Versionado del esquema (PRAGMA user_version) y migraciones transaccionales.
//!
//! La versión se guarda en el propio archivo de base de datos (PRAGMA
//! user_version), no en una tabla: es un entero en la cabecera del archivo,
//! se puede leer de forma barata antes de tocar cualquier tabla, y sobrevive
//! intacto a la apertura. Una base nueva queda en versión 0 y se migra de
//! forma atómica dentro de una transacción.
//!
//! Reglas:
//! - Versión de esquema FUTURA o desconocida => la base se rechaza intacta
//!   (no se escribe ni un byte del esquema ni de los datos).
//! - Migración en transacción: o se aplican todos los cambios o ninguno.
//! - Base ilegible o corrupta => error [`StorageError::Corrupted`]; jamás se
//!   borra ni se regenera el archivo: la aplicación debe informar y el
//!   usuario decide.
//!
//! Una base con datos pasa a la última versión en una sola transacción, por
//! muchos pasos que haya. Antes de cambiar una base con datos, el almacén guarda una
//! copia ([`super::upgrade`]).
//!
//! Versión 2 (T8, fase 1c): cada mensaje dice a cuál sigue y cada conversación,
//! qué rama se ve. Así una pregunta puede tener varias versiones.
//!
//! Versión 3 (T8, fase 2c): los proyectos de Programar, qué conversaciones son
//! de cada uno y los pasos que dio el modelo en cada respuesta.
//!
//! Versión 4 (T8, fase 3c, y T9, fase 1c): los cambios que propone el modelo y qué
//! se hizo con ellos, qué habilidades hay encendidas en cada sitio, y los proyectos
//! que el usuario ha quitado de la lista.
//!
//! Versión 5 (T9, fase 2d): qué se envió a una aplicación y qué decidió el usuario.
//!
//! Versión 6 (T10, fase 2): los resúmenes de lo que ya no le cabe al modelo.
//!
//! Versión 7 (T13): los archivos y las imágenes que lleva cada pregunta.

use rusqlite::Connection;

use crate::storage::types::StorageError;

/// Versión de esquema que implementa esta construcción de la aplicación.
pub const CURRENT_SCHEMA_VERSION: i64 = 7;

/// Sobre `message_count`: la primera propuesta de esquema usaba una columna
/// `GENERATED VIRTUAL` con `COUNT(*)` correlacionado. SQLite lo declara
/// inválido: la expresión de una columna generada **no admite subconsultas**
/// (y además referiría a una tabla creada después). Se aplica la alternativa
/// más simple correcta: `message_count` no se almacena, se calcula como
/// subconsulta escalar en la única lectura que la necesita
/// ([`super::store::ConversationStore::list_conversations`]), siempre exacta
/// y sin contador que mantener desincronizado. El coste es una cuenta por
/// conversación en cada listado, con el índice `idx_messages_conversation_seq`
/// cubriendo la búsqueda.
const MIGRATION_V1: &str = r#"
CREATE TABLE conversations (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    system_prompt TEXT,
    profile_id TEXT,
    model_id TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);
CREATE INDEX idx_conversations_updated_at ON conversations(updated_at_ms);

CREATE TABLE messages (
    id TEXT PRIMARY KEY NOT NULL,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content TEXT NOT NULL,
    reasoning_content TEXT,
    status TEXT CHECK (status IN (
        'submitting', 'streaming', 'cancelling',
        'completed', 'cancelled', 'failed', 'disconnected'
    )),
    request_id TEXT,
    profile_id TEXT,
    model_id TEXT,
    finish_reason TEXT,
    error_code TEXT,
    error_message TEXT,
    prompt_tokens INTEGER,
    completion_tokens INTEGER,
    total_tokens INTEGER,
    prompt_ms REAL,
    prompt_per_second REAL,
    prompt_per_token_ms REAL,
    predicted_ms REAL,
    predicted_per_second REAL,
    predicted_per_token_ms REAL,
    created_at_ms INTEGER NOT NULL,
    UNIQUE (conversation_id, seq)
);
CREATE INDEX idx_messages_conversation_seq ON messages(conversation_id, seq);
"#;

/// Las ramas de una conversación (T8, fase 1c).
///
/// - `parent_id`: a qué mensaje sigue; vacío en el primero. Sin clave ajena: al
///   borrar una conversación, SQLite tendría que buscar los hijos de cada
///   mensaje. Que exista y sea de la misma conversación lo comprueba el almacén.
/// - `active_message_id`: el último mensaje de la rama que se ve.
/// - `unread_messages`: cuántos mensajes anteriores ya no leyó el modelo al
///   escribir esta respuesta; vacío = no se sabe.
/// - `thinking`: cuánto se le pidió que pensara; vacío = lo normal.
///
/// Lo que ya había es una sola rama: cada mensaje sigue al anterior.
const MIGRATION_V2: &str = r#"
ALTER TABLE messages ADD COLUMN parent_id TEXT;
ALTER TABLE messages ADD COLUMN unread_messages INTEGER;
ALTER TABLE messages ADD COLUMN thinking TEXT CHECK (thinking IN ('off', 'deep'));
ALTER TABLE conversations ADD COLUMN active_message_id TEXT;
UPDATE messages SET parent_id = (
    SELECT previous.id FROM messages AS previous
    WHERE previous.conversation_id = messages.conversation_id AND previous.seq < messages.seq
    ORDER BY previous.seq DESC LIMIT 1
);
UPDATE conversations SET active_message_id = (
    SELECT newest.id FROM messages AS newest
    WHERE newest.conversation_id = conversations.id
    ORDER BY newest.seq DESC LIMIT 1
);
"#;

/// Los proyectos de Programar (T8, fase 2c).
///
/// - `projects`: la carpeta o el `.zip` que eligió el usuario.
/// - `conversations.project_id`: de qué proyecto es; vacío = del Chat.
/// - `message_steps`: qué miró el modelo en cada respuesta, dónde y cómo acabó.
///   **Nunca lo que leyó.** `source` dice de dónde sale la herramienta: hoy,
///   `project`. `dropped`: su resultado se quitó del contexto porque no cabía.
const MIGRATION_V3: &str = r#"
CREATE TABLE projects (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('folder', 'zip')),
    path TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    opened_at_ms INTEGER NOT NULL
);
ALTER TABLE conversations ADD COLUMN project_id TEXT REFERENCES projects(id);
CREATE INDEX idx_conversations_project ON conversations(project_id);
CREATE TABLE message_steps (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    source TEXT NOT NULL,
    tool TEXT NOT NULL,
    target TEXT,
    query TEXT,
    status TEXT NOT NULL CHECK (status IN ('done', 'failed', 'cancelled')),
    error TEXT,
    first_line INTEGER,
    last_line INTEGER,
    total INTEGER,
    cut INTEGER NOT NULL DEFAULT 0,
    dropped INTEGER NOT NULL DEFAULT 0,
    elapsed_ms INTEGER,
    PRIMARY KEY (message_id, position)
) WITHOUT ROWID;
"#;

/// Los cambios que propone el modelo en Programar (T8, fase 3c), uno por archivo y
/// respuesta.
///
/// - `edits`: qué texto se quita y cuál se pone; con eso se rehace si el archivo
///   ha cambiado. `hunks`: las líneas que se enseñan.
/// - `base_sha256`: lo que había en el archivo; vacío si es nuevo.
///   `result_sha256`: cómo queda, que es lo que el usuario acepta.
/// - `moved`: se rehízo sobre un archivo que ya no era el que leyó el modelo.
/// - `new_folders`: carpetas que se crearon al aplicarlo.
///
/// Lo que había antes en el archivo no está en la base: es una copia aparte.
///
/// Y de T9, fase 1c: `switched_on`, lo que hay encendido en una conversación o en un
/// proyecto, con la huella de lo que el usuario vio al encenderlo; y
/// `projects.unlisted`, un proyecto quitado de la lista, que guarda sus
/// conversaciones y vuelve al abrir otra vez su carpeta.
const MIGRATION_V4: &str = r#"
CREATE TABLE message_changes (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    path TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('proposed', 'applied', 'rejected', 'undone')),
    base_sha256 TEXT,
    result_sha256 TEXT NOT NULL,
    edits TEXT NOT NULL,
    hunks TEXT NOT NULL,
    added INTEGER NOT NULL,
    removed INTEGER NOT NULL,
    moved INTEGER NOT NULL DEFAULT 0,
    new_folders INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (message_id, position)
);
CREATE TABLE switched_on (
    conversation_id TEXT REFERENCES conversations(id) ON DELETE CASCADE,
    project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    CHECK ((conversation_id IS NULL) <> (project_id IS NULL))
);
CREATE INDEX idx_switched_on_conversation ON switched_on(conversation_id);
CREATE INDEX idx_switched_on_project ON switched_on(project_id);
ALTER TABLE projects ADD COLUMN unlisted INTEGER NOT NULL DEFAULT 0;
"#;

/// Lo que el modelo pidió a una aplicación (T9, fase 2d). Lo que ella contestó no se
/// guarda, como en Programar.
///
/// - `arguments`: los datos que se le enviaron, en JSON. Solo de las aplicaciones.
/// - `decision`: qué dijo el usuario (`once`, `conversation`, `before` = ya lo había
///   permitido, o `no`); vacío si no hubo que preguntar.
const MIGRATION_V5: &str = r#"
ALTER TABLE message_steps ADD COLUMN arguments TEXT;
ALTER TABLE message_steps ADD COLUMN decision TEXT;
"#;

/// Lo que lee el modelo cuando la conversación ya no le cabe (T10, fase 2): el resumen de
/// todo hasta un mensaje, incluido. Los mensajes no se tocan.
const MIGRATION_V6: &str = r#"
CREATE TABLE message_summaries (
    message_id TEXT PRIMARY KEY NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    content TEXT NOT NULL,
    model_id TEXT,
    created_at_ms INTEGER NOT NULL
) WITHOUT ROWID;
"#;

/// Los archivos adjuntos a una pregunta (T13): la ficha de cada uno.
///
/// - `id`: el nombre de lo que se guardó de él, en la carpeta de su conversación. La misma
///   pregunta hecha otra vez lleva el mismo: por eso no es único.
/// - `bytes`: lo que pesaba el archivo. **El archivo no se guarda**; de una imagen, la copia
///   reducida y sin la fecha ni el sitio.
/// - `facts`: páginas, hojas, filas o medidas, en JSON.
const MIGRATION_V7: &str = r#"
CREATE TABLE message_attachments (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('document', 'image')),
    name TEXT NOT NULL,
    format TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    facts TEXT NOT NULL,
    PRIMARY KEY (message_id, position)
) WITHOUT ROWID;
"#;

/// Ajustes por conexión exigidos por este módulo.
///
/// - `busy_timeout`: convierte bloqueos momentáneos (checkpoint de WAL,
///   segunda ventana de la aplicación arrancada a la vez) en esperas cortas
///   en lugar de errores inmediatos; agotado el plazo, el error de ocupación
///   se reporta como [`StorageError::Unavailable`] (reintentable).
/// - `foreign_keys`: SQLite lo desactiva por defecto y el modelo de datos
///   depende del `ON DELETE CASCADE`; es un ajuste **por conexión**, no del
///   archivo, así que se aplica en todas.
pub fn configure_connection(conn: &Connection, busy_timeout_ms: u32) -> Result<(), StorageError> {
    conn.busy_timeout(std::time::Duration::from_millis(u64::from(busy_timeout_ms)))
        .map_err(|_| StorageError::Unavailable)?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|_| StorageError::Unavailable)?;
    Ok(())
}
/// Activa WAL (journal por cola de ficheros) y lo **verifica**.
///
/// WAL permite lecturas concurrentes durante escrituras (listar conversaciones
/// mientras se guarda un turno) y escribe el archivo principal por enteros en
/// los checkpoints, no de forma parcial. El modo queda grabado en el archivo,
/// pero se restablece y comprueba en cada apertura: si `PRAGMA journal_mode`
/// no responde `wal` (p. ej. otro proceso sostiene el archivo con modo
/// incompatible), se aborta el arranque del almacén en vez de seguir con un
/// journal distinto del que los demás supuestos dan por bueno.
pub fn enable_wal(conn: &Connection) -> Result<(), StorageError> {
    let mut stmt = conn
        .prepare("PRAGMA journal_mode=WAL")
        .map_err(|_| StorageError::Unavailable)?;
    let mode: String = stmt
        .query_map([], |row| row.get(0))
        .map_err(|_| StorageError::Unavailable)?
        .next()
        .ok_or(StorageError::Unavailable)?
        .map_err(|_| StorageError::Unavailable)?;
    if mode.eq_ignore_ascii_case("wal") {
        Ok(())
    } else {
        Err(StorageError::Unavailable)
    }
}

/// Sincronización reducida, consciente y **declarada**.
///
/// Con `synchronous=NORMAL` sobre WAL, cada commit no fuerza un fsync: tras
/// un fallo de energía o del sistema operativo justo después de confirmar una
/// transacción, la última transacción puede perderse (o no perderse nada); la
/// estructura de la base sigue siendo íntegra y WAL la recupera en el
/// siguiente arranque. Trade-off aceptado explícitamente para conversaciones
/// locales frente al coste de fsync por turno. Ninguna promesa de "cero
/// pérdida" se hace ni puede hacerse desde esta capa.
pub fn set_synchronous_normal(conn: &Connection) -> Result<(), StorageError> {
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(|_| StorageError::Unavailable)?;
    Ok(())
}

/// Lee la versión de esquema actual. Base ilegible => [`StorageError::Corrupted`]
/// (el archivo no se ha tocado).
pub fn read_user_version(conn: &Connection) -> Result<i64, StorageError> {
    match conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)) {
        Ok(version) => Ok(version),
        Err(err) if is_corruption_error(&err) => Err(StorageError::Corrupted),
        Err(_) => Err(StorageError::Unavailable),
    }
}

fn write_user_version(conn: &Connection, version: i64) -> Result<(), StorageError> {
    conn.pragma_update(None, "user_version", version)
        .map_err(|_| StorageError::Unavailable)?;
    Ok(())
}

/// Rechaza versiones futuras o inválidas **antes** de cualquier escritura, de
/// modo que abrir una base incompatible no la modifique en absoluto.
pub fn check_version_supported(version: i64) -> Result<(), StorageError> {
    if version > CURRENT_SCHEMA_VERSION {
        return Err(StorageError::SchemaVersionFuture { found: version });
    }
    if version < 0 {
        // user_version es uint32 en la cabecera; negativo solo cabe vía PRAGMA
        // escrito a mano. Base que esta aplicación no debe tocar.
        return Err(StorageError::SchemaVersionFuture { found: version });
    }
    Ok(())
}

/// Deja la base en la versión esperada. Idempotente: una base ya en
/// [`CURRENT_SCHEMA_VERSION`] no se toca (`Ok(false)`). `Ok(true)` = se ejecutó
/// una migración. Estados de error: ver [`read_user_version`] y
/// [`check_version_supported`].
pub fn migrate(conn: &Connection) -> Result<bool, StorageError> {
    let current = read_user_version(conn)?;
    check_version_supported(current)?;
    if current == CURRENT_SCHEMA_VERSION {
        return Ok(false);
    }
    // check_version_supported ya descartó futuro e inválidos, y SQLite solo
    // produce 0 en archivos nuevos o válidos sin PRAGMA.
    if current == 0 {
        migrate_v0_to_v1(conn)?;
    }
    // Todos los pasos en una sola transacción: o queda en la última versión, o
    // como estaba, nunca en una intermedia de la que no hay copia.
    let failed = |err: rusqlite::Error| super::upgrade::failed(&err);
    let tx = conn.unchecked_transaction().map_err(failed)?;
    if current <= 1 {
        apply_v2(&tx)?;
    }
    if current <= 2 {
        tx.execute_batch(MIGRATION_V3).map_err(failed)?;
    }
    if current <= 3 {
        tx.execute_batch(MIGRATION_V4).map_err(failed)?;
    }
    if current <= 4 {
        tx.execute_batch(MIGRATION_V5).map_err(failed)?;
    }
    if current <= 5 {
        tx.execute_batch(MIGRATION_V6).map_err(failed)?;
    }
    tx.execute_batch(MIGRATION_V7).map_err(failed)?;
    tx.pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION)
        .map_err(failed)?;
    tx.commit().map_err(failed)?;
    Ok(true)
}

/// ¿Es una base con datos que hay que pasar a la versión actual?
pub fn needs_backup(version: i64) -> bool {
    version > 0 && version < CURRENT_SCHEMA_VERSION
}

fn migrate_v0_to_v1(conn: &Connection) -> Result<(), StorageError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|_| StorageError::Unavailable)?;
    tx.execute_batch(MIGRATION_V1).map_err(|err| {
        if is_corruption_error(&err) {
            StorageError::Corrupted
        } else {
            StorageError::Unavailable
        }
    })?;
    write_user_version(&tx, 1)?;
    tx.commit().map_err(|_| StorageError::Unavailable)
}

fn apply_v2(conn: &Connection) -> Result<(), StorageError> {
    let failed = |err: rusqlite::Error| super::upgrade::failed(&err);
    conn.execute_batch(MIGRATION_V2).map_err(failed)?;
    if !is_one_branch(conn).map_err(failed)? {
        return Err(StorageError::UpgradeFailed);
    }
    Ok(())
}

/// ¿Cada mensaje sigue al anterior de su conversación, y se ve hasta el último?
/// Se comprueba fila a fila, sin fiarse de la consulta que lo escribió.
fn is_one_branch(conn: &Connection) -> rusqlite::Result<bool> {
    let mut expected: std::collections::HashMap<String, Option<String>> = Default::default();
    let mut rows = conn.prepare(
        "SELECT conversation_id, id, parent_id FROM messages ORDER BY conversation_id, seq",
    )?;
    let mut rows = rows.query([])?;
    while let Some(row) = rows.next()? {
        let last = expected.entry(row.get(0)?).or_default();
        if row.get::<_, Option<String>>(2)? != *last {
            return Ok(false);
        }
        *last = Some(row.get(1)?);
    }
    let mut rows = conn.prepare("SELECT id, active_message_id FROM conversations")?;
    let mut rows = rows.query([])?;
    while let Some(row) = rows.next()? {
        let last = expected.remove(&row.get::<_, String>(0)?).flatten();
        if row.get::<_, Option<String>>(1)? != last {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Una base de la versión 1, como las de ForJalAI antes de la fase 1c de T8.
#[cfg(test)]
pub(super) fn create_v1(conn: &Connection) {
    migrate_v0_to_v1(conn).expect("esquema 1");
    enable_wal(conn).expect("modo WAL");
}

/// Una base de la versión 2, como las de ForJalAI antes de la fase 2 de T8.
#[cfg(test)]
pub(super) fn upgrade_to_v2(conn: &Connection) {
    apply_v2(conn).expect("esquema 2");
    write_user_version(conn, 2).expect("versión 2");
}

/// Una base de la versión 3, como las de ForJalAI antes de la fase 3 de T8.
#[cfg(test)]
pub(super) fn upgrade_to_v3(conn: &Connection) {
    upgrade_to_v2(conn);
    conn.execute_batch(MIGRATION_V3).expect("esquema 3");
    write_user_version(conn, 3).expect("versión 3");
}

/// Una base de la versión 4, como las de ForJalAI antes de la fase 2 de T9.
#[cfg(test)]
pub(super) fn upgrade_to_v4(conn: &Connection) {
    upgrade_to_v3(conn);
    conn.execute_batch(MIGRATION_V4).expect("esquema 4");
    write_user_version(conn, 4).expect("versión 4");
}

/// Una base de la versión 5, como las de ForJalAI antes de la fase 2 de T10.
#[cfg(test)]
pub(super) fn upgrade_to_v5(conn: &Connection) {
    upgrade_to_v4(conn);
    conn.execute_batch(MIGRATION_V5).expect("esquema 5");
    write_user_version(conn, 5).expect("versión 5");
}

/// Una base de la versión 6, como las de ForJalAI antes de T13.
#[cfg(test)]
pub(super) fn upgrade_to_v6(conn: &Connection) {
    upgrade_to_v5(conn);
    conn.execute_batch(MIGRATION_V6).expect("esquema 6");
    write_user_version(conn, 6).expect("versión 6");
}

/// Lo mismo que [`HALF_WAY`], de los cambios a las versiones siguientes.
#[cfg(test)]
pub(super) const HALF_WAY_V3: &str = MIGRATION_V3;
#[cfg(test)]
pub(super) const HALF_WAY_V4: &str = MIGRATION_V4;
#[cfg(test)]
pub(super) const HALF_WAY_V5: &str = MIGRATION_V5;
#[cfg(test)]
pub(super) const HALF_WAY_V6: &str = MIGRATION_V6;
#[cfg(test)]
pub(super) const HALF_WAY_V7: &str = MIGRATION_V7;

/// El cambio a la versión 2, sin terminar: lo que habría escrito si algo lo
/// corta a mitad.
#[cfg(test)]
pub(super) const HALF_WAY: &str = MIGRATION_V2;

/// Errores de ilegitilidad/corrupción del archivo. Nunca se borra ni
/// regenera la base por ellos.
pub fn is_corruption_error(err: &rusqlite::Error) -> bool {
    matches!(
        err.sqlite_error_code(),
        Some(rusqlite::ffi::ErrorCode::DatabaseCorrupt)
            | Some(rusqlite::ffi::ErrorCode::NotADatabase)
    )
}

/// Bloqueo tras agotar el `busy_timeout`.
pub fn is_busy_error(err: &rusqlite::Error) -> bool {
    matches!(
        err.sqlite_error_code(),
        Some(rusqlite::ffi::ErrorCode::DatabaseBusy)
    )
}
