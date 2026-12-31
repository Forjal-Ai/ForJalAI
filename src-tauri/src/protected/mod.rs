//! Ruta protegida oficial de conversaciones (T0.I6).
//!
//! # Objeto (ámbito declarado)
//!
//! Integra OFICIALMENTE en la compilación normal de la aplicación la
//! infraestructura de autoridad, almacenamiento, persistencia incremental,
//! recuperación y gestión de conversaciones validada durante T0 (ruta
//! experimental): el AI Workspace pasa a operar sobre
//!
//! `React/TypeScript → Tauri IPC → SessionMutationGateway → InferenceManager
//! → SQLite` (base de producción) con el destino resuelto DESDE EL BACKEND
//! contra el supervisor de motores y el almacén de perfiles existentes
//! (Basalt como primer motor real; el contrato de destino es el mismo que
//! usa `basalt_chat_send`: perfil pedido ↔ perfil del store ↔ vinculación
//! viva del supervisor).
//!
//! **Reutilización, no duplicación (T0.I6)**: esta ruta NO crea un segundo
//! controlador, gestor de inferencias ni mecanismo de persistencia.
//! Compone los componentes ya existentes y los comparte con la ruta
//! experimental:
//!
//! - [`crate::authority::SessionAuthority`]: autoridad de sesión única
//!   (adquisición única, validación fail-closed, mutaciones protegidas).
//! - [`crate::engines::chat_ipc::session_gateway::SessionMutationGateway`]:
//!   coordinación de turnos (admisión, escritura terminal, abandono,
//!   reconciliación) sobre el MISMO `InferenceManager` de producción y la
//!   MISMA `StorageState` de producción que se gestionan en el estado
//!   gestionado.
//! - [`crate::turns::progress::TurnProgressPersister`]: el progreso de un
//!   turno lo persiste EXCLUSIVAMENTE el persister del backend bajo la
//!   autoridad interna (el frontend no escribe progreso: ningún comando de
//!   progreso existe en esta ruta).
//! - [`crate::turns::recovery::StartupRecovery`]: recuperación automática de
//!   arranque de los turnos interrumpidos por ejecuciones anteriores,
//!   linearizando las operaciones de la ruta con su desenlace. El desenlace
//!   declarado lo aporta ESTA ruta ([`protected_recovery_outcome`]).
//! - [`crate::storage`]: SQLite de producción (esquema existente, información
//!   almacenada anteriormente respetada) con su exclusividad real entre
//!   procesos (`storage::lock`, tomada ANTES de abrir la base).
//!
//! # Activación predeterminada y reversión temporal explícita (T0.I6-C)
//!
//! La ruta protegida es el comportamiento **PREDDETERMINADO** de la
//! compilación normal: la aplicación arranca con ella SIN ninguna variable
//! de entorno (arranque normal: `npm run tauri -- dev` o el binario de
//! producción tal cual). La selección la hace el entorno de arranque
//! mediante [`PROTECTED_MODE_ENV`]:
//!
//! - Ausente → modo ACTIVO (predeterminado oficial).
//! - `1`/`true` (trim + case-insensitive) → activación explícita (continúa
//!   siendo válida).
//! - `0`/`false` (trim + case-insensitive) → REVERSIÓN TEMPORAL EXPLÍCITA
//!   al comportamiento anterior (modo INACTIVO: no se adquiere autoridad,
//!   no se dispara recuperación y los comandos protegidos se rechazan con
//!   `protectedModeInactive`). La arquitectura anterior queda relegada a
//!   un mecanismo temporal de compatibilidad y diagnóstico; NO se elimina
//!   de forma irreversible.
//! - Cualquier otro valor (incluida la cadena vacía) → configuración
//!   INVÁLIDA: la selección devuelve un error explícito
//!   (`protectedModeInvalid`) y el arranque ABORTA con él. NO hay
//!   degradación automática a la arquitectura antigua ni selección en
//!   silencio: la reversión solo existe vía `0`/`false` explícitos.
//!
//! La selección se resuelve UNA sola vez en el arranque (`run()`) y es
//! INMUTABLE durante la ejecución del proceso: no hay cambio de modo en
//! caliente («no permitir cambios de modo durante inferencias activas» se
//! cumple estructuralmente —cambiar de modo exige reiniciar la
//! aplicación—).
//!
//! Con la ruta ACTIVA, los comandos IPC antiguos que eludirían las garantías
//! (escrituras `storage_*` sin autoridad y admisión cruda `basalt_chat_send`
//! / `basalt_chat_cancel`) se BLOQUEAN con un rechazo declarado
//! (`protectedModeActive`): no existe ninguna ruta alternativa de escritura
//! o inferencia, y dos arquitecturas incompatibles nunca operan simultáneamente
//! sobre los mismos recursos (ver [`ensure_legacy_chat`] /
//! [`ensure_legacy_storage`]). Las superficies de lectura y gestión de
//! motores/perfiles/supervisor NO se tocan (el Workspace las sigue
//! consumiendo para los estados reales del motor).
//!
//! # Ciclo de vida del documento de la ventana de producción (T0.I6-A,
//! # cierre definitivo en T0.I6-B)
//!
//! ## Garantías REALES verificadas en la pila instalada
//!
//! Verificadas contra las fuentes instaladas (no contra la documentación):
//! tauri 2.12.7, tauri-runtime 2.12.4, tauri-runtime-wry 2.12.5, wry 0.57.4.
//!
//! - `tauri::Builder::on_page_load` (tauri 2.12.7 `app.rs`) SÍ existe y es
//!   de ALCANCE DE APP: se registra en construcción y se aplica a TODO
//!   webview que se cree —incluida la ventana de configuración— porque
//!   `manager/webview.rs` envuelve SIEMPRE `pending.on_page_load_handler`
//!   con una llamada al hook global (y a los hooks de plugins) en la
//!   creación de cada webview, y la ventana de producción se crea por esa
//!   vía (`app.rs`: `WebviewWindowBuilder::from_config(...).build()`).
//! - En Windows (WebView2) wry 0.57.4 (`webview2/mod.rs`) cablea ese
//!   handler a los eventos `ContentLoading` (`Started`) y
//!   `NavigationCompleted` (`Finished`), que se disparan en TODA
//!   navegación —incluida la recarga (F5/`location.reload()`)—: una
//!   recarga SÍ es observable desde Rust mediante este hook (la
//!   limitación declarada en T0.I6-A se cerró en T0.I6-B con esta API;
//!   la investigación previa solo había examinado la adjunción EN
//!   TIEMPO DE EJECUCIÓN a la ventana ya creada).
//! - `WebviewBuilder::on_navigation`/`on_page_load` por VENTANA y el
//!   evento adjunctable en tiempo de ejecución (`WebviewEvent`) siguen
//!   como se declaró: los canales por ventana son solo de construcción y
//!   `WebviewEvent` solo expone `DragDrop`. El hook GLOBAL de carga no
//!   ofrece veto: no existe `on_navigation` de alcance de app, así que
//!   una recarga NO puede impedirse antes de comprometerse —solo
//!   observarse en `ContentLoading` e invalidar la autoridad.
//! - `WindowEvent::Destroyed` (tao) SÍ es adjunctable en tiempo de ejecución
//!   a la ventana ya creada: es la otra transición de ciclo de vida
//!   observable que esta ruta invalida terminalmente.
//! - Orden efectivo (verificado en el código de tauri 2.12.7
//!   `app.rs::setup`): la ventana de configuración Y el hook `setup` de la
//!   app corren de forma síncrona en el hilo del event loop ANTES de que
//!   se despache ningún evento de WebView2 (los eventos se entregan por
//!   bombeo de mensajes en ese mismo hilo y no pueden interrumpir código
//!   síncrono). Por tanto el cableado del vigilante (URL legítima +
//!   enlace del runtime) precede SIEMPRE al primer evento de carga.
//! - La procedencia de los comandos IPC se resuelve desde el webview EMISOR
//!   del mensaje (la etiqueta no es falseable desde JS), pero la etiqueta
//!   identifica la INSTANCIA de ventana, NO una generación JavaScript: una
//!   recarga (F5) conserva la etiqueta `main` con un documento nuevo.
//! - `tauri::App::restart`/`request_restart` existen en la pila instalada
//!   (reinicio real del proceso): la ruta puede solicitar un reinicio
//!   explícito cuando la operación segura no puede garantizarse.
//!
//! ## Política de la ruta (conservadora y honesta)
//!
//! - La autoridad se adquiere UNA sola vez al construir el runtime (la
//!   ventana legítima acaba de ser creada por la configuración; su documento
//!   es el único que existirá). Fallar la adquisición es terminal
//!   (fail-closed: la ruta queda invalidada y todo comando se rechaza).
//!   NO existe ninguna adquisición posterior: una nueva generación del
//!   documento no puede adquirirla (la autoridad es un estado único del
//!   proceso y `SessionAuthority::invalidate` es terminal).
//! - El documento inicial legítimo se autoriza por SECUENCIA de eventos de
//!   carga del hook global (el primer evento con la URL legítima registra la
//!   generación inicial; la autoridad ya fue adquirida en el arranque).
//! - Cualquier carga de página POSTERIOR (recarga F5/`location.reload()`,
//!   navegación que sustituye el documento) invalida la autoridad
//!   TERMINALMENTE ([`ProtectedDocumentWatcher`], cableado por el hook
//!   `tauri::Builder::on_page_load` de `run()` solo con el modo activo).
//! - La destrucción de la ventana invalida la autoridad terminalmente
//!   (`on_window_destroyed`, cableado por [`wire_production_window`]).
//! - Las transiciones incompatibles detectables (recarga, sustitución,
//!   destrucción) invalidan; lo NO observable desde la app se DECLARA en
//!   los límites (veto previo imposible; hueco FIFO con el despacho IPC).
//!
//! ## Protección frente a recargas, sustituciones del documento y
//! ## operaciones tardías (T0.I6-B)
//!
//! - **Recargas/sustituciones**: el hook global de carga de página observa
//!   `ContentLoading` (inicio de carga de cada documento) y
//!   `NavigationCompleted` (fin de carga). El primer par de eventos con la
//!   URL legítima autoriza la generación inicial; cualquier evento
//!   posterior es una sustitución del documento y la autoridad se invalida
//!   terminalmente (la nueva generación re-lee la verdad de la base —
//!   hidratación + recuperación + admisión única— pero NO opera: su IPC se
//!   rechaza hasta reiniciar completamente la aplicación).
//! - **Orden respecto al IPC (analizado, no supuesto)**: por navegación,
//!   `ContentLoading` precede a la ejecución de los scripts del nuevo
//!   documento y a su `NavigationCompleted`; la invalidación (terminal) se
//!   aplica en el primer evento de sustitución, ANTES de que la nueva
//!   generación pueda completar ninguna operación. LÍMITE DECLARADO (mismo
//!   que la ruta experimental): no hay FIFO cruzado demostrado entre los
//!   eventos de WebView2 y el despacho de comandos IPC (canales distintos);
//!   una operación de una generación anterior puede llegar antes que el
//!   evento de invalidación. La contención la aporta el mutex del ciclo de
//!   vida del documento: las operaciones en vuelo terminan, las posteriores
//!   a la invalidación se rechazan con código estable y la invalidación es
//!   terminal (no hay re-adquisición que explote).
//! - **Operaciones tardías**: toda operación verifica la autoridad bajo la
//!   MISMA toma de bloqueo del ciclo de vida del documento (`document` →
//!   autoridad): una operación en vuelo termina y las posteriores a una
//!   invalidación se rechazan con código estable. Las escrituras SQLite son
//!   atómicas por operación y el gateway serializa la admisión (exclusión
//!   de una sola inferencia activa): una operación tardía no puede pisar
//!   un mensaje terminal ni admitir una segunda inferencia concurrente.
//! - **Navegación interna SPA y StrictMode**: el enrutado cliente (páginas
//!   de la app), el doble montaje de React y el HMR de Vite DENTRO del
//!   documento no generan eventos de carga de página: la política permanece
//!   inerte y la autoridad no se pierde. (Un HMR de Vite que fuerce una
//!   recarga COMPLETA sí sustituye el documento: invalida, como
//!   cualquier recarga.)
//! - **Etiqueta vs generación**: la etiqueta `main` identifica la
//!   INSTANCIA de ventana; la identidad de generación la aporta la
//!   SECUENCIA de eventos de carga sobre ese webview (el canal IPC no
//!   transporta identidad de documento: no se confunde una con otra).
//! - **Si la operación segura no puede garantizarse** (autoridad
//!   invalidada, detección de modo fallida, almacenamiento no disponible),
//!   la ruta BLOQUEA las operaciones incompatibles con su código estable y
//!   exige un reinicio EXPLÍCITO de la aplicación (la UI lo declara; la
//!   pila instalada ofrece `App::restart` para un reinicio asistido).
//!
//! # Límites declarados (no tapados, T0.I6-B)
//!
//! - **No hay veto previo de la recarga**: no existe un `on_navigation` de
//!   alcance de app en la pila instalada; el hook global de carga solo
//!   OBSERVA (no puede cancelar la navegación antes de que se comprometa).
//!   La recarga se ejecuta; lo que la ruta garantiza es la invalidación
//!   terminal en el primer evento de sustitución y el rechazo de todo el
//!   IPC posterior.
//! - **Hueco FIFO con el despacho IPC** (declarado arriba): el orden
//!   efectivo entre eventos de WebView2 y comandos IPC no es demostrable
//!   desde el espacio de usuario; la contención la aporta el mutex del
//!   ciclo de vida (operaciones en vuelo terminan; posteriores se rechazan).
//! - **URL legítima como hecho de plataforma**: qué URL reporta el WebView
//!   real en la carga inicial sigue siendo un hecho de plataforma que exige
//!   la validación manual del runbook (`docs/protected-workspace.md`). Si
//!   no coincidiera con [`legitimate_document_url`], la política falla en
//!   CERRADO: la primera carga no autoriza y la autoridad se invalida (nunca
//!   se abre de más).
//! - **La identidad de una generación JS no es observable por IPC**: el
//!   canal IPC de Tauri no transporta identidad de documento (mismas
//!   declaraciones que la ruta experimental); la protección es temporal
//!   (secuencia de eventos + adquisición única + invalidación terminal +
//!   reinicio obligatorio).
//!
//! # Almacenamiento
//!
//! La base es la de PRODUCCIÓN (`<app-data>/conversations.sqlite3`, la fija
//! el backend): su exclusividad entre procesos la impone el bloqueo del
//! sistema operativo tomado al abrirla ([`crate::storage::lock`]). Un fallo
//! de apertura (otra instancia viva, base ilegible) se DECLARA en el estado
//! (`storageAvailable: false` + código estable) y las operaciones de la ruta
//! lo rechazan: NO hay degradación silenciosa a un modo sin persistencia.
//!
//! # Cancelación: límite del contrato heredado (declarado)
//!
//! La cancelación es la del contrato existente ([`InferenceManager::cancel`]):
//! local (flag entre lecturas + abort de la tarea, que cierra el futuro HTTP)
//! y clasificada SIN confirmación del motor —Basalt no expone un endpoint de
//! cancelación ni confirma las que acepta—. Cancelar localmente NO demuestra
//! que el motor remoto haya terminado efectivamente su generación: el
//! resultado (`cancelled`/`alreadyCompleted`) lo fija el backend en el
//! momento de la cancelación y la terminal se emite al desmontar el worker
//! local. La reconciliación de un turno interrumpido cierra el registro con
//! el desenlace honesto de la ruta; nada se reenvía al motor.
//!
//! # Superficie IPC (solo compilación normal)
//!
//! Ver [`ipc`]: comandos `protected_*` con procedencia de ventana verificada
//! (la ventana de producción, etiqueta [`PRODUCTION_WINDOW_LABEL`]), eventos
//! por `tauri::ipc::Channel` por petición (sin canal global ni ACL nueva) y
//! credencial de sesión que nunca viaja por IPC.

