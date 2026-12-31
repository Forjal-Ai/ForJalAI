//! Ruta experimental de IPC real de Tauri (T0.I3.3).
//!
//! # Objeto y aislamiento (ámbito declarado)
//!
//! Este módulo es **infraestructura experimental**: conecta la arquitectura
//! de autoridad/gateway (T0.I3.1/I3.2) con el ciclo de vida real de Tauri y
//! expone una ruta IPC funcional y protegida
//! `React/TypeScript → Tauri IPC → SessionMutationGateway → InferenceManager
//! → SQLite` para validar el sistema desde un WebView real.
//!
//! **Restricciones duras (todas verificables en el código):**
//!
//! - Compilación gateada por la feature `experimental-ipc`
//!   (`#[cfg(feature = "experimental-ipc")]` en `lib.rs`): la compilación
//!   normal y el comportamiento de producción quedan INTACTOS —ningún comando
//!   nuevo, ninguna ventana nueva, ningún módulo nuevo en el binario por
//!   defecto—. No añade dependencias (npm ni crates).
//! - **Separación efectiva de compilaciones (T0.I3.3-B)**: con la feature
//!   activa, la compilación experimental es un mundo aparte de producción:
//!   - **Inicialización independiente**: `lib.rs` NO inicializa la base real
//!     de conversaciones, los perfiles, el supervisor de producción ni el
//!     manager de inferencias de producción (ese bloque no compila con la
//!     feature); la ruta experimental es autosuficiente y [`setup_experimental`]
//!     lo verifica fail-closed (`assert_no_production_state`).
//!   - **Registro exclusivo de comandos**: el `invoke_handler` solo contiene
//!     los comandos `experimental_*`; los comandos de producción no se
//!     registran y Tauri los rechaza con «Command … not found» desde
//!     cualquier ventana (verificado en tauri 2.12.7
//!     `src/webview/mod.rs::on_message`).
//!   - **Ventanas**: la ventana de producción NO se crea (`build.rs` vacía
//!     `app.windows` en la configuración empotrada mediante `TAURI_CONFIG`,
//!     el mecanismo de fusión que la propia pila Tauri soporta —sin ampliar
//!     permisos, sin tocar CSP ni `tauri.conf.json`—); la única ventana que
//!     existe es la experimental ([`is_authorized_window_label`]); cualquier
//!     ventana no autorizada se cierra (barrido de [`setup_experimental`] +
//!     guardia de ventanas de `lib.rs`).
//! - **Aislamiento COMPLETO frente a los recursos de producción** (T0.I3.3-A):
//!   - **Base de datos**: la ruta experimental abre su base SQLite en un
//!     directorio temporal del sistema operativo EXCLUSIVO POR INSTANCIA
//!     (`<temp>/lawa-experimental-ipc/run-<pid>-<nanos>/`, creación
//!     exclusiva: nunca se elimina ningún directorio —pertenezca o no a esta
//!     instancia—), jamás `<app-data>/conversations.sqlite3`.
//!   - **Perfiles y motores**: la ruta NO consulta el almacén de perfiles ni
//!     el supervisor de producción y su `InferenceManager` es EXCLUSIVO de la
//!     ruta (no compartido con producción): ninguna operación experimental
//!     puede desplazar, cancelar ni bloquear una inferencia de producción, ni
//!     viceversa. El destino es SIEMPRE el servidor HTTP/SSE local de pruebas
//!     ([`engine`], doble de red que el cliente de inferencia de producción
//!     consume por sockets reales); un `profileId` del contrato antiguo se
//!     rechaza de forma explícita (no enruta al supervisor ni se ignora en
//!     silencio). El frontend jamás aporta puerto ni destino.
//!   - **Comandos**: cada comando de la ruta verifica la procedencia de la
//!     ventana invocante (ver [`ipc`]): ninguna otra ventana —p. ej. la de
//!     producción— puede invocar la autoridad interna compartida. Los comandos
//!     de producción no forman parte de esta superficie.
//! - **La persistencia de producción no es competencia de esta ruta**: ningún
//!   comando `storage_*` cambia (en esta compilación ni siquiera existen: los
//!   comandos de producción no se registran) y la ruta experimental es una
//!   superficie aparte que JAMÁS toca la base de producción. Desde T0.I6-C la
//!   persistencia de producción rige por defecto en la compilación normal vía
//!   la ruta protegida (`src-tauri/src/protected/`): no es responsabilidad de
//!   esta ruta experimental.
//! - Sin cambios de esquema SQLite, capacidades, permisos ni CSP.
//!
//! # Ciclo de vida real del WebView (T0.I3.3 §1, revisado en T0.I3.3-A)
//!
//! La ventana experimental se crea programáticamente (la ventana de
//! producción, declarada en `tauri.conf.json`, no se toca) con los únicos
//! canales de ciclo de vida que la pila instalada (tauri 2.12.7,
//! tauri-runtime-wry 2.12.5, wry 0.57.4) expone de forma demostrable desde
//! el código:
//!
//! - `on_navigation` (canal `NavigationStarting` de WebView2, cableado
//!   verificado en wry 0.57.4 `webview2` + tauri-runtime-wry 2.12.5): la
//!   primera navegación al documento legítimo ENLAZA el documento y adquiere
//!   la autoridad (adquisición única). Cualquier navegación posterior —incluso
//!   a la misma URL (recarga)— se veta e INVALIDA la autoridad.
//! - `on_page_load` (canales `ContentLoading`/`NavigationCompleted`): señal
//!   secundaria. Mientras el documento legítimo carga, los eventos iniciales
//!   se ignoran; cualquier carga de página posterior al inicio inicial
//!   (p. ej. una recarga que se colara del veto de navegación por el hueco
//!   fail-open aguas arriba) invalida la autoridad.
//! - `on_window_event(Destroyed)` (canal tao, adjuntable en tiempo de
//!   ejecución a la ventana ya creada): la destrucción del WebView invalida
//!   la autoridad.
//!
//! ## Garantías reales verificadas en la pila instalada (revisión I3.3-A)
//!
//! - **Orden de eventos por navegación**: para UNA navegación,
//!   `NavigationStarting` precede a `ContentLoading`, que precede a
//!   `NavigationCompleted` (todos los handlers se registran sobre el mismo
//!   `CoreWebView2` y se despachan en el hilo de UI). Por tanto el enlace del
//!   documento inicial lo hace siempre `on_navigation` cuando el canal se
//!   dispara; el enlace por `on_page_load` solo opera si `NavigationStarting`
//!   NO se disparó (incertidumbre de plataforma declarada) y no puede ser
//!   seguido por un `NavigationStarting` tardío de la misma carga.
//! - **URL legítima en producción**: `WebviewUrl::App("index.html")` se
//!   resuelve en tauri ignorando `index.html` y usando `get_app_url`
//!   (verificado en tauri 2.12.7 `manager/webview.rs` + `protocol::origin`):
//!   en Windows es `http://tauri.localhost`, que normalizado por `Url` es
//!   idéntico a la URL legítima que construye [`legitimate_url`]. El
//!   emparejamiento es estructural (ambos lados pasan por `url::Url`).
//! - **Procedencia de los comandos**: Tauri resuelve el argumento `Window`
//!   de un comando desde el webview EMISOR del mensaje IPC
//!   (`InvokeMessage.webview`, verificado en tauri 2.12.7 `ipc/command.rs` +
//!   `window/mod.rs` + `webview/mod.rs::on_message`), NO desde el payload del
//!   frontend: la etiqueta de la ventana invocante no es falseable desde JS.
//!
//! La política es **conservadora**: perdida la autoridad, la recuperación
//! exige reiniciar completamente la aplicación (la autoridad es un estado
//! terminal; `SessionAuthority::invalidate` bloquea adquisiciones, mutaciones
//! y revocaciones para siempre).
//!
//! ## Qué NO se puede demostrar (bloqueantes declarados, no inventados)
//!
//! - **La identidad de una generación JS no es observable por IPC**: el canal
//!   IPC de Tauri no transporta identidad de documento. La etiqueta de la
//!   ventana, el origen de la URL y la posesión de una credencial NO son
//!   prueba suficiente de identidad de generación; por eso la credencial
//!   nunca sale de Rust (ningún comando la recibe ni la devuelve) y la
//!   protección es temporal: adquisición única + invalidación ante cada
//!   transición de ciclo de vida observable + reinicio obligatorio tras
//!   perderla.
//! - **No hay FIFO cruzado demostrado** entre los eventos de WebView2
//!   (navegación/carga) y el despacho de comandos IPC (canales distintos):
//!   una operación IPC retrasada de una generación anterior puede llegar
//!   antes que el evento de invalidación. La contención la aporta el mutex
//!   de la autoridad (las operaciones en vuelo terminan; las posteriores se
//!   rechazan), no el orden de los eventos.
//! - **Hueco fail-open aguas arriba**: tauri-runtime-wry envuelve el handler
//!   de navegación con `url.parse().map(...).unwrap_or(true)`: una URL no
//!   analizable por el crate `url` se permite sin consultar la política. La
//!   señal de `on_page_load` la cubre de forma defensiva después del inicio
//!   inicial; el hueco no es cerrable desde el espacio de usuario sin
//!   parchear la pila (prohibido).
//! - **Conducta de recarga/carga inicial sin verificar sobre WebView real**:
//!   si `NavigationStarting` no se disparara en la recarga (F5/
//!   `location.reload()`) o en la carga inicial, son hechos de plataforma que
//!   exigen la validación manual declarada en los entregables. Mientras
//!   ningún evento legítimo enlace el documento, la adquisición permanece
//!   CERRADA (fail-closed: sin documento enlazado no hay autoridad y todos
//!   los comandos se rechazan).
//! - **React StrictMode / navegación SPA interna / HMR de Vite** no generan
//!   eventos de navegación ni de carga de página (son sustituciones dentro
//!   del mismo documento): la política permanece inerte y la autoridad no se
//!   pierde. El frontend evita adquisiciones duplicadas por diseño (la
//!   autoridad la adquiere Rust una sola vez; el cliente TS no la posee).
//!
//! # Orden de bloqueos
//!
//! `document` (mutex del ciclo de vida) → autoridad (mutex de
//! `SessionAuthority`) → estado del manager → store (SQLite). El mutex
//! `tracked` del gateway sigue siendo hoja dentro de las operaciones del
//! gateway. La cancelación protegida (T0.I3.3-A) toma `document` y, dentro de
//! la misma toma, el estado del manager: nunca al revés (ninguna ruta toma el
//! estado del manager antes que `document`). Los handlers de ciclo de vida
//! son cortos y síncronos (sin esperas); las operaciones SQLite de los
//! comandos se ejecutan en el pool de bloqueo (`spawn_blocking`), mismo
//! patrón que `storage::ipc`.
//!
//! # Superficie IPC (todos los comandos gateados por la feature)
//!
//! **Procedencia (T0.I3.3-A)**: TODOS los comandos —incluidos los de lectura
//! y los del contrato antiguo— verifican que la ventana invocante es la
//! ventana experimental (etiqueta resuelta por Tauri desde el webview emisor
//! del IPC). Ninguna otra ventana puede usar la autoridad interna compartida;
//! el rechazo es `forbiddenWindow` (cero efectos).
//!
//! - `experimental_status`: estado de la ruta (nunca falla por el estado de
//!   la ruta; solo rechaza la procedencia de ventana).
//! - `experimental_conversation_create`: mutación protegida por
//!   [`GuardedMutations`] con la autoridad interna.
//! - `experimental_conversation_get`: lectura de verificación (las lecturas no
//!   requieren autoridad; la procedencia de ventana sí se verifica).
//!
//! **El progreso lo persiste solo el backend (T0.I4).** El progreso parcial de
//! un turno lo escribe EXCLUSIVAMENTE [`progress::TurnProgressPersister`]
//! (envolvente del sink del turno, bajo la misma autoridad y la misma mutación
//! protegida). No existe ningún comando IPC de progreso desde el frontend:
//! `experimental_message_progress` se ELIMINÓ en T0.I4 porque su única vía de
//! uso real habría interferido con el persister (dos escritores del progreso
//! del mismo mensaje sin linearización: el frontend podría pisar con un
//! snapshot más viejo el progreso ya almacenado, o escribir sobre un registro
//! que el gateway ya cerró). La integración del AI Workspace (T0.I4) consume
//! la ruta sin escribir progreso desde el frontend.
//! - `experimental_turn_begin` / `experimental_turn_confirm` /
//!   `experimental_turn_abandon` / `experimental_turn_reconcile`:
//!   operaciones del gateway con la autoridad interna. El destino es siempre
//!   el motor de pruebas local: un `profileId` no vacío se rechaza con
//!   `invalidRequest` (aislamiento frente a perfiles/motores de producción).
//! - `experimental_turn_cancel`: cancelación de admisión (manager) ATÓMICA
//!   frente a invalidaciones concurrentes: la validación de la autoridad y la
//!   cancelación comparten la misma toma de bloqueo del ciclo de vida del
//!   documento (sin ventana entre validar y cancelar).
//!
//! Los eventos de inferencia de la ruta experimental viajan por
//! `tauri::ipc::Channel` (streaming recomendado por Tauri, sin ACL): cada
//! turno los entrega DIRECTO al contexto JS que lo invocó. El canal de
//! producción (`basalt://inference`) y su controlador no reciben ningún
//! evento experimental ni viceversa.

