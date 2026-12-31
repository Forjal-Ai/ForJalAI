//! Pruebas de la capa de persistencia local (Fase 2.1E.3B.6.1).
//!
//! Todas usan bases de datos temporales aisladas; jamás la base real de la
//! aplicación. Ejecutar con `--test-threads=1` (convención del proyecto).

use super::*;
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Directorio temporal con limpieza robusta en Windows: los ficheros
/// `-wal`/`-shm` pueden seguir retenidos momentáneamente al cerrar la
/// conexión, así que se reintenta el borrado.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = loop {
            let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = std::env::temp_dir()
                .join("lawa-storage-tests")
                .join(format!("lawa-storage-{}-{}-{}", tag, std::process::id(), n));
            // `create_dir` falla si ya existe: Windows reutiliza los números de
            // proceso y una carpeta que dejó otra ejecución traería sus datos.
            let parent = candidate.parent().expect("tiene carpeta padre");
            std::fs::create_dir_all(parent).expect("crear la carpeta padre");
            if std::fs::create_dir(&candidate).is_ok() {
                break candidate;
            }
        };
        Self { path }
    }

    fn db_path(&self) -> PathBuf {
        self.path.join("conversaciones.sqlite3")
    }

    fn open(&self) -> ConversationStore {
        ConversationStore::open(&self.db_path())
            .unwrap_or_else(|err| panic!("fallo al abrir la base de pruebas: {err}"))
    }

    fn open_with_busy_timeout(&self, busy_timeout_ms: u32) -> ConversationStore {
        ConversationStore::open_with_busy_timeout(&self.db_path(), busy_timeout_ms)
            .unwrap_or_else(|err| panic!("fallo al abrir la base de pruebas: {err}"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..12 {
            if std::fs::remove_dir_all(&self.path).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

// ----------------------------------------------------------------------
// Constructores de conveniencia
// ----------------------------------------------------------------------

fn nueva_conversacion(id: &str, title: &str, updated_at_ms: i64) -> NewConversation {
    NewConversation {
        id: id.to_string(),
        title: title.to_string(),
        system_prompt: None,
        profile_id: None,
        model_id: None,
        created_at_ms: updated_at_ms,
        updated_at_ms,
    }
}

fn mensaje_usuario(id: &str, content: &str, created_at_ms: i64) -> NewMessage {
    NewMessage {
        id: id.to_string(),
        role: MessageRole::User,
        content: content.to_string(),
        reasoning_content: None,
        status: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms,
        ..Default::default()
    }
}

fn mensaje_asistente(id: &str, content: &str, created_at_ms: i64) -> NewMessage {
    NewMessage {
        id: id.to_string(),
        role: MessageRole::Assistant,
        content: content.to_string(),
        reasoning_content: None,
        status: Some(MessageStatus::Streaming),
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms,
        ..Default::default()
    }
}

fn progreso_vacio() -> MessageProgress {
    MessageProgress {
        content: None,
        reasoning_content: None,
        status: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        usage: None,
        timings: None,
    }
}

fn cierre(status: MessageStatus, content: &str) -> MessageFinish {
    MessageFinish {
        status,
        content: content.to_string(),
        reasoning_content: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        finish_reason: None,
        error: None,
        usage: None,
        timings: None,
    }
}

// ----------------------------------------------------------------------
// Esquema, versionado y apertura
// ----------------------------------------------------------------------

#[test]
fn open_creates_schema_at_current_version_with_wal() {
    let dir = TempDir::new("esquema");
    let _store = dir.open();
    // Comprobación externa (conexión cruda) de lo que quedó en el archivo.
    let conn = Connection::open(dir.db_path()).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, CURRENT_SCHEMA_VERSION);
    let mode: String = conn
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode.to_lowercase(), "wal");
}

#[test]
fn wal_files_appear_while_open() {
    let dir = TempDir::new("wal-vivo");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    // Con datos escritos y la conexión abierta, el journal WAL existe.
    let wal = dir.db_path().with_extension("sqlite3-wal");
    assert!(
        wal.exists(),
        "esperaba un fichero -wal mientras la base está abierta"
    );
}

#[test]
fn reopen_keeps_data_and_does_not_remigrate() {
    let dir = TempDir::new("reapertura");
    {
        let store = dir.open();
        store
            .create_conversation(nueva_conversacion("conv-1", "La primera", 100))
            .unwrap();
        store
            .append_message("conv-1", mensaje_usuario("m-1", "hola", 110))
            .unwrap();
    }
    // Reapertura: los datos siguen y la migración no volvió a ejecutarse
    // (si se hubiera re-ejecutado sobre tablas existentes, `open` fallaría).
    let store = dir.open();
    let convo = store.get_conversation("conv-1").unwrap().unwrap();
    assert_eq!(convo.title, "La primera");
    assert_eq!(store.list_messages("conv-1").unwrap().len(), 1);
    let conn = Connection::open(dir.db_path()).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, CURRENT_SCHEMA_VERSION);
}

#[test]
fn future_schema_version_is_rejected_without_touching_file() {
    let dir = TempDir::new("version-futura");
    {
        let store = dir.open();
        store
            .create_conversation(nueva_conversacion("conv-1", "Título", 100))
            .unwrap();
    }
    // Marca de versión futura, escrita a mano (como haría una versión más
    // nueva de la aplicación).
    let conn = Connection::open(dir.db_path()).unwrap();
    conn.execute_batch("PRAGMA user_version = 99;").unwrap();
    drop(conn);
    let antes = std::fs::read(dir.db_path()).unwrap();
    let err = ConversationStore::open(&dir.db_path())
        .expect_err("una base de versión futura debe rechazarse");
    assert_eq!(err, StorageError::SchemaVersionFuture { found: 99 });
    assert_eq!(err.code(), "incompatibleSchema");
    let despues = std::fs::read(dir.db_path()).unwrap();
    assert_eq!(
        antes, despues,
        "la base de versión futura no debe modificarse"
    );
}

#[test]
fn corrupted_header_reports_corrupted_without_destroying_file() {
    let dir = TempDir::new("corrupta");
    {
        let store = dir.open();
        store
            .create_conversation(nueva_conversacion("conv-1", "Título", 100))
            .unwrap();
    }
    // Destruye la firma del cabecero SQLite («file is not a database») sin
    // borrar ni acortar el archivo: el almacén debe declararse y respetarlo.
    let bytes = {
        let mut bytes = std::fs::read(dir.db_path()).unwrap();
        bytes[..16].copy_from_slice(b"basura deliberad");
        std::fs::write(dir.db_path(), &bytes).unwrap();
        bytes
    };
    let err =
        ConversationStore::open(&dir.db_path()).expect_err("una base ilegible debe rechazarse");
    assert_eq!(err.code(), "corrupted", "error inesperado: {err:?}");
    let tras_apertura = std::fs::read(dir.db_path()).unwrap();
    assert_eq!(bytes, tras_apertura, "la base corrupta no debe modificarse");
    // Y sigue rechazándose en un segundo intento: no se autorrepara nunca.
    let err = ConversationStore::open(&dir.db_path())
        .expect_err("la base corrupta sigue siendo ilegible");
    assert_eq!(err.code(), "corrupted");
    assert_eq!(
        bytes,
        std::fs::read(dir.db_path()).unwrap(),
        "el archivo permanece intacto tras varios intentos"
    );
}

#[test]
fn exhausted_busy_timeout_maps_to_unavailable() {
    let dir = TempDir::new("busy");
    // Timeout corto para que la prueba no espere los 5 s por defecto.
    let store = dir.open_with_busy_timeout(50);
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    // Bloqueo real: otra conexión (simula la segunda ventana de la
    // aplicación) sostiene la transacción de escritura.
    let bloqueante = Connection::open(dir.db_path()).unwrap();
    bloqueante
        .execute_batch(
            "BEGIN IMMEDIATE; \
             INSERT INTO conversations (id, title, created_at_ms, updated_at_ms) \
                 VALUES ('bloqueante', 'X', 1, 1);",
        )
        .unwrap();
    let inicio = Instant::now();
    let err = store
        .create_conversation(nueva_conversacion("conv-2", "Otra", 200))
        .expect_err("la escritura debe fallar mientras otra conexión escribe");
    let esperado = inicio.elapsed();
    assert_eq!(
        err.code(),
        "storageUnavailable",
        "error inesperado: {err:?}"
    );
    // El `busy_timeout` de 50 ms debe haberse agotado antes de declarar el
    // fallo: un error inmediato (µs) probaría que el timeout no se aplicó.
    assert!(
        esperado >= Duration::from_millis(40),
        "busy_timeout no respetado: el fallo llegó tras {esperado:?}"
    );
    // Al liberar el bloqueo, la misma operación pasa sin tocar nada.
    bloqueante.execute_batch("ROLLBACK;").unwrap();
    drop(bloqueante);
    store
        .create_conversation(nueva_conversacion("conv-2", "Otra", 200))
        .unwrap();
}

// ----------------------------------------------------------------------
// Exclusividad real entre procesos (Fase 2.1E.3B.6.4-D)
// ----------------------------------------------------------------------

use super::lock::StoreLock;
use super::lock::lock_path;
use std::path::Path;

/// Nombre del archivo de bloqueo tal como lo deriva el módulo `lock`.
fn ruta_bloqueo(dir: &TempDir) -> PathBuf {
    lock_path(&dir.db_path())
}

/// Lista ordenada y estable de los nombres de archivo de un directorio: así
/// se comprueba que un intento rechazado no dejó archivos nuevos (ni una base
/// alternativa, ni un respaldo, ni un `.lock` de repuesto).
fn nombres_de(dir: &TempDir) -> Vec<String> {
    let mut nombres: Vec<String> = std::fs::read_dir(&dir.path)
        .unwrap_or_else(|_| panic!("no se pudo listar {}", dir.path.display()))
        .map(|entrada| {
            entrada
                .expect("entrada de directorio ilegible")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    nombres.sort();
    nombres
}

#[test]
fn lock_path_is_the_database_path_with_the_lock_suffix() {
    // El bloqueo se deriva de la ruta EXACTA de la base (no de un nombre fijo
    // por directorio): es lo que hace que dos caminos alias a la misma base
    // colisionen en el mismo bloqueo.
    let dir = TempDir::new("bloqueo-nombre");
    let bloqueos = [
        dir.db_path(),
        PathBuf::from("C:\\datos\\conversaciones.sqlite3"),
        PathBuf::from("/perfil/datos/conversaciones.sqlite3"),
    ]
    .map(|base| lock_path(&base))
    .into_iter()
    .map(|bloqueo| bloqueo.to_string_lossy().into_owned())
    .collect::<Vec<_>>();
    assert_eq!(
        bloqueos[0],
        format!("{}.lock", dir.db_path().to_string_lossy())
    );
    assert_eq!(
        bloqueos[1], "C:\\datos\\conversaciones.sqlite3.lock",
        "bloqueo: {bloqueos:?}"
    );
    assert_eq!(bloqueos[2], "/perfil/datos/conversaciones.sqlite3.lock");
    // Y nunca coincide con la base: el bloqueo es un archivo aparte.
    assert_ne!(lock_path(&dir.db_path()), dir.db_path());
}

#[test]
fn open_creates_an_empty_lock_file_and_never_deletes_it() {
    let dir = TempDir::new("bloqueo-vida");
    assert!(
        !ruta_bloqueo(&dir).exists(),
        "sin apertura no debe existir archivo de bloqueo"
    );
    {
        let store = dir.open();
        // El bloqueo existe y está VACÍO: nunca se escribe en él, solo se
        // bloquea. Mientras el dueño lo sostiene ni siquiera nosotros podemos
        // leer su contenido (el rango bloqueado rechaza la lectura), así que el
        // tamaño se comprueba por metadatos, que no tocan ningún byte.
        let bloqueo = ruta_bloqueo(&dir);
        assert_eq!(
            std::fs::metadata(&bloqueo)
                .expect("falta el archivo de bloqueo")
                .len(),
            0,
            "el archivo de bloqueo debe quedar vacío"
        );
        // Los datos se escriben con normalidad bajo el bloqueo.
        store
            .create_conversation(nueva_conversacion("conv-1", "Título", 100))
            .unwrap();
    }
    // Soltado el store, el archivo SIGUE ahí: jamás se borra (borrarlo no
    // liberaría nada —quien sostiene el bloqueo es el handle, no el archivo— y
    // dejaría espacio para una carrera entre dos instancias).
    assert!(ruta_bloqueo(&dir).exists());
    // Y la reapertura lo reutiliza intacto.
    let antes = std::fs::read(&ruta_bloqueo(&dir)).unwrap();
    assert!(antes.is_empty(), "{:?}", antes);
    drop(dir.open());
    assert_eq!(antes, std::fs::read(&ruta_bloqueo(&dir)).unwrap());
}

#[test]
fn a_lock_file_without_an_owner_does_not_block_anything() {
    let dir = TempDir::new("bloqueo-huerfano");
    // Resto de una apertura anterior (o de cualquier otro origen): archivo
    // existente, con contenido, y sin ningún proceso que lo bloquee. Aquí no
    // hay nada que «detectar»: la base debe abrirse con normalidad y el resto
    // debe respetarse tal cual.
    let bloqueo = ruta_bloqueo(&dir);
    std::fs::write(&bloqueo, b"resto ajeno sin bloquear").unwrap();
    let contenido_antes = std::fs::read(&bloqueo).unwrap();

    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    drop(store);

    assert_eq!(
        contenido_antes,
        std::fs::read(&bloqueo).unwrap(),
        "el archivo de bloqueo no se lee, no se escribe ni se trunca"
    );
}

/// Sondeo de si alguien tiene **aún** un handle sobre el archivo de bloqueo: se
/// abre sin compartir ningún acceso. Mientras el handle del dueño esté abierto,
/// el sistema lo rechaza; en cuanto se cierra, la exclusividad se fue con él
/// (el sistema operativo libera los bloqueos de rango al cerrar el último
/// handle). Es el sondeo que puede hacerse **dentro del mismo proceso**, donde
/// por otra parte ni siquiera podríamos tomar un segundo bloqueo.
#[cfg(windows)]
fn bloqueo_en_curso(bloqueo: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    // Si no podemos abrirlo sin compartir ningún acceso, es que otro handle lo
    // tiene todavía.
    !std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(bloqueo)
        .is_ok()
}

#[test]
#[cfg(windows)]
fn the_lock_is_held_while_the_store_lives_and_released_when_it_drops() {
    let dir = TempDir::new("bloqueo-liberacion");
    let bloqueo = ruta_bloqueo(&dir);
    let base = dir.db_path();

    // La afirmación que importa es sobre el BLOQUEO, no sobre un handle
    // cualquiera: mientras el store vive, el sistema lo rechaza.
    let tienda = dir.open();
    assert!(
        bloqueo_en_curso(&bloqueo),
        "mientras el store vive, debe haber un handle sobre el archivo de bloqueo"
    );
    assert_eq!(
        StoreLock::acquire(&base)
            .expect_err("la exclusiva del store sigue en pie")
            .code(),
        "storageOccupied",
        "el bloqueo debe seguir tomado mientras el store vive"
    );
    drop(tienda);
    assert!(
        !bloqueo_en_curso(&bloqueo),
        "el store debe cerrar la conexión Y liberar el bloqueo al caer"
    );
    // El bloqueo queda libre de verdad: puede tomarse desde cero.
    drop(StoreLock::acquire(&base).expect("tras caer el store la exclusiva debe quedar libre"));
    // Y tras liberarlo, la base vuelve a poder abrirse (la liberación es por
    // `Drop`, no un artefacto del cierre del proceso).
    drop(dir.open());
}

#[test]
#[cfg(windows)]
fn closing_the_store_frees_the_database_and_the_lock_together() {
    // El orden de campos de `ConversationStore` (`inner` declarado antes que
    // `_lock`) es lo que garantiza que la conexión se cierra ANTES de liberar
    // el bloqueo: al revés, otra instancia podría abrir la base mientras
    // nuestra conexión aún está escribiendo o checkpointeando el WAL. Ese
    // instante exacto no es observable desde fuera del `Drop` (y por eso esta
    // prueba no lo comprueba: el orden se garantiza leyendo la declaración de
    // campos). Lo que sí se comprueba aquí es el efecto: al caer el store
    // quedan libres la base y el archivo de bloqueo, y la base queda íntegra y
    // recuperable (WAL incluido) sin que nadie escriba en ella.
    let dir = TempDir::new("bloqueo-cierre");
    let bloqueo = ruta_bloqueo(&dir);
    let base = dir.db_path();
    {
        let tienda = dir.open();
        tienda
            .create_conversation(nueva_conversacion("conv-1", "Título", 100))
            .unwrap();
        assert!(bloqueo_en_curso(&bloqueo));
        assert!(
            bloqueo_en_curso(&base),
            "mientras el store vive, la base debe seguir abierta"
        );
    }
    assert!(!bloqueo_en_curso(&base), "la conexión debe quedar cerrada");
    assert!(!bloqueo_en_curso(&bloqueo), "y el bloqueo, liberado");
    // La base quedó íntegra y legible para el siguiente.
    let conn = Connection::open(&base).unwrap();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM conversations", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn exclusivity_is_enforced_by_the_system_not_by_the_internal_mutex() {
    // El `Mutex` interior del store solo serializa hilos; no tiene nada que
    // ver con la exclusividad. La prueba es que `StoreLock::acquire` —una
    // llamada que no toca ese `Mutex` en absoluto— rechaza un segundo bloqueo
    // sobre la misma base. En Windows los bloqueos de rango colisionan entre
    // handles distintos aunque pertenezcan al MISMO proceso, así que la
    // exclusividad es real y queda por encima de cualquier objeto Rust: dos
    // `ConversationStore` de la misma ruta, dentro o fuera del proceso, no
    // pueden coexistir. Demostrado aquí intra-proceso y, lo que es obligatorio,
    // entre procesos reales en las pruebas de `lock_xproc`.
    let dir = TempDir::new("bloqueo-sistema");
    let base = dir.db_path();
    let tienda = dir.open();

    // `StoreLock` sin `Mutex` de por medio: el rechazo lo emite el sistema.
    let error = StoreLock::acquire(&base).expect_err("el bloqueo del store sigue tomado");
    assert_eq!(error.code(), "storageOccupied", "error: {error:?}");
    // Y lo mismo desde una tienda completamente distinta: no es un permiso
    // prestado ni una casualidad del orden de apertura.
    assert_eq!(
        ConversationStore::open(&base)
            .expect_err("una segunda conexión no puede compartir la exclusiva")
            .code(),
        "storageOccupied"
    );
    // La primera tienda, dueña legítima, sigue funcionando.
    tienda
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();

    drop(tienda);
    drop(StoreLock::acquire(&base).expect("el bloqueo debe poder retomarse tras soltarlo"));
    drop(dir.open());
}

#[test]
fn a_failed_lock_declares_impossibility_and_never_creates_the_database() {
    let dir = TempDir::new("bloqueo-imposible");
    // Inyección determinista de «el bloqueo no se puede tomar»: el archivo de
    // bloqueo es un directorio, así que abrirlo en lectura/escritura lo rechaza
    // el sistema. No es posesión de otro proceso, y debe declararse aparte.
    let base = dir.db_path();
    std::fs::create_dir_all(ruta_bloqueo(&dir)).unwrap();

    let err = ConversationStore::open(&base)
        .expect_err("sin poder garantizar la exclusividad la base no debe abrirse");
    assert_eq!(err.code(), "storageLockUnavailable", "error: {err:?}");
    // La distinción importa: «no pude bloquear» ≠ «otro proceso lo tiene».
    assert_ne!(err.code(), "storageOccupied");
    // Y, lo decisivo: SQLite nunca se abrió, así que la base no existe. No se
    // crea ninguna base alternativa «para seguir funcionando».
    assert!(
        !base.exists(),
        "se creó la base sin exclusividad: {:?}",
        nombres_de(&dir)
    );
    // El fallo es estable: un segundo intento declara lo mismo.
    assert_eq!(
        ConversationStore::open(&base).unwrap_err().code(),
        "storageLockUnavailable"
    );
    assert!(!base.exists());
}

#[test]
#[cfg(not(windows))]
fn a_platform_without_lock_support_refuses_to_open_the_database() {
    // Fail-closed deliberado: sin `LockFileEx` no hay exclusividad garantizable,
    // y «abrir porque suele funcionar» sería afirmar autoridad de escritura sin
    // tenerla. La plataforma lo declara y la base ni se crea.
    let dir = TempDir::new("bloqueo-sin-plataforma");
    let base = dir.db_path();

    let err = ConversationStore::open(&base)
        .expect_err("sin exclusividad garantizable la base no debe abrirse");
    assert_eq!(err.code(), "storageLockUnavailable", "error: {err:?}");
    assert!(err.to_string().contains("plataforma"), "{err}");
    assert!(!base.exists(), "sin exclusividad no se crea la base");
}

#[test]
fn a_base_that_cannot_be_opened_still_maps_to_storage_unavailable() {
    let dir = TempDir::new("bloqueo-base-no-abrible");
    // El bloqueo se toma sin problema (`.lock` es un archivo normal), pero la
    // base es un directorio: SQLite no puede abrirla. Es la clase «base no
    // abrible», distinta de la ocupación y de la imposibilidad de bloquear.
    let base = dir.db_path();
    std::fs::create_dir_all(&base).unwrap();
    let err = ConversationStore::open(&base)
        .expect_err("una base ilegible debe declararse, no inventarse");
    assert_eq!(err.code(), "storageUnavailable", "error: {err:?}");
    assert!(
        ruta_bloqueo(&dir).exists(),
        "el bloqueo se tomó: la base es lo que no se pudo abrir"
    );
}

#[test]
#[cfg(windows)]
fn a_rejected_open_releases_the_lock_for_the_next_attempt() {
    let dir = TempDir::new("bloqueo-tras-rechazo");
    {
        let store = dir.open();
        store
            .create_conversation(nueva_conversacion("conv-1", "Título", 100))
            .unwrap();
    }
    // Base corrupta: se rechaza DESPUÉS de tomar el bloqueo, y el bloqueo tiene
    // que devolverse al fallar (si no, una sola base dañada bloquearía la
    // aplicación para el resto de la sesión).
    let bytes = {
        let mut bytes = std::fs::read(dir.db_path()).unwrap();
        bytes[..16].copy_from_slice(b"basura deliberad");
        std::fs::write(dir.db_path(), &bytes).unwrap();
        bytes
    };
    assert_eq!(
        ConversationStore::open(&dir.db_path())
            .expect_err("una base corrupta debe rechazarse")
            .code(),
        "corrupted"
    );
    assert!(
        !bloqueo_en_curso(&ruta_bloqueo(&dir)),
        "un rechazo de apertura no puede dejar el bloqueo tomado"
    );
    assert_eq!(bytes, std::fs::read(dir.db_path()).unwrap());

    // Mismo caso con un esquema futuro.
    let dir2 = TempDir::new("bloqueo-tras-rechazo-futura");
    {
        let store = dir2.open();
        store
            .create_conversation(nueva_conversacion("conv-1", "Título", 100))
            .unwrap();
    }
    let conn = Connection::open(dir2.db_path()).unwrap();
    conn.execute_batch("PRAGMA user_version = 99;").unwrap();
    drop(conn);
    assert_eq!(
        ConversationStore::open(&dir2.db_path())
            .expect_err("un esquema futuro debe rechazarse")
            .code(),
        "incompatibleSchema"
    );
    assert!(
        !bloqueo_en_curso(&ruta_bloqueo(&dir2)),
        "un rechazo por esquema tampoco puede dejar el bloqueo tomado"
    );
}

#[test]
fn the_five_outcomes_have_stable_distinct_codes() {
    // Los cinco desenlaces que la capa superior necesita distinguir, cada uno
    // con su código estable y ninguno repetido: la UI no puede confundir «no
    // hay base» con «hay dos instancias» ni con «el esquema es de otra época».
    let disponible = StorageError::ConversationNotFound("conv-1".to_string());
    let casos: Vec<(StorageError, &str)> = vec![
        (StorageError::Occupied, "storageOccupied"),
        (
            StorageError::LockProtectionUnavailable(5),
            "storageLockUnavailable",
        ),
        (StorageError::Unavailable, "storageUnavailable"),
        (
            StorageError::SchemaVersionFuture { found: 99 },
            "incompatibleSchema",
        ),
        (StorageError::Corrupted, "corrupted"),
    ];
    let mut codigos: Vec<&str> = casos.iter().map(|(_, code)| *code).collect();
    codigos.push(disponible.code());
    let mut ordenado = codigos.clone();
    ordenado.sort_unstable();
    let sin_duplicados: Vec<&str> = {
        ordenado.dedup();
        ordenado
    };
    assert_eq!(
        codigos.len(),
        sin_duplicados.len(),
        "los códigos de los cinco desenlaces no pueden repetirse"
    );
    for (error, esperado) in &casos {
        assert_eq!(error.code(), *esperado, "error: {error:?}");
        // Y siempre hay un mensaje legible: un fallo silencioso es peor que un
        // fallo ruidoso.
        assert!(!error.to_string().is_empty(), "{error:?} sin mensaje");
    }
    // El motivo sin código de sistema (plataforma sin bloqueo) se describe sin
    // inventarse un número.
    let sin_plataforma = StorageError::LockProtectionUnavailable(-1);
    assert!(
        sin_plataforma.to_string().contains("plataforma"),
        "{}",
        sin_plataforma
    );
    assert!(
        !StorageError::LockProtectionUnavailable(5)
            .to_string()
            .contains("plataforma"),
        "el código del sistema debe explicarse como tal"
    );
}

// ----------------------------------------------------------------------
// Exclusividad REAL entre procesos
//
// En Windows un bloqueo de rango SÍ colisiona entre handles distintos aunque
// sean del mismo proceso (lo impone el sistema; véase
// `exclusivity_is_enforced_by_the_system_not_by_the_internal_mutex`), pero eso
// no prueba lo que importa: dos instancias **separadas** de la aplicación, y que
// el sistema libere la exclusiva cuando el dueño muere de forma abrupta. Aquí la
// segunda instancia es un PROCESO real, lanzado por `lock_xproc` a partir del
// propio binario de pruebas, y es el único proceso que estas pruebas terminan.
// Solo se usan directorios y bases temporales.
// ----------------------------------------------------------------------

use super::lock_xproc::Auxiliar;
use super::lock_xproc::MODO_BLOQUEO;
use super::lock_xproc::MODO_TIENDA;

/// Variantes de la misma ruta que, sin canonicar nada, resuelven al mismo
/// archivo de base: mayúsculas, un componente `.` y una travesía `sub\..`.
fn variantes_alias(dir: &TempDir) -> Vec<(&'static str, PathBuf)> {
    let nombre = dir
        .db_path()
        .file_name()
        .expect("la base de pruebas debe tener nombre de archivo")
        .to_os_string();
    std::fs::create_dir_all(dir.path.join("sub")).expect("no se pudo crear el subdirectorio");
    vec![
        (
            "mayúsculas",
            PathBuf::from(dir.db_path().as_os_str().to_string_lossy().to_uppercase()),
        ),
        ("componente punto", dir.path.join(".").join(&nombre)),
        (
            "travesía sub/../",
            dir.path.join("sub").join("..").join(&nombre),
        ),
    ]
}

#[test]
#[cfg(windows)]
fn a_second_instance_that_opens_the_same_base_is_rejected_without_touching_it() {
    let dir = TempDir::new("xproc-tienda");
    let base = dir.db_path();
    // Segunda instancia REAL: abre la base de verdad (la crea y migra) y
    // escribe en ella con commit.
    let _auxiliar = Auxiliar::lanzar(MODO_TIENDA, &base);
    assert!(base.exists(), "la otra instancia debía crear la base");

    let archivos_antes = nombres_de(&dir);
    let bytes_antes = std::fs::read(&base).unwrap();

    let inicio = Instant::now();
    let error = ConversationStore::open(&base)
        .expect_err("otra instancia tiene la base en exclusiva: hay que declararlo");
    let espera = inicio.elapsed();
    assert_eq!(error.code(), "storageOccupied", "error: {error:?}");
    // La respuesta es inmediata. Si la exclusividad dependiera del
    // `busy_timeout` de SQLite (5 s por defecto) estaríamos esperando: el
    // bloqueo del sistema operativo responde al instante y sin ambigüedad.
    assert!(
        espera < Duration::from_secs(2),
        "rechazo tardío ({espera:?}): podría venir del busy_timeout, no del bloqueo"
    );
    // Nada tocado: ni un byte de la base, ni un archivo nuevo (no se creó una
    // base alternativa «para seguir funcionando»).
    assert_eq!(
        bytes_antes,
        std::fs::read(&base).unwrap(),
        "la base de la otra instancia no puede modificarse"
    );
    let archivos_despues = nombres_de(&dir);
    assert_eq!(
        archivos_antes, archivos_despues,
        "el intento rechazado dejó archivos nuevos"
    );
}

#[test]
#[cfg(windows)]
fn a_foreign_lock_on_the_lock_file_is_occupied_even_without_sqlite() {
    // El auxiliar toma SOLO la exclusividad del sistema operativo (ni siquiera
    // abre SQLite). Si esta instancia pudiese abrir la base, el mecanismo sería
    // decorativo.
    let dir = TempDir::new("xproc-bloqueo");
    let base = dir.db_path();
    let _auxiliar = Auxiliar::lanzar(MODO_BLOQUEO, &base);

    let error = ConversationStore::open(&base)
        .expect_err("el bloqueo de otro proceso debe impedir la apertura");
    assert_eq!(error.code(), "storageOccupied", "error: {error:?}");
    // Sin exclusividad, SQLite ni se intenta: la base no se creó.
    assert!(!base.exists(), "se creó la base sin exclusividad");
}

#[test]
#[cfg(windows)]
fn the_system_releases_the_exclusivity_when_the_owner_dies() {
    let dir = TempDir::new("xproc-muerte");
    let base = dir.db_path();
    let mut auxiliar = Auxiliar::lanzar(MODO_TIENDA, &base);
    assert_eq!(
        ConversationStore::open(&base)
            .expect_err("mientras el dueño vive, la base está ocupada")
            .code(),
        "storageOccupied"
    );

    // Terminación abrupta (`TerminateProcess`): el dueño NO puede liberar nada
    // — no corre su `Drop` —, así que lo que se prueba aquí es que el sistema
    // operativo libera el bloqueo al cerrar los handles del proceso.
    let estado = auxiliar
        .matar()
        .expect("no se pudo terminar al auxiliar de pruebas");
    assert!(
        !estado.success(),
        "el auxiliar debía morir de forma abrupta, no salir limpio: {estado}"
    );
    drop(auxiliar);

    // Y la apertura pasa: el bloqueo no sobrevivió a su dueño.
    let tienda = ConversationStore::open(&base)
        .unwrap_or_else(|error| panic!("la exclusividad no se liberó al morir el dueño: {error}"));
    // Lo que la instancia muerta confirmó sigue ahí: WAL recuperado por SQLite
    // en la apertura, sin pérdida ni invento.
    let conversacion = tienda
        .get_conversation("conv-auxiliar")
        .unwrap()
        .expect("el commit de la instancia muerta debe sobrevivir a su muerte");
    assert_eq!(conversacion.title, "Escrita por la otra instancia");
}

#[test]
#[cfg(windows)]
fn alias_paths_to_the_same_base_collide_with_the_same_lock() {
    let dir = TempDir::new("xproc-alias");
    let base = dir.db_path();
    let variantes = variantes_alias(&dir);
    let _auxiliar = Auxiliar::lanzar(MODO_BLOQUEO, &base);

    for (etiqueta, variante) in &variantes {
        // La variante no está canonicada: el bloqueo se deriva de esa ruta
        // exacta y el kernel resuelve contra el mismo archivo, así que la
        // segunda instancia tiene que chocar con el mismo bloqueo.
        let error = ConversationStore::open(variante).err().unwrap_or_else(|| {
            panic!(
                "la variante «{etiqueta}» abrió una base ya bloqueada: \
                 el bloqueo se tomó por otra ruta"
            )
        });
        assert_eq!(
            error.code(),
            "storageOccupied",
            "variante «{etiqueta}» ({variante:?}): {error:?}"
        );
    }
}

#[test]
#[cfg(windows)]
fn a_lock_taken_through_an_alias_path_blocks_the_canonical_path_too() {
    // Dirección inversa: la otra instancia llegó por una ruta alias y esta
    // pide la ruta normal. Si el bloqueo viviera en dos archivos distintos
    // según el camino, aquí pasaría y tendríamos dos instancias escribiendo.
    let dir = TempDir::new("xproc-alias-inverso");
    let base = dir.db_path();
    let alias = dir.path.join("sub").join("..").join(
        base.file_name()
            .expect("la base de pruebas debe tener nombre de archivo"),
    );
    let _auxiliar = Auxiliar::lanzar(MODO_BLOQUEO, &alias);

    let error = ConversationStore::open(&base)
        .expect_err("la ruta normal debe chocar con el bloqueo tomado por el alias");
    assert_eq!(error.code(), "storageOccupied", "error: {error:?}");
}

#[test]
#[cfg(windows)]
fn a_hardlink_to_the_same_base_is_a_declared_gap_of_the_mechanism() {
    // LÍMITE DECLARADO DEL MECANISMO, no cobertura: un enlace duro es alcanzable
    // por dos caminos cuyos archivos `.lock` son archivos DISTINTOS, así que el
    // bloqueo tomado por un camino no protege al otro y dos instancias podrían
    // escribir sobre los mismos datos. Aquí se prueba el hueco para que quede
    // por escrito y no se anuncie como cubierto lo que no lo está. Para la base
    // real (ruta fija del app-data, decisión 37) no existe este escenario.
    let dir = TempDir::new("xproc-enlace-duro");
    let base = dir.db_path();
    let enlace = dir.path.join("conexio-enlace-duro.sqlite3");
    let bloqueo_base = ruta_bloqueo(&dir);
    let bloqueo_enlace = lock_path(&enlace);

    {
        let tienda = dir.open();
        tienda
            .create_conversation(nueva_conversacion("conv-1", "Primera", 100))
            .unwrap();
    }
    // Los dos `.lock` son archivos distintos: el hueco nace aquí.
    assert_ne!(bloqueo_base, bloqueo_enlace);
    if std::fs::hard_link(&base, &enlace).is_err() {
        // Sin enlaces duros en este sistema de archivos el límite sigue
        // declarado (documentado en `lock.rs`); no hay forma de reproducirlo.
        return;
    }

    // Segunda instancia REAL que llega por el enlace y toma su exclusividad.
    let _auxiliar = Auxiliar::lanzar(MODO_BLOQUEO, &enlace);
    // Y esta instancia abre por la ruta normal: pasa. Es exactamente el hueco.
    let tienda = ConversationStore::open(&base)
        .expect("así se manifiesta el límite: el bloqueo del enlace no protege la ruta normal");
    tienda
        .create_conversation(nueva_conversacion("conv-2", "Segunda", 200))
        .unwrap();
    drop(tienda);

    // Los datos son UN solo archivo: lo escrito por una ruta se ve por la otra,
    // que es lo que convierte el hueco en riesgo real de dos escritores.
    let conn = Connection::open(&enlace).unwrap();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM conversations", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2, "los dos caminos apuntan al mismo archivo");
}

#[test]
#[cfg(windows)]
fn different_bases_in_the_same_directory_do_not_block_each_other() {
    let dir = TempDir::new("xproc-vecinas");
    let bloqueada = dir.db_path();
    let vecina = dir.path.join("otra-base.sqlite3");
    let _auxiliar = Auxiliar::lanzar(MODO_BLOQUEO, &bloqueada);

    // El bloqueo es por base, no por directorio: otra base del mismo
    // directorio sigue siendo utilisable.
    let tienda = ConversationStore::open(&vecina)
        .unwrap_or_else(|error| panic!("una base distinta no puede estar bloqueada: {error}"));
    tienda
        .create_conversation(nueva_conversacion("conv-b", "Vecina", 10))
        .unwrap();
    // Y la bloqueada sigue bloqueada mientras el dueño viva.
    assert_eq!(
        ConversationStore::open(&bloqueada)
            .expect_err("el dueño sigue vivo")
            .code(),
        "storageOccupied"
    );
    drop(tienda);
    drop(_auxiliar);
    // Muerto el auxiliar, su base queda libre (liberación por cierre del
    // proceso, no porque la nuestra exista).
    drop(
        ConversationStore::open(&bloqueada)
            .expect("tras morir el dueño su base debe poder abrirse"),
    );
}

#[test]
fn create_and_get_conversation_roundtrip() {
    let dir = TempDir::new("conv-roundtrip");
    let store = dir.open();
    let creada = store
        .create_conversation(NewConversation {
            id: "conv-1".to_string(),
            title: "Conversación ñoña con «comillas»".to_string(),
            system_prompt: Some("sé breve".to_string()),
            profile_id: Some("perfil-a".to_string()),
            model_id: Some("Qwen3.8-Flash-Next UD-IQ2_XS".to_string()),
            created_at_ms: 100,
            updated_at_ms: 100,
        })
        .unwrap();
    assert_eq!(creada.id, "conv-1");
    assert_eq!(creada.title, "Conversación ñoña con «comillas»");
    assert_eq!(creada.system_prompt.as_deref(), Some("sé breve"));
    assert_eq!(
        creada.model_id.as_deref(),
        Some("Qwen3.8-Flash-Next UD-IQ2_XS")
    );
    let leida = store.get_conversation("conv-1").unwrap().unwrap();
    assert_eq!(leida, creada);
    assert!(store.get_conversation("no-existe").unwrap().is_none());
}

#[test]
fn create_conversation_duplicate_id_is_declared_not_merged() {
    let dir = TempDir::new("conv-duplicada");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Primera", 100))
        .unwrap();
    let err = store
        .create_conversation(nueva_conversacion("conv-1", "Segunda", 200))
        .expect_err("la creación no es idempotente");
    assert_eq!(
        err,
        StorageError::ConversationIdAlreadyExists("conv-1".to_string())
    );
    assert_eq!(err.code(), "conversationIdAlreadyExists");
    // La primera quedó intacta.
    assert_eq!(
        store.get_conversation("conv-1").unwrap().unwrap().title,
        "Primera"
    );
}

#[test]
fn las_instrucciones_se_guardan_se_quitan_y_no_reordenan_la_lista() {
    let dir = TempDir::new("conv-instrucciones");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Una", 1_000))
        .unwrap();
    let leer = || store.get_conversation("conv-1").unwrap().unwrap();

    store
        .set_instructions("conv-1", Some("  Contesta en inglés.\n"))
        .unwrap();
    assert_eq!(leer().system_prompt.as_deref(), Some("Contesta en inglés."));
    assert_eq!(leer().updated_at_ms, 1_000);
    assert_eq!(leer().title, "Una");

    // Vacías o solo con espacios: la conversación deja de tenerlas.
    for vacias in [None, Some(""), Some("  \n ")] {
        store.set_instructions("conv-1", Some("algo")).unwrap();
        store.set_instructions("conv-1", vacias).unwrap();
        assert_eq!(leer().system_prompt, None);
    }

    assert_eq!(
        store.set_instructions("no-existe", Some("x")).unwrap_err(),
        StorageError::ConversationNotFound("no-existe".to_string())
    );
}

#[test]
fn las_instrucciones_tienen_un_maximo_tambien_al_crear() {
    let dir = TempDir::new("conv-instrucciones-max");
    let store = dir.open();
    let justas = "ñ".repeat(MAX_INSTRUCTIONS_CHARS);
    let mut nueva = nueva_conversacion("conv-1", "Una", 1);
    nueva.system_prompt = Some(justas.clone());
    store.create_conversation(nueva).unwrap();
    store.set_instructions("conv-1", Some(&justas)).unwrap();

    let largas = format!("{justas}x");
    let rechazo = StorageError::TooLarge {
        field: "system prompt".to_string(),
        limit: MAX_INSTRUCTIONS_CHARS,
    };
    assert_eq!(
        store.set_instructions("conv-1", Some(&largas)).unwrap_err(),
        rechazo
    );
    let guardadas = store.get_conversation("conv-1").unwrap().unwrap();
    assert_eq!(guardadas.system_prompt, Some(justas));
    let mut otra = nueva_conversacion("conv-2", "Otra", 1);
    otra.system_prompt = Some(largas);
    assert_eq!(store.create_conversation(otra).unwrap_err(), rechazo);
    assert_eq!(store.get_conversation("conv-2").unwrap(), None);
}

#[test]
fn rename_updates_title_without_touching_updated_at() {
    let dir = TempDir::new("conv-rename");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Antes", 100))
        .unwrap();
    store.rename_conversation("conv-1", "Después").unwrap();
    let convo = store.get_conversation("conv-1").unwrap().unwrap();
    assert_eq!(convo.title, "Después");
    assert_eq!(
        convo.updated_at_ms, 100,
        "renombrar no es actividad de chat"
    );
    let err = store
        .rename_conversation("no-existe", "X")
        .expect_err("renombrar una conversación ausente es un error");
    assert_eq!(
        err,
        StorageError::ConversationNotFound("no-existe".to_string())
    );
}

#[test]
fn delete_conversation_cascades_messages_and_is_idempotent() {
    let dir = TempDir::new("conv-delete");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_usuario("m-1", "hola", 110))
        .unwrap();
    store
        .append_message("conv-1", mensaje_asistente("m-2", "adiós", 120))
        .unwrap();
    assert_eq!(store.delete_conversation("conv-1").unwrap(), true);
    assert!(store.get_conversation("conv-1").unwrap().is_none());
    // El borrado en cascada se comprueba sobre la tabla, no solo por la API.
    let conn = Connection::open(dir.db_path()).unwrap();
    let restantes: i64 = conn
        .query_row("SELECT COUNT(*) FROM messages", [], |row| row.get(0))
        .unwrap();
    assert_eq!(restantes, 0, "los mensajes deben borrarse en cascada");
    // Segunda pasada: no había nada que borrar, pero no es un error.
    assert_eq!(store.delete_conversation("conv-1").unwrap(), false);
}

/// T12: lo que el modelo recordaba de una conversación borrada se quita al abrir ForJalAI.
#[test]
fn sabe_si_una_conversacion_existe() {
    let dir = TempDir::new("conv-existe");
    let store = dir.open();
    let existe = |id: &str| store.has_conversation(id).unwrap();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    assert!(existe("conv-1") && !existe("conv-2"));
    store.delete_conversation("conv-1").unwrap();
    assert!(!existe("conv-1"));
    assert!(store.has_conversation("").is_err());
}

#[test]
fn list_conversations_orders_by_activity_then_id() {
    let dir = TempDir::new("conv-listado");
    let store = dir.open();
    // Las tres con el mismo updated_at: el desempate debe ser el id (ASC).
    store
        .create_conversation(nueva_conversacion("charlie", "C", 100))
        .unwrap();
    store
        .create_conversation(nueva_conversacion("alpha", "A", 100))
        .unwrap();
    store
        .create_conversation(nueva_conversacion("bravo", "B", 100))
        .unwrap();
    let ids: Vec<String> = store
        .list_conversations()
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, ["alpha", "bravo", "charlie"]);
    // Un mensaje sube a `bravo` al tope (updated_at más reciente).
    store
        .append_message("bravo", mensaje_usuario("m-1", "hola", 200))
        .unwrap();
    let resumen = store.list_conversations().unwrap();
    assert_eq!(resumen[0].id, "bravo");
    assert_eq!(resumen[0].message_count, 1);
    assert_eq!(resumen[0].updated_at_ms, 200);
    assert_eq!(resumen[1].message_count, 0);
}

// ----------------------------------------------------------------------
// Mensajes: creación, orden, duplicados, límites
// ----------------------------------------------------------------------

#[test]
fn append_message_assigns_seq_and_lists_in_order() {
    let dir = TempDir::new("msg-seq");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    // Mismo created_at_ms deliberado: el orden lo fija `seq`, no el reloj.
    let primero = store
        .append_message("conv-1", mensaje_usuario("m-1", "uno", 110))
        .unwrap();
    let segundo = store
        .append_message("conv-1", mensaje_asistente("m-2", "dos", 110))
        .unwrap();
    let tercero = store
        .append_message("conv-1", mensaje_usuario("m-3", "tres", 110))
        .unwrap();
    assert_eq!((primero.seq, segundo.seq, tercero.seq), (1, 2, 3));
    let mensajes = store.list_messages("conv-1").unwrap();
    let ids: Vec<&str> = mensajes.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["m-1", "m-2", "m-3"]);
    // `get_conversation_with_messages` coincide con las lecturas separadas.
    let completa = store
        .get_conversation_with_messages("conv-1")
        .unwrap()
        .unwrap();
    assert_eq!(completa.messages, mensajes);
    assert_eq!(completa.conversation.id, "conv-1");
    // La conversación avanzó su actividad al recibir mensajes.
    assert_eq!(completa.conversation.updated_at_ms, 110);
    assert!(
        store
            .get_conversation_with_messages("no-existe")
            .unwrap()
            .is_none()
    );
}

