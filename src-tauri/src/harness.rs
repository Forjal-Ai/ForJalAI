//! Harness de integración vertical de pruebas (T0.I3.2-D).
//!
//! # Objeto y aislamiento (ámbito declarado)
//!
//! Este módulo es **infraestructura de pruebas**: cierra la ruta experimental
//! `TypeScript → contrato de comunicación de prueba → Rust → InferenceManager
//! → SQLite → respuesta a TypeScript` con componentes REALES:
//!
//! - [`SessionMutationGateway`] + [`SessionAuthority`] + [`InferenceManager`]
//!   de producción (la misma lógica autoritativa, de admisión y de
//!   reconciliación que cableará el IPC futuro);
//! - SQLite REAL sobre un directorio temporal aislado (nunca la base de la
//!   aplicación);
//! - un servidor HTTP/SSE efímero por escenario ([`engine`]) en el que el
//!   cliente de inferencia de producción (`ChatHttpClient`) habla por
//!   sockets reales. Nunca se lanza el motor real ni se usa ningún puerto de
//!   producción.
//!
//! El consumo lo hace el binario `turn_gateway_harness` (única forma de
//! ejecutarlo: `src/bin/turn_gateway_harness.rs` → este módulo), lanzado por
//! las pruebas de integración de TypeScript. **Restricciones duras**: no
//! registra comandos IPC de producción, no toca capacidades, CSP, esquema
//! SQLite ni configuración de la app, no añade dependencias y no activa la
//! persistencia en producción. En el binario de la aplicación este módulo
//! queda sin referenciar (sin superficie IPC).
//!
//! # Protocolo (transporte de pruebas local)
//!
//! JSON líneas por stdio, una línea por mensaje:
//!
//! - Petición (TS → harness): `{"id": <n>, "op": "<operación>", "params": {...}}`
//! - Respuesta (harness → TS): `{"id": <n>, "ok": true, "result": {...}}` o
//!   `{"id": <n>, "ok": false, "error": {"code": "...", "message": "..."}}`
//! - Evento (harness → TS, sin solicitar): `{"event": "inference", "epoch":
//!   <n>, "data": {...InferenceEventDto...}}` — los eventos llevan la
//!   `epoch` de su generación: tras un `harness.reset` los eventos tardíos de
//!   workers anteriores conservan la epoch vieja y el consumidor los descarta.
//!
//! Operaciones: `turn.begin`, `turn.confirm`, `turn.reconcile`,
//! `turn.abandon`, `turn.cancel`, `engine.spawn`,
//! `storage.createConversation`, `storage.getConversation`,
//! `storage.appendMessage`, `storage.progress`, `storage.finish`,
//! `authority.invalidate`, `harness.snapshot`, `harness.reset`.
//!
//! Las operaciones `storage.*` son actos del propio consumidor de pruebas
//! (siembra, lecturas y escrituras directas que simulan al escritor ajeno):
//! espejan el comportamiento del IPC de producción (que tampoco pasa por la
//! capa de guarda todavía), NO son una ruta autoritativa nueva.
//!
//! # Orden de demolición (reset y apagado)
//!
//! Gateway (su `Drop` olvida SUS propias huellas de exclusión) → manager →
//! almacenamiento (cierra la conexión y libera la exclusividad del sistema
//! operativo sobre `<base>.lock`) → directorio (borra los archivos). El
//! manager viejo muere después que el gateway viejo para que la liberación
//! de huellas llegue a un manager vivo. Los workers en vuelo conservan sus
//! propios `Arc` (emisor, cliente, sink de la epoch vieja): sus `Weak` al
//! manager ya no actualizan y no informan `finish`; sus eventos viajan con la
//! epoch vieja.

mod engine;
mod ops;
mod protocol;

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::authority::{SessionAuthority, SessionId};
use crate::engines::chat::ChatHttpClient;
use crate::engines::chat_ipc::{
    ChatEventSink, InferenceEventDto, InferenceManager, SinkClosed,
    session_gateway::SessionMutationGateway,
};
use crate::storage::{DB_FILE_NAME, StorageState};

/// Versión del protocolo del harness. El consumidor la verifica en la línea
/// `ready`: un desacuerdo se declara en vez de interpretar a ciegas.
pub const PROTOCOL_VERSION: u64 = 1;

/// Cliente de inferencia con tiempos cortos (construcción generosa, lectura
/// viva): el harness no espera timeouts de producción entre fragmentos.
fn harness_client() -> ChatHttpClient {
    ChatHttpClient::with_stream_timeouts(Duration::from_secs(2), Duration::from_secs(20))
}

// ---------------------------------------------------------------------------
// Salida compartida por stdio
// ---------------------------------------------------------------------------

/// Escritorio compartido: TODA escritura a stdout (respuestas del hilo
/// principal y eventos de los workers) pasa por esta única cerradura, de modo
/// que las líneas nunca se entremezclan.
struct SharedOut {
    stdout: Mutex<std::io::Stdout>,
}

impl Default for SharedOut {
    fn default() -> Self {
        Self {
            stdout: Mutex::new(std::io::stdout()),
        }
    }
}

fn write_json(out: &SharedOut, value: &Value) {
    let mut guard = out
        .stdout
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = writeln!(guard, "{value}");
    let _ = guard.flush();
}

/// Sink de eventos del harness: serializa cada [`InferenceEventDto`] con la
/// `epoch` de su generación. Un worker de una generación anterior conserva el
/// sink viejo (epoch vieja) y sus eventos tardíos son descartables por el
/// consumidor.
struct StdoutSink {
    epoch: u64,
    out: Arc<SharedOut>,
}