// Submódulos de la ruta experimental: `ipc` y `engine` son
// `pub(crate)` porque la raíz del crate los nombra (registro de comandos y
// pruebas); la superficie efectiva es la crate-internal (ningún consumidor
// externo: la app es un crate de aplicación).
pub(crate) mod engine;
pub(crate) mod ipc;
/// Persistencia incremental del progreso de los turnos (T0.I3.3-D): la
/// consume `ipc` (cableado de `experimental_turn_begin`) y las pruebas del
/// módulo.
pub(crate) mod progress;
/// Recuperación de arranque de los turnos interrumpidos por ejecuciones
/// anteriores (T0.I5): la dispara el enlace del documento y la linearizan las
/// operaciones que tocan la base.
pub(crate) mod recovery;
/// Auxiliar de las pruebas de T0.I5 entre procesos (persistencia y
/// recuperación entre ejecuciones independientes): solo se lanza a sí mismo,
/// nunca a otro proceso, y sólo donde existe `LockFileEx` (mismo patrón que
/// `storage::lock_xproc`).
#[cfg(all(test, windows))]
mod xproc;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::Url;

use crate::authority::{AuthorityError, SessionAuthority, SessionId};
use crate::engines::chat_ipc::session_gateway::SessionMutationGateway;
use crate::engines::chat_ipc::{ChatCancelResult, ChatIpcError, InferenceManager};
use crate::storage::guarded::GuardedMutations;
use crate::storage::{DB_FILE_NAME, StorageState};

