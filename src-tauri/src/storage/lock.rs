//! Exclusividad real entre procesos sobre la base de conversaciones
//! (Fase 2.1E.3B.6.4-D).
//!
//! El `Mutex` interno del store solo serializa hilos del MISMO proceso, y
//! `busy_timeout` de SQLite solo hace esperar: ninguna de las dos cosas
//! impide que una segunda instancia de la aplicación abra la misma base y
//! escriba a la vez. Aquí se toma una exclusividad de verdad, impuesta por el
//! sistema operativo.
//!
//! # Mecanismo (Windows)
//!
//! Bloqueo exclusivo de 1 byte sobre `<base>.lock` con `LockFileEx`
//! (`LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY`), el mismo
//! mecanismo ya verificado en máquina para el almacén de manifiestos de
//! motores (`engines/store.rs`, Fase 2.1E.1). Propiedades que lo hacen
//! válido para este fin y por qué se descartaron las alternativas:
//!
//! - **El sistema operativo lo libera si el proceso dueño muere** (el cierre
//!   del handle suelta los bloqueos): una instancia colgada o matada no
//!   bloquea para siempre la base. Ninguna marca en el disco ofrece eso.
//! - Se bloquea **1 byte, no «hasta el EOF» con longitud 0**: sobre un
//!   archivo vacío la longitud 0 no bloquea nada y dos instancias creerían
//!   tener el paso franco (comprobado en máquina).
//! - Se pasa un `OVERLAPPED` real, nunca `NULL`: hay builds de Windows que
//!   referencian el puntero incluso con handle no superpuesto (acceso nulo
//!   observado en máquina).
//! - `FAIL_IMMEDIATELY` y **sin reintento**: quien pregunta necesita una
//!   respuesta instantánea y honesta («hay otra instancia», no «espera y
//!   reza»). `busy_timeout` no es exclusividad: solo retrasa el conflicto.
//! - Descartado como mecanismo: comprobar si el archivo de bloqueo **existe**
//!   (su existencia no significa «ocupado»: un archivo puede quedar ahí sin
//!   ningún bloqueo y tras una muerte), guardar el PID dentro, una marca de
//!   tiempo, o revisar el estado después de escribir. Ninguna de esas señales
//!   es una exclusividad impuesta por el SO; ninguna se usa.
//!
//! # Ciclo de vida y límites declarados
//!
//! - El bloqueo se toma **antes** de abrir/crear/migrar la base y se mantiene
//!   mientras el store viva; se suelta solo cuando la conexión ya está
//!   cerrada (`Drop` del store: campos en orden de declaración).
//! - El archivo de bloqueo **nunca se lee, se escribe ni se borra**; solo se
//!   abre (con `create`) y se bloquea. Si existiera un resto de una versión
//!   anterior, se reutiliza tal cual.
//! - El bloqueo es **advisory**: lo cumplen los procesos que usan este
//!   mecanismo. Un agente externo que abra la base por su cuenta (otro
//!   SQLite, un explorador con «abrir en exclusiva») queda fuera de toda
//!   protección; aquí se protege a las instancias de esta aplicación, no se
//!   afirma lo imposible.
//! - El rechazo es **estricto**, y no por elección nuestra sino por cómo lo
//!   impone el sistema: un rango ya tomado se rechaza también si el handle que
//!   lo pidió es del **mismo** proceso. Así, dentro de un mismo proceso solo un
//!   almacén puede tener una base abierta, y un segundo intento se declara como
//!   lo estaría desde otra instancia. Es deliberado y mejor que antes: dos
//!   almacenes sobre la misma ruta abrían dos conexiones que no se coordinaban
//!   entre sí (el `Mutex` es por almacén, no compartido).
//! - **Rutas alias**: el archivo de bloqueo se deriva de la ruta exacta de la
//!   base (sufijo `.lock`), así que mayúsculas/minúsculas, componentes `.` y
//!   `..`, enlaces y junctions resuelven en el kernel contra el mismo archivo
//!   y el bloqueo collide como debe. **Excepción declarada**: un archivo
//!   enlazado duro (`CreateHardLinkW`) es alcanzable por dos caminos cuyos
//!   `.lock` son archivos *distintos*, y ahí este mecanismo no protege. Para
//!   la base real (ruta fija del app-data de Tauri decidida en `lib.rs`) no
//!   existe ese escenario; no se simula cubrirlo.
//! - Plataformas sin `LockFileEx`: se declara la imposibilidad
//!   ([`StorageError::LockProtectionUnavailable`]) y **no se abre la base**.
//!   Fail-closed deliberado: sin exclusividad garantizable se prefiere no
//!   afirmar persistencia.

use std::path::{Path, PathBuf};

use crate::storage::types::StorageError;

/// Sufijo del archivo de bloqueo: siempre `<ruta-de-la-base>.lock`, junto a
/// la base. Derivarlo de la ruta exacta (y no, p. ej., de un nombre fijo por
/// directorio) es lo que hace que dos caminos alias a la misma base colisionen
/// en el mismo bloqueo.
const LOCK_SUFFIX: &str = ".lock";

/// Ventana de bloqueo en bytes. Uno basta: lo que se busca es la posesión
/// excluyente del rango, no tapar un contenido (el archivo está y queda vacío).
#[cfg(windows)]
const LOCK_BYTES: u32 = 1;

/// `36` (`ERROR_FILE_LOCK_CONFLICT`): el otro código que puede devolver un
/// bloqueo de rango ya en posesión de otro proceso. `windows-sys` 0.61.2 no lo
/// exporta, así que se declara aquí en lugar de dejar ese caso como un fallo
/// genérico de infraestructura.
#[cfg(windows)]
const ERROR_FILE_LOCK_CONFLICT: u32 = 36;