impl StdoutSink {
    fn new(epoch: u64, out: Arc<SharedOut>) -> Self {
        Self { epoch, out }
    }
}

impl ChatEventSink for StdoutSink {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        let line = json!({
            "event": "inference",
            "epoch": self.epoch,
            "data": event,
        });
        write_json(&self.out, &line);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Directorio temporal aislado por generación
// ---------------------------------------------------------------------------

/// Directorio temporal de la base SQLite de una generación. La limpieza es
/// mejor esfuerzo (los `-wal`/`-shm` pueden seguir retenidos un instante al
/// cerrar): mismo patrón robusto que las pruebas del gateway.
struct TempHarnessDir {
    path: PathBuf,
}

impl TempHarnessDir {
    fn new(epoch: u64) -> Self {
        let path = std::env::temp_dir()
            .join("lawa-turn-gateway-harness")
            .join(format!("gen-{epoch}-pid-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&path);
        Self { path }
    }
}

impl Drop for TempHarnessDir {
    fn drop(&mut self) {
        for _ in 0..12 {
            if std::fs::remove_dir_all(&self.path).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
}

// ---------------------------------------------------------------------------
// Estado del harness
// ---------------------------------------------------------------------------

/// Estado vivo del harness: una generación completa (autoridad + sesión +
/// manager + almacenamiento + gateway + sink) más el registro de motores de
/// pruebas. `None` durante la demolición (reset/apagado): una operación que
/// la alcance declara `harnessUninitialized` (fail-closed, nunca se sirve
/// estado a medias).
pub struct HarnessState {
    epoch: u64,
    out: Arc<SharedOut>,
    session_id: Option<SessionId>,
    authority: Option<Arc<SessionAuthority>>,
    manager: Option<Arc<InferenceManager>>,
    storage: Option<Arc<StorageState>>,
    gateway: Option<Arc<SessionMutationGateway>>,
    db_dir: Option<TempHarnessDir>,
    sink: Option<Arc<StdoutSink>>,
    engines: HashMap<String, u16>,
}

impl HarnessState {
    /// Construye la primera generación: autoridad adquirida, base temporal
    /// abierta, manager y gateway. Un fallo de apertura se declara (no se
    /// silencia): el harness no puede servir una generación sin base.
    fn new(out: Arc<SharedOut>) -> Self {
        let mut state = Self {
            epoch: 0,
            out,
            session_id: None,
            authority: None,
            manager: None,
            storage: None,
            gateway: None,
            db_dir: None,
            sink: None,
            engines: HashMap::new(),
        };
        state
            .build_generation()
            .expect("la primera generación del harness");
        state
    }

    /// Construye una generación nueva (epoch + 1) sobre recursos vírgenes.
    fn build_generation(&mut self) -> Result<(), String> {
        let epoch = self.epoch + 1;
        let authority = Arc::new(SessionAuthority::new());
        let session_id = authority
            .acquire()
            .map_err(|err| format!("la autoridad no pudo conceder la sesión: {err}"))?;
        let db_dir = TempHarnessDir::new(epoch);
        let storage = Arc::new(StorageState::open(&db_dir.path.join(DB_FILE_NAME)));
        if !storage.status().available {
            return Err(format!(
                "la base temporal de la generación {epoch} no pudo abrirse: {:?}",
                storage.status().error
            ));
        }
        let manager = Arc::new(InferenceManager::with_client(harness_client()));
        let sink = Arc::new(StdoutSink::new(epoch, Arc::clone(&self.out)));
        let gateway = Arc::new(SessionMutationGateway::new(
            Arc::clone(&authority),
            Arc::clone(&manager),
            Arc::clone(&storage),
        ));
        self.epoch = epoch;
        self.session_id = Some(session_id);
        self.authority = Some(authority);
        self.manager = Some(manager);
        self.storage = Some(storage);
        self.gateway = Some(gateway);
        self.db_dir = Some(db_dir);
        self.sink = Some(sink);
        self.engines.clear();
        Ok(())
    }

    /// Demolición de la generación vigente en el orden declarado (cabecero):
    /// gateway (su `Drop` olvida SUS huellas) → manager → almacenamiento
    /// (cierra la conexión y libera la exclusividad del SO) → directorio
    /// (borra los archivos, mejor esfuerzo). Cada asignación suelta el valor
    /// viejo en ese orden.
    fn teardown(&mut self) {
        self.gateway = None;
        self.manager = None;
        self.storage = None;
        self.db_dir = None;
        self.session_id = None;
        self.authority = None;
        self.sink = None;
        self.engines.clear();
    }
}

// ---------------------------------------------------------------------------
// Bucle principal
// ---------------------------------------------------------------------------

/// Punto de entrada del binario `turn_gateway_harness`: inicializa la
/// primera generación, publica la línea `ready` y atiende peticiones de
/// stdio hasta el cierre. Nunca devuelve: al cierre del stdin demuele la
/// generación y termina el proceso (los hilos de los motores pueden estar
/// bloqueados en `accept`; mueren con el proceso).
pub fn run() {
    let out = Arc::new(SharedOut::default());
    let mut state = HarnessState::new(Arc::clone(&out));
    let session_id = state
        .session_id
        .as_ref()
        .expect("la primera generación concede sesión")
        .as_str()
        .to_string();
    write_json(
        &out,
        &json!({
            "ready": true,
            "protocol": PROTOCOL_VERSION,
            "sessionId": session_id,
        }),
    );

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    while let Some(Ok(line)) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        let response = state.dispatch_line(&line);
        write_json(&out, &response);
    }

    // stdin cerrado (o EOF): demolición ordenada y salida.
    state.teardown();
    std::process::exit(0);
}