#[test]
fn append_message_rejects_unknown_conversation() {
    let dir = TempDir::new("msg-sin-conv");
    let store = dir.open();
    let err = store
        .append_message("no-existe", mensaje_usuario("m-1", "hola", 110))
        .expect_err("no se puede escribir en una conversación ausente");
    assert_eq!(
        err,
        StorageError::ConversationNotFound("no-existe".to_string())
    );
    assert_eq!(err.code(), "conversationNotFound");
    assert!(
        store.get_message("m-1").unwrap().is_none(),
        "no debe haber quedado nada"
    );
}

#[test]
fn append_message_duplicate_id_is_declared_not_updated() {
    let dir = TempDir::new("msg-duplicado");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_usuario("m-1", "contenido original", 110))
        .unwrap();
    let err = store
        .append_message("conv-1", mensaje_usuario("m-1", "otro contenido", 200))
        .expect_err("reutilizar un id de mensaje es un conflicto");
    assert_eq!(err, StorageError::MessageIdAlreadyExists("m-1".to_string()));
    assert_eq!(err.code(), "messageIdAlreadyExists");
    // El mensaje original quedó intacto.
    assert_eq!(
        store.get_message("m-1").unwrap().unwrap().content,
        "contenido original"
    );
}

#[test]
fn assistant_needs_status_on_create_and_user_must_not_have_it() {
    let dir = TempDir::new("msg-roles");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    // Asistente sin estado: imposible saber qué turno es.
    let err = store
        .append_message(
            "conv-1",
            NewMessage {
                status: None,
                ..mensaje_asistente("m-1", "x", 110)
            },
        )
        .expect_err("el asistente requiere estado");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    // Asistente naciendo en estado terminal: se guarda con finish_message.
    let err = store
        .append_message(
            "conv-1",
            NewMessage {
                status: Some(MessageStatus::Completed),
                ..mensaje_asistente("m-1", "x", 110)
            },
        )
        .expect_err("un mensaje del asistente no nace cerrado");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    // Usuario con estado de inferencia: no existe tal cosa.
    let err = store
        .append_message(
            "conv-1",
            NewMessage {
                status: Some(MessageStatus::Streaming),
                ..mensaje_usuario("m-1", "x", 110)
            },
        )
        .expect_err("el usuario no tiene turno de inferencia");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    // Ninguno de los tres dejó rastro.
    assert!(store.list_messages("conv-1").unwrap().is_empty());
}