/// Ruta del archivo de bloqueo correspondiente a una base.
pub(crate) fn lock_path(db_path: &Path) -> PathBuf {
    // Concatenación sobre `OsString`: conserva la ruta exacta (incluidas sus
    // alias) sin canonicar, que es justo lo que se quiere.
    let mut path = db_path.as_os_str().to_os_string();
    path.push(LOCK_SUFFIX);
    PathBuf::from(path)
}

/// Dueño de la exclusividad sobre una base durante toda su vida útil.
///
/// Debe permanecer vivo mientras la base esté abierta: en cuanto cae fuera de
/// alcance, el sistema libera el rango y otra instancia podría abrir la misma
/// base. Por eso es un campo de `ConversationStore` y no una variable local de
/// `open`.
pub(crate) struct StoreLock {
    /// Handle del archivo de bloqueo. Se conserva vivo sin usarlo: cerrar el
    /// handle (al caer el `File`) liberaría el bloqueo. Nunca se borra el
    /// archivo: su existencia por sí sola no significa «ocupado».
    #[cfg(windows)]
    _handle: std::fs::File,
}

impl StoreLock {
    /// Toma la exclusividad sobre la base en `db_path`, **sin reintentar**.
    ///
    /// Distingue los tres desenlaces que el llamante necesita por separado:
    /// libre (`Ok`), el rango ya está tomado
    /// ([`StorageError::Occupied`]: otra instancia, o este mismo proceso por
    /// otra vía), o imposibilidad de garantizar la exclusividad
    /// ([`StorageError::LockProtectionUnavailable`]). En ningún caso se abre la
    /// base: quien recibe `Err` no tiene autoridad de escritura, y así se
    /// garantiza que el archivo de la base no se crea ni se toca sin exclusividad.
    pub(crate) fn acquire(db_path: &Path) -> Result<Self, StorageError> {
        acquire_native(&lock_path(db_path))
    }
}

impl std::fmt::Debug for StoreLock {
    /// Sin rutas ni identificadores: solo declara el hecho.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreLock").finish_non_exhaustive()
    }
}

impl Drop for StoreLock {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::HANDLE;
            use windows_sys::Win32::Storage::FileSystem::UnlockFile;

            let handle = self._handle.as_raw_handle() as HANDLE;
            // El rango debe coincidir con el de `acquire` (offset 0, 1 byte).
            // Un fallo aquí no es declarable ni importante: a continuación se
            // cierra el handle (`File::drop`) y el sistema libera el bloqueo
            // de todos modos.
            unsafe { UnlockFile(handle, 0, 0, LOCK_BYTES, 0) };
        }
    }
}

/// Exclusividad nativa (Windows): abre/crea el archivo de bloqueo y toma el
/// rango en exclusiva sin esperar.
#[cfg(windows)]
fn acquire_native(path: &Path) -> Result<StoreLock, StorageError> {
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, FALSE, GetLastError, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::{
        LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;

    // `create` sin `truncate`: el archivo nunca se escribe ni se acorta; si ya
    // existe (resto de otra apertura) se reutiliza intacto.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .open(path)
        .map_err(|error| StorageError::LockProtectionUnavailable(os_code(&error)))?;

    let handle = file.as_raw_handle() as HANDLE;
    // SAFETY: `zeroed::<OVERLAPPED>()` es una representación válida de la
    // estructura (todos sus campos son enteros/punteros) y sirve de
    // «sin evento, sincronoso».
    let mut overlapped: OVERLAPPED = unsafe { core::mem::zeroed() };
    // SAFETY: `handle` es el handle de un `File` vivo, `overlapped` es una
    // estructura real (nunca `NULL`) que vive más que la llamada, y el rango
    // (offset 0, `LOCK_BYTES`) está dentro del archivo.
    let ok = unsafe {
        LockFileEx(
            handle,
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            LOCK_BYTES,
            0,
            &mut overlapped,
        )
    };
    if ok != FALSE {
        return Ok(StoreLock { _handle: file });
    }

    // SAFETY: lectura del último código de error de este hilo, inmediatamente
    // después de la llamada fallida.
    let last_error = unsafe { GetLastError() };
    if last_error == ERROR_LOCK_VIOLATION || last_error == ERROR_FILE_LOCK_CONFLICT {
        return Err(StorageError::Occupied);
    }
    // Todo lo demás (acceso denegado, disco lleno, fuera de memoria…) no es
    // «otra instancia»: es que aquí no se puede garantizar la exclusividad.
    // El código Win32 es `u32`, pero los de `LockFileEx` caben en `i32` con
    // holgura: se conserva el número exacto para poder declararlo.
    Err(StorageError::LockProtectionUnavailable(
        i32::try_from(last_error).unwrap_or(i32::MAX),
    ))
}

/// El fallo no puede traducirse por el `Display` de `io::Error`: su texto
/// puede contener la ruta. Se declara solo el código numérico del sistema.
#[cfg(windows)]
fn os_code(error: &std::io::Error) -> i32 {
    error.raw_os_error().unwrap_or(0)
}

/// Sin `LockFileEx` no hay exclusividad garantizable. En lugar de abrir la
/// base «porque es lo que suele funcionar», se declara el impedimento: la
/// capa superior no afirmará persistencia disponible.
#[cfg(not(windows))]
fn acquire_native(_path: &Path) -> Result<StoreLock, StorageError> {
    // Sin código del sistema que reportar (no se intentó ninguna llamada).
    Err(StorageError::LockProtectionUnavailable(-1))
}