pub(crate) mod apps;
pub(crate) mod changes;
pub(crate) mod compaction;
pub(crate) mod disk_memory;
pub(crate) mod documents;
pub(crate) mod ipc;
pub(crate) mod packages;
pub(crate) mod projects;
pub(crate) mod runs;
pub(crate) mod skills;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::authority::SessionAuthority;
use crate::engines::chat_ipc::session_gateway::SessionMutationGateway;
use crate::engines::chat_ipc::{ChatCancelResult, ChatIpcError, InferenceManager};
use crate::engines::store::ProfileStore;
use crate::processes::Supervisor;
use crate::storage::StorageState;
use crate::storage::guarded::GuardedMutations;
use crate::storage::ipc::StorageCommandError;
use crate::turns::recovery::{RecoveryOutcome, StartupRecovery};

/// Variable de entorno de arranque que selecciona el modo protegido
/// (T0.I6-C). La ruta protegida es el comportamiento PREDDETERMINADO:
/// ausente → modo ACTIVO. `1`/`true` (trim + case-insensitive) →
/// activación explícita (válida). `0`/`false` (trim + case-insensitive) →
/// reversión temporal explícita al comportamiento anterior de
/// compatibilidad. Cualquier otro valor (incluida la cadena vacía) →
/// error explícito `protectedModeInvalid`: el arranque aborta SIN
/// degradación automática a la arquitectura antigua. La selección la hace
/// el entorno de arranque —no el frontend—: la autoridad se adquiere y la
/// recuperación se dispara antes de que exista documento alguno.
pub const PROTECTED_MODE_ENV: &str = "LAWA_PROTECTED_WORKSPACE";