#[test]
fn user_message_has_no_status_and_assistant_keeps_its_own() {
    let dir = TempDir::new("msg-estado-nullable");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    let usuario = store
        .append_message("conv-1", mensaje_usuario("m-1", "hola", 110))
        .unwrap();
    assert_eq!(usuario.status, None);
    assert_eq!(usuario.role, MessageRole::User);
    let asistente = store
        .append_message("conv-1", mensaje_asistente("m-2", "adiós", 120))
        .unwrap();
    assert_eq!(asistente.status, Some(MessageStatus::Streaming));
    assert_eq!(asistente.role, MessageRole::Assistant);
}

/// T0.I5 — Enumeración de asistentes NO terminales (la consume la
/// recuperación de arranque de la ruta experimental): sólo `assistant` con
/// estado `submitting`/`streaming`/`cancelling`; los terminales y los usuarios
/// quedan fuera; el orden es por conversación y `seq`.
#[test]
fn non_terminal_assistant_messages_lists_only_open_turns_in_order() {
    let dir = TempDir::new("msg-no-terminales");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-b", "B", 100))
        .unwrap();
    store
        .create_conversation(nueva_conversacion("conv-a", "A", 100))
        .unwrap();
    // conv-a: usuario + asistente no terminal (streaming) + asistente terminal.
    store
        .append_message("conv-a", mensaje_usuario("a-user", "hola", 110))
        .unwrap();
    store
        .append_message("conv-a", mensaje_asistente("a-open", "parcial", 120))
        .unwrap();
    store
        .append_message("conv-a", mensaje_asistente("a-closed", "x", 130))
        .unwrap();
    store
        .finish_message("a-closed", cierre(MessageStatus::Completed, "x"))
        .unwrap();
    // conv-b: asistente no terminal (submitting).
    store
        .append_message(
            "conv-b",
            NewMessage {
                id: "b-open".to_string(),
                role: MessageRole::Assistant,
                content: String::new(),
                reasoning_content: None,
                status: Some(MessageStatus::Submitting),
                request_id: None,
                profile_id: None,
                model_id: None,
                created_at_ms: 140,
                ..Default::default()
            },
        )
        .unwrap();

    let abiertos = store.list_non_terminal_assistant_messages().unwrap();
    let ids: Vec<&str> = abiertos.iter().map(|m| m.id.as_str()).collect();
    // Orden por conversación (conv-a antes que conv-b) y `seq` dentro de ella.
    assert_eq!(ids, vec!["a-open", "b-open"]);
    assert_eq!(abiertos[0].conversation_id, "conv-a");
    assert_eq!(abiertos[1].conversation_id, "conv-b");
    // Los terminales y los usuarios no aparecen.
    assert!(abiertos.iter().all(|m| m.role == MessageRole::Assistant));
    assert!(abiertos.iter().all(|m| {
        !m.status
            .expect("todo asistente listado tiene estado")
            .is_terminal()
    }));
}

