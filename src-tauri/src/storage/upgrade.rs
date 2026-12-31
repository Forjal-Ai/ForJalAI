//! La copia de seguridad que se guarda antes de cambiar el esquema de una base
//! con datos (T8, fase 1c; decisión 123).
//!
//! La hace SQLite (`VACUUM INTO`), no el sistema de archivos: en modo WAL los
//! últimos mensajes pueden no estar aún en el archivo principal. Se escribe con
//! otro nombre, se abre, se compara con el original y solo entonces recibe el
//! suyo; si algo de eso falla, la base no se toca.
//!
//! Queda junto a la base, con la fecha en el nombre, para poder volver a una
//! versión anterior de ForJalAI, que no sabe abrir el esquema nuevo. Lleva las
//! conversaciones enteras, también las que se borren después: por eso se quita
//! sola a los [`KEPT_DAYS`] días.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, params};

use super::schema::read_user_version;
use super::types::StorageError;

/// Días que se guarda la copia.
const KEPT_DAYS: f64 = 30.0;

/// Copia la base entera junto a ella y la comprueba. Devuelve dónde está.
pub(super) fn back_up(conn: &Connection, base: &Path) -> Result<PathBuf, StorageError> {
    let stamp: String = conn
        .query_row(
            "SELECT strftime('%Y%m%d-%H%M%S', 'now', 'localtime')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| failed(&error))?;
    let copy = base.with_file_name(format!("{}{stamp}.sqlite3", prefix(base)));
    let partial = copy.with_extension("parcial");
    let made = write(conn, &partial).and_then(|()| {
        std::fs::rename(&partial, &copy).map_err(|error| failed_file(&error))?;
        Ok(copy)
    });
    if made.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    made
}

fn write(conn: &Connection, partial: &Path) -> Result<(), StorageError> {
    let target = partial.to_str().ok_or(StorageError::UpgradeFailed)?;
    conn.execute("VACUUM INTO ?1", params![target])
        .map_err(|error| failed(&error))?;
    // SQLite no espera a que la copia llegue al disco.
    std::fs::OpenOptions::new()
        .write(true)
        .open(partial)
        .and_then(|file| file.sync_all())
        .map_err(|error| failed_file(&error))?;

    check(conn, partial)
}

/// La copia se abre, está sana y tiene lo mismo que el original.
fn check(conn: &Connection, copy: &Path) -> Result<(), StorageError> {
    let copy = Connection::open_with_flags(
        copy,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| failed(&error))?;
    let healthy: String = copy
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .map_err(|error| failed(&error))?;
    let same = read_user_version(&copy)? == read_user_version(conn)?
        && figures(&copy).map_err(|error| failed(&error))?
            == figures(conn).map_err(|error| failed(&error))?;
    if healthy != "ok" || !same {
        return Err(StorageError::UpgradeFailed);
    }
    Ok(())
}

/// Lo que tiene que coincidir: cuántas conversaciones, cuántos mensajes y
/// cuánto texto. El texto no se lee.
fn figures(conn: &Connection) -> rusqlite::Result<(i64, i64, i64)> {
    conn.query_row(
        "SELECT (SELECT COUNT(*) FROM conversations), COUNT(*), \
            COALESCE(SUM(LENGTH(content) + LENGTH(COALESCE(reasoning_content, ''))), 0) \
         FROM messages",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
}

/// Quita las copias de esta base con más de [`KEPT_DAYS`] días, y los restos de
/// una que se cortó a mitad. Solo con la base ya abierta y en su sitio, y solo
/// archivos con el nombre exacto que les pone ForJalAI.
pub(super) fn prune(conn: &Connection, base: &Path) {
    let Some(Ok(entries)) = base.parent().map(std::fs::read_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((stamp, partial)) = name.to_str().and_then(|name| parse(base, name)) else {
            continue;
        };
        let old = conn
            .query_row(
                "SELECT julianday('now', 'localtime') - julianday(?1) > ?2",
                params![stamp, KEPT_DAYS],
                |row| row.get(0),
            )
            .unwrap_or(false);
        if partial || old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// `conversations-copia-`, detrás de lo cual va la fecha.
fn prefix(base: &Path) -> String {
    let stem = base.file_stem().unwrap_or_default().to_string_lossy();
    format!("{stem}-copia-")
}

/// La fecha de una copia de esta base (`AAAA-MM-DD HH:MM:SS`) y si está a
/// medias; `None` si el archivo no es una de ellas.
fn parse(base: &Path, name: &str) -> Option<(String, bool)> {
    let rest = name.strip_prefix(&prefix(base))?;
    let (stamp, partial) = match rest.split_once('.')? {
        (stamp, "sqlite3") => (stamp, false),
        (stamp, "parcial") => (stamp, true),
        _ => return None,
    };
    let shape = stamp.len() == 15
        && stamp.bytes().enumerate().all(|(at, byte)| {
            if at == 8 {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        });
    shape.then(|| {
        let [year, month, day, hour, minute, second] =
            [0..4, 4..6, 6..8, 9..11, 11..13, 13..15].map(|part| &stamp[part]);
        (
            format!("{year}-{month}-{day} {hour}:{minute}:{second}"),
            partial,
        )
    })
}

/// Un fallo de SQLite al preparar el cambio de esquema: por falta de sitio, que
/// tiene arreglo, o por otra cosa.
pub(super) fn failed(error: &rusqlite::Error) -> StorageError {
    match error.sqlite_error_code() {
        Some(rusqlite::ffi::ErrorCode::DiskFull) => StorageError::UpgradeNoSpace,
        _ => StorageError::UpgradeFailed,
    }
}

fn failed_file(error: &std::io::Error) -> StorageError {
    match error.kind() {
        std::io::ErrorKind::StorageFull => StorageError::UpgradeNoSpace,
        _ => StorageError::UpgradeFailed,
    }
}

#[cfg(test)]
mod tests;