/// Etiqueta de la ventana de producción: la crea la configuración de Tauri
/// sin etiqueta explícita y tauri 2 le asigna el defecto `"main"`
/// (verificado en tauri-utils 2.10.4 `config.rs::default_window_label`). Es
/// la única procedencia admitida por los comandos de esta ruta.
pub const PRODUCTION_WINDOW_LABEL: &str = "main";

/// Identificador de la ruta (estado declarado).
pub const PROTECTED_ROUTE_ID: &str = "protected-workspace";

/// Modo de almacenamiento declarado por la ruta: la base de PRODUCCIÓN (la
/// fija el backend; el frontend jamás aporta rutas).
pub const PROTECTED_STORAGE_MODE: &str = "production";

/// Código del error declarado por la reconciliación automática de arranque
/// de ESTA ruta (T0.I6): declara la causa REAL (la ejecución anterior
/// terminó sin cerrar el turno), no un cierre de aplicación ni un fallo del
/// motor.
const RECOVERY_ERROR_CODE: &str = "protectedTurnRecoveredRestart";

/// Mensaje del error declarado: explica la prueba de interrupción y lo que se
/// preservó (el turno NO se reenvió ni se reanudó).
const RECOVERY_ERROR_MESSAGE: &str = "La ejecución anterior de la aplicación terminó sin cerrar este turno: \
     la exclusividad del almacenamiento de producción y el ciclo de vida del \
     backend demuestran que la inferencia quedó interrumpida. El turno no se \
     reenvió ni se reanudó; los datos almacenados (contenido, razonamiento, \
     requestId, modelo, perfil, métricas y fechas) se preservan.";

/// Motivo de fin declarado por la reconciliación automática (mismo patrón que
/// la reconciliación de la ruta experimental: `interrupted`; el motor nunca
/// emitió ese valor, el cierre es local).
const RECOVERY_FINISH_REASON: &str = "interrupted";

/// Desenlace declarado de la recuperación de arranque de ESTA ruta (lo
/// consume [`StartupRecovery::spawn_once`] al adquirir la autoridad).
pub fn protected_recovery_outcome() -> RecoveryOutcome {
    RecoveryOutcome {
        error_code: RECOVERY_ERROR_CODE,
        error_message: RECOVERY_ERROR_MESSAGE,
        finish_reason: RECOVERY_FINISH_REASON,
    }
}