#[test]
fn messages_per_conversation_cap_is_declared_not_truncated() {
    let dir = TempDir::new("msg-tope");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    for n in 1..=MAX_MESSAGES_PER_CONVERSATION {
        let id = format!("m-{n}");
        store
            .append_message("conv-1", mensaje_usuario(&id, "x", 100))
            .unwrap_or_else(|err| {
                panic!("el mensaje {n} de {MAX_MESSAGES_PER_CONVERSATION} debía caber: {err}")
            });
    }
    let err = store
        .append_message("conv-1", mensaje_usuario("m-desborde", "x", 100))
        .expect_err("el tope debe declararse");
    assert_eq!(
        err,
        StorageError::TooLarge {
            field: "messages per conversation".to_string(),
            limit: MAX_MESSAGES_PER_CONVERSATION as usize,
        }
    );
    assert_eq!(err.code(), "tooLarge");
    assert_eq!(store.list_messages("conv-1").unwrap().len(), 1000);
}

// ----------------------------------------------------------------------
// Versiones de una pregunta (T8, fase 1c)
// ----------------------------------------------------------------------

/// Añade una pregunta y su respuesta detrás de `follows`.
fn turno(store: &ConversationStore, conv: &str, n: &str, follows: Follows) {
    let pregunta = NewMessage {
        follows,
        ..mensaje_usuario(&format!("p{n}"), "x", 100)
    };
    store.append_message(conv, pregunta).unwrap();
    store
        .append_message(conv, mensaje_asistente(&format!("r{n}"), "y", 100))
        .unwrap();
}

