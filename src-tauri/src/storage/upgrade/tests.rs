//! Pasar al esquema de ahora desde los anteriores (T8, fases 1c, 2c y 3c; T9, 2d, y T10, 2):
//! con bases como las que dejaba cada versión, y con lo que puede salir mal.

use super::*;
use crate::storage::lock_xproc::Auxiliar;
use crate::storage::schema;
use crate::storage::store::ConversationStore;
use crate::storage::types::MessageStatus;

struct Folder(PathBuf);

impl Folder {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("lawa-upgrade-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn base(&self) -> PathBuf {
        self.0.join("conversations.sqlite3")
    }
    /// Lo que hay en la carpeta que no es la base ni lo suyo.
    fn others(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| !name.starts_with("conversations.sqlite3"))
            .collect();
        names.sort();
        names
    }
    /// Una base de una versión anterior con esas conversaciones, cerrada del todo.
    fn base_at(&self, version: i64, conversations: &[(&str, &[&str])]) -> Vec<String> {
        let rows = self.old_base(conversations);
        let conn = Connection::open(self.base()).unwrap();
        match version {
            2 => schema::upgrade_to_v2(&conn),
            3 => schema::upgrade_to_v3(&conn),
            4 => schema::upgrade_to_v4(&conn),
            5 => schema::upgrade_to_v5(&conn),
            6 => schema::upgrade_to_v6(&conn),
            _ => {}
        }
        rows
    }
    /// Una base de la versión 1 con esas conversaciones (id, estados de sus
    /// respuestas), cerrada del todo.
    fn old_base(&self, conversations: &[(&str, &[&str])]) -> Vec<String> {
        let conn = Connection::open(self.base()).unwrap();
        schema::create_v1(&conn);
        conn.execute_batch("BEGIN").unwrap();
        for (at, (id, answers)) in conversations.iter().enumerate() {
            conn.execute(
                "INSERT INTO conversations VALUES (?1, 'Título ' || ?1, NULL, NULL, NULL, ?2, ?2)",
                params![id, at as i64],
            )
            .unwrap();
            for (turn, status) in answers.iter().enumerate() {
                let seq = turn as i64 * 2 + 1;
                conn.execute(
                    "INSERT INTO messages (id, conversation_id, seq, role, content, created_at_ms) \
                     VALUES (?1 || '-p' || ?2, ?1, ?2, 'user', 'Pregunta ñ ' || ?2, ?2)",
                    params![id, seq],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO messages (id, conversation_id, seq, role, content, \
                        reasoning_content, status, profile_id, model_id, completion_tokens, \
                        predicted_per_second, predicted_ms, created_at_ms) \
                     VALUES (?1 || '-r' || ?2, ?1, ?2, 'assistant', 'Respuesta ' || ?2, 'pienso', \
                        ?3, 'perfil', 'modelo', ?2 * 10, 12.5, 100.25, ?2)",
                    params![id, seq + 1, status],
                )
                .unwrap();
            }
        }
        conn.execute_batch("COMMIT").unwrap();
        dump(&conn)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        for _ in 0..12 {
            if std::fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
}

/// Todo lo que guardaba la versión 1, fila a fila: si no cambia, tampoco cambia
/// ninguna cifra de Rendimiento, de su CSV ni del recomendador, que salen de ahí.
fn dump(conn: &Connection) -> Vec<String> {
    let mut rows = Vec::new();
    for sql in [
        "SELECT id, title, system_prompt, profile_id, model_id, created_at_ms, updated_at_ms \
         FROM conversations ORDER BY id",
        "SELECT id, conversation_id, seq, role, content, reasoning_content, status, request_id, \
            profile_id, model_id, finish_reason, error_code, error_message, prompt_tokens, \
            completion_tokens, total_tokens, prompt_ms, prompt_per_second, prompt_per_token_ms, \
            predicted_ms, predicted_per_second, predicted_per_token_ms, created_at_ms \
         FROM messages ORDER BY id",
    ] {
        let mut statement = conn.prepare(sql).unwrap();
        let columns = statement.column_count();
        let mut found = statement.query([]).unwrap();
        while let Some(row) = found.next().unwrap() {
            let values: Vec<String> = (0..columns)
                .map(|column| format!("{:?}", row.get_ref(column).unwrap()))
                .collect();
            rows.push(values.join("|"));
        }
    }
    rows
}

fn version(path: &Path) -> i64 {
    read_user_version(&Connection::open(path).unwrap()).unwrap()
}

/// Las versiones de las que se viene.
const BEFORE: [i64; 6] = [1, 2, 3, 4, 5, 6];

const FINISHED: &[&str] = &["completed", "failed", "cancelled", "completed"];

#[test]
fn una_base_anterior_se_ve_igual_y_deja_su_copia_al_lado() {
    for from in BEFORE {
        se_ve_igual_y_deja_su_copia(from);
    }
}

fn se_ve_igual_y_deja_su_copia(from: i64) {
    let folder = Folder::new(&format!("igual-{from}"));
    let before = folder.base_at(
        from,
        &[
            ("vacia", &[]),
            ("normal", FINISHED),
            ("a-medias", &["completed", "streaming"]),
        ],
    );
    let store = ConversationStore::open(&folder.base()).unwrap();

    for (id, count) in [("vacia", 0), ("normal", 8), ("a-medias", 4)] {
        let seen = store.get_conversation_with_messages(id).unwrap().unwrap();
        assert_eq!(seen.messages.len(), count, "{id}");
        assert_eq!(seen.messages, store.list_messages(id).unwrap(), "{id}");
        assert!(
            seen.versions.is_empty() && seen.hidden_messages == 0,
            "{id}"
        );
        for (at, message) in seen.messages.iter().enumerate() {
            let previous = at.checked_sub(1).map(|at| seen.messages[at].id.clone());
            assert_eq!(message.parent_id, previous, "{id}");
            assert_eq!((message.unread_messages, &message.thinking), (None, &None));
        }
    }
    // El turno interrumpido se sigue encontrando para recuperarlo.
    let interrupted = store.list_non_terminal_assistant_messages().unwrap();
    assert_eq!(interrupted.len(), 1);
    assert_eq!(interrupted[0].status, Some(MessageStatus::Streaming));
    drop(store);

    assert_eq!(dump(&Connection::open(folder.base()).unwrap()), before);
    assert_eq!(version(&folder.base()), schema::CURRENT_SCHEMA_VERSION);
    // La copia es la base de antes: la abre la versión anterior.
    let copies = folder.others();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(
        parse(&folder.base(), &copies[0]).map(|(_, partial)| partial),
        Some(false)
    );
    let copy = folder.0.join(&copies[0]);
    assert_eq!(version(&copy), from);
    assert_eq!(dump(&Connection::open(&copy).unwrap()), before);
}

#[test]
fn solo_se_copia_una_vez_y_una_base_nueva_no_se_copia() {
    let folder = Folder::new("una-vez");
    folder.old_base(&[]);
    for _ in 0..3 {
        drop(ConversationStore::open(&folder.base()).unwrap());
    }
    assert_eq!(folder.others().len(), 1);

    let fresh = Folder::new("nueva");
    drop(ConversationStore::open(&fresh.base()).unwrap());
    assert_eq!(version(&fresh.base()), schema::CURRENT_SCHEMA_VERSION);
    assert!(fresh.others().is_empty());
    // Con las mismas columnas que la que se ha cambiado.
    let columns = |base: &Path| -> Vec<String> {
        let conn = Connection::open(base).unwrap();
        let mut statement = conn
            .prepare(
                "SELECT m.name || ' ' || c.name || ' ' || c.type FROM sqlite_master m, \
                 pragma_table_info(m.name) c WHERE m.type = 'table' ORDER BY 1",
            )
            .unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };
    assert_eq!(columns(&folder.base()), columns(&fresh.base()));
}

#[test]
fn una_conversacion_de_mil_mensajes_y_otras_cien() {
    for from in BEFORE {
        mil_mensajes_y_otras_cien(from);
    }
}

fn mil_mensajes_y_otras_cien(from: i64) {
    let folder = Folder::new(&format!("mil-{from}"));
    let long = vec!["completed"; 500];
    let ids: Vec<String> = (0..100).map(|n| format!("c{n}")).collect();
    let mut all: Vec<(&str, &[&str])> = ids.iter().map(|id| (id.as_str(), FINISHED)).collect();
    all.push(("larga", &long));
    let before = folder.base_at(from, &all);
    let started = std::time::Instant::now();
    let store = ConversationStore::open(&folder.base()).unwrap();
    println!("copia y cambio de esquema: {:?}", started.elapsed());
    let seen = store
        .get_conversation_with_messages("larga")
        .unwrap()
        .unwrap();
    assert_eq!(seen.messages.len(), 1_000);
    assert_eq!(seen.messages, store.list_messages("larga").unwrap());
    drop(store);
    assert_eq!(dump(&Connection::open(folder.base()).unwrap()), before);
}

#[test]
fn una_copia_que_no_tiene_lo_mismo_no_vale() {
    let folder = Folder::new("copia-mala");
    folder.old_base(&[("normal", FINISHED), ("otra", FINISHED)]);
    let conn = Connection::open(folder.base()).unwrap();
    let path = back_up(&conn, &folder.base()).unwrap();
    assert_eq!(check(&conn, &path), Ok(()));
    for spoil in [
        "DELETE FROM messages WHERE id = 'otra-r8'",
        "DELETE FROM conversations WHERE id = 'otra'",
        "UPDATE messages SET content = '' WHERE id = 'otra-p1'",
        "PRAGMA user_version = 2",
    ] {
        let bad = folder.0.join("mala.sqlite3");
        std::fs::copy(&path, &bad).unwrap();
        Connection::open(&bad)
            .unwrap()
            .execute_batch(spoil)
            .unwrap();
        assert_eq!(
            check(&conn, &bad),
            Err(StorageError::UpgradeFailed),
            "{spoil}"
        );
    }
    // Ni un archivo cortado, ni uno que no está.
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(folder.0.join("mala.sqlite3"), &bytes[..bytes.len() / 2]).unwrap();
    for name in ["mala.sqlite3", "no-existe.sqlite3"] {
        assert!(check(&conn, &folder.0.join(name)).is_err(), "{name}");
    }
}

#[test]
fn si_la_copia_no_se_puede_guardar_la_base_no_se_toca() {
    for from in BEFORE {
        sin_copia_no_se_toca(from);
    }
}

fn sin_copia_no_se_toca(from: i64) {
    let folder = Folder::new(&format!("sin-copia-{from}"));
    let before = folder.base_at(from, &[("normal", FINISHED)]);
    // En el sitio de la copia de estos segundos hay una carpeta.
    let conn = Connection::open_in_memory().unwrap();
    for second in 0..20 {
        let stamp: String = conn
            .query_row(
                "SELECT strftime('%Y%m%d-%H%M%S', 'now', 'localtime', '+' || ?1 || ' seconds')",
                params![second],
                |row| row.get(0),
            )
            .unwrap();
        std::fs::create_dir(
            folder
                .0
                .join(format!("conversations-copia-{stamp}.parcial")),
        )
        .unwrap();
    }
    let error = ConversationStore::open(&folder.base()).unwrap_err();
    assert_eq!(error, StorageError::UpgradeFailed);
    assert_eq!(version(&folder.base()), from);
    assert_eq!(dump(&Connection::open(folder.base()).unwrap()), before);
}

#[test]
fn si_el_cambio_falla_la_base_sigue_igual_y_no_se_acumulan_copias() {
    let folder = Folder::new("cambio-falla");
    let before = folder.old_base(&[("normal", FINISHED)]);
    // Una columna que ya estaba: el cambio no puede hacerse.
    Connection::open(folder.base())
        .unwrap()
        .execute_batch("ALTER TABLE conversations ADD COLUMN active_message_id TEXT")
        .unwrap();
    for _ in 0..2 {
        let error = ConversationStore::open(&folder.base()).unwrap_err();
        assert_eq!(error, StorageError::UpgradeFailed);
    }
    assert_eq!(version(&folder.base()), 1);
    assert_eq!(dump(&Connection::open(folder.base()).unwrap()), before);
    assert!(folder.others().is_empty(), "{:?}", folder.others());
}

/// Lo que falla es el último paso: tampoco se queda en la versión de en medio,
/// que nadie ha pedido y de la que no hay copia.
#[test]
fn si_falla_el_ultimo_paso_no_se_queda_a_medio_camino() {
    for from in BEFORE {
        let folder = Folder::new(&format!("ultimo-paso-{from}"));
        let before = folder.base_at(from, &[("normal", FINISHED)]);
        // Lo que ya está no se puede crear.
        Connection::open(folder.base())
            .unwrap()
            .execute_batch("CREATE TABLE message_attachments (otra TEXT)")
            .unwrap();
        let error = ConversationStore::open(&folder.base()).unwrap_err();
        assert_eq!(error, StorageError::UpgradeFailed);
        assert_eq!(version(&folder.base()), from);
        assert_eq!(dump(&Connection::open(folder.base()).unwrap()), before);
        assert!(folder.others().is_empty(), "{:?}", folder.others());
    }
}

/// El mismo error que da SQLite con el disco lleno, sin llenarlo.
#[test]
fn sin_sitio_en_el_disco_se_dice_y_la_base_sigue_igual() {
    for from in BEFORE {
        sin_sitio_sigue_igual(from);
    }
}

fn sin_sitio_sigue_igual(from: i64) {
    let folder = Folder::new(&format!("sin-sitio-{from}"));
    // Páginas llenas: cualquier dato más pide sitio nuevo.
    let before = folder.base_at(from, &[("normal", &["completed"; 200])]);
    let conn = Connection::open(folder.base()).unwrap();
    let pages: i64 = conn
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    let limit: i64 = conn
        .query_row(&format!("PRAGMA max_page_count = {pages}"), [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(limit, pages);
    let result = schema::migrate(&conn).map(|_| ());
    assert_eq!(result, Err(StorageError::UpgradeNoSpace));
    drop(conn);
    assert_eq!(version(&folder.base()), from);
    assert_eq!(dump(&Connection::open(folder.base()).unwrap()), before);
    assert_eq!(StorageError::UpgradeNoSpace.code(), "upgradeNoSpace");
}

/// Auxiliar: deja el cambio escrito y sin terminar, y espera a que lo maten.
#[test]
#[ignore = "auxiliar de la prueba del cambio de esquema cortado a mitad"]
fn auxiliar_a_mitad() {
    let args: Vec<String> = std::env::args().collect();
    let Some(at) = args.iter().position(|arg| arg == "za-mitad") else {
        std::process::exit(2);
    };
    let conn = Connection::open(&args[at + 1]).unwrap();
    // Lo escrito llega al archivo WAL, como en un cambio grande.
    conn.execute_batch("PRAGMA cache_size = 1; PRAGMA cache_spill = 1; BEGIN IMMEDIATE")
        .unwrap();
    if read_user_version(&conn).unwrap() == 1 {
        conn.execute_batch(schema::HALF_WAY).unwrap();
    } else {
        let change = match read_user_version(&conn).unwrap() {
            2 => schema::HALF_WAY_V3,
            3 => schema::HALF_WAY_V4,
            4 => schema::HALF_WAY_V5,
            5 => schema::HALF_WAY_V6,
            _ => schema::HALF_WAY_V7,
        };
        conn.execute_batch(change).unwrap();
        // Desde la versión 2, los cambios no escriben filas: se añaden para que llegue
        // algo al disco antes de cortarlo.
        conn.execute_batch(
            "INSERT INTO message_steps (message_id, position, source, tool, target, status) \
             SELECT id, 1, 'project', 'read_lines', hex(zeroblob(400)), 'done' FROM messages",
        )
        .unwrap();
    }
    std::fs::write(&args[at + 2], "ok").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(25));
    std::process::exit(0);
}

#[test]
fn un_cambio_cortado_a_mitad_no_deja_rastro_y_se_repite_al_abrir() {
    for from in BEFORE {
        cortado_a_mitad_no_deja_rastro(from);
    }
}

fn cortado_a_mitad_no_deja_rastro(from: i64) {
    let folder = Folder::new(&format!("cortado-{from}"));
    let before = folder.base_at(from, &[("normal", FINISHED), ("otra", &["completed"; 200])]);
    let mut other = Auxiliar::lanzar_en(
        "za-mitad",
        &folder.base(),
        "storage::upgrade::tests::auxiliar_a_mitad",
    );
    let wal = folder.base().with_extension("sqlite3-wal");
    assert!(
        wal.metadata().unwrap().len() > 0,
        "no se había escrito nada"
    );
    other.matar().unwrap();
    drop(other);
    // Y una copia que tampoco llegó a terminarse.
    let partial = "conversations-copia-20261222-101010.parcial";
    std::fs::write(folder.0.join(partial), "a medias").unwrap();

    assert_eq!(version(&folder.base()), from);
    let store = ConversationStore::open(&folder.base()).unwrap();
    assert_eq!(
        store
            .get_conversation_with_messages("otra")
            .unwrap()
            .unwrap()
            .messages
            .len(),
        400
    );
    drop(store);
    assert_eq!(version(&folder.base()), schema::CURRENT_SCHEMA_VERSION);
    assert_eq!(dump(&Connection::open(folder.base()).unwrap()), before);
    let left = folder.others();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_ne!(left[0], partial);
}

#[test]
fn las_copias_se_quitan_a_los_treinta_dias_y_nada_mas() {
    let folder = Folder::new("caducan");
    let conn = Connection::open_in_memory().unwrap();
    let days_ago = |days: i64| -> String {
        conn.query_row(
            "SELECT 'conversations-copia-' || strftime('%Y%m%d-%H%M%S', 'now', 'localtime', '-' || ?1 || ' days') || '.sqlite3'",
            params![days],
            |row| row.get(0),
        )
        .unwrap()
    };
    let keep = [
        days_ago(0),
        days_ago(29),
        "conversations-copia-mia.sqlite3".to_string(),
        "conversations-copia-20200101-000000.sqlite3.bak".to_string(),
        "conversations-copia-20200101.sqlite3".to_string(),
        "conversations-copia-ñ0200101-00000.sqlite3".to_string(),
        "otra-copia-20200101-000000.sqlite3".to_string(),
        "nota.txt".to_string(),
    ];
    let drop_these = [
        days_ago(31),
        "conversations-copia-20200101-000000.sqlite3".to_string(),
        "conversations-copia-20200101-000000.parcial".to_string(),
    ];
    for name in keep.iter().chain(&drop_these) {
        std::fs::write(folder.0.join(name), "x").unwrap();
    }
    drop(ConversationStore::open(&folder.base()).unwrap());
    let mut expected = keep.to_vec();
    expected.sort();
    assert_eq!(folder.others(), expected);
}

/// Lo que ya había de Programar y de las habilidades sigue igual, y los pasos de antes no
/// dicen nada de lo que no se guardaba (T9, fase 2d).
#[test]
fn los_pasos_los_cambios_y_lo_encendido_de_antes_siguen_ahi() {
    let folder = Folder::new("pasos-de-antes");
    folder.base_at(4, &[("normal", FINISHED)]);
    let rows = |sql: &str| -> i64 {
        let conn = Connection::open(folder.base()).unwrap();
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    };
    Connection::open(folder.base())
        .unwrap()
        .execute_batch(
            "INSERT INTO message_steps (message_id, position, source, tool, target, status, \
                first_line, elapsed_ms) \
             VALUES ('normal-r2', 1, 'project', 'read_lines', 'a.js', 'done', 3, 12); \
             INSERT INTO message_changes (message_id, position, path, state, result_sha256, edits, \
                hunks, added, removed) \
             VALUES ('normal-r2', 1, 'a.js', 'applied', 'x', '[]', '[]', 1, 0); \
             INSERT INTO switched_on VALUES ('normal', NULL, 'skill', 'tarifas', 'h')",
        )
        .unwrap();
    let store = ConversationStore::open(&folder.base()).unwrap();
    let seen = store.get_conversation_with_messages("normal").unwrap();
    let steps = seen.unwrap().steps.remove("normal-r2").unwrap();
    assert_eq!(steps.len(), 1);
    let step = &steps[0];
    assert_eq!(
        (step.target.as_deref(), step.first_line),
        (Some("a.js"), Some(3))
    );
    assert_eq!((&step.arguments, &step.decision), (&None, &None));
    drop(store);
    for table in ["message_steps", "message_changes", "switched_on"] {
        assert_eq!(rows(&format!("SELECT COUNT(*) FROM {table}")), 1, "{table}");
    }
}