/// Selecciona el modo protegido desde el entorno de arranque (T0.I6-C).
///
/// Contrato (la ruta protegida es el comportamiento PREDDETERMINADO):
/// - Ausente → `Ok(true)`: modo ACTIVO (arranque normal sin variables de
///   entorno; es el comportamiento predeterminado de la compilación normal).
/// - `1`/`true` (trim + case-insensitive) → `Ok(true)`: activación
///   explícita (continúa siendo válida).
/// - `0`/`false` (trim + case-insensitive) → `Ok(false)`: reversión
///   temporal explícita al comportamiento anterior de compatibilidad y
///   diagnóstico.
/// - Cualquier otro valor (incluida la cadena vacía) → `Err` con código
///   estable `protectedModeInvalid`: error EXPLÍCITO y seguro. Un valor
///   inválido NO se interpreta a medias ni se ignora: no hay degradación
///   automática a la arquitectura antigua (la reversión solo existe vía
///   `0`/`false` explícitos) y el arranque aborta con el error declarado.
/// - Una variable con texto NO Unicode (`VarError::NotUnicode`) → el mismo
///   error explícito `protectedModeInvalid`: SOLO la variable AUSENTE
///   (`VarError::NotPresent`) activa el comportamiento predeterminado; un
///   valor ilegible no se confunde con ausencia.
///
/// La selección la hace el entorno de arranque (no el frontend): la
/// autoridad se adquiere y la recuperación se dispara antes de que exista
/// documento alguno. [`run`] la resuelve UNA sola vez al inicio (es
/// inmutable durante la ejecución del proceso).
pub fn protected_mode_from_env() -> Result<bool, ProtectedSetupError> {
    match std::env::var(PROTECTED_MODE_ENV) {
        Ok(value) => {
            let normalized = value.trim().to_ascii_lowercase();
            match normalized.as_str() {
                "1" | "true" => Ok(true),
                "0" | "false" => Ok(false),
                _ => Err(ProtectedSetupError::new(
                    "protectedModeInvalid",
                    format!(
                        "Valor inválido «{value}» en {PROTECTED_MODE_ENV}: los valores aceptados \
                         son «1»/«true» (ruta protegida —que además es el comportamiento \
                         predeterminado cuando la variable está ausente—) y «0»/«false» \
                         (reversión temporal al comportamiento anterior). El arranque aborta \
                         con este error explícito: no hay degradación automática a la \
                         arquitectura antigua."
                    ),
                )),
            }
        }
        // Ausente (ÚNICO caso que activa el defecto): la ruta protegida es
        // el comportamiento PREDDETERMINADO (T0.I6-C: el arranque normal no
        // fija ninguna variable).
        Err(std::env::VarError::NotPresent) => Ok(true),
        // Texto no Unicode: configuración INVÁLIDA explícita (no se
        // confunde con ausencia ni se interpreta a medias): el arranque
        // aborta sin degradación automática a la arquitectura antigua.
        Err(std::env::VarError::NotUnicode(_)) => Err(ProtectedSetupError::new(
            "protectedModeInvalid",
            format!(
                "El valor de {PROTECTED_MODE_ENV} no es texto Unicode válido: los valores \
                 aceptados son «1»/«true» (ruta protegida —que además es el comportamiento \
                 predeterminado cuando la variable está ausente—) y «0»/«false» (reversión \
                 temporal al comportamiento anterior). El arranque aborta con este error \
                 explícito: no hay degradación automática a la arquitectura antigua."
            ),
        )),
    }
}

// ---------------------------------------------------------------------------
// Guardia del modo (fuente única de verdad del modo activo)
// ---------------------------------------------------------------------------

/// Modo protegido activo en esta ejecución: lo fija el arranque de la
/// compilación normal ([`set_protected_mode`], una sola vez, antes de que
/// exista comando alguno) y lo consultan los comandos protegidos (rechazo
/// `protectedModeInactive` si está inactivo) y los comandos heredados
/// (rechazo `protectedModeActive` si está activo). Un único `AtomicBool` por
/// proceso: el modo no cambia en caliente (cambiarlo exige reiniciar la
/// aplicación), de modo que dos arquitecturas incompatibles nunca operan a
/// la vez sobre los mismos recursos.
static PROTECTED_MODE_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Fija el modo protegido de la ejecución (una sola vez, en el arranque).
///
/// Inmutabilidad (T0.I6-C): `run()` llama a esta función UNA sola vez, con
/// la selección resuelta del entorno de arranque antes de que exista
/// comando alguno; durante la ejecución del proceso el modo NO cambia
/// (cambiarlo exige reiniciar la aplicación). Las pruebas pueden alternarlo
/// para ejercitar ambos modos (convención declarada en la suite, que se
/// ejecuta con `--test-threads=1`).
pub fn set_protected_mode(active: bool) {
    PROTECTED_MODE_ACTIVE.store(active, Ordering::SeqCst);
}

/// ¿El modo protegido está activo en esta ejecución?
pub fn protected_mode_active() -> bool {
    PROTECTED_MODE_ACTIVE.load(Ordering::SeqCst)
}

/// Rechazo de un comando heredado de chat cuando el modo protegido está
/// activo: la admisión cruda (sin turno persistido ni autoridad) eludiría
/// las garantías de la ruta protegida. Cero efectos.
pub fn legacy_chat_rejection(command: &str) -> ChatIpcError {
    ChatIpcError::new(
        "protectedModeActive",
        format!(
            "El comando «{command}» está retirado en el modo protegido: \
             la inferencia y su persistencia pasan exclusivamente por la ruta \
             protegida (admisión por el gateway de turnos bajo autoridad de \
             sesión). No existe una ruta alternativa de admisión en esta \
             ejecución."
        ),
    )
}

/// Rechazo de un comando heredado de almacenamiento cuando el modo protegido
/// está activo: las escrituras sin autoridad (y el listado/lectura sin
/// linearización con la recuperación) eludirían las garantías de la ruta
/// protegida. Cero efectos.
pub fn legacy_storage_rejection(command: &str) -> StorageCommandError {
    StorageCommandError {
        code: "protectedModeActive".to_string(),
        message: format!(
            "El comando «{command}» está retirado en el modo protegido: \
             la persistencia de conversaciones pasa exclusivamente por la ruta \
             protegida (mutaciones bajo autoridad de sesión, progreso dueño \
             único del backend y lecturas linearizadas con la recuperación de \
             arranque). No existe una ruta alternativa de escritura en esta \
             ejecución."
        ),
    }
}

/// Guardia de los comandos heredados de CHAT (`basalt_chat_send` /
/// `basalt_chat_cancel`): rechazo declarado si el modo protegido está
/// activo (el comportamiento predeterminado de T0.I6-C); con la reversión
/// explícita (`LAWA_PROTECTED_WORKSPACE=0`) el comando conserva su
/// comportamiento íntegro —el modo de compatibilidad y diagnóstico queda
/// INTACTO—.
#[cfg(not(feature = "experimental-ipc"))]
pub fn ensure_legacy_chat(command: &str) -> Result<(), ChatIpcError> {
    if protected_mode_active() {
        Err(legacy_chat_rejection(command))
    } else {
        Ok(())
    }
}