/// Lo que se ve, las versiones y cuántos mensajes hay fuera de la vista.
fn vista(store: &ConversationStore, conv: &str) -> (String, String, usize) {
    let vista = store.get_conversation_with_messages(conv).unwrap().unwrap();
    let ids: Vec<&str> = vista.messages.iter().map(|m| m.id.as_str()).collect();
    let versiones: Vec<String> = vista
        .versions
        .iter()
        .map(|(id, todas)| format!("{id}={}", todas.join("/")))
        .collect();
    (ids.join(" "), versiones.join(" "), vista.hidden_messages)
}

fn con_dos_turnos(tag: &str) -> (TempDir, ConversationStore) {
    let dir = TempDir::new(tag);
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("c", "Título", 1))
        .unwrap();
    turno(&store, "c", "1", Follows::Visible);
    turno(&store, "c", "2", Follows::Visible);
    (dir, store)
}

fn esperado(ids: &str, versiones: &str, ocultos: usize) -> (String, String, usize) {
    (ids.to_string(), versiones.to_string(), ocultos)
}

#[test]
fn otra_version_nace_del_mismo_punto_y_la_primera_no_se_pierde() {
    let (_dir, store) = con_dos_turnos("version");
    assert_eq!(vista(&store, "c"), esperado("p1 r1 p2 r2", "", 0));

    turno(&store, "c", "2b", Follows::Message("r1".to_string()));
    assert_eq!(
        vista(&store, "c"),
        esperado("p1 r1 p2b r2b", "p2b=p2/p2b", 2)
    );
    // Lo siguiente sigue a lo que se ve, no a lo último que se escribió antes.
    turno(&store, "c", "3", Follows::Visible);
    assert_eq!(
        vista(&store, "c"),
        esperado("p1 r1 p2b r2b p3 r3", "p2b=p2/p2b", 2)
    );

    store.show_version("c", "p2").unwrap();
    assert_eq!(vista(&store, "c"), esperado("p1 r1 p2 r2", "p2=p2/p2b", 4));
    // Lo que se escribe ahora sigue por aquí, y se ve.
    turno(&store, "c", "4", Follows::Visible);
    assert_eq!(
        vista(&store, "c"),
        esperado("p1 r1 p2 r2 p4 r4", "p2=p2/p2b", 4)
    );
    // Y al volver a la otra está entera, con lo que se escribió después.
    store.show_version("c", "p2b").unwrap();
    assert_eq!(
        vista(&store, "c"),
        esperado("p1 r1 p2b r2b p3 r3", "p2b=p2/p2b", 4)
    );
}