/// Etiqueta de la ventana experimental (la identifica como INSTANCIA de
/// ventana; no es prueba de identidad de generación JS —ver el cabecero—).
pub const EXPERIMENTAL_WINDOW_LABEL: &str = "experimental";

/// T0.I3.3-B — Política de ventanas de la compilación experimental: la
/// ÚNICA ventana autorizada es la experimental. Ninguna otra etiqueta se
/// admite (ni la de producción —que en esta compilación ni siquiera se crea:
/// `build.rs` vacía `app.windows`— ni ninguna otra). La función es pura y
/// estable: la consumen el barrido de [`setup_experimental`], el guardia de
/// ventanas de `lib.rs` y las pruebas de aislamiento.
pub fn is_authorized_window_label(label: &str) -> bool {
    label == EXPERIMENTAL_WINDOW_LABEL
}

/// Variable de entorno que elige el escenario del motor de pruebas local
/// (`stream` por defecto; ver [`engine::EngineScenario`]).
pub const ENGINE_SCENARIO_ENV: &str = "LAWA_EXPERIMENTAL_ENGINE";

/// Variable de entorno que selecciona de forma EXPLÍCITA el modo
/// experimental persistente de T0.I5. Se activa si y sólo si el valor (tras
/// trim) es `1` o `true` (case-insensitive); ausente o cualquier otro valor:
/// modo temporal actual (base exclusiva por instancia en `<temp>`). La
/// selección la hace el entorno de arranque —no el frontend—: la base se
/// abre con su bloqueo exclusivo antes de que exista documento alguno.
pub const EXPERIMENTAL_PERSISTENT_ENV: &str = "LAWA_EXPERIMENTAL_PERSISTENT";

/// Subdirectorio del app-data de Tauri donde vive la base del modo
/// experimental persistente (T0.I5): `<app-data>/experimental/conversations.sqlite3`.
///
/// Separación ESTRICTA frente a las otras dos bases:
/// - la de producción (`<app-data>/conversations.sqlite3`, en la raíz del
///   app-data: ningún archivo de la ruta experimental la toca);
/// - la temporal experimental (`<temp>/lawa-experimental-ipc/run-…`, en el
///   temporal del sistema operativo: otra raíz).
///
/// El directorio lo determina Rust (el frontend jamás aporta rutas) y la
/// base persistente NUNCA se elimina automáticamente: los datos sobreviven
/// entre ejecuciones por diseño.
pub const EXPERIMENTAL_PERSISTENT_DIR: &str = "experimental";

/// Modo de almacenamiento de la ruta experimental (T0.I5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageMode {
    /// Base temporal exclusiva por instancia en `<temp>` (comportamiento
    /// histórico: cada ejecución arranca en blanco).
    Temporary,
    /// Base estable en `<app-data>/experimental/` (T0.I5: los datos
    /// sobreviven entre ejecuciones; exclusividad real entre instancias vía
    /// el bloqueo del sistema operativo).
    Persistent,
}

impl StorageMode {
    /// Nombre estable para el estado declarado (`experimental_status`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Temporary => "temporary",
            Self::Persistent => "persistent",
        }
    }
}

/// ¿El modo experimental persistente está seleccionado de forma explícita
/// (T0.I5)? Se activa si y sólo si [`EXPERIMENTAL_PERSISTENT_ENV`] vale `1` o
/// `true` (trim + case-insensitive). Ausente o cualquier otro valor: modo
/// temporal (el comportamiento anterior queda disponible por defecto).
pub fn persistent_mode_from_env() -> bool {
    match std::env::var(EXPERIMENTAL_PERSISTENT_ENV) {
        Ok(value) => {
            let normalized = value.trim().to_ascii_lowercase();
            normalized == "1" || normalized == "true"
        }
        Err(_) => false,
    }
}