/// Guardia de los comandos heredados de ALMACENAMIENTO (`storage_*`):
/// rechazo declarado si el modo protegido está activo (el comportamiento
/// predeterminado de T0.I6-C); con la reversión explícita el comando
/// conserva su comportamiento íntegro (modo de compatibilidad y
/// diagnóstico).
#[cfg(not(feature = "experimental-ipc"))]
pub fn ensure_legacy_storage(command: &str) -> Result<(), StorageCommandError> {
    if protected_mode_active() {
        Err(legacy_storage_rejection(command))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Estado del documento de la ventana de producción
// ---------------------------------------------------------------------------

/// Estado del documento de la ruta protegida (máquina de estados del ciclo
/// de vida de la ventana de producción).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProtectedDocumentState {
    /// Reversión temporal explícita (`LAWA_PROTECTED_WORKSPACE=0`,
    /// T0.I6-C): la ruta no opera; los comandos protegidos se rechazan con
    /// `protectedModeInactive` y la aplicación conserva el comportamiento
    /// anterior de compatibilidad y diagnóstico.
    Inactive,
    /// Autoridad adquirida (la ventana legítima de la configuración existe):
    /// las operaciones de la ruta están habilitadas.
    Active,
    /// Estado terminal: la autoridad fue invalidada (destrucción de la
    /// ventana o fallo de adquisición). La recuperación exige reiniciar
    /// completamente la aplicación.
    Invalidated,
}

impl ProtectedDocumentState {
    /// Nombre estable para el estado declarado.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::Invalidated => "invalidated",
        }
    }
}

/// Rechazo tipado del arranque de la ruta protegida (fail-closed del
/// cableado de ciclo de vida): código + mensaje declarados, convertible en
/// el error de anyhow de Tauri (implementa `Error` + `Display`, requisito
/// de la conversión).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedSetupError {
    /// Código estable en camelCase.
    pub code: String,
    /// Mensaje legible en español.
    pub message: String,
}

impl ProtectedSetupError {
    fn new(code: &str, message: String) -> Self {
        Self {
            code: code.to_string(),
            message,
        }
    }
}

impl std::fmt::Display for ProtectedSetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ProtectedSetupError {}

/// Estado interno del ciclo de vida del documento, protegido por mutex.
struct ProtectedDocument {
    state: ProtectedDocumentState,
    /// Credencial interna: la posee SOLO Rust; ningún comando IPC la recibe
    /// ni la devuelve. `Some` solo en [`ProtectedDocumentState::Active`].
    session: Option<crate::authority::SessionId>,
}

// ---------------------------------------------------------------------------
// Runtime protegido
// ---------------------------------------------------------------------------

/// Runtime de la ruta protegida oficial: una única autoridad compartida +
/// el ciclo de vida de la ventana de producción + los componentes
/// COMPARTIDOS de producción (el mismo `InferenceManager`, la misma
/// `StorageState` y el mismo `Supervisor`/`ProfileStore` que usa la
/// compilación normal) + el gateway de turnos + la recuperación de arranque.
///
/// No crea recursos paralelos: el manager, el almacenamiento y el supervisor
/// son los del estado gestionado de la aplicación (los recibe por
/// referencia); la autoridad, el gateway, el guard y la recuperación son
/// instancias propias de ESTA ruta (no hay dos autoridades ni dos gateways
/// operando sobre los mismos recursos: el modo se fija en el arranque).
pub struct ProtectedWorkspace {
    /// Modo protegido activo en esta ejecución (espejo del guardia global).
    enabled: bool,
    /// Única autoridad de sesión de la ruta (compartida por todas las
    /// operaciones; no hay una autoridad por operación).
    authority: Arc<SessionAuthority>,
    /// Ciclo de vida del documento de la ventana de producción.
    document: Mutex<ProtectedDocument>,
    /// El MISMO manager de inferencias de producción (admisión,
    /// cancelación y reserva). Compartido por referencia con el estado
    /// gestionado: en el modo protegido es el ÚNICO consumidor de admisión
    /// (los comandos crudos están bloqueados).
    manager: Arc<InferenceManager>,
    /// La MISMA base de producción (esquema existente, datos anteriores
    /// respetados, exclusividad real entre procesos).
    storage: Arc<StorageState>,
    /// Mutaciones de conversación protegidas por la autoridad compartida.
    guarded: Arc<GuardedMutations>,
    /// Gateway de turnos sobre los componentes anteriores.
    gateway: Arc<SessionMutationGateway>,
    /// Recuperación de arranque de turnos interrumpidos: se dispara al
    /// adquirir la autoridad y lineariza las operaciones que tocan la base.
    recovery: Arc<StartupRecovery>,
    /// Ruta de la base de producción (se declara en el estado; la fija el
    /// backend, el frontend jamás aporta rutas).
    db_path: PathBuf,
}

impl ProtectedWorkspace {
    /// Construye el runtime protegido. `manager` y `storage` son los
    /// componentes COMPARTIDOS de producción (referencias del estado
    /// gestionado); `db_path` es la ruta de la base de producción (la fija
    /// el cableado de la app desde el app-data de Tauri).
    ///
    /// Con `enabled` (modo protegido activo —el comportamiento predeterminado
    /// de T0.I6-C—): adquiere la autoridad UNA sola vez (fail-closed: un fallo
    /// de adquisición es terminal —la ruta queda invalidada y todo comando se
    /// rechaza—) y dispara la recuperación de arranque (el manager está VIRGEN
    /// en este instante: cero admisiones, cero workers, cero pares rastreados;
    /// la prueba de interrupción es la misma de la ruta experimental:
    /// exclusividad del almacenamiento + ciclo de vida del backend). Sin
    /// `enabled` (reversión temporal explícita, T0.I6-C): la ruta queda
    /// INACTIVA (no se adquiere autoridad ni se dispara recuperación; la
    /// aplicación conserva el comportamiento anterior de compatibilidad y
    /// diagnóstico).
    pub fn new(
        enabled: bool,
        manager: Arc<InferenceManager>,
        storage: Arc<StorageState>,
        db_path: PathBuf,
    ) -> Self {
        let authority = Arc::new(SessionAuthority::new());
        let guarded = Arc::new(GuardedMutations::new(
            Arc::clone(&authority),
            Arc::clone(&storage),
        ));
        let gateway = Arc::new(SessionMutationGateway::new(
            Arc::clone(&authority),
            Arc::clone(&manager),
            Arc::clone(&storage),
        ));
        let mut state = ProtectedDocumentState::Inactive;
        let mut session = None;
        if enabled {
            match authority.acquire() {
                Ok(acquired) => {
                    session = Some(acquired);
                    state = ProtectedDocumentState::Active;
                }
                Err(_) => {
                    // Fail-closed: sin autoridad no hay ruta (el fallo solo
                    // puede ser `Internal`: RNG del sistema). La ruta queda
                    // invalidada y lo DECLARA en su estado.
                    let _ = authority.invalidate();
                    state = ProtectedDocumentState::Invalidated;
                }
            }
        }
        let runtime = Self {
            enabled,
            authority,
            document: Mutex::new(ProtectedDocument { state, session }),
            manager,
            storage,
            guarded,
            gateway,
            recovery: Arc::new(StartupRecovery::new()),
            db_path,
        };
        if enabled {
            runtime.trigger_startup_recovery();
        }
        runtime
    }