#[test]
fn versiones_de_la_primera_pregunta_y_versiones_dentro_de_una_version() {
    let (_dir, store) = con_dos_turnos("version-raiz");
    turno(&store, "c", "1b", Follows::Nothing);
    assert_eq!(vista(&store, "c"), esperado("p1b r1b", "p1b=p1/p1b", 4));
    turno(&store, "c", "4", Follows::Visible);
    turno(&store, "c", "4b", Follows::Message("r1b".to_string()));
    turno(&store, "c", "4c", Follows::Message("r1b".to_string()));
    assert_eq!(
        vista(&store, "c"),
        esperado("p1b r1b p4c r4c", "p1b=p1/p1b p4c=p4/p4b/p4c", 8)
    );
    store.show_version("c", "p1").unwrap();
    assert_eq!(vista(&store, "c"), esperado("p1 r1 p2 r2", "p1=p1/p1b", 8));
    // Al volver, lo último que se escribió por ahí.
    store.show_version("c", "p1b").unwrap();
    assert_eq!(vista(&store, "c").0, "p1b r1b p4c r4c");
}

#[test]
fn un_mensaje_no_puede_seguir_a_otro_de_otra_conversacion() {
    let (_dir, store) = con_dos_turnos("version-ajena");
    store
        .create_conversation(nueva_conversacion("otra", "Otra", 1))
        .unwrap();
    turno(&store, "otra", "o", Follows::Visible);
    for id in ["ro", "no-existe"] {
        let nuevo = NewMessage {
            follows: Follows::Message(id.to_string()),
            ..mensaje_usuario("nuevo", "x", 1)
        };
        let error = StorageError::MessageNotFound(id.to_string());
        assert_eq!(store.append_message("c", nuevo).unwrap_err(), error);
        assert_eq!(store.show_version("c", id).unwrap_err(), error);
    }
    assert_eq!(vista(&store, "c"), esperado("p1 r1 p2 r2", "", 0));
}

#[test]
fn las_versiones_cuentan_para_el_maximo_y_se_borran_con_su_conversacion() {
    let (_dir, store) = con_dos_turnos("version-tope");
    turno(&store, "c", "2b", Follows::Message("r1".to_string()));
    let resumen = &store.list_conversations().unwrap()[0];
    assert_eq!(resumen.message_count, 6);
    for n in 7..=MAX_MESSAGES_PER_CONVERSATION {
        store
            .append_message("c", mensaje_usuario(&format!("m{n}"), "x", 1))
            .unwrap();
    }
    store.show_version("c", "p2").unwrap();
    let error = store
        .append_message("c", mensaje_usuario("de-mas", "x", 1))
        .unwrap_err();
    assert_eq!(error.code(), "tooLarge");
    assert!(store.delete_conversation("c").unwrap());
    assert!(store.list_messages("c").unwrap().is_empty());
}

#[test]
fn cuantos_mensajes_hay_antes_en_su_rama() {
    let (_dir, store) = con_dos_turnos("version-antes");
    turno(&store, "c", "2b", Follows::Message("r1".to_string()));
    for (id, antes) in [("p1", 0), ("r1", 1), ("p2", 2), ("r2b", 3)] {
        assert_eq!(store.messages_before(id).unwrap(), Some(antes), "{id}");
    }
    assert_eq!(store.messages_before("no-existe").unwrap(), None);
}

#[test]
fn se_guarda_cuanto_no_leyo_y_cuanto_penso() {
    let (_dir, store) = con_dos_turnos("version-datos");
    let nuevo = |id: &str, thinking: &str| NewMessage {
        unread_messages: Some(12),
        thinking: Some(thinking.to_string()),
        ..mensaje_asistente(id, "", 1)
    };
    store.append_message("c", nuevo("r3", "off")).unwrap();
    let guardado = store.get_message("r3").unwrap().unwrap();
    assert_eq!(guardado.unread_messages, Some(12));
    assert_eq!(guardado.thinking.as_deref(), Some("off"));
    // Un nivel que no existe no entra.
    assert!(store.append_message("c", nuevo("r4", "mucho")).is_err());
}

// ----------------------------------------------------------------------
// Progreso parcial del asistente
// ----------------------------------------------------------------------

#[test]
fn progress_none_preserves_and_some_replaces() {
    let dir = TempDir::new("prog-coalesce");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message(
            "conv-1",
            NewMessage {
                reasoning_content: Some("pienso".to_string()),
                ..mensaje_asistente("m-1", "parcial", 110)
            },
        )
        .unwrap();
    // `None` en todo conserva el contenido y el razonamiento previos.
    let registro = store
        .save_message_progress("m-1", progreso_vacio())
        .unwrap();
    assert_eq!(registro.content, "parcial");
    assert_eq!(registro.reasoning_content.as_deref(), Some("pienso"));
    assert_eq!(registro.status, Some(MessageStatus::Streaming));
    // `Some` sustituye solo los campos aportados.
    let registro = store
        .save_message_progress(
            "m-1",
            MessageProgress {
                content: Some("parcial más largo".to_string()),
                model_id: Some("modelo-x".to_string()),
                ..progreso_vacio()
            },
        )
        .unwrap();
    assert_eq!(registro.content, "parcial más largo");
    assert_eq!(registro.reasoning_content.as_deref(), Some("pienso"));
    assert_eq!(registro.model_id.as_deref(), Some("modelo-x"));
    // El progreso de estados intermedios progresa; un estado terminal aquí
    // es un error de contrato del llamante (se cierra con finish_message).
    let registro = store
        .save_message_progress(
            "m-1",
            MessageProgress {
                status: Some(MessageStatus::Cancelling),
                ..progreso_vacio()
            },
        )
        .unwrap();
    assert_eq!(registro.status, Some(MessageStatus::Cancelling));
    let err = store
        .save_message_progress(
            "m-1",
            MessageProgress {
                status: Some(MessageStatus::Completed),
                ..progreso_vacio()
            },
        )
        .expect_err("el progreso no cierra turnos");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    assert_eq!(
        store.get_message("m-1").unwrap().unwrap().status,
        Some(MessageStatus::Cancelling),
        "el estado rechazado no debe haber alterado nada"
    );
}

#[test]
fn progress_rejects_user_message_and_unknown_id() {
    let dir = TempDir::new("prog-invalido");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_usuario("m-1", "hola", 110))
        .unwrap();
    let err = store
        .save_message_progress("m-1", progreso_vacio())
        .expect_err("solo los mensajes del asistente admiten progreso");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    let err = store
        .save_message_progress("no-existe", progreso_vacio())
        .expect_err("el mensaje debe existir");
    assert_eq!(err, StorageError::MessageNotFound("no-existe".to_string()));
    assert_eq!(err.code(), "messageNotFound");
}