/// Estado del documento legítimo de la ruta experimental (máquina de
/// estados del ciclo de vida).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocumentState {
    /// El documento legítimo aún no ha enlazado (la adquisición está
    /// cerrada: fail-closed).
    Pending,
    /// Documento legítimo enlazado y autoridad adquirida.
    Active,
    /// Estado terminal: la autoridad fue invalidada. La recuperación exige
    /// reiniciar completamente la aplicación.
    Invalidated,
}

/// Estado interno del ciclo de vida del documento, protegido por mutex.
struct DocumentLifecycle {
    state: DocumentState,
    /// URL del documento legítimo (normalizada por [`Url`]).
    legitimate_url: Url,
    /// Credencial interna: la posee SOLO Rust; ningún comando IPC la recibe
    /// ni la devuelve. `Some` solo en [`DocumentState::Active`].
    session: Option<SessionId>,
    /// `true` cuando el inicio inicial del documento ya terminó
    /// (`NavigationCompleted`): a partir de ahí, cualquier carga de página
    /// es una sustitución del documento.
    initial_load_completed: bool,
}

/// Runtime experimental: una única autoridad compartida + el documento de
/// ciclo de vida + los componentes AISLADOS de la ruta (manager exclusivo,
/// almacenamiento temporal, gateway) + el motor de pruebas local.
pub struct ExperimentalRuntime {
    /// Única autoridad de sesión de la ruta (compartida por todas las
    /// operaciones; no hay una autoridad por operación).
    authority: Arc<SessionAuthority>,
    /// Ciclo de vida del documento legítimo (estado + credencial interna).
    document: Mutex<DocumentLifecycle>,
    /// Manager de inferencias EXCLUSIVO de la ruta experimental (T0.I3.3-A:
    /// aislamiento completo frente a los motores de producción —la exclusión
    /// de admisión rige solo esta ruta; ninguna operación experimental puede
    /// desplazar, cancelar ni bloquear una inferencia de producción, ni
    /// viceversa—).
    manager: Arc<InferenceManager>,
    /// Almacenamiento sobre la base temporal experimental (nunca la base
    /// real del usuario).
    storage: Arc<StorageState>,
    /// Mutaciones de conversación protegidas por la autoridad compartida
    /// (la misma autoridad del gateway; el guard es sin estado: solo
    /// referencias). Las operaciones de turno las coordina el gateway.
    guarded: Arc<GuardedMutations>,
    /// Gateway de turnos sobre los componentes anteriores.
    gateway: Arc<SessionMutationGateway>,
    /// Motor de pruebas local (servidor HTTP/SSE efímero).
    engine: engine::ExperimentalEngine,
    /// Ruta de la base experimental (se declara en el estado; nunca la base
    /// real del usuario). Temporal exclusiva por instancia (T0.I3.3-A) o
    /// estable del modo persistente (T0.I5) según [`StorageMode`].
    db_path: PathBuf,
    /// Modo de almacenamiento declarado en el estado (T0.I5).
    storage_mode: StorageMode,
    /// Recuperación de arranque de turnos interrumpidos (T0.I5): se dispara
    /// al enlazar el documento y lineariza las operaciones que tocan la base.
    recovery: Arc<recovery::StartupRecovery>,
}

impl ExperimentalRuntime {
    /// Construye el runtime experimental: autoridad compartida, base SQLite
    /// en la ruta indicada (el cableado de la app pasa la ruta temporal
    /// EXCLUSIVA por instancia de T0.I3.3-A o la estable del modo
    /// persistente de T0.I5; las pruebas, una por caso) y el motor de
    /// pruebas indicado. El `manager` aportado es el exclusivo de la ruta
    /// (aislado de producción).
    ///
    /// `storage_mode` declara en el estado qué modo de almacenamiento rige la
    /// ruta (T0.I5); la ruta de la base la aporta el cableado (Rust la
    /// determina: temporal exclusiva por instancia o `<app-data>/experimental/`;
    /// el frontend jamás aporta rutas).
    ///
    /// La URL legítima la aporta el cableado (la construye Rust desde la
    /// configuración de la app, nunca el frontend). Una URL no analizable
    /// (vacía) hace nacer la política invalidada (fail-closed: sin documento
    /// legítimo enlazable no se concede autoridad alguna).
    pub fn new(
        authority: Arc<SessionAuthority>,
        manager: Arc<InferenceManager>,
        legitimate_url: Url,
        db_path: PathBuf,
        engine: engine::ExperimentalEngine,
        storage_mode: StorageMode,
    ) -> Self {
        let storage = Arc::new(StorageState::open(&db_path));
        let guarded = Arc::new(GuardedMutations::new(
            Arc::clone(&authority),
            Arc::clone(&storage),
        ));
        let gateway = Arc::new(SessionMutationGateway::new(
            Arc::clone(&authority),
            Arc::clone(&manager),
            Arc::clone(&storage),
        ));
        let state = if legitimate_url.as_str().is_empty() {
            // Fail-closed: URL legítima inconfigurable → política nacida
            // invalidada (lleva consigo a la autoridad).
            let _ = authority.invalidate();
            DocumentState::Invalidated
        } else {
            DocumentState::Pending
        };
        Self {
            authority,
            document: Mutex::new(DocumentLifecycle {
                state,
                legitimate_url,
                session: None,
                initial_load_completed: false,
            }),
            manager,
            storage,
            guarded,
            gateway,
            engine,
            db_path,
            storage_mode,
            recovery: Arc::new(recovery::StartupRecovery::new()),
        }
    }