    /// Bloquea el ciclo de vida del documento. Un mutex envenenado es un
    /// estado ambiguo: la política pasa a invalidada (fail-closed) y se
    /// intenta invalidar la autoridad (mismo patrón que la ruta
    /// experimental).
    fn lock_document(&self) -> MutexGuard<'_, ProtectedDocument> {
        match self.document.lock() {
            Ok(guard) => guard,
            Err(_) => {
                let mut guard = self
                    .document
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let _ = self.authority.invalidate();
                guard.state = ProtectedDocumentState::Invalidated;
                guard
            }
        }
    }

    /// Rechazo tipado si el modo protegido está inactivo (los comandos de
    /// lectura también lo exigen: sin modo activo no hay ruta que consulte).
    /// En T0.I6-C la inactividad solo existe por reversión temporal
    /// explícita (`LAWA_PROTECTED_WORKSPACE=0`): el mensaje lo declara.
    pub fn require_enabled(&self) -> Result<(), ChatIpcError> {
        if self.enabled {
            Ok(())
        } else {
            Err(ChatIpcError::new(
                "protectedModeInactive",
                "El modo protegido no está activo en esta ejecución: la ruta protegida \
                 quedó desactivada por reversión temporal explícita \
                 (LAWA_PROTECTED_WORKSPACE=0 en el arranque) y la aplicación conserva su \
                 comportamiento anterior de compatibilidad. Quite la variable de reversión \
                 y reinicie para volver a la ruta protegida (el comportamiento \
                 predeterminado).",
            ))
        }
    }

    /// Dispara la recuperación de arranque tras una adquisición exitosa:
    /// sólo con autoridad activa y credencial vigente. El disparo es único
    /// por ejecución ([`StartupRecovery::spawn_once`]) y el trabajo corre en
    /// el pool de bloqueo (la construcción del runtime permanece corta).
    fn trigger_startup_recovery(&self) {
        let doc = self.lock_document();
        if doc.state != ProtectedDocumentState::Active {
            return;
        }
        let Some(session) = doc.session.clone() else {
            return;
        };
        drop(doc);
        self.recovery.spawn_once(
            Arc::clone(&self.gateway),
            Arc::clone(&self.storage),
            session,
            protected_recovery_outcome(),
        );
    }

    /// Credencial interna vigente, o el rechazo tipado correspondiente.
    /// Fuente única de identidad para todos los comandos de mutación: la
    /// autoridad la conserva Rust; el frontend nunca la aporta.
    pub fn session(&self) -> Result<crate::authority::SessionId, ChatIpcError> {
        let doc = self.lock_document();
        match doc.state {
            ProtectedDocumentState::Active => match &doc.session {
                Some(session) => Ok(session.clone()),
                None => Err(ChatIpcError::new(
                    "authorityInvalidated",
                    "La autoridad de sesión está activa pero sin credencial: estado \
                     ambiguo; la operación se rechaza.",
                )),
            },
            ProtectedDocumentState::Inactive => Err(ChatIpcError::new(
                "protectedModeInactive",
                "El modo protegido no está activo en esta ejecución: la autoridad no se \
                 ha adquirido (la aplicación conserva su comportamiento anterior).",
            )),
            ProtectedDocumentState::Invalidated => Err(ChatIpcError::new(
                "authorityInvalidated",
                "La autoridad de sesión fue invalidada (la ventana de producción dejó \
                 de ser vigente o la adquisición falló): todas las operaciones se \
                 rechazan hasta reiniciar completamente la aplicación.",
            )),
        }
    }

    /// Destrucción de la ventana de producción: invalidación terminal (sólo
    /// con el modo activo: la ruta inactiva no tiene autoridad que morir).
    pub fn on_window_destroyed(&self) {
        if !self.enabled {
            return;
        }
        self.invalidate_document();
    }

    /// Sustitución del documento de la ventana de producción (T0.I6-B): una
    /// recarga (F5/`location.reload()`) o una navegación que reemplaza el
    /// documento inicial invalida la autoridad TERMINALMENTE (la nueva
    /// generación no adquiere autoridad: la adquisición es única y la
    /// invalidación es terminal; la recuperación exige reiniciar
    /// completamente la aplicación). Lo dispara el cableado del vigilante
    /// ([`ProtectedDocumentWatcher`]) desde el hook global de carga de
    /// página; en modo inactivo no hay autoridad que morir (inerte).
    pub fn on_document_replaced(&self) {
        if !self.enabled {
            return;
        }
        self.invalidate_document();
    }

    /// Invalidación terminal compartida: la credencial muere con la
    /// autoridad y el estado no se reabre (política conservadora: reinicio
    /// completo de la aplicación).
    fn invalidate_document(&self) {
        let mut doc = self.lock_document();
        let _ = self.authority.invalidate();
        doc.session = None;
        doc.state = ProtectedDocumentState::Invalidated;
    }

    /// Cancelación de admisión PROTEGIDA por la autoridad interna y ATÓMICA
    /// frente a invalidaciones concurrentes (mismo patrón que la ruta
    /// experimental): la validación de la autoridad y la cancelación se
    /// ejecutan bajo la MISMA toma de bloqueo del ciclo de vida del
    /// documento (orden de bloqueos: `document` → estado del manager).
    ///
    /// LÍMITE DEL CONTRATO HEREDADO (declarado): la cancelación es LOCAL.
    /// Basalt no expone un endpoint de cancelación ni confirma las que
    /// acepta, así que cancelar aquí NO demuestra que el motor remoto haya
    /// terminado efectivamente su generación: el resultado
    /// (`cancelled`/`alreadyCompleted`) lo clasifica el backend en el momento
    /// y el terminal `cancelled` lo emite el worker local al desmontarse.
    pub fn cancel(&self, request_id: &str) -> Result<ChatCancelResult, ChatIpcError> {
        let doc = self.lock_document();
        // Validación de autoridad bajo la misma toma (fail-closed): sin
        // autoridad vigente no se admite cancelar.
        match doc.state {
            ProtectedDocumentState::Active if doc.session.is_some() => {}
            ProtectedDocumentState::Active => {
                return Err(ChatIpcError::new(
                    "authorityInvalidated",
                    "La autoridad de sesión está activa pero sin credencial: estado \
                     ambiguo; la cancelación se rechaza.",
                ));
            }
            ProtectedDocumentState::Inactive => {
                return Err(ChatIpcError::new(
                    "protectedModeInactive",
                    "El modo protegido no está activo en esta ejecución: la cancelación \
                     de la ruta protegida no opera.",
                ));
            }
            ProtectedDocumentState::Invalidated => {
                return Err(ChatIpcError::new(
                    "authorityInvalidated",
                    "La autoridad de sesión fue invalidada: los workers en vuelo \
                     terminan por sí mismos; cancelar ya no se admite hasta reiniciar \
                     completamente la aplicación.",
                ));
            }
        }
        self.manager.cancel(request_id)
    }

    /// Estado declarado de la ruta (para `protected_status`; nunca falla por
    /// el estado de la ruta).
    pub fn status(&self) -> ipc::ProtectedStatusDto {
        let doc = self.lock_document();
        let storage = self.storage.status();
        ipc::ProtectedStatusDto {
            route: PROTECTED_ROUTE_ID.to_string(),
            active: self.enabled,
            window_label: PRODUCTION_WINDOW_LABEL.to_string(),
            event_delivery: "ipc-channel".to_string(),
            document: doc.state.as_str().to_string(),
            webview_destroyed_invalidates: true,
            // DECLARADO (T0.I6-B): una recarga del documento SÍ invalida la
            // autoridad: el hook global `tauri::Builder::on_page_load`
            // observa las cargas de página de la ventana de producción
            // (canales `ContentLoading`/`NavigationCompleted` de WebView2,
            // verificado en la pila instalada: tauri 2.12.7 + wry 0.57.4) y
            // [`ProtectedDocumentWatcher`] invalida terminalmente ante toda
            // carga posterior a la generación inicial legítima.
            reload_invalidates_authority: true,
            storage_available: storage.available,
            storage_schema_version: storage.schema_version,
            storage_error: storage.error,
            db_path: self.db_path.display().to_string(),
            storage_mode: PROTECTED_STORAGE_MODE.to_string(),
            startup_recovery: ipc::StartupRecoveryDto::from_snapshot(&self.recovery.snapshot()),
        }
    }

    /// El almacenamiento COMPARTIDO de producción.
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

    /// Recuperación de arranque (estado declarado y punto de linearización).
    pub fn startup_recovery(&self) -> &Arc<StartupRecovery> {
        &self.recovery
    }

    /// Resuelve el destino de un turno DESDE EL BACKEND contra el
    /// supervisor de motores y los almacenes de perfiles COMPARTIDOS (el
    /// mismo contrato que usa `basalt_chat_send`: perfil pedido ↔ perfil del
    /// store ↔ vinculación viva del supervisor; el frontend jamás aporta
    /// puerto, PID ni URL). Compatibilidad con motores gestionados: el
    /// destino es SIEMPRE el servicio gestionado verificado (un motor
    /// externo no puede servir el chat: el contrato existente no lo permite
    /// —declarado—). Desde T1.7B-2 el servicio gestionado puede ser de
    /// Basalt O de Strata (decisión 73): la costura de resolución
    /// ([`crate::engines::chat_ipc::resolve_managed_engines`]) consulta el
    /// almacén de Basalt primero (camino byte a byte intacto) y, si el
    /// perfil no está allí pero sí en el de Strata, resuelve el servicio
    /// gestionado de Strata. La autoridad, la ventana y la persistencia NO
    /// cambian (cambio mínimo y declarado en T0).
    pub fn resolve_destination(
        &self,
        supervisor: &Supervisor,
        profiles: &ProfileStore,
        strata_profiles: &crate::engines::strata_service::StrataProfileStore,
        llama_profiles: &crate::engines::llama::LlamaProfileStore,
        profile_id: &str,
    ) -> Result<crate::engines::chat_ipc::ResolvedTarget, ChatIpcError> {
        crate::engines::chat_ipc::resolve_managed_engines(
            supervisor,
            profiles,
            strata_profiles,
            llama_profiles,
            profile_id,
        )
    }
}