#[test]
fn progress_and_usage_timings_roundtrip() {
    let dir = TempDir::new("prog-metricas");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_asistente("m-1", "", 110))
        .unwrap();
    let registro = store
        .save_message_progress(
            "m-1",
            MessageProgress {
                usage: Some(StoredUsage {
                    prompt_tokens: 10,
                    completion_tokens: 4,
                    total_tokens: 14,
                }),
                timings: Some(StoredTimings {
                    prompt_ms: Some(120.5),
                    prompt_per_second: Some(83.31),
                    prompt_per_token_ms: None,
                    predicted_ms: None,
                    predicted_per_second: None,
                    predicted_per_token_ms: None,
                }),
                ..progreso_vacio()
            },
        )
        .unwrap();
    assert_eq!(
        registro.usage,
        Some(StoredUsage {
            prompt_tokens: 10,
            completion_tokens: 4,
            total_tokens: 14
        })
    );
    let timings = registro
        .timings
        .expect("deben conservarse los tiempos parciales");
    assert_eq!(timings.prompt_ms, Some(120.5));
    assert_eq!(timings.prompt_per_second, Some(83.31));
    assert_eq!(timings.predicted_ms, None, "lo que no llegó sigue ausente");
    // Un progreso posterior sin métricas no borra las ya guardadas.
    let registro = store
        .save_message_progress("m-1", progreso_vacio())
        .unwrap();
    assert_eq!(registro.usage.unwrap().total_tokens, 14);
    // Y una marca nueva coexiste con la anterior campo a campo.
    let registro = store
        .save_message_progress(
            "m-1",
            MessageProgress {
                timings: Some(StoredTimings {
                    prompt_ms: Some(200.0),
                    prompt_per_second: Some(83.31),
                    prompt_per_token_ms: Some(5.0),
                    predicted_ms: None,
                    predicted_per_second: None,
                    predicted_per_token_ms: None,
                }),
                ..progreso_vacio()
            },
        )
        .unwrap();
    assert_eq!(registro.timings.unwrap().prompt_ms, Some(200.0));
}

// ----------------------------------------------------------------------
// Estados terminales
// ----------------------------------------------------------------------

#[test]
fn finish_requires_terminal_status_and_assistant_role() {
    let dir = TempDir::new("fin-contratos");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_usuario("m-1", "hola", 110))
        .unwrap();
    store
        .append_message("conv-1", mensaje_asistente("m-2", "parcial", 120))
        .unwrap();
    // Estado no terminal: es progreso, no cierre.
    let err = store
        .finish_message("m-2", cierre(MessageStatus::Streaming, "parcial"))
        .expect_err("finalizar exige estado terminal");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    // Mensaje del usuario: no tiene turno que cerrar (y su `status` es NULL,
    // la validación debe responder por rol, no por lectura ilegible).
    let err = store
        .finish_message("m-1", cierre(MessageStatus::Completed, "hola"))
        .expect_err("el usuario no se finaliza");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    // Mensaje ausente.
    let err = store
        .finish_message("no-existe", cierre(MessageStatus::Completed, "x"))
        .expect_err("el mensaje debe existir");
    assert_eq!(err, StorageError::MessageNotFound("no-existe".to_string()));
    // Nada cambió.
    assert_eq!(
        store.get_message("m-2").unwrap().unwrap().status,
        Some(MessageStatus::Streaming)
    );
}

#[test]
fn finish_persists_terminal_state_content_usage_and_error() {
    let dir = TempDir::new("fin-cierre");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_asistente("m-1", "parcial", 110))
        .unwrap();
    let cerrado = store
        .finish_message(
            "m-1",
            MessageFinish {
                finish_reason: Some("stop".to_string()),
                model_id: Some("modelo-real".to_string()),
                usage: Some(StoredUsage {
                    prompt_tokens: 7,
                    completion_tokens: 3,
                    total_tokens: 10,
                }),
                timings: Some(StoredTimings {
                    prompt_ms: Some(50.0),
                    prompt_per_second: Some(140.0),
                    prompt_per_token_ms: Some(7.1),
                    predicted_ms: Some(200.0),
                    predicted_per_second: Some(15.0),
                    predicted_per_token_ms: Some(66.7),
                }),
                ..cierre(MessageStatus::Completed, "respuesta completa")
            },
        )
        .unwrap();
    assert_eq!(cerrado.status, Some(MessageStatus::Completed));
    assert_eq!(cerrado.content, "respuesta completa");
    assert_eq!(cerrado.finish_reason.as_deref(), Some("stop"));
    assert_eq!(cerrado.model_id.as_deref(), Some("modelo-real"));
    assert_eq!(cerrado.usage.unwrap().total_tokens, 10);
    assert!(cerrado.timings.is_some());
    assert_eq!(cerrado.error, None);
    // Y persistió: otra lectura desde la misma conexión lo confirma.
    assert_eq!(store.get_message("m-1").unwrap().unwrap(), cerrado);
}

#[test]
fn finish_with_error_keeps_partial_content() {
    let dir = TempDir::new("fin-error");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_asistente("m-1", "empezado…", 110))
        .unwrap();
    let cerrado = store
        .finish_message(
            "m-1",
            MessageFinish {
                error: Some(StoredError {
                    code: "engineCrashed".to_string(),
                    message: "el motor se cerró a mitad del turno".to_string(),
                }),
                ..cierre(MessageStatus::Failed, "empezado…")
            },
        )
        .unwrap();
    assert_eq!(cerrado.status, Some(MessageStatus::Failed));
    assert_eq!(cerrado.content, "empezado…");
    let error = cerrado.error.clone().unwrap();
    assert_eq!(error.code, "engineCrashed");
    assert_eq!(error.message, "el motor se cerró a mitad del turno");
    // Cancelación: mismo mecanismo, estado distinto.
    store
        .append_message("conv-1", mensaje_asistente("m-2", "medio texto", 120))
        .unwrap();
    store
        .save_message_progress(
            "m-2",
            MessageProgress {
                status: Some(MessageStatus::Cancelling),
                ..progreso_vacio()
            },
        )
        .unwrap();
    let cancelado = store
        .finish_message("m-2", cierre(MessageStatus::Cancelled, "medio texto"))
        .unwrap();
    assert_eq!(cancelado.status, Some(MessageStatus::Cancelled));
    assert_eq!(cancelado.content, "medio texto");
    assert_eq!(cancelado.usage, None, "lo que no existió sigue siendo NULL");
}

#[test]
fn identical_refirm_is_idempotent_noop() {
    let dir = TempDir::new("fin-reafirmar");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_asistente("m-1", "parcial", 110))
        .unwrap();
    let primer_cierre = store
        .finish_message(
            "m-1",
            MessageFinish {
                finish_reason: Some("stop".to_string()),
                ..cierre(MessageStatus::Completed, "respuesta final")
            },
        )
        .unwrap();
    // Reintento benigno del guard del SSE: mismo estado, sin error → no-op.
    let reafirmado = store
        .finish_message("m-1", cierre(MessageStatus::Completed, "otro texto"))
        .expect("reafirmar el mismo estado terminal debe aceptarse");
    assert_eq!(reafirmado, primer_cierre);
    assert_eq!(
        reafirmado.content, "respuesta final",
        "la reafirmación no reescribe el contenido"
    );
    // Con error idéntico también es reafirmación.
    store
        .append_message("conv-1", mensaje_asistente("m-2", "parcial", 120))
        .unwrap();
    let cerrado = store
        .finish_message(
            "m-2",
            MessageFinish {
                error: Some(StoredError {
                    code: "timeout".to_string(),
                    message: "sin respuesta".to_string(),
                }),
                ..cierre(MessageStatus::Disconnected, "parcial")
            },
        )
        .unwrap();
    let reafirmado = store
        .finish_message(
            "m-2",
            MessageFinish {
                error: Some(StoredError {
                    code: "timeout".to_string(),
                    message: "sin respuesta".to_string(),
                }),
                ..cierre(MessageStatus::Disconnected, "parcial")
            },
        )
        .expect("mismo estado y mismo error es reafirmación");
    assert_eq!(reafirmado, cerrado);
}

#[test]
fn conflicting_terminal_transition_is_rejected_intact() {
    let dir = TempDir::new("fin-conflicto");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_asistente("m-1", "parcial", 110))
        .unwrap();
    let cerrado = store
        .finish_message("m-1", cierre(MessageStatus::Completed, "respuesta final"))
        .unwrap();
    // Un stream tardío que llega con otro estado: conflicto declarado.
    let err = store
        .finish_message("m-1", cierre(MessageStatus::Cancelled, "otro texto"))
        .expect_err("un turno cerrado no se reabre con otro estado");
    assert_eq!(
        err,
        StorageError::TerminalConflict {
            message_id: "m-1".to_string(),
            current: MessageStatus::Completed,
            attempted: MessageStatus::Cancelled,
        }
    );
    assert_eq!(err.code(), "terminalConflict");
    assert_eq!(store.get_message("m-1").unwrap().unwrap(), cerrado);
    // Cambiar solo el error sobre el mismo estado también es conflicto.
    let err = store
        .finish_message(
            "m-1",
            MessageFinish {
                error: Some(StoredError {
                    code: "otro".to_string(),
                    message: "distinto".to_string(),
                }),
                ..cierre(MessageStatus::Completed, "respuesta final")
            },
        )
        .expect_err("mismo estado con error distinto no es reafirmación");
    assert!(matches!(err, StorageError::TerminalConflict { .. }));
    // Y el progreso tardío sobre turno cerrado tampoco pasa.
    let err = store
        .save_message_progress("m-1", progreso_vacio())
        .expect_err("el progreso tardío debe rechazarse");
    assert_eq!(
        err,
        StorageError::TerminalConflict {
            message_id: "m-1".to_string(),
            current: MessageStatus::Completed,
            attempted: MessageStatus::Completed,
        }
    );
    assert_eq!(store.get_message("m-1").unwrap().unwrap(), cerrado);
}

// ----------------------------------------------------------------------
// Límites declarados (nunca truncados)
// ----------------------------------------------------------------------