    /// Bloquea el ciclo de vida del documento. Un mutex envenenado es un
    /// estado ambiguo: la política pasa a invalidada (fail-closed) y se
    /// intenta invalidar la autoridad (el resultado se ignora: una autoridad
    /// rota rechazaría todo con `Internal`).
    fn lock_document(&self) -> MutexGuard<'_, DocumentLifecycle> {
        match self.document.lock() {
            Ok(guard) => guard,
            Err(_) => {
                // No hay camino posible a un guard válido: se devuelve un
                // estado terminal ficticio… imposible sin guard. El pánico
                // solo ocurre si un handler anterior entró en pánico; en
                // release (`panic = "abort"`) el proceso termina. En debug,
                // se recupera el estado y se marca invalidado.
                let mut guard = self
                    .document
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let _ = self.authority.invalidate();
                guard.state = DocumentState::Invalidated;
                guard
            }
        }
    }

    /// Handler del canal `NavigationStarting` (vía `on_navigation`).
    ///
    /// Devuelve `true` (la plataforma continúa la navegación) o `false` (la
    /// plataforma la cancela y conserva intacta la página actual). Reglas:
    ///
    /// - Invalidada: veto sin cambios (la autoridad ya está muerta).
    /// - Pendiente + URL legítima: el documento enlaza y la autoridad se
    ///   adquiere (adquisición única); la navegación se autoriza.
    /// - Pendiente + otra URL: transición incompatible → veto + invalidación.
    /// - Activa (cualquier URL, incluida la legítima —intento de recarga
    ///   completa—): transición incompatible → veto + invalidación.
    pub fn on_navigation(&self, url: &Url) -> bool {
        let mut doc = self.lock_document();
        match doc.state {
            DocumentState::Invalidated => false,
            DocumentState::Pending => {
                if *url == doc.legitimate_url {
                    doc.bind(&self.authority);
                    // T0.I5: el enlace del documento dispara la recuperación
                    // de arranque (turnos interrumpidos de ejecuciones
                    // anteriores; prueba de interrupción: exclusividad del
                    // almacenamiento + ciclo de vida del backend aún virgen).
                    self.trigger_startup_recovery(&doc);
                    true
                } else {
                    doc.invalidate(&self.authority);
                    false
                }
            }
            DocumentState::Active => {
                doc.invalidate(&self.authority);
                false
            }
        }
    }

    /// Handler de los canales `ContentLoading`/`NavigationCompleted` (vía
    /// `on_page_load`). Señal secundaria de sustitución del documento:
    ///
    /// - Invalidada: se ignora.
    /// - Pendiente + URL legítima: el evento de navegación no llegó (o la
    ///   carga inicial enlaza por este canal): el documento enlaza y la
    ///   autoridad se adquiere. Pendiente + otra URL: invalidación.
    /// - Activa + inicio inicial sin terminar: los eventos del inicio
    ///   inicial se ignoran; el `NavigationCompleted` cierra el inicio.
    /// - Activa + inicio inicial terminado: cualquier carga de página es una
    ///   sustitución del documento (p. ej. una recarga que se colara del
    ///   veto por el hueco fail-open) → invalidación.
    pub fn on_page_load(&self, finished: bool, url: &Url) {
        let mut doc = self.lock_document();
        match doc.state {
            DocumentState::Invalidated => {}
            DocumentState::Pending => {
                if *url == doc.legitimate_url {
                    doc.bind(&self.authority);
                    // T0.I5: mismo disparo que `on_navigation` (este canal es
                    // la señal secundaria de enlace cuando la navegación no
                    // llegó): la recuperación se dispara UNA sola vez.
                    self.trigger_startup_recovery(&doc);
                } else {
                    doc.invalidate(&self.authority);
                }
            }
            DocumentState::Active => {
                if !doc.initial_load_completed {
                    if finished {
                        doc.initial_load_completed = true;
                    }
                } else {
                    doc.invalidate(&self.authority);
                }
            }
        }
    }

    /// Destrucción del WebView experimental: invalidación terminal.
    pub fn on_webview_destroyed(&self) {
        let mut doc = self.lock_document();
        doc.invalidate(&self.authority);
    }

    /// Dispara la recuperación de arranque (T0.I5) tras un enlace exitoso del
    /// documento: sólo con autoridad activa y credencial vigente. El disparo
    /// es único por ejecución ([`recovery::StartupRecovery::spawn_once`]) y
    /// el trabajo corre en el pool de bloqueo (el handler de ciclo de vida
    /// permanece corto y síncrono: no se sostiene ninguna cerradura durante
    /// la recuperación).
    fn trigger_startup_recovery(&self, doc: &DocumentLifecycle) {
        if doc.state != DocumentState::Active {
            return;
        }
        let Some(session) = doc.session.clone() else {
            return;
        };
        self.recovery.spawn_once(
            Arc::clone(&self.gateway),
            Arc::clone(&self.storage),
            session,
            // T0.I6: la recuperación es compartida; el desenlace declarado lo
            // aporta ESTA ruta (sus palabras, no las de la otra ruta).
            recovery::experimental_recovery_outcome(),
        );
    }

    /// Recuperación de arranque (T0.I5): estado declarado y punto de
    /// linearización que consumen los comandos de la ruta.
    pub fn startup_recovery(&self) -> &Arc<recovery::StartupRecovery> {
        &self.recovery
    }

    /// Credencial interna vigente, o el rechazo tipado correspondiente.
    /// Fuente única de identidad para todos los comandos de mutación: la
    /// autoridad la conserva en Rust; el frontend nunca la aporta.
    pub fn session(&self) -> Result<SessionId, ExperimentalRouteError> {
        let doc = self.lock_document();
        Self::session_from(&doc)
    }

    /// Núcleo de la comprobación de autoridad sobre un guard YA tomado (lo
    /// toma [`Self::session`] o [`Self::cancel`]: el mutex de `std` no es
    /// reentrante, así que la validación y su efecto comparten una sola toma).
    fn session_from(doc: &DocumentLifecycle) -> Result<SessionId, ExperimentalRouteError> {
        match doc.state {
            DocumentState::Active => match &doc.session {
                Some(session) => Ok(session.clone()),
                None => Err(ExperimentalRouteError::new(
                    "authorityInvalidated",
                    "La autoridad de sesión está activa pero sin credencial: estado ambiguo; la operación se rechaza.",
                )),
            },
            DocumentState::Pending => Err(ExperimentalRouteError::new(
                "authorityPending",
                "El documento legítimo aún no ha enlazado: la autoridad no se ha adquirido (adquisición cerrada, fail-closed).",
            )),
            DocumentState::Invalidated => Err(ExperimentalRouteError::new(
                "authorityInvalidated",
                "La autoridad de sesión fue invalidada (el documento legítimo dejó de ser vigente): todas las operaciones se rechazan hasta reiniciar completamente la aplicación.",
            )),
        }
    }

    /// Cancelación de admisión PROTEGIDA por la autoridad interna y ATÓMICA
    /// frente a invalidaciones concurrentes (T0.I3.3-A): la validación de la
    /// autoridad y la cancelación se ejecutan bajo la MISMA toma de bloqueo
    /// del ciclo de vida del documento (orden de bloqueos: `document` →
    /// estado del manager). Una invalidación concurrente no puede
    /// intercalarse entre validar y cancelar: o se serializa antes (la
    /// cancelación es legítima) o después (la cancelación se rechaza con
    /// `authorityInvalidated`: la autoridad ya murió). Cero efectos sobre la
    /// base y los procesos: solo el manager de la ruta.
    pub fn cancel(&self, request_id: &str) -> Result<ChatCancelResult, ChatIpcError> {
        let doc = self.lock_document();
        Self::session_from(&doc)?;
        self.manager.cancel(request_id)
    }

    /// Estado declarado de la ruta (para `experimental_status`; nunca falla).
    pub fn status(&self) -> ipc::ExperimentalStatusDto {
        let doc = self.lock_document();
        let storage = self.storage.status();
        ipc::ExperimentalStatusDto {
            route: "experimental-ipc".to_string(),
            window_label: EXPERIMENTAL_WINDOW_LABEL.to_string(),
            event_delivery: "ipc-channel".to_string(),
            document: match doc.state {
                DocumentState::Pending => "pending".to_string(),
                DocumentState::Active => "active".to_string(),
                DocumentState::Invalidated => "invalidated".to_string(),
            },
            legitimate_url: doc.legitimate_url.to_string(),
            webview_destroyed_invalidates: true,
            storage_available: storage.available,
            storage_schema_version: storage.schema_version,
            storage_error: storage.error,
            db_path: self.db_path.display().to_string(),
            db_is_temporary: self.storage_mode == StorageMode::Temporary,
            // T0.I5: modo de almacenamiento declarado (temporal / persistente)
            // y estado de la recuperación de arranque.
            storage_mode: self.storage_mode.as_str().to_string(),
            startup_recovery: ipc::StartupRecoveryDto::from_snapshot(&self.recovery.snapshot()),
            production_persistence_disabled: true,
            turn_profile_id: ipc::TEST_ENGINE_PROFILE_ID.to_string(),
            test_engine: self.engine.status(),
        }
    }

    /// Almacenamiento temporal experimental.
    pub fn storage(&self) -> &Arc<StorageState> {
        &self.storage
    }

    /// Mutaciones de conversación protegidas por la autoridad compartida.
    pub fn guarded(&self) -> &Arc<GuardedMutations> {
        &self.guarded
    }

    /// Gateway de turnos.
    pub fn gateway(&self) -> &Arc<SessionMutationGateway> {
        &self.gateway
    }

    /// Puerto del motor de pruebas local (lo resuelve Rust; el frontend
    /// nunca aporta puerto).
    pub fn test_engine_port(&self) -> u16 {
        self.engine.port()
    }
}