// ---------------------------------------------------------------------------
// Vigilante de cargas de página del documento de producción (T0.I6-B)
// ---------------------------------------------------------------------------

/// URL del documento legítimo de la ventana de producción (T0.I6-B): la
/// construye Rust desde la configuración de la app (nunca el frontend),
/// replicando la resolución de `get_app_url` de Tauri (mismo criterio que la
/// ruta experimental, verificado en tauri 2.12.7 `manager/webview.rs` +
/// `protocol::origin`):
///
/// - Desarrollo (`cfg(dev)`): el `devUrl` de Vite.
/// - Producción: origen del protocolo de la app — `http://tauri.localhost`
///   en Windows/Android y `tauri://localhost` en el resto.
///
/// **Declarado**: qué URL reporta exactamente el WebView real en la carga
/// inicial es un hecho de plataforma (validación manual del runbook); si no
/// coincidiera, la política falla en CERRADO (el evento no autoriza y la
/// autoridad se invalida: nunca se abre de más).
pub fn legitimate_document_url<R: tauri::Runtime>(app: &tauri::App<R>) -> tauri::Url {
    #[cfg(dev)]
    {
        if let Some(dev_url) = app.config().build.dev_url.as_ref() {
            return dev_url.clone();
        }
    }
    #[cfg(windows)]
    let url = tauri::Url::parse("http://tauri.localhost")
        .expect("la URL de producción legítima es constante y analizable");
    #[cfg(not(windows))]
    let url = tauri::Url::parse("tauri://localhost")
        .expect("la URL de producción legítima es constante y analizable");
    let _ = app;
    url
}

/// Estado interno del vigilante (protegido por mutex).
struct WatcherInner {
    /// URL legítima del documento (la fija [`ProtectedDocumentWatcher::configure`]
    /// desde la configuración de la app en el arranque).
    legitimate_url: Option<tauri::Url>,
    /// Runtime enlazado por el cableado de arranque (para la invalidación).
    runtime: Option<Arc<ProtectedWorkspace>>,
    /// La carga inicial legítima ya se observó (primer evento con URL legítima).
    initial_load_seen: bool,
    /// El inicio inicial terminó (`NavigationCompleted` de la generación inicial).
    initial_load_completed: bool,
    /// Terminal: se observó una sustitución del documento (o un evento no
    /// autorizable). La autoridad queda invalidada y no hay re-adquisición.
    invalidated: bool,
}