#[test]
fn title_limit_is_measured_in_unicode_points() {
    let dir = TempDir::new("limite-titulo");
    let store = dir.open();
    // Exacto en el límite: cabe. «ñ» cuenta como un punto Unicode.
    let limite = "ñ".repeat(MAX_TITLE_CHARS);
    store
        .create_conversation(NewConversation {
            title: limite.clone(),
            ..nueva_conversacion("conv-1", "", 100)
        })
        .unwrap_or_else(|err| {
            panic!("un título de exactamente {MAX_TITLE_CHARS} puntos debe caber: {err}")
        });
    // Un punto más: se declara, no se trunca.
    let err = store
        .create_conversation(NewConversation {
            title: format!("{limite}x"),
            ..nueva_conversacion("conv-2", "", 100)
        })
        .expect_err("el exceso debe declararse");
    assert_eq!(
        err,
        StorageError::TooLarge {
            field: "conversation title".to_string(),
            limit: MAX_TITLE_CHARS,
        }
    );
    assert_eq!(err.code(), "tooLarge");
    // Renombrar sigue la misma política.
    let err = store
        .rename_conversation("conv-1", &format!("{limite}y"))
        .expect_err("el exceso no se truncó en silencio");
    assert!(matches!(err, StorageError::TooLarge { .. }));
    assert_eq!(
        store.get_conversation("conv-1").unwrap().unwrap().title,
        limite
    );
}

#[test]
fn content_and_error_message_limits_are_declared_not_truncated() {
    let dir = TempDir::new("limite-contenido");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    let limite = "é".repeat(MAX_CONTENT_CHARS);
    store
        .append_message("conv-1", mensaje_usuario("m-1", &limite, 110))
        .unwrap_or_else(|err| {
            panic!("un contenido de exactamente {MAX_CONTENT_CHARS} puntos debe caber: {err}")
        });
    let err = store
        .append_message("conv-1", mensaje_usuario("m-2", &format!("{limite}x"), 110))
        .expect_err("el exceso debe declararse");
    assert_eq!(
        err,
        StorageError::TooLarge {
            field: "content".to_string(),
            limit: MAX_CONTENT_CHARS,
        }
    );
    // El razonamiento tiene su propio límite (mismo techo, campo distinto).
    let err = store
        .append_message(
            "conv-1",
            NewMessage {
                reasoning_content: Some(format!("{limite}x")),
                ..mensaje_asistente("m-3", "x", 110)
            },
        )
        .expect_err("el razonamiento también está acotado");
    assert_eq!(
        err,
        StorageError::TooLarge {
            field: "reasoning content".to_string(),
            limit: MAX_CONTENT_CHARS,
        }
    );
    // Progreso parcial del asistente: misma política.
    store
        .append_message("conv-1", mensaje_asistente("m-4", "x", 110))
        .unwrap();
    let err = store
        .save_message_progress(
            "m-4",
            MessageProgress {
                content: Some("z".repeat(MAX_ASSISTANT_PROGRESS_CHARS + 1)),
                ..progreso_vacio()
            },
        )
        .expect_err("el progreso no admite un texto mayor que el final");
    assert_eq!(
        err,
        StorageError::TooLarge {
            field: "content".to_string(),
            limit: MAX_ASSISTANT_PROGRESS_CHARS,
        }
    );
    // El mensaje de error del cierre va acotado aparte.
    store
        .append_message("conv-1", mensaje_asistente("m-5", "x", 110))
        .unwrap();
    let err = store
        .finish_message(
            "m-5",
            MessageFinish {
                error: Some(StoredError {
                    code: "corta".to_string(),
                    message: "m".repeat(MAX_ERROR_MESSAGE_CHARS + 1),
                }),
                ..cierre(MessageStatus::Failed, "x")
            },
        )
        .expect_err("el mensaje de error también está acotado");
    assert_eq!(
        err,
        StorageError::TooLarge {
            field: "error message".to_string(),
            limit: MAX_ERROR_MESSAGE_CHARS,
        }
    );
}

#[test]
fn ids_are_bounded_and_reject_blanks_and_control_chars() {
    let dir = TempDir::new("limite-ids");
    let store = dir.open();
    // Id vacío o en blanco.
    let err = store
        .create_conversation(nueva_conversacion("  ", "Título", 100))
        .expect_err("el id no puede ser blanco");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    // Carácter de control.
    let err = store
        .create_conversation(nueva_conversacion("con\nv", "Título", 100))
        .expect_err("el id no admite caracteres de control");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    // Longitud: exacto cabe, +1 se declara.
    let limite = "a".repeat(MAX_ID_CHARS);
    store
        .create_conversation(nueva_conversacion(&limite, "Título", 100))
        .unwrap();
    let err = store
        .create_conversation(nueva_conversacion(&format!("{limite}a"), "Título", 100))
        .expect_err("el id está acotado");
    assert_eq!(
        err,
        StorageError::TooLarge {
            field: "conversation id".to_string(),
            limit: MAX_ID_CHARS,
        }
    );
    // El id de mensaje viaja la misma política.
    let err = store
        .append_message("conv-1", mensaje_usuario("m-1\n", "hola", 110))
        .expect_err("el id de mensaje no admite control");
    assert!(matches!(err, StorageError::InvalidInput(_)));
    let err = store
        .append_message("conv-1", mensaje_usuario(&"m-".repeat(70), "hola", 110))
        .expect_err("el id de mensaje está acotado");
    assert_eq!(
        err,
        StorageError::TooLarge {
            field: "message id".to_string(),
            limit: MAX_ID_CHARS,
        }
    );
    // El id de modelo admite nombres reales largos del motor.
    store
        .create_conversation(NewConversation {
            model_id: Some("Q".repeat(MAX_MODEL_ID_CHARS)),
            ..nueva_conversacion("conv-2", "Título", 100)
        })
        .unwrap();
}

// ----------------------------------------------------------------------
// Integridad referencial y de datos a nivel de archivo
// ----------------------------------------------------------------------

#[test]
fn schema_enforces_foreign_keys_and_role_check() {
    let dir = TempDir::new("integridad-cruda");
    let _store = dir.open();
    // Conexión cruda con la misma política de FK que el store.
    let conn = Connection::open(dir.db_path()).unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    // Un mensaje huérfano viola la FK.
    let err = conn
        .execute(
            "INSERT INTO messages (id, conversation_id, seq, role, content, created_at_ms) \
             VALUES ('x-1', 'no-existe', 1, 'user', 'hola', 1)",
            [],
        )
        .expect_err("la FK debe rechazar el mensaje huérfano");
    assert!(matches!(
        err.sqlite_error_code(),
        Some(rusqlite::ffi::ErrorCode::ConstraintViolation)
    ));
    // El rol `system` no existe: el CHECK lo rechaza.
    store_insert_rol_invalido(&conn);
}

fn store_insert_rol_invalido(conn: &Connection) {
    let err = conn
        .execute(
            "INSERT INTO messages (id, conversation_id, seq, role, content, created_at_ms) \
             VALUES ('x-2', 'c', 1, 'system', 'hola', 1)",
            [],
        )
        .expect_err("el CHECK de rol debe rechazar valores inventados");
    assert!(matches!(
        err.sqlite_error_code(),
        Some(rusqlite::ffi::ErrorCode::ConstraintViolation)
    ));
}

#[test]
fn unique_conversation_seq_is_enforced_at_file_level() {
    let dir = TempDir::new("integridad-seq");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("conv-1", "Título", 100))
        .unwrap();
    store
        .append_message("conv-1", mensaje_usuario("m-1", "uno", 110))
        .unwrap();
    // Si alguien escribiera a mano una fila con un `seq` repetido, la clave
    // `UNIQUE (conversation_id, seq)` lo impide aunque el store no lo hiciera.
    let conn = Connection::open(dir.db_path()).unwrap();
    let err = conn
        .execute(
            "INSERT INTO messages (id, conversation_id, seq, role, content, created_at_ms) \
             VALUES ('m-2', 'conv-1', 1, 'user', 'dos', 120)",
            [],
        )
        .expect_err("el par (conversación, seq) debe ser único");
    assert!(matches!(
        err.sqlite_error_code(),
        Some(rusqlite::ffi::ErrorCode::ConstraintViolation)
    ));
}

// ----------------------------------------------------------------------
// Contrato de concurrencia del tipo
// ----------------------------------------------------------------------

#[test]
fn store_is_send_and_sync() {
    fn exigir_send_sync<T: Send + Sync>() {}
    exigir_send_sync::<ConversationStore>();
}

// ----------------------------------------------------------------------
// T2 — Recuento de respuestas completas por (perfil, modelo)
// ----------------------------------------------------------------------

#[test]
fn answer_counts_only_count_completed_assistant_messages_by_profile_and_model() {
    let dir = TempDir::new("recuento-respuestas");
    let store = dir.open();
    store
        .create_conversation(nueva_conversacion("c1", "Uno", 1))
        .unwrap();
    let mut n = 0;
    let mut asistente = |profile: Option<&str>, model: Option<&str>, status: MessageStatus| {
        n += 1;
        let id = format!("m{n}");
        let mut message = mensaje_asistente(&id, "", 10 + n);
        message.profile_id = profile.map(str::to_string);
        message.model_id = model.map(str::to_string);
        store.append_message("c1", message).unwrap();
        store.finish_message(&id, cierre(status, "hola")).unwrap();
    };
    asistente(Some("p-basalt"), Some("Qwen4"), MessageStatus::Completed);
    asistente(Some("p-basalt"), Some("Qwen4"), MessageStatus::Completed);
    asistente(Some("p-basalt"), Some("Qwen4"), MessageStatus::Failed);
    asistente(Some("p-basalt"), Some("Qwen4"), MessageStatus::Cancelled);
    asistente(None, Some("inkling"), MessageStatus::Completed);
    // Un mensaje del usuario nunca cuenta.
    let mut user = mensaje_usuario("u1", "pregunta", 5);
    user.profile_id = Some("p-basalt".to_string());
    user.model_id = Some("Qwen4".to_string());
    store.append_message("c1", user).unwrap();

    assert_eq!(
        store.list_answer_counts().unwrap(),
        vec![
            (None, Some("inkling".to_string()), 1),
            (Some("p-basalt".to_string()), Some("Qwen4".to_string()), 2),
        ]
    );
}