impl DocumentLifecycle {
    /// Enlaza el documento legítimo y adquiere la autoridad (adquisición
    /// única). Fail-closed: si la adquisición falla (RNG del sistema,
    /// contadores), la política pasa a invalidada y no se publica
    /// propietario.
    fn bind(&mut self, authority: &SessionAuthority) {
        match authority.acquire() {
            Ok(session) => {
                self.session = Some(session);
                self.state = DocumentState::Active;
            }
            Err(err) => {
                let _ = authority.invalidate();
                self.session = None;
                self.state = DocumentState::Invalidated;
                debug_assert!(
                    matches!(err, AuthorityError::Internal(_)),
                    "la adquisición solo puede fallar con Internal desde Unowned"
                );
            }
        }
    }

    /// Invalidación terminal: la credencial muere con la autoridad y el
    /// estado no se reabre (política conservadora: reinicio completo de la
    /// aplicación).
    fn invalidate(&mut self, authority: &SessionAuthority) {
        let _ = authority.invalidate();
        self.session = None;
        self.state = DocumentState::Invalidated;
    }
}

/// Rechazo tipado de la ruta experimental cuando la autoridad no está
/// disponible (documento pendiente o autoridad invalidada). Los rechazos del
/// gateway/almacén/admisión conservan sus propios códigos estables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExperimentalRouteError {
    pub code: String,
    pub message: String,
}

impl ExperimentalRouteError {
    fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.to_string(),
            message: message.to_string(),
        }
    }
}

impl From<ExperimentalRouteError> for ChatIpcError {
    fn from(err: ExperimentalRouteError) -> Self {
        ChatIpcError::new(&err.code, err.message)
    }
}

impl std::fmt::Display for ExperimentalRouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ExperimentalRouteError {}

// ---------------------------------------------------------------------------
// Cableado con el ciclo de vida real de Tauri (T0.I3.3)
// ---------------------------------------------------------------------------

/// URL del documento legítimo de la ventana experimental: la construye Rust
/// desde la configuración de la app (nunca el frontend), replicando la
/// resolución de `get_app_url` de Tauri (verificado en tauri 2.12.7
/// `manager/mod.rs` + `protocol::origin`):
///
/// - Desarrollo (`cfg(dev)`): el `devUrl` de Vite (la navegación la reporta
///   tal cual; la igualdad estricta casa).
/// - Producción: `frontendDist` es una ruta en esta configuración, así que
///   Tauri sirve el origen del protocolo de la app: `http://tauri.localhost`
///   en Windows/Android y `tauri://localhost` en el resto. La ventana
///   experimental carga `WebviewUrl::App("index.html")`, que tauri resuelve
///   IGNORANDO `index.html` y usando exactamente ese origen
///   (`manager/webview.rs::prepare_webview`): el emparejamiento es
///   estructural, ambos lados normalizados por `url::Url`.
///
/// **Declarado**: qué URL reporta exactamente el WebView real en la carga
/// inicial sigue siendo un hecho de plataforma (validación manual); si no
/// coincidiera, la política falla en cerrado: la primera navegación no
/// enlazaría el documento y la adquisición quedaría cerrada (nunca se abre de
/// más).
fn legitimate_url<R: tauri::Runtime>(app: &tauri::App<R>) -> Url {
    #[cfg(dev)]
    {
        if let Some(dev_url) = app.config().build.dev_url.as_ref() {
            return dev_url.clone();
        }
    }
    #[cfg(windows)]
    let url = Url::parse("http://tauri.localhost")
        .expect("la URL de producción legítima es constante y analizable");
    #[cfg(not(windows))]
    let url = Url::parse("tauri://localhost")
        .expect("la URL de producción legítima es constante y analizable");
    let _ = app;
    url
}