/// Vigilante de las cargas de página del documento de producción (T0.I6-B):
/// máquina de estados pura del ciclo de vida del documento, compartida entre
/// el cableado de arranque (configure + link, en `setup`) y el hook global
/// `tauri::Builder::on_page_load` registrado en `run()` SOLO con el modo
/// protegido activo.
///
/// Política (secuencia de eventos sobre el webview de producción —la
/// etiqueta identifica la INSTANCIA de ventana, no una generación JS: la
/// identidad de generación la aporta la secuencia—):
///
/// - Primer evento con la URL legítima: autoriza la generación inicial (la
///   autoridad se adquirió en el arranque; aquí solo se REGISTRA).
/// - Cualquier carga posterior (recarga, sustitución, URL ajena):
///   invalidación terminal del runtime enlazado.
/// - Evento sin URL legítima configurada o antes del cableado: fail-closed
///   (no debería darse por el orden verificado de tauri: el `setup` y la
///   creación de la ventana de configuración corren en el hilo del event
///   loop ANTES de que se despache ningún evento de WebView2).
///
/// Orden de bloqueos: `watcher` → `document` (runtime). El runtime nunca
/// toma el mutex del vigilante (sin ciclo).
pub struct ProtectedDocumentWatcher {
    inner: Mutex<WatcherInner>,
}

impl ProtectedDocumentWatcher {
    /// Vigilante virgen (sin URL legítima, sin runtime, sin eventos).
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(WatcherInner {
                legitimate_url: None,
                runtime: None,
                initial_load_seen: false,
                initial_load_completed: false,
                invalidated: false,
            }),
        }
    }

    /// Bloqueo fail-closed: un mutex envenenado es un estado ambiguo → se
    /// marca invalidado y se invalida el runtime enlazado (mismo patrón que
    /// el ciclo de vida del documento del runtime).
    fn lock(&self) -> MutexGuard<'_, WatcherInner> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(_) => {
                let mut guard = self
                    .inner
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.invalidated = true;
                if let Some(runtime) = &guard.runtime {
                    runtime.on_document_replaced();
                }
                guard
            }
        }
    }

    /// Fija la URL legítima del documento (el cableado de arranque la aporta
    /// desde la configuración de la app; precede a todo evento de carga por
    /// el orden verificado de tauri 2.12.7 `app.rs::setup`).
    pub fn configure(&self, legitimate_url: tauri::Url) {
        let mut inner = self.lock();
        inner.legitimate_url = Some(legitimate_url);
    }

    /// Enlaza el runtime de la ruta: toda invalidación observada ANTES del
    /// enlace (no debería darse por el orden verificado; fail-closed) se
    /// aplica al enlazar.
    pub fn link(&self, runtime: &Arc<ProtectedWorkspace>) {
        let already_invalidated = {
            let mut inner = self.lock();
            inner.runtime = Some(Arc::clone(runtime));
            inner.invalidated
        };
        if already_invalidated {
            runtime.on_document_replaced();
        }
    }

    /// Handler del hook global de carga de página (firmado para el cableado
    /// de `run()`: `tauri::Builder::on_page_load` filtra por etiqueta de
    /// ventana antes de llamarlo). `finished` distingue
    /// `PageLoadEvent::Finished` (`NavigationCompleted`) de `Started`
    /// (`ContentLoading`).
    ///
    /// Ver la política de la estructura (secuencia: generación inicial →
    /// sustitución terminal; fail-closed sin URL legítima).
    pub fn on_page_load(&self, url: &tauri::Url, finished: bool) {
        let mut inner = self.lock();
        if inner.invalidated {
            return;
        }
        let legitimate_matches = match &inner.legitimate_url {
            Some(legitimate) => url == legitimate,
            // Fail-closed: sin URL legítima configurada no se puede
            // autorizar ningún documento.
            None => {
                self.invalidate_locked(&mut inner);
                return;
            }
        };
        if !legitimate_matches {
            // Sustitución por un documento ajeno: invalidación terminal.
            self.invalidate_locked(&mut inner);
            return;
        }
        if !inner.initial_load_seen {
            // Generación inicial legítima: se autoriza (registro de la
            // secuencia; la autoridad ya fue adquirida en el arranque).
            inner.initial_load_seen = true;
            if finished {
                inner.initial_load_completed = true;
            }
            return;
        }
        // La generación inicial ya se observó: los eventos de SU carga
        // (el `Finished` que cierra el inicio) son inercia; cualquier otra
        // carga es una sustitución del documento → invalidación terminal.
        if !inner.initial_load_completed {
            if finished {
                inner.initial_load_completed = true;
                return;
            }
        }
        self.invalidate_locked(&mut inner);
    }

    /// Invalidación terminal bajo la cerradura ya tomada (orden de
    /// bloqueos: `watcher` → `document`).
    fn invalidate_locked(&self, inner: &mut WatcherInner) {
        inner.invalidated = true;
        if let Some(runtime) = &inner.runtime {
            runtime.on_document_replaced();
        }
    }
}

// ---------------------------------------------------------------------------
// Cableado con el ciclo de vida real de la ventana de producción
// ---------------------------------------------------------------------------

/// Cablea la destrucción de la ventana de producción con la invalidación
/// terminal de la autoridad (T0.I6). La ventana la crea la configuración de
/// Tauri con la etiqueta [`PRODUCTION_WINDOW_LABEL`] (defecto verificado en
/// tauri-utils): si no existiera, el cableado no es efectivo y el arranque
/// ABORTA (fail-closed: sin política de ventana efectiva no hay ruta que
/// declarar viva). Las cargas de página del documento (recarga/sustitución)
/// NO se cablean aquí: las observa el hook global
/// `tauri::Builder::on_page_load` registrado en `run()` (T0.I6-B) y las
/// gobierna [`ProtectedDocumentWatcher`].
pub fn wire_production_window<R: tauri::Runtime>(
    app: &tauri::App<R>,
    runtime: &Arc<ProtectedWorkspace>,
) -> tauri::Result<()> {
    use tauri::Manager;

    let window = app
        .get_webview_window(PRODUCTION_WINDOW_LABEL)
        .ok_or_else(|| {
            tauri::Error::Anyhow(
                ProtectedSetupError::new(
                    "protectedWindowMissing",
                    format!(
                        "La ventana de producción «{PRODUCTION_WINDOW_LABEL}» no existe: \
                         el cableado de ciclo de vida de la ruta protegida no es \
                         efectivo y el arranque aborta (fail-closed)."
                    ),
                )
                .into(),
            )
        })?;
    let runtime_for_destroy = Arc::clone(runtime);
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            runtime_for_destroy.on_window_destroyed();
        }
    });
    Ok(())
}
