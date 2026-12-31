//! Infraestructura compartida de turnos (T0.I6).
//!
//! # Objeto (ámbito declarado)
//!
//! Componentes reutilizables por las DOS rutas que operan sobre el ciclo de
//! vida de un turno de conversación:
//!
//! - la **ruta experimental** de Tauri (feature `experimental-ipc`, T0.I3.3
//!   …T0.I5): infraestructura de pruebas con motor de pruebas local y base
//!   SQLite temporal/persistente propia;
//! - la **ruta protegida oficial** (compilación normal, T0.I6): el AI
//!   Workspace real sobre el supervisor de motores, los perfiles y la base
//!   SQLite de producción, con autoridad de sesión y gateway de turnos.
//!
//! Cada ruta aporta su propio runtime (ciclo de vida del documento,
//! almacenamiento, destino de inferencia y superficie IPC), pero NO duplica
//! estos mecanismos:
//!
//! - [`progress`]: [`progress::TurnProgressPersister`] — envolvente del sink
//!   del consumidor que persiste el progreso incremental de un turno bajo la
//!   autoridad interna (T0.I3.3-D). Es el DUEÑO ÚNICO del progreso de un
//!   turno: el frontend nunca escribe progreso.
//! - [`recovery`]: [`recovery::StartupRecovery`] — recuperación de arranque
//!   de los turnos interrumpidos por ejecuciones anteriores (T0.I5): dispara
//!   una sola vez al enlazar el documento y lineariza las operaciones de la
//!   ruta con su desenlace. El desenlace declarado (código, mensaje y motivo
//!   de fin) lo aporta cada ruta: la causa REAL de la interrupción la
//!   declara la ruta, no este módulo.
//! - [`engine`]: servidor HTTP/SSE local de pruebas (doble de red del
//!   cliente de inferencia de producción): infraestructura de PRUEBAS de
//!   ambas rutas, gateada como tal (`cfg(test)` o feature
//!   `experimental-ipc`): el producto distribuido de la compilación normal
//!   no incluye ningún servidor de pruebas.
//!
//! # Lo que este módulo NO contiene
//!
//! - Las garantías de autoridad y de turnos: viven en
//!   [`crate::authority`] (SessionAuthority) y en
//!   [`crate::engines::chat_ipc::session_gateway`] (SessionMutationGateway),
//!   compartidas por las dos rutas sin copia alguna.
//! - El almacenamiento: [`crate::storage`] (SQLite + exclusividad entre
//!   procesos). El progreso y la recuperación escriben por sus mecanismos
//!   protegidos existentes (`GuardedMutations` / gateway).
//! - El ciclo de vida del documento: cada ruta lo cablea con los canales que
//!   su ventana expone (navegación/carga para la ventana experimental;
//!   arranque/destrucción de ventana para la ventana de producción —la
//!   compilación normal la crea la configuración de Tauri y sus canales de
//!   navegación no son adjuntables en tiempo de ejecución: hecho de
//!   plataforma declarado en el runbook de la ruta protegida).

/// Servidor HTTP/SSE local de pruebas (T0.I3.3; compartido en T0.I6): solo
/// existe donde hay pruebas que lo consumen o la compilación experimental
/// que lo lanza. El producto distribuido normal no lo incluye.
#[cfg(any(test, feature = "experimental-ipc"))]
pub(crate) mod engine;

/// Persistencia incremental del progreso de un turno (T0.I3.3-D; compartido
/// en T0.I6).
pub(crate) mod progress;

/// Recuperación de arranque de turnos interrumpidos (T0.I5; compartido en
/// T0.I6).
pub(crate) mod recovery;

/// Sink de eventos compartido de las rutas de turnos (T0.I6): el adaptador
/// sobre el `Channel` por petición del consumidor.
pub(crate) mod sink;