/// URL que carga la ventana experimental: en desarrollo el `devUrl` de Vite
/// (la misma que usa la ventana de producción); en producción, el
/// `index.html` empaquetado (resuelto contra `frontendDist` por Tauri).
fn experimental_webview_url<R: tauri::Runtime>(app: &tauri::App<R>) -> tauri::WebviewUrl {
    #[cfg(dev)]
    {
        if let Some(dev_url) = app.config().build.dev_url.as_ref() {
            return tauri::WebviewUrl::External(dev_url.clone());
        }
    }
    let _ = app;
    tauri::WebviewUrl::App("index.html".into())
}

/// Nombre base del directorio temporal de la ruta experimental dentro de
/// `<temp>` de cada instancia (T0.I3.3-A).
pub const EXPERIMENTAL_TEMP_BASE: &str = "lawa-experimental-ipc";

/// Máximo de intentos para crear un directorio exclusivo (colisión de nombre
/// por reutilización de PID/reloj: prácticamente imposible; el bucle acota la
/// defensa).
const INSTANCE_DIR_ATTEMPTS: u32 = 64;

/// Crea el directorio temporal EXCLUSIVO POR INSTANCIA de la base
/// experimental (T0.I3.3-A): `<temp>/<base>/run-<pid>-<nanos>/`.
///
/// Garantías (verificables en el código):
///
/// - **Creación exclusiva** (`DirBuilder::create` falla si el directorio ya
///   existe): la instancia NUNCA reclama un directorio preexistente.
/// - **Cero eliminaciones**: ningún código de la ruta elimina directorios ni
///   archivos ajenos —no existe `remove_dir_all` en la ruta—. Un directorio
///   que ya existe pertenece a otra ejecución (otra instancia viva o una
///   previa): se conserva intacto y esta instancia usa un nombre nuevo (el
///   sufijo `run-<pid>-<nanos>` con reintento acotado cubre la colisión).
/// - Cada ejecución deja su propio directorio en el temporal del sistema
///   operativo (declarado: lo limpia el sistema, no la app).
pub fn create_instance_db_dir(base: &str) -> std::io::Result<PathBuf> {
    let parent = std::env::temp_dir().join(base);
    std::fs::create_dir_all(&parent)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                "el reloj del sistema no está disponible para el nombre exclusivo del directorio temporal",
            )
        })?
        .as_nanos();
    for attempt in 0..INSTANCE_DIR_ATTEMPTS {
        let dir = parent.join(format!("run-{}-{nanos:x}-{attempt}", std::process::id()));
        match std::fs::DirBuilder::new().create(&dir) {
            Ok(()) => return Ok(dir),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no se pudo crear un directorio temporal exclusivo por instancia (colisión persistente de nombres)",
    ))
}

/// T0.I3.3-B — Verificación fail-closed de aislamiento de inicialización: la
/// compilación experimental NO inicializa recursos de producción (base real
/// de conversaciones, perfiles, supervisor ni manager de inferencias de
/// producción —el bloque de inicialización de `lib.rs` ni siquiera compila
/// con la feature activada—). Si el estado gestionado contuviera alguno de
/// esos recursos, la separación ya no sería efectiva: la ruta aborta el
/// arranque en vez de operar junto a producción. Es la contraparte en tiempo
/// de ejecución de la separación estructural (`#[cfg]`): `setup_experimental`
/// la invoca como primer paso (cero efectos ante contaminación). Su
/// verificación sobre un WebView real es un hecho de plataforma declarado en
/// el runbook (los exe de prueba de `cargo test` no enlazan el manifiesto de
/// controles comunes v6 que exige `tauri::Builder::build` en Windows).
fn assert_no_production_state<R: tauri::Runtime>(app: &tauri::App<R>) -> tauri::Result<()> {
    use tauri::Manager;

    let contaminated = app
        .try_state::<crate::engines::store::ProfileStore>()
        .is_some()
        || app
            .try_state::<Arc<crate::processes::Supervisor>>()
            .is_some()
        || app
            .try_state::<Arc<crate::engines::chat_ipc::InferenceManager>>()
            .is_some()
        || app
            .try_state::<Arc<crate::storage::StorageState>>()
            .is_some();
    if contaminated {
        return Err(tauri::Error::Anyhow(
            ExperimentalRouteError::new(
                "productionStateContaminated",
                "la compilación experimental no admite coexistir con estado de producción \
                 (perfiles, supervisor, manager de inferencias de producción o base real de \
                 conversaciones): la separación de compilaciones no es efectiva; se aborta el \
                 arranque (fail-closed).",
            )
            .into(),
        ));
    }
    Ok(())
}

/// T0.I3.3-B — Barrido de ventanas no autorizadas existentes: cierra toda
/// ventana cuya etiqueta no sea la autorizada (política de
/// [`is_authorized_window_label`]). Cubre el caso en que una ventana de
/// configuración hubiera llegado a crearse antes del `setup` (en la
/// compilación experimental `build.rs` vacía `app.windows`, así que el caso
/// real es una contaminación de configuración o un cambio futuro: el barrido
/// la neutraliza en vez de convivir con ella). Un fallo de cierre aborta el
/// arranque (fail-closed: sin política de ventanas efectiva no hay ruta que
/// declarar viva).
fn close_unauthorized_windows<R: tauri::Runtime>(app: &tauri::App<R>) -> tauri::Result<()> {
    use tauri::Manager;

    // `webview_windows` (no `windows`, gated por la feature `unstable` de
    // tauri): en esta app todas las ventanas son `WebviewWindow` —la
    // experimental y las de configuración—, y `WebviewWindow::close` es la
    // vía estable de cierre.
    for (label, window) in app.webview_windows() {
        if !is_authorized_window_label(&label) {
            window.close()?;
        }
    }
    Ok(())
}

/// Cablea la ruta experimental en el ciclo de vida real de la app
/// (T0.I3.3-B: separación efectiva de compilaciones):
///
/// 0. Verifica fail-closed que no existe estado de producción en el estado
///    gestionado ([`assert_no_production_state`]): esta compilación no
///    inicializa base real, perfiles, supervisor ni manager de producción.
/// 1. Construye el runtime con la autoridad vírgen, el manager EXCLUSIVO de
///    la ruta (aislado de producción, T0.I3.3-A), la base temporal exclusiva
///    por instancia y el motor de pruebas local: la ruta es autosuficiente.
/// 2. Crea la ventana experimental programáticamente —la ÚNICA ventana
///    autorizada— con los dos canales de ciclo de vida demostrables de la
///    pila instalada: `on_navigation` (enlace del documento + veto de toda
///    navegación posterior) y `on_page_load` (señal secundaria de
///    sustitución). La ventana de producción NO se crea: `build.rs` vacía
///    `app.windows` en la configuración empotrada de esta compilación.
/// 3. Adjunta la destrucción del WebView (`WindowEvent::Destroyed`,
///    adjuntable en tiempo de ejecución a la ventana ya creada).
/// 4. Barrido final de ventanas no autorizadas existentes
///    ([`close_unauthorized_windows`]): si alguna llegara a existir, se
///    cierra (defensa en profundidad junto al guardia de ventanas de
///    `lib.rs`, que cierra cualquier ventana no autorizada creada después).
///
/// Es genérico sobre el runtime (`R: Runtime`) para que las pruebas de
/// aislamiento puedan ejercitarlo con el runtime de pruebas de Tauri
/// (`tauri::test::mock_builder`): la producción lo usa con el runtime Wry.
///
/// Un fallo de cualquier paso aborta el arranque (la ruta experimental es el
/// objeto de la compilación con la feature activada: sin recursos propios
/// aislados ni política de ventanas efectiva no hay ruta que declarar viva;
/// fail-closed).
pub fn setup_experimental<R: tauri::Runtime>(app: &mut tauri::App<R>) -> tauri::Result<()> {
    use tauri::Manager;

    // 0) Aislamiento de inicialización verificado (fail-closed): ningún
    //    recurso de producción en el estado gestionado.
    assert_no_production_state(app)?;

    // Manager de inferencias EXCLUSIVO de la ruta experimental (T0.I3.3-A):
    // la exclusión de admisión rige solo esta ruta. Ninguna operación
    // experimental puede desplazar, cancelar ni bloquear una inferencia de
    // producción (manager compartido con producción) ni viceversa.
    let manager = Arc::new(InferenceManager::new());
    let authority = Arc::new(SessionAuthority::new());

    // Modo de almacenamiento (T0.I5): selección EXPLÍCITA del entorno de
    // arranque ([`EXPERIMENTAL_PERSISTENT_ENV`]) —el frontend jamás aporta
    // rutas—. La ruta de la base la determina Rust:
    // - Temporal (defecto, T0.I3.3-A): `<temp>/lawa-experimental-ipc/
    //   run-<pid>-<nanos>/conversations.sqlite3`, creación exclusiva y CERO
    //   eliminaciones (un directorio preexistente pertenece a otra ejecución
    //   y se conserva intacto).
    // - Persistente (T0.I5): `<app-data>/experimental/conversations.sqlite3`,
    //   estable entre ejecuciones; la exclusividad entre instancias la impone
    //   el bloqueo del sistema operativo (se toma ANTES de abrir la base:
    //   dos instancias incompatibles nunca la usan a la vez —la segunda
    //   queda declarada fuera de juego con `storageOccupied`—); la base
    //   persistente NUNCA se elimina automáticamente.
    // En ambos modos NUNCA se toca la base real del usuario
    // (`<app-data>/conversations.sqlite3`).
    let storage_mode = if persistent_mode_from_env() {
        StorageMode::Persistent
    } else {
        StorageMode::Temporary
    };
    let db_path = match storage_mode {
        StorageMode::Temporary => {
            let db_dir = create_instance_db_dir(EXPERIMENTAL_TEMP_BASE)
                .map_err(|err| tauri::Error::Anyhow(err.into()))?;
            db_dir.join(DB_FILE_NAME)
        }
        StorageMode::Persistent => {
            let app_data = app
                .path()
                .app_data_dir()
                .map_err(|err| tauri::Error::Anyhow(err.into()))?;
            app_data
                .join(EXPERIMENTAL_PERSISTENT_DIR)
                .join(DB_FILE_NAME)
        }
    };

    // Motor de pruebas local (escenario por variable de entorno, declarado
    // en el estado): nunca se lanza un motor real.
    let engine = engine::ExperimentalEngine::spawn(engine::EngineScenario::from_env());

    let runtime = Arc::new(ExperimentalRuntime::new(
        authority,
        manager,
        legitimate_url(app),
        db_path,
        engine,
        storage_mode,
    ));
    app.manage(runtime.clone());

    // 2) Ventana experimental (la única autorizada) con los handlers de
    //    ciclo de vida.
    let webview_url = experimental_webview_url(app);
    let runtime_for_navigation = Arc::clone(&runtime);
    let runtime_for_page_load = Arc::clone(&runtime);
    let window = tauri::WebviewWindowBuilder::new(app, EXPERIMENTAL_WINDOW_LABEL, webview_url)
        .title("ForJalAI (experimental)")
        .inner_size(1100.0, 760.0)
        .min_inner_size(900.0, 600.0)
        .resizable(true)
        // T3 · decisión 94: sin el gestor nativo de arrastre de Tauri, el
        // WebView recibe los archivos soltados como eventos HTML (adjuntos del
        // chat). Soltar fuera del chat no navega: lo impide el guardia del
        // frontend (`installFileDropGuard`); una navegación así se vetaría e
        // invalidaría la autoridad.
        .disable_drag_drop_handler()
        // Canal `NavigationStarting`: la primera navegación al documento
        // legítimo enlaza el documento y adquiere la autoridad; cualquier
        // navegación posterior se veta e invalida.
        .on_navigation(move |url| runtime_for_navigation.on_navigation(url))
        // Canales `ContentLoading`/`NavigationCompleted`: señal secundaria de
        // sustitución del documento tras el inicio inicial.
        .on_page_load(move |_window, payload| {
            runtime_for_page_load.on_page_load(
                matches!(payload.event(), tauri::webview::PageLoadEvent::Finished),
                payload.url(),
            )
        })
        .build()?;

    // 3) Destrucción del WebView: invalidación terminal (adjuntable en tiempo
    //    de ejecución a la ventana ya creada).
    let runtime_for_destroy = Arc::clone(&runtime);
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            runtime_for_destroy.on_webview_destroyed();
        }
    });

    // 4) Barrido de ventanas no autorizadas existentes (T0.I3.3-B).
    close_unauthorized_windows(app)?;

    Ok(())
}
