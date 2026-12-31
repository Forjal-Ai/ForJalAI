//! Implementación nativa (Win32) de la creación y terminación segura de
//! procesos propios mediante Job Objects.
//!
//! Restricciones que hacen seguros los bloques `unsafe` de este módulo:
//! - Los handles obtenidos de la API (`CreateJobObjectW`, `CreateProcessW`,
//!   `CreatePipe`) se guardan inmediatamente en wrappers RAII ([`Handle`],
//!   [`JobObject`], [`OwnedProcess`], [`PipeReadHandle`]); un mismo handle raw
//!   nunca es poseído por dos wrappers.
//! - Toda cadena pasada a la API en formato UTF-16 es un `Vec<u16>` terminado
//!   en NUL, construido por nosotros, vivo durante toda la llamada, y con el
//!   buffer mutable donde la API lo exige (`lpCommandLine`).
//! - `lpApplicationName`, `lpCurrentDirectory`, `lpEnvironment` y los
//!   `SECURITY_ATTRIBUTES` se pasan como punteros nulos o a datos válidos.
//! - `PROCESS_INFORMATION` relleno por `CreateProcessW` solo se usa cuando la
//!   llamada devolvió éxito, y siempre se cierran `hProcess` y `hThread`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;
use std::sync::OnceLock;
use std::time::Duration;

#[cfg(test)]
use std::cell::Cell;

use windows_sys::Win32::Foundation::{
    CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND,
    ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, FALSE, GENERIC_READ, GetLastError, HANDLE,
    HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, NO_ERROR, STATUS_PENDING, SetHandleInformation,
    TRUE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetTcpTable2, MIB_TCP_STATE_LISTEN, MIB_TCPROW2, MIB_TCPTABLE2,
};
use windows_sys::Win32::Security::{
    CopySid, GetLengthSid, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_JOB_MEMORY,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAndIoAccountingInformation,
    JobObjectBasicProcessIdList, JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
};
use windows_sys::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    OpenProcess, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, STARTUPINFOW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::engines::config::join_command_line;
use crate::processes::error::ProcessError;

mod offstage;
#[cfg(test)]
pub(crate) mod tests;

/// Código de salida que se imprime a los procesos terminados por nosotros,
/// para distinguirlos en logs o en el observador de la fase siguiente.
pub(crate) const TERMINATE_EXIT_CODE: u32 = 1;

/// Valor `STILL_ACTIVE` (259) que `GetExitCodeProcess` informa mientras el
/// proceso sigue vivo. Nota clásica: es ambiguo si un proceso real decidiera
/// morir con ese código exacto; los auxiliares de prueba nunca lo usan.
const STILL_ACTIVE: u32 = STATUS_PENDING as u32;

/// Comprueba si un handle raw es nulo o el sentinela de «handle inválido».
fn is_invalid(handle: HANDLE) -> bool {
    handle.is_null() || handle == INVALID_HANDLE_VALUE
}

/// Construye [`ProcessError::Native`] leyendo el último error de sistema.
///
/// SAFETY: `GetLastError` solo tiene sentido inmediatamente después de una
/// llamada Win32 que devolvió fallo, que es el único uso hecho aquí.
fn win_last_error(api: &'static str) -> ProcessError {
    ProcessError::Native {
        api,
        code: unsafe { GetLastError() },
    }
}

/// RAII sobre un `HANDLE` de Windows: lo cierra al perderse de alcance.
pub(crate) struct Handle(HANDLE);

impl Handle {
    /// Asume la posesión de un handle abierto real (o `INVALID_HANDLE_VALUE`,
    /// que se tolera y no se cierra).
    ///
    /// SAFETY: `raw` debe provenir de una llamada Win32 que lo abrió, y no
    /// debe existir ningún otro dueño que lo cierre; es válido o nulo.
    unsafe fn from_raw(raw: HANDLE) -> Self {
        Self(raw)
    }

    fn get(&self) -> HANDLE {
        self.0
    }

    /// Cierra el handle ahora y lo marca como vacío. Idempotente.
    fn close_now(&mut self) {
        if !is_invalid(self.0) {
            // SAFETY: cerramos una única vez (luego el campo pasa a nulo) un
            // handle que este wrapper poseía en exclusiva.
            unsafe { CloseHandle(self.0) };
        }
        self.0 = ptr::null_mut();
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.close_now();
    }
}

// SAFETY: un HANDLE es un entero de tamaño de palabra gestionado por el
// núcleo; CloseHandle/GetExitCodeProcess/WaitForSingleObject son thread-safe
// y la posesión del wrapper no depende del hilo que lo creó.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

/// Extremo de lectura de un conducto (pipe) anónimo, poseído por RAII.
///
/// Solo la capa de procesos crea estos handles (mediante `CreatePipe`); no
/// existe ninguna API pública para construir uno a partir de un handle ajeno,
/// así que la captura de registros solo puede aplicarse a procesos creados
/// por [`spawn`] o [`spawn_captured`], nunca a procesos externos.
pub struct PipeReadHandle {
    handle: Handle,
}

impl PipeReadHandle {
    /// Handle raw para lecturas avanzadas internas del crate.
    pub(crate) fn raw(&self) -> HANDLE {
        self.handle.get()
    }

    /// Lee de forma **no bloqueante** los bytes disponibles en el conducto.
    /// Devuelve `Ok(0)` si ahora mismo no hay datos o si el extremo de
    /// escritura ya se cerró (EOF). Nunca espera: apto para sondeos periódicos
    /// desde cualquier hilo, sin mutex de por medio.
    pub fn read_available(&self, buf: &mut [u8]) -> Result<usize, ProcessError> {
        let mut avail = 0u32;
        // SAFETY: handle válido poseído por este wrapper; punteros de salida
        // apuntan a u32s vivos; `buf` es vivo y mutable durante la llamada.
        let ok = unsafe {
            PeekNamedPipe(
                self.handle.get(),
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                ptr::null_mut(),
                &mut avail,
                ptr::null_mut(),
            )
        };
        if ok == FALSE {
            let code = unsafe { GetLastError() };
            // EOF: el hijo murió y todas las copias del extremo de escritura
            // están cerradas. Es un cierre normal, no un fallo.
            if code == ERROR_BROKEN_PIPE {
                return Ok(0);
            }
            return Err(ProcessError::Native {
                api: "PeekNamedPipe",
                code,
            });
        }
        if avail == 0 {
            return Ok(0);
        }
        // Hay al menos `avail` bytes: leer `min(avail, buf.len())` no bloquea.
        let want = (avail as usize).min(buf.len());
        let n = read_pipe(self.handle.get(), &mut buf[..want])?;
        Ok(n)
    }

    /// Comprueba si el extremo de escritura del conducto se cerró del todo
    /// (el hijo murió y ya nadie puede escribir). Rápido y no bloqueante.
    pub fn is_eof(&self) -> Result<bool, ProcessError> {
        let mut avail = 0u32;
        // SAFETY: handle válido poseído por este wrapper; `&mut avail` vivo.
        // Buffer y contador de lectura nulos: solo se pide el nº de bytes
        // disponibles (permitido por la API cuando ambos son nulos).
        let ok = unsafe {
            PeekNamedPipe(
                self.handle.get(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut avail,
                ptr::null_mut(),
            )
        };
        if ok == FALSE {
            let code = unsafe { GetLastError() };
            if code == ERROR_BROKEN_PIPE {
                return Ok(true);
            }
            return Err(ProcessError::Native {
                api: "PeekNamedPipe",
                code,
            });
        }
        Ok(false)
    }

    /// Lee hasta `buf.len()` bytes **bloqueando** hasta que llega algo o el
    /// extremo de escritura se cierra del todo. `Ok(None)` significa EOF.
    ///
    /// Prohibido llamarlo desde hilos con mutexes adquiridos ni desde la UI:
    /// está pensado para hilos lectores dedicados de la futura capa de logs,
    /// que por diseño solo existen mientras el proceso hijo vive.
    pub fn read_blocking(&self, buf: &mut [u8]) -> Result<Option<usize>, ProcessError> {
        if buf.is_empty() {
            return Ok(Some(0));
        }
        let n = read_pipe(self.handle.get(), buf)?;
        if n == 0 {
            Ok(None) // el pipe devolvió 0: escritor ya cerrado
        } else {
            Ok(Some(n))
        }
    }

    /// Construcción interna: solo el código de este módulo posee pipes.
    ///
    /// SAFETY: `raw` debe ser un handle de lectura de pipe recién abierto por
    /// `CreatePipe`, poseído en exclusiva por el caller.
    unsafe fn from_raw(raw: HANDLE) -> Self {
        Self {
            handle: unsafe { Handle::from_raw(raw) },
        }
    }
}

// SAFETY: igual que `Handle`; CloseHandle es thread-safe.
unsafe impl Send for PipeReadHandle {}
unsafe impl Sync for PipeReadHandle {}

impl Default for PipeReadHandle {
    /// Estado vacío: handle nulo que `Handle` tolera y nunca cierra. Permite
    /// extraer la posesión con `std::mem::take` (las pruebas de captura deben
    /// mover el conducto a un hilo lector dedicado).
    fn default() -> Self {
        Self {
            handle: Handle(ptr::null_mut()),
        }
    }
}

/// Extremo de escritura de un conducto anónimo: la entrada de un proceso propio
/// lanzado con [`spawn_confined`] (T9, fase 2a). Al soltarlo, el hijo lee el final
/// de su entrada.
pub struct PipeWriteHandle {
    handle: Handle,
}

impl PipeWriteHandle {
    /// Escribe todo. **Bloquea** mientras el hijo no lea: solo desde un hilo propio.
    /// Si el hijo muere, devuelve el error de Windows y no espera más.
    pub fn write_blocking(&self, mut bytes: &[u8]) -> Result<(), ProcessError> {
        while !bytes.is_empty() {
            let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
            let mut written = 0u32;
            // SAFETY: handle válido poseído por este wrapper; `bytes` vive durante
            // la llamada y `length` no pasa de su tamaño; escritura síncrona.
            let ok = unsafe {
                WriteFile(
                    self.handle.get(),
                    bytes.as_ptr(),
                    length,
                    &mut written,
                    ptr::null_mut(),
                )
            };
            if ok == FALSE {
                return Err(win_last_error("WriteFile"));
            }
            bytes = &bytes[written as usize..];
        }
        Ok(())
    }
}

/// Para quien solo necesita leer o escribir, sin saber que hay un proceso detrás.
/// Bloquean como [`PipeReadHandle::read_blocking`] y [`PipeWriteHandle::write_blocking`].
impl std::io::Read for PipeReadHandle {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.read_blocking(buf).map_err(std::io::Error::other)?;
        Ok(read.unwrap_or(0))
    }
}

impl std::io::Write for PipeWriteHandle {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.write_blocking(bytes).map_err(std::io::Error::other)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Extremos de lectura de stdout y stderr de un proceso propio lanzado con
/// [`spawn_captured`]. Son el único puente entre el hijo y la capa de
/// registros ([`crate::processes::logs`]).
pub struct LogPipes {
    pub stdout: PipeReadHandle,
    pub stderr: PipeReadHandle,
}

/// Par de conductos de redirección creados por [`spawn_captured`]: los dos
/// extremos de lectura (nuestros, no heredables) y los dos de escritura
/// (heredables, para entregarlos al hijo). Todos son RAII: en cualquier
/// camino de salida se cierran de forma acotada.
struct Redirección {
    out_read: PipeReadHandle,
    out_write: Handle,
    err_read: PipeReadHandle,
    err_write: Handle,
    /// stdin del hijo: el dispositivo NUL (el hijo nunca lee del padre) o, si se le
    /// va a escribir, el extremo de lectura de su conducto (T9, fase 2a).
    input: Handle,
    /// Nuestro extremo de ese conducto.
    in_write: Option<PipeWriteHandle>,
}

impl Redirección {
    /// Quita la bandera de heredabilidad a los tres handles que se listaron
    /// en `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`. Debe llamarse **después** de
    /// `CreateProcessW` (antes la API rechazaría los handles) y es lo bastante
    /// temprano: cualquier otro lanzamiento que esta llamada pudiera crear se
    /// hace siempre tras ella.
    ///
    /// Devuelve `false` si alguna `SetHandleInformation` falla; los handles ya
    /// no son heredables en ese caso solo parcialmente, pero el llamante cierra
    /// sus copias de inmediato, de modo que no puede pasarle nada a nadie.
    fn desheredar(&mut self) -> bool {
        set_inheritable(self.out_write.get(), false)
            && set_inheritable(self.err_write.get(), false)
            && set_inheritable(self.input.get(), false)
    }
}

/// Resultado de [`spawn_captured`]: el proceso propio y sus conductos de
/// lectura de stdout/stderr.
pub struct SpawnedProcess {
    pub process: OwnedProcess,
    pub pipes: LogPipes,
}

/// Marca (o quita) la bandera de heredabilidad de un handle. `false` si la
/// llamada falla (el último error queda disponible para `GetLastError`).
fn set_inheritable(handle: HANDLE, inherit: bool) -> bool {
    // SAFETY: `handle` es válido durante la llamada; la bandera es un u32.
    let flags = if inherit { HANDLE_FLAG_INHERIT } else { 0 };
    (unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, flags) }) != 0
}

/// Lee hasta `buf.len()` bytes de un conducto con `ReadFile`. Devuelve el nº
/// de bytes leídos (0 = el escritor se cerró: EOF).
///
/// Envuelve la llamada `unsafe`:
///
/// SAFETY: `handle` debe ser un extremo de lectura de pipe válido durante la
/// llamada, y `buf` un buffer vivo y mutable de su longitud.
fn read_pipe(handle: HANDLE, buf: &mut [u8]) -> Result<usize, ProcessError> {
    let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
    let mut read = 0u32;
    // SAFETY: handle válido; `buf` vivo y mutable; `&mut read` vivo. Paso
    // lpOverlapped nulo: lectura síncrona (el llamante se comprometió a los
    // términos de bloqueo documentados en `PipeReadHandle`).
    let ok = unsafe {
        ReadFile(
            handle,
            buf.as_mut_ptr().cast(),
            len,
            &mut read,
            ptr::null_mut(),
        )
    };
    if ok == FALSE {
        let err = win_last_error("ReadFile");
        // Algunas variantes de la API devuelven ERROR_BROKEN_PIPE como fallo
        // al leer un pipe cuyo escritor ya se cerró: es EOF, no un error.
        if matches!(
            err,
            ProcessError::Native {
                code: ERROR_BROKEN_PIPE,
                ..
            }
        ) {
            return Ok(0);
        }
        return Err(err);
    }
    Ok(read as usize)
}

/// Crea los conductos de redirección para la captura de registros.
///
/// Los extremos de escritura y el dispositivo NUL (stdin del hijo) se crean
/// con `SECURITY_ATTRIBUTES` heredable: son los únicos handles que el hijo va
/// a recibir, y solo porque se listan en `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`.
/// **Deben conservar la bandera de heredabilidad hasta después de
/// `CreateProcessW`**: si un handle listado llega no heredable, la API falla
/// con `ERROR_INVALID_PARAMETER`. La bandera se quita en
/// [`Redirección::desheredar`], que se llama justo tras `CreateProcessW`, y en
/// todas las salidas de error de esta función. Los extremos de lectura nunca
/// son heredables.
///
/// Ningún fallo aquí crea proceso: todas las salidas erróneas desheredan y
/// cierran lo que se hubiera abierto (el closure `cerrar` hace ambas cosas si
/// `CreatePipe` falla a medias, y el resto se cierra por RAII o por cierre
/// explícito).
///
/// Con `con_entrada`, el hijo recibe un tercer conducto como stdin en vez de NUL.
fn crear_redirección(con_entrada: bool) -> Result<Redirección, ProcessError> {
    // Inyección de fallo: ni siquiera se abre un conducto.
    #[cfg(test)]
    if consume_fail_point(FailPoint::PipeCreate) {
        return Err(ProcessError::PipeSetup);
    }
    // Cierra un handle recién abierto: primero le quita la heredabilidad (por
    // si la llamada reintentase o sobreviviera a este fallo, nunca debe poder
    // pasarle un handle nuestro a otro lanzamiento), y luego lo cierra.
    let cerrar = |handle: HANDLE| {
        if !is_invalid(handle) {
            set_inheritable(handle, false);
            // SAFETY: handle recién abierto por nosotros, único dueño, y ya
            // desheredado: ninguna otra creación puede heredarlo.
            unsafe { CloseHandle(handle) };
        }
    };
    // SAFETY: SECURITY_ATTRIBUTES válido, versión y tamaño correctos; los
    // punteros de salida de CreatePipe apuntan a HANDLEs vivos.
    let crear = |api: &'static str,
                 sa: Option<&SECURITY_ATTRIBUTES>|
     -> Result<(HANDLE, HANDLE), ProcessError> {
        let mut read: HANDLE = ptr::null_mut();
        let mut write: HANDLE = ptr::null_mut();
        let sa_ptr = sa.map_or(ptr::null(), |attrs| attrs as *const SECURITY_ATTRIBUTES);
        let ok = unsafe { CreatePipe(&mut read, &mut write, sa_ptr, 0) };
        if ok == FALSE || is_invalid(read) || is_invalid(write) {
            // CreatePipe puede haber abierto un lado antes de fallar: los
            // cerramos si son handles reales.
            cerrar(read);
            cerrar(write);
            return Err(win_last_error(api));
        }
        Ok((read, write))
    };

    // Inyección de fallo tras el primer par: ejercita el cierre del par ya
    // creado cuando la segunda CreatePipe falla.
    #[cfg(test)]
    let inject_second_fail = consume_fail_point(FailPoint::PipeCreateSecond);

    // stdout
    let sa_out = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: ptr::null_mut(),
        bInheritHandle: TRUE,
    };
    let (out_read, out_write) = crear("CreatePipe", Some(&sa_out))?;
    // stderr
    let sa_err = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: ptr::null_mut(),
        bInheritHandle: TRUE,
    };
    #[cfg(test)]
    let err_created = if inject_second_fail {
        Err(win_last_error("CreatePipe"))
    } else {
        crear("CreatePipe", Some(&sa_err))
    };
    #[cfg(not(test))]
    let err_created = crear("CreatePipe", Some(&sa_err));
    let (err_read, err_write) = match err_created {
        Ok(pair) => pair,
        Err(err) => {
            // El primer par quedó abierto y aún no tiene dueño RAII: se
            // deshereda y se cierra aquí mismo.
            cerrar(out_read);
            cerrar(out_write);
            return Err(err);
        }
    };
    // stdin del hijo: dispositivo NUL. Tiene que crearse heredable y seguir
    // siéndolo hasta tras `CreateProcessW` (un handle listado en la lista de
    // atributos que no es heredable hace fallar a la API con
    // ERROR_INVALID_PARAMETER); `Redirección::desheredar` le quita la bandera
    // junto con los extremos de escritura.
    let sa_nul = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: ptr::null_mut(),
        bInheritHandle: TRUE,
    };
    if con_entrada {
        let (in_read, in_write) = match crear("CreatePipe", Some(&sa_nul)) {
            Ok(pair) => pair,
            Err(err) => {
                cerrar(out_read);
                cerrar(out_write);
                cerrar(err_read);
                cerrar(err_write);
                return Err(err);
            }
        };
        // Los tres extremos nuestros no los hereda nadie. Si otro proceso tuviera
        // una copia del de escritura, cerrarlo no le diría al hijo que ha acabado.
        for own in [in_write, out_read, err_read] {
            set_inheritable(own, false);
        }
        // SAFETY: handles recién abiertos, poseídos en exclusiva desde aquí.
        return Ok(unsafe {
            Redirección {
                out_read: PipeReadHandle::from_raw(out_read),
                out_write: Handle::from_raw(out_write),
                err_read: PipeReadHandle::from_raw(err_read),
                err_write: Handle::from_raw(err_write),
                input: Handle::from_raw(in_read),
                in_write: Some(PipeWriteHandle {
                    handle: Handle::from_raw(in_write),
                }),
            }
        });
    }
    let nul_wide = to_wide("NUL")?;
    // SAFETY: `nul_wide` es UTF-16 terminado en NUL, vivo durante la llamada;
    // lectura genérica sobre el dispositivo NUL, compartida.
    let nul = unsafe {
        CreateFileW(
            nul_wide.as_ptr(),
            GENERIC_READ,
            windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ
                | windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE,
            ptr::from_ref(&sa_nul).cast(),
            windows_sys::Win32::Storage::FileSystem::OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    if is_invalid(nul) {
        // El código nativo se preserva (diagnóstico); la categoría legible de
        // redirección vive en `ProcessError::PipeSetup`, reservada para los
        // fallos de preparación sin causa Win32 atribuible.
        let err = win_last_error("CreateFileW");
        // Los cuatro pipes siguen sin dueño RAII: se desheredan y cierran.
        cerrar(out_read);
        cerrar(out_write);
        cerrar(err_read);
        cerrar(err_write);
        return Err(err);
    }
    // SAFETY: handles recién abiertos, poseídos en exclusiva por estos
    // wrappers RAII a partir de ahora.
    let this = Redirección {
        out_read: unsafe { PipeReadHandle::from_raw(out_read) },
        out_write: unsafe { Handle::from_raw(out_write) },
        err_read: unsafe { PipeReadHandle::from_raw(err_read) },
        err_write: unsafe { Handle::from_raw(err_write) },
        input: unsafe { Handle::from_raw(nul) },
        in_write: None,
    };
    Ok(this)
}

/// Lista de atributos de proceso/hilo que restringe la heredabilidad de
/// handles a los handles listados (Windows Vista+). RAII: libera la lista al
/// perderse de alcance.
struct AttrList {
    buf: Vec<u8>,
}

impl AttrList {
    /// `container`: la identidad y los permisos del contenedor en el que nace el
    /// proceso, si va encerrado (T9, fase 2a). Como `handles`, tiene que seguir viva
    /// hasta después de `CreateProcessW`.
    fn new(
        handles: &mut [HANDLE],
        container: Option<&SECURITY_CAPABILITIES>,
    ) -> Result<Self, ProcessError> {
        debug_assert!(
            !handles.is_empty(),
            "la lista de handles no puede estar vacía"
        );
        let count = 1 + u32::from(container.is_some());
        let mut size = 0usize;
        // SAFETY: primera pasada con lista nula para consultar el tamaño. La
        // API responde FALSE + ERROR_INSUFFICIENT_BUFFER y `size` rellenado.
        let ok = unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), count, 0, &mut size) };
        if ok != FALSE {
            // Éxito inesperado con lista nula: estado desconocido, abortamos
            // la preparación sin crear nada (sin causa Win32 atribuible).
            return Err(ProcessError::PipeSetup);
        }
        let expected = ProcessError::Native {
            api: "InitializeProcThreadAttributeList",
            code: ERROR_INSUFFICIENT_BUFFER,
        };
        let err = win_last_error("InitializeProcThreadAttributeList");
        if err != expected {
            return Err(err);
        }
        if size == 0 {
            return Err(expected);
        }
        let mut buf = vec![0u8; size];
        // SAFETY: `buf` es vivo y del tamaño exacto devuelto; `size` sigue
        // vivo durante la llamada.
        let ok = unsafe {
            InitializeProcThreadAttributeList(buf.as_mut_ptr().cast(), count, 0, &mut size)
        };
        if ok == FALSE {
            return Err(win_last_error("InitializeProcThreadAttributeList"));
        }
        let mut this = Self { buf };
        let list = this.buf.as_mut_ptr().cast::<_>();
        // SAFETY: lista recién inicializada; `handles` es vivo y no se mueve
        // hasta tras la llamada (UpdateProcThreadAttribute guarda punteros a
        // sus elementos, que deben seguir vivos hasta CreateProcessW).
        let ok = unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_mut_ptr().cast(),
                size_of::<HANDLE>() * handles.len(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if ok == FALSE {
            // La lista se libera con el Drop.
            return Err(win_last_error("UpdateProcThreadAttribute"));
        }
        if let Some(container) = container {
            // SAFETY: como arriba; `container` y los SID a los que apunta viven hasta
            // después de CreateProcessW.
            let ok = unsafe {
                UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                    ptr::from_ref(container).cast(),
                    size_of::<SECURITY_CAPABILITIES>(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            };
            if ok == FALSE {
                return Err(win_last_error("UpdateProcThreadAttribute"));
            }
        }
        Ok(this)
    }

    fn get(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buf.as_mut_ptr().cast()
    }
}

impl Drop for AttrList {
    fn drop(&mut self) {
        // SAFETY: la lista fue inicializada con éxito y aún no se ha
        // borrado; este Drop se ejecuta una sola vez.
        unsafe { DeleteProcThreadAttributeList(self.get()) };
    }
}

/// Job Object propio con `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
///
/// Cerrar este objeto (por `Drop`) termina de forma atómica a todos los
/// procesos que contiene, incluidos los descendientes heredados. No es
/// heredable por procesos hijos: se crea sin `SECURITY_ATTRIBUTES`.
pub(crate) struct JobObject {
    handle: Handle,
}

/// Lo que no puede hacer una aplicación encerrada con lo que el usuario tiene delante.
const NOTHING_ON_SCREEN: u32 = JOB_OBJECT_UILIMIT_READCLIPBOARD
    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
    | JOB_OBJECT_UILIMIT_HANDLES
    | JOB_OBJECT_UILIMIT_GLOBALATOMS
    | JOB_OBJECT_UILIMIT_DESKTOP
    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
    | JOB_OBJECT_UILIMIT_EXITWINDOWS;

impl JobObject {
    fn new() -> Result<Self, ProcessError> {
        Self::with_limits(None)
    }

    /// Con `limits`, además de morir con la app: lo que pueden reservar de memoria
    /// entre todos sus procesos, y que uno que falla acabe sin la ventana de Windows
    /// que pregunta qué hacer (T9, fase 2a).
    fn with_limits(limits: Option<&Confinement>) -> Result<Self, ProcessError> {
        #[cfg(test)]
        if consume_fail_point(FailPoint::JobCreate) {
            return Err(ProcessError::Injected("CreateJobObjectW"));
        }
        // SAFETY: ambos parámetros nulos => job anónimo, no heredable, con el
        // descriptor de seguridad por defecto. Devuelve un handle nuevo o el
        // sentinela inválido; no se duplica ninguna posesión.
        let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if is_invalid(raw) {
            return Err(win_last_error("CreateJobObjectW"));
        }
        let mut this = Self {
            // SAFETY: raw acaba de ser abierto por esta llamada y solo este
            // wrapper lo poseerá.
            handle: unsafe { Handle::from_raw(raw) },
        };
        #[cfg(test)]
        if consume_fail_point(FailPoint::JobSet) {
            return Err(ProcessError::Injected("SetInformationJobObject"));
        }
        // Se usa `JobObjectExtendedLimitInformation` y no la clase básica
        // (`JobObjectBasicLimitInformation`): verificado empíricamente en este
        // entorno que el kernel rechaza con ERROR_INVALID_PARAMETER (87)
        // cualquier `LimitFlags` distinto de cero en la clase básica, mientras
        // que la extendida acepta `KILL_ON_JOB_CLOSE` sin problema. La clase
        // extendida es además la recomendada por Microsoft para límites.
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: windows_sys::Win32::System::JobObjects::JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                ..windows_sys::Win32::System::JobObjects::JOBOBJECT_BASIC_LIMIT_INFORMATION::default()
            },
            ..JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default()
        };
        if let Some(limits) = limits {
            info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            if let Some(bytes) = limits.memory_bytes {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
                info.JobMemoryLimit = bytes;
            }
            if let Some(processes) = limits.processes {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
                info.BasicLimitInformation.ActiveProcessLimit = processes;
            }
        }
        // El contenedor protege los archivos y la red, pero no lo que hay en la pantalla:
        // encerrada, seguía pudiendo leer el portapapeles y ver las ventanas de otros.
        if limits.is_some_and(|limits| limits.container.is_some()) {
            let screen = JOBOBJECT_BASIC_UI_RESTRICTIONS {
                UIRestrictionsClass: NOTHING_ON_SCREEN,
            };
            // SAFETY: como abajo.
            let ok = unsafe {
                SetInformationJobObject(
                    this.handle.get(),
                    JobObjectBasicUIRestrictions,
                    ptr::from_ref(&screen).cast(),
                    size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
                )
            };
            if ok == FALSE {
                return Err(win_last_error("SetInformationJobObject"));
            }
        }
        // SAFETY: `&info` apunta a una estructura válida y tamaño-coherente
        // durante toda la llamada; el handle es válido.
        let ok = unsafe {
            SetInformationJobObject(
                this.handle.get(),
                JobObjectExtendedLimitInformation,
                ptr::from_ref(&info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == FALSE {
            let err = win_last_error("SetInformationJobObject");
            this.handle.close_now();
            return Err(err);
        }
        Ok(this)
    }

    fn get(&self) -> HANDLE {
        self.handle.get()
    }

    /// Contadores de E/S del job (todo el árbol): consulta de SOLO LECTURA
    /// al kernel (`QueryInformationJobObject`, clase
    /// `JobObjectBasicAndIoAccountingInformation`, la que incluye
    /// `IO_COUNTERS`). No modifica el job, sus límites ni sus miembros.
    ///
    /// CORRECCIÓN 3 T1.7B: medida del sistema de lo que ESCRIBE/LEE el
    /// árbol de una tarea (p. ej. la descarga de Strata): los contadores
    /// los lleva el kernel, no el hijo, así que miden actividad real
    /// aunque el proceso hable poco por sus conductos.
    fn io_counters(&self) -> Result<JobIoCounters, ProcessError> {
        let mut info = JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION::default();
        // SAFETY: `&mut info` apunta a una estructura válida y
        // tamaño-coherente durante toda la llamada (el tamaño pedido es
        // `size_of` de la misma); el handle es válido y está poseído por
        // este wrapper; `lpReturnLength` nulo está permitido por la API
        // cuando el buffer del llamante es del tamaño de la clase.
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle.get(),
                JobObjectBasicAndIoAccountingInformation,
                ptr::from_mut(&mut info).cast(),
                size_of::<JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION>() as u32,
                ptr::null_mut(),
            )
        };
        if ok == FALSE {
            return Err(win_last_error("QueryInformationJobObject"));
        }
        Ok(JobIoCounters {
            read_bytes: info.IoInfo.ReadTransferCount,
            write_bytes: info.IoInfo.WriteTransferCount,
            read_ops: info.IoInfo.ReadOperationCount,
            write_ops: info.IoInfo.WriteOperationCount,
        })
    }
}

impl JobObject {
    /// Tiempo de procesador que ha gastado todo el árbol desde que nació, también los
    /// que ya acabaron. Consulta de SOLO LECTURA al kernel.
    fn cpu_time(&self) -> Result<Duration, ProcessError> {
        let mut info = JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION::default();
        // SAFETY: como en `io_counters`: estructura viva, con su tamaño real, y un
        // handle que posee `self`.
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle.get(),
                JobObjectBasicAndIoAccountingInformation,
                ptr::from_mut(&mut info).cast(),
                size_of::<JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION>() as u32,
                ptr::null_mut(),
            )
        };
        if ok == FALSE {
            return Err(win_last_error("QueryInformationJobObject"));
        }
        // Windows lo da en unidades de 100 nanosegundos.
        let ticks = info.BasicInfo.TotalUserTime + info.BasicInfo.TotalKernelTime;
        Ok(Duration::from_nanos(
            u64::try_from(ticks).unwrap_or(0).saturating_mul(100),
        ))
    }
}

impl JobObject {
    /// Lo más que ha reservado todo el árbol a la vez. Consulta de SOLO LECTURA al kernel.
    fn peak_memory(&self) -> Result<usize, ProcessError> {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // SAFETY: como en `io_counters`: estructura viva, con su tamaño real, y un
        // handle que posee `self`.
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle.get(),
                JobObjectExtendedLimitInformation,
                ptr::from_mut(&mut info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ptr::null_mut(),
            )
        };
        if ok == FALSE {
            return Err(win_last_error("QueryInformationJobObject"));
        }
        Ok(info.PeakJobMemoryUsed)
    }
}

/// Procesos que caben en la lectura de la lista de un job. Un motor usa unos
/// pocos; si hubiera más, la lectura falla y se declara (no se da una parte
/// por el total).
const MAX_JOB_PROCESSES: usize = 256;

/// `JOBOBJECT_BASIC_PROCESS_ID_LIST` con sitio para [`MAX_JOB_PROCESSES`].
#[repr(C)]
struct JobProcessIdList {
    assigned: u32,
    in_list: u32,
    ids: [usize; MAX_JOB_PROCESSES],
}

impl JobObject {
    /// Identificadores de los procesos vivos del job (todo el árbol).
    /// Consulta de SOLO LECTURA al kernel.
    fn process_ids(&self) -> Result<Vec<u32>, ProcessError> {
        let mut list = JobProcessIdList {
            assigned: 0,
            in_list: 0,
            ids: [0; MAX_JOB_PROCESSES],
        };
        // SAFETY: `list` tiene la misma disposición que
        // `JOBOBJECT_BASIC_PROCESS_ID_LIST` (dos `u32` y la lista), sigue viva
        // durante la llamada y se pasa su tamaño real; el handle lo posee
        // `self`; `lpReturnLength` nulo está permitido.
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle.get(),
                JobObjectBasicProcessIdList,
                ptr::from_mut(&mut list).cast(),
                size_of::<JobProcessIdList>() as u32,
                ptr::null_mut(),
            )
        };
        if ok == FALSE {
            return Err(win_last_error("QueryInformationJobObject"));
        }
        let count = (list.in_list as usize).min(MAX_JOB_PROCESSES);
        Ok(list.ids[..count].iter().map(|id| *id as u32).collect())
    }
}

// SAFETY: igual que `Handle`; cerrar un job desde otro hilo es válido.
unsafe impl Send for JobObject {}
unsafe impl Sync for JobObject {}

/// Contadores de E/S de un Job Object (CORRECCIÓN 3 T1.7B): bytes y
/// operaciones ACUMULADOS desde la creación del job para TODO el árbol de
/// procesos que contiene (`JobObjectBasicAndIoAccountingInformation` →
/// `IO_COUNTERS` del kernel).
///
/// Sirven de reloj de actividad MEDIDA de una tarea: un hijo que descarga
/// avanza los contadores de escritura aunque reporte poco por sus
/// conductos. Nota de medición (declarada en el dominio que los consume):
/// cubren TODO el árbol (otros archivos, registros), no solo el archivo
/// que interesa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JobIoCounters {
    /// Bytes leídos por el árbol (todas las operaciones de lectura).
    pub read_bytes: u64,
    /// Bytes escritos por el árbol (todas las operaciones de escritura).
    pub write_bytes: u64,
    /// Operaciones de lectura completadas.
    pub read_ops: u64,
    /// Operaciones de escritura completadas.
    pub write_ops: u64,
}

/// Handle **duplicado** del Job Object de una ejecución gestionada, válido
/// mientras viva este wrapper (Fase 2.1E.2B).
///
/// Se obtiene con [`OwnedProcess::job_handle`] y sirve exclusivamente para
/// consultar pertenencia ([`JobHandle::contains_process`]): no puede asignar
/// procesos ni modificar límites.
///
/// Interacción con `KILL_ON_JOB_CLOSE`: la duplicación es una segunda
/// referencia al job, así que mientras exista un [`JobHandle`] el cierre del
/// [`OwnedProcess`] no termina el árbol por esa vía (el `TerminateProcess`
/// sobre el proceso principal sí es inmediato). Por eso el único consumidor —
/// la sonda de disponibilidad— lo libera al terminar cada sondeo, acotado por
/// sus timeouts internos: la contención queda garantizada con un retraso como
/// máximo del propio sondeo.
pub struct JobHandle {
    handle: Handle,
}

impl JobHandle {
    /// Consulta de pertenencia tri-estado sobre `pid`:
    /// * `Ok(Some(true))` — el proceso pertenece a este Job Object (él o, lo
    ///   que para la sonda es lo mismo, un descendiente que heredó el job: la
    ///   pertenencia se transmite a todos los hijos).
    /// * `Ok(Some(false))` — el proceso existe y **se demuestra** que no
    ///   pertenece (ocupante externo del puerto).
    /// * `Ok(None)` — el proceso ya no existe (`OpenProcess` respondió
    ///   `ERROR_INVALID_PARAMETER`): desapareció entre la lectura de la tabla
    ///   TCP y esta consulta.
    /// * `Err` — cualquier otro fallo (p. ej. acceso denegado a un proceso de
    ///   otro usuario, error de la API de jobs). Jamás se afirma pertenencia
    ///   sin evidencia, y un fallo nunca se disfraza de «no pertenece»: el
    ///   llamante debe fallar cerrado y puede distinguir el caso en logs.
    ///
    /// Pasos: `OpenProcess` con `PROCESS_QUERY_LIMITED_INFORMATION` (derechos
    /// mínimos de lectura de estado, suficientes para la consulta y sin
    /// capacidad de modificar nada) y `IsProcessInJob` contra el job propio.
    /// El handle del proceso consultado se cierra siempre, en éxito y en
    /// fallo (RAII).
    pub fn contains_process(&self, pid: u32) -> Result<Option<bool>, ProcessError> {
        // SAFETY: derechos limitados de solo lectura; `handle=0` (nada
        // heredable). Si el handle devuelto es válido, pasa a ser poseído
        // inmediatamente por el wrapper `Handle` de abajo, que lo cierra.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if is_invalid(raw) {
            let error = win_last_error("OpenProcess");
            // Un PID que no identifica ningún proceso vivo produce
            // ERROR_INVALID_PARAMETER (87), no ERROR_ACCESS_DENIED: lo
            // reportamos como desaparición (`Ok(None)`), no como fallo.
            if error.windows_error() == Some(ERROR_INVALID_PARAMETER) {
                return Ok(None);
            }
            return Err(error);
        }
        // SAFETY: `raw` acaba de abrirlo esta llamada y nadie más lo posee.
        let process = unsafe { Handle::from_raw(raw) };
        let mut in_job: i32 = 0;
        // SAFETY: ambos handles siguen vivos durante la llamada (el del job
        // lo posee `self`, el del proceso `process`); `&mut in_job` es memoria
        // válida y válida para un `BOOL`.
        let ok = unsafe { IsProcessInJob(process.get(), self.handle.get(), &mut in_job) };
        if ok == FALSE {
            return Err(win_last_error("IsProcessInJob"));
        }
        Ok(Some(in_job != 0))
    }
}

// SAFETY: solo contiene un handle; las consultas usadas son thread-safe.
unsafe impl Send for JobHandle {}
unsafe impl Sync for JobHandle {}

/// Estado de anidación de Job Objects del proceso actual.
///
/// Si la aplicación ya corre dentro de un Job Object (típico en consolas
/// pseudo-terminal o en entornos de pruebas), el job propio debe poder
/// anidarse en él; si el sistema o las directivas locales no lo permiten,
/// lanzar procesos fallará con `ERROR_ACCESS_DENIED` en
/// `CreateJobObjectW`. Solo se informa; las fases siguientes decidirán la
/// política.
#[derive(Debug, Clone, Copy)]
pub struct JobObjectNesting {
    /// `true` si el proceso actual pertenece a un Job Object (o no se pudo
    /// comprobar: se asume el caso pesimista).
    pub nested_in_job: bool,
}

/// Consulta (una sola vez) si el proceso actual está dentro de un Job Object.
pub fn job_nesting() -> &'static JobObjectNesting {
    static NESTING: OnceLock<JobObjectNesting> = OnceLock::new();
    NESTING.get_or_init(|| {
        let mut in_job: i32 = 0;
        // SAFETY: `GetCurrentProcess()` devuelve el pseudo-handle del proceso
        // actual (siempre válido, nunca se cierra); `lpjob` nulo pregunta por
        // «cualquier job»; `&mut in_job` es un BOOL vivo durante la llamada.
        let ok = unsafe { IsProcessInJob(GetCurrentProcess(), ptr::null_mut(), &mut in_job) };
        if ok == FALSE {
            // Error inesperado: conservador, asumimos que sí estamos en un job.
            JobObjectNesting {
                nested_in_job: true,
            }
        } else {
            JobObjectNesting {
                nested_in_job: in_job != 0,
            }
        }
    })
}

/// Pide al kernel la tabla TCP-IPv4 del sistema y devuelve los PIDs dueños de
/// un socket en escucha (`LISTEN`) sobre `port` (Fase 2.1E.2B).
///
/// Uso: comprobación de disponibilidad de puerto antes de un arranque y
/// verificación de titularidad del puerto por la sonda de disponibilidad. Es
/// **solo lectura** de una tabla del kernel: no abre sockets, no se conecta a
/// nadie y nunca termina ni modifica proceso alguno.
///
/// Dos hechos importantes:
/// - La tabla es IPv4. Los motores de esta app escuchan siempre en
///   `127.0.0.1` (el host lo fija `config::build_args`), así que sus sockets
///   aparecen aquí; un ocupante en otra familia se manifestará como fallo de
///   escucha del hijo, que la sonda nunca acepta como «listo».
/// - Con un proceso ajeno en otro usuario/sesión es posible que su PID no se
///   publique (el kernel solo entrega el dueño a quien tiene derechos). Por
///   eso el llamante no puede usar un vector vacío como garantía absoluta: la
///   sonda sigue verificando además la identidad del servicio y la
///   titularidad sobre el PID gestionado.
pub fn tcp_listen_pids(port: u16) -> Result<Vec<u32>, ProcessError> {
    // Tamaño inicial amplio y real: evita el paso de sondeo en la práctica y
    // limita el coste (200 filas ≈ 6,7 KiB).
    const MAX_ROWS: usize = 65_536;
    let mut capacity_rows: usize = 200;
    // Reintentos máximos por `ERROR_INSUFFICIENT_BUFFER` sin crecer (cambios
    // de tamaño entre llamadas): acota el bucle por construcción.
    let mut retries: u32 = 0;
    loop {
        let row_size = size_of::<MIB_TCPROW2>();
        // El buffer debe alojar la cabecera (`dwNumEntries`) + filas.
        let mut buffer = vec![0u8; size_of::<MIB_TCPTABLE2>() + row_size * capacity_rows];
        let mut size_bytes = buffer.len() as u32;
        // SAFETY: `buffer` es memoria viva y mutable de `size_bytes` bytes;
        // `GetTcpTable2` escribe ahí una `MIB_TCPTABLE2` con capacidad para
        // `capacity_rows` filas (cabecera + filas contiguas, alineada a u32).
        let status = unsafe {
            GetTcpTable2(
                buffer.as_mut_ptr().cast::<MIB_TCPTABLE2>(),
                &mut size_bytes,
                TRUE,
            )
        };
        if status == NO_ERROR {
            // La llamada rellenó la tabla: reinterpretamos la cabecera dentro
            // del mismo buffer vivo.
            // SAFETY: `GetTcpTable2` con NO_ERROR garantiza una cabecera
            // válida de `buffer`.
            let table = unsafe { &*(buffer.as_ptr().cast::<MIB_TCPTABLE2>()) };
            let entries = table.dwNumEntries as usize;
            // Cota dura contra un valor disparatado del kernel: las filas que
            // seguimos no pueden exceder la capacidad real del buffer. La
            // matriz inline `table` es `[MIB_TCPROW2; 1]`; slicing hasta
            // `entries` sigue dentro de `buffer` tras acotar.
            let capacity_rows_actual = (buffer.len() - size_of::<MIB_TCPTABLE2>()) / row_size + 1;
            let entries = entries.min(capacity_rows_actual);
            // SAFETY: filas contiguas tras la cabecera, dentro del buffer
            // vivo y dentro del límite calculado.
            let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), entries) };
            let mut pids = Vec::new();
            for row in rows {
                // `dwState` es u32 en windows-sys 0.61; la constante llega
                // como i32. Puerto local en orden de red (big-endian) en los
                // 16 bits bajos: `swap_bytes` lo traduce al orden local.
                if row.dwState == MIB_TCP_STATE_LISTEN as u32
                    && (row.dwLocalPort as u16).swap_bytes() == port
                {
                    pids.push(row.dwOwningPid);
                }
            }
            pids.sort_unstable();
            pids.dedup();
            return Ok(pids);
        }
        if status == ERROR_INSUFFICIENT_BUFFER {
            // `size_bytes` trae el tamaño necesario: pedimos el exacto más un
            // margen corto para cambios entre las dos llamadas.
            let needed_rows =
                (size_bytes as usize - size_of::<MIB_TCPTABLE2>()).div_ceil(row_size) + 8;
            if needed_rows > MAX_ROWS {
                return Err(ProcessError::Native {
                    api: "GetTcpTable2",
                    code: ERROR_INSUFFICIENT_BUFFER,
                });
            }
            if needed_rows > capacity_rows {
                capacity_rows = needed_rows;
            } else {
                retries += 1;
                if retries > 3 {
                    return Err(ProcessError::Native {
                        api: "GetTcpTable2",
                        code: ERROR_INSUFFICIENT_BUFFER,
                    });
                }
            }
            continue;
        }
        return Err(win_last_error("GetTcpTable2"));
    }
}

/// Una capacidad de un contenedor cuenta solo si va encendida (`winnt.h`).
const SE_GROUP_ENABLED: u32 = 0x4;

/// Un identificador de seguridad de Windows (SID), copiado en memoria propia.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Sid(Vec<u32>);

impl Sid {
    /// Copia uno que ha dado Windows; `None` si no se puede.
    ///
    /// SAFETY: `raw` tiene que apuntar a un SID válido durante la llamada.
    pub(crate) unsafe fn copy(raw: PSID) -> Option<Self> {
        // SAFETY: el SID es válido, como exige esta función.
        let length = unsafe { GetLengthSid(raw) };
        // De cuatro en cuatro bytes: es la alineación que pide.
        let mut own = vec![0u32; (length as usize).div_ceil(4)];
        // SAFETY: `own` es memoria propia de al menos `length` bytes.
        (unsafe { CopySid(length, own.as_mut_ptr().cast(), raw) } != 0).then_some(Self(own))
    }

    pub(crate) fn as_ptr(&self) -> PSID {
        self.0.as_ptr().cast_mut().cast()
    }
}

/// El contenedor de Windows (AppContainer) en el que nace un proceso: quién es y qué
/// se le permite además de sus carpetas. Lo prepara `apps/cage.rs`.
#[derive(Clone)]
pub(crate) struct Container {
    pub sid: Sid,
    pub capabilities: Vec<Sid>,
}

/// Lo que limita a un proceso lanzado con [`spawn_confined`] (T9, fase 2a).
#[derive(Clone, Default)]
pub(crate) struct Confinement {
    /// Memoria que pueden reservar entre él y los que abra.
    pub memory_bytes: Option<usize>,
    /// Procesos que puede haber a la vez, contándolo a él.
    pub processes: Option<u32>,
    /// `None` = suelto, con los permisos del usuario.
    pub container: Option<Container>,
}

/// Opciones de lanzamiento de un proceso propio.
#[derive(Debug, Clone, Default)]
pub struct SpawnOptions {
    /// Ejecutable a lanzar. Debe ser una ruta absoluta y válida en UTF-16.
    pub program: PathBuf,
    /// Argumentos, en la forma ya resuelta por
    /// [`crate::engines::config::join_command_line`]; nunca se interpretan
    /// mediante un shell.
    pub args: Vec<String>,
    /// Directorio de trabajo del hijo, si se desea distinto del actual. Debe
    /// ser absoluto.
    pub working_dir: Option<PathBuf>,
    /// Si es `true`, el hijo no recibirá consola propia (`CREATE_NO_WINDOW`).
    /// Una app Tauri siempre quiere lanzar motores sin ventana de consola.
    pub hide_window: bool,
    /// Entorno del hijo (T1.5B): `None` = el hijo HEREDA el entorno del
    /// padre (comportamiento histórico: el supervisor de motores lo usa tal
    /// cual); `Some(entries)` = entorno EXACTO dado como pares
    /// `(nombre, valor)` —el bloque se construye en el formato UTF-16 de
    /// doble terminación NUL que exige `CreateProcessW` (`lpEnvironment`)—,
    /// sin mezclar con el del padre. La preparación del entorno Python
    /// (T1.5B) lo usa para entregar un entorno SANEADO (sin
    /// `PYTHONHOME`/`PYTHONPATH`/`PYTHONSTARTUP`/`PIP_*`/`VIRTUAL_ENV`
    /// heredados y con `PYTHONNOUSERSITE=1` fijado): la política la fija el
    /// llamante; la capa solo transporta el bloque.
    pub env: Option<Vec<(String, String)>>,
}

impl SpawnOptions {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            ..Self::default()
        }
    }
}

/// Proceso propio creado por [`spawn`] y poseído por este objeto.
///
/// La posesión es la única vía para gestionar el proceso: no hay constructor
/// público que acepte un PID ajeno. Al perderse de alcance este objeto se
/// termina el proceso (código [`TERMINATE_EXIT_CODE`]) y se cierra su job,
/// lo que elimina también a todos sus descendientes heredados.
pub struct OwnedProcess {
    pid: u32,
    job: JobObject,
    process: Handle,
    thread: Handle,
}

// SAFETY: los campos solo contienen handles (enteros nucleares) y un u32;
// todas las operaciones usadas (esperar, terminar, cerrar) son thread-safe.
unsafe impl Send for OwnedProcess {}
unsafe impl Sync for OwnedProcess {}

impl std::fmt::Debug for OwnedProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnedProcess")
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

impl OwnedProcess {
    /// Identificador de proceso del hijo poseído.
    pub fn process_id(&self) -> u32 {
        self.pid
    }

    /// Duplica el handle del Job Object que contiene a este proceso y a sus
    /// descendientes, para consultas de pertenencia (Fase 2.1E.2B).
    ///
    /// El job original sigue poseído por `self`: la duplicación es una
    /// segunda referencia, no una transferencia. Mientras viva el duplicado, el
    /// cierre de `self` retrasa acotadamente el kill del árbol por
    /// `KILL_ON_JOB_CLOSE` (ver [`JobHandle`]); el llamante debe liberarlo en
    /// cuanto termine su comprobación.
    pub(crate) fn job_handle(&self) -> Result<JobHandle, ProcessError> {
        let mut raw: HANDLE = ptr::null_mut();
        // SAFETY: ambos handles de origen son válidos y poseídos por `self`
        // (pseudo-handle del proceso actual + job); `&mut raw` es memoria
        // válida; `DUPLICATE_SAME_ACCESS` no pide derechos nuevos, así que no
        // puede fallar por desemejora de permisos. Si la llamada tiene éxito,
        // `raw` es un handle nuevo poseído en exclusiva por el `JobHandle`
        // devuelto.
        let ok = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                self.job.get(),
                GetCurrentProcess(),
                &mut raw,
                0,
                FALSE,
                DUPLICATE_SAME_ACCESS,
            )
        };
        if ok == FALSE {
            return Err(win_last_error("DuplicateHandle"));
        }
        // SAFETY: `raw` acaba de duplicarse en esta llamada y nadie más lo
        // posee.
        Ok(JobHandle {
            handle: unsafe { Handle::from_raw(raw) },
        })
    }

    /// Contadores de E/S del Job Object que contiene a este proceso y a sus
    /// descendientes (CORRECCIÓN 3 T1.7B): bytes LEÍDOS/ESCRITOS acumulados
    /// medidos por el kernel para todo el árbol desde el lanzamiento.
    ///
    /// Solo lectura: no modifica el job ni a sus miembros. A diferencia de
    /// [`OwnedProcess::job_handle`], NO duplica el handle (la duplicación
    /// alargaría la vida del job con `KILL_ON_JOB_CLOSE`): la consulta se
    /// hace sobre el handle poseído por `self`.
    pub fn job_io_counters(&self) -> Result<JobIoCounters, ProcessError> {
        self.job.io_counters()
    }

    /// Tiempo de procesador que ha gastado con todos los que haya abierto (T9, fase
    /// 2a). Como [`OwnedProcess::job_io_counters`], no duplica el handle.
    pub fn job_cpu_time(&self) -> Result<Duration, ProcessError> {
        self.job.cpu_time()
    }

    /// Lo más que ha llegado a reservar con todos los que haya abierto (T13). Como
    /// [`OwnedProcess::job_io_counters`], no duplica el handle.
    pub fn job_peak_memory(&self) -> Result<usize, ProcessError> {
        self.job.peak_memory()
    }

    /// Procesos vivos del Job Object (este y sus descendientes; T6). Como
    /// [`OwnedProcess::job_io_counters`], no duplica el handle.
    pub fn job_process_ids(&self) -> Result<Vec<u32>, ProcessError> {
        self.job.process_ids()
    }

    /// Estado del proceso: `true` mientras sigue vivo.
    ///
    /// Ambigüedad conocida y aceptada: si un proceso terminara con el código
    /// 259 (`STILL_ACTIVE`) se reportaría como vivo. Nuestra política de
    /// terminación nunca usa 259 y los auxiliares propios tampoco.
    pub fn is_running(&self) -> Result<bool, ProcessError> {
        Ok(raw_exit_code(self.process.get())? == STILL_ACTIVE)
    }

    /// Espera hasta `timeout` la terminación voluntaria del proceso.
    /// Devuelve su código de salida o `None` si sigue vivo tras el plazo.
    pub fn wait(&self, timeout: Duration) -> Result<Option<u32>, ProcessError> {
        match wait_object(self.process.get(), timeout)? {
            true => Ok(Some(raw_exit_code(self.process.get())?)),
            false => Ok(None),
        }
    }

    /// Termina de forma inmediata el proceso con [`TERMINATE_EXIT_CODE`].
    ///
    /// La terminación no es cooperativo: puede interrumpir escritura de
    /// ficheros del motor. Solo debe usarse tras un apagado cooperativo o al
    /// descartar procesos que no pueden haber dejado estado (en la fase 2.1D
    /// completa, el patrón «apagar con cortesía, luego esto» vivirá en la
    /// máquina de estados).
    pub fn terminate(&self) -> Result<(), ProcessError> {
        // SAFETY: el handle del proceso es válido y poseído por este objeto.
        let ok = unsafe { TerminateProcess(self.process.get(), TERMINATE_EXIT_CODE) };
        if ok == FALSE {
            return Err(win_last_error("TerminateProcess"));
        }
        // Espera acotada para que el estado sea coherente al volver al
        // llamante; el job se encargará de los descendientes si hiciera falta.
        // No se propaga un tiempo de espera agotado: el cierre del job en el
        // Drop es la red de seguridad.
        let _ = wait_object(self.process.get(), Duration::from_secs(5));
        Ok(())
    }

    /// Construcción interna: solo [`spawn`] puede poseer un proceso.
    ///
    /// SAFETY: `process` y `thread` deben ser handles abiertos por
    /// `CreateProcessW` para `pid`, poseídos en exclusiva por este objeto.
    unsafe fn from_parts(pid: u32, job: JobObject, process: Handle, thread: Handle) -> Self {
        Self {
            pid,
            job,
            process,
            thread,
        }
    }
}

impl Drop for OwnedProcess {
    fn drop(&mut self) {
        // Limpieza de emergencia acotada: primero terminamos al proceso (si
        // sigue vivo), luego cerramos sus handles, y por último el job —al
        // caer la última referencia del job el sistema termina a cualquier
        // miembro restante (KillOnJobClose), incluidos descendientes heredados.
        // Nunca se usa TerminateJobObject: con KillOnJobClose el resultado es
        // el mismo y dependemos de una sola garantía del sistema.
        // SAFETY: cerramos una única vez, mediante close_now, los handles que
        // este objeto poseía en exclusiva.
        unsafe {
            TerminateProcess(self.process.get(), TERMINATE_EXIT_CODE);
        }
        self.thread.close_now();
        self.process.close_now();
        // `self.job` se cierra con su Drop de campo: kill de la árbol.
    }
}

/// Lee el código de salida actual de un proceso (o [`STILL_ACTIVE`]).
///
/// Envuelve la llamada `unsafe`:
///
/// SAFETY: `process` es un handle de proceso válido mantenido vivo por el
/// [`OwnedProcess`] (o por el llamante de error), y `&mut code` está vivo
/// durante la llamada.
fn raw_exit_code(process: HANDLE) -> Result<u32, ProcessError> {
    let mut code = 0u32;
    let ok = unsafe { GetExitCodeProcess(process, &mut code) };
    if ok == FALSE {
        return Err(win_last_error("GetExitCodeProcess"));
    }
    Ok(code)
}

/// Espera hasta `timeout` la señalización de un handle. `true` = signaled.
///
/// Envuelve la llamada `unsafe`:
///
/// SAFETY: `handle` es un handle de sincronización válido durante la llamada
/// (perteneciente al [`OwnedProcess`] que invoca).
fn wait_object(handle: HANDLE, timeout: Duration) -> Result<bool, ProcessError> {
    let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
    // millis queda acotado (nunca INFINITE): ninguna espera nativa es infinita.
    let result = unsafe { WaitForSingleObject(handle, millis) };
    match result {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        // WAIT_FAILED u otro valor inesperado: last-error explica el motivo.
        WAIT_FAILED | _ => Err(win_last_error("WaitForSingleObject")),
    }
}

/// Construye un buffer UTF-16 terminado en NUL a partir de texto UTF-8.
fn to_wide(text: &str) -> Result<Vec<u16>, ProcessError> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    if wide.contains(&0) {
        return Err(ProcessError::InvalidUnicode);
    }
    wide.push(0);
    Ok(wide)
}

/// Construye el bloque de entorno del hijo (`lpEnvironment` de
/// `CreateProcessW`): pares `NOMBRE=valor\0` en UTF-16, cerrados con un NUL
/// adicional (doble terminación: el formato que exige la API). Se rechaza
/// cualquier NUL, el nombre vacío o un `=` dentro del nombre (el formato de
/// par no quedaría sin ambigüedad). T1.5B: la preparación del entorno Python
/// entrega un entorno SANEADO con este mecanismo.
fn to_env_block(entries: &[(String, String)]) -> Result<Vec<u16>, ProcessError> {
    let mut block: Vec<u16> = Vec::new();
    for (name, value) in entries {
        if name.is_empty() || name.contains('\0') || name.contains('=') {
            // Nombre inválido (p. ej. las variables ocultas de Windows `=C:`):
            // se declara QUÉ parte se rechazó (el entorno) y qué variable.
            return Err(ProcessError::InvalidEnvironment(name.clone()));
        }
        if value.contains('\0') {
            return Err(ProcessError::InvalidEnvironment(name.clone()));
        }
        block.extend(name.encode_utf16());
        block.push('=' as u16);
        block.extend(value.encode_utf16());
        block.push(0);
    }
    // Doble terminación: la cadena vacía que cierra el bloque.
    block.push(0);
    Ok(block)
}

/// Construye un buffer UTF-16 terminado en NUL a partir de una `OsStr`.
fn to_wide_os(text: &OsStr) -> Result<Vec<u16>, ProcessError> {
    let mut wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(ProcessError::InvalidUnicode);
    }
    wide.push(0);
    Ok(wide)
}

/// Rechaza rutas que no sean absolutas o que contengan NULes interiores.
fn validate_path(path: &PathBuf) -> Result<(), ProcessError> {
    if path.to_str().is_none() {
        return Err(ProcessError::InvalidUnicode);
    }
    if path.as_os_str().to_str().is_some_and(|s| s.contains('\0')) {
        return Err(ProcessError::InvalidUnicode);
    }
    if !path.is_absolute() {
        return Err(ProcessError::InvalidExePath(path.clone()));
    }
    Ok(())
}

/// Cierra los handles que `CreateProcessW` entregó y, si el proceso aún está
/// vivo (suspendido o en marcha), lo termina antes de cerrarlos.
///
/// Solo se usa en rutas de error, inmediatamente después de un
/// `CreateProcessW` exitoso cuyo resultado aún no está poseído por ningún
/// wrapper.
///
/// SAFETY: `pi` debe contener los handles recién abiertos por
/// `CreateProcessW`, sin ningún otro dueño.
unsafe fn cleanup_created(pi: &PROCESS_INFORMATION) {
    if !is_invalid(pi.hProcess) {
        // Terminar un hilo suspendido descarta sus APCs pendientes: el
        // proceso muere sin haber ejecutado instrucción del candidato.
        unsafe { TerminateProcess(pi.hProcess, TERMINATE_EXIT_CODE) };
    }
    if !is_invalid(pi.hThread) {
        unsafe { CloseHandle(pi.hThread) };
    }
    if !is_invalid(pi.hProcess) {
        unsafe { CloseHandle(pi.hProcess) };
    }
}

/// Lanza un proceso bajo nuestro control exclusivo.
///
/// Garantías:
/// - el proceso nace suspendido y queda asignado al Job Object propio (con
///   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) **antes** de reanudarse;
/// - si la asignación o la reanudación fallan, se limpia exclusivamente al
///   proceso recién creado (terminar + cerrar sus handles) y se cierra el job;
///   ningún otro proceso puede ser tocado;
/// - no se heredan handles ni se intermedia un shell.
///
/// Ventana de riesgo (no resuelta, ver docs de `mod`): entre la creación
/// suspendida y la asignación al job, un cierre abrupto del padre dejaría un
/// candidato suspendido huérfano. No hay API que haga ambas atómicas.
pub fn spawn(options: SpawnOptions) -> Result<OwnedProcess, ProcessError> {
    // 1. Validación estricta de rutas y argumentos antes de tocar la API.
    validate_path(&options.program)?;
    for arg in &options.args {
        if arg.contains('\0') {
            return Err(ProcessError::InvalidUnicode);
        }
    }
    if let Some(working_dir) = &options.working_dir {
        validate_path(working_dir)
            .map_err(|_| ProcessError::InvalidWorkingDir(working_dir.clone()))?;
    }

    // 2. Buffers UTF-16 terminados en NUL, vivos hasta tras CreateProcessW.
    //    La línea de órdenes se construye con el mismo formateador validado
    //    para CommandLineToArgvW (config::join_command_line), que es el
    //    analizador que usa CreateProcessW para lpCommandLine.
    let exe_wide = to_wide_os(options.program.as_os_str())?;
    let command_line = join_command_line(&options.program, &options.args);
    let mut command_line_wide = to_wide(&command_line)?;
    let working_dir_wide = options
        .working_dir
        .as_ref()
        .map(|path| to_wide_os(path.as_os_str()))
        .transpose()?;
    // T1.5B: entorno del hijo (Some = bloque exacto saneado; None = heredado).
    let env_block = match &options.env {
        Some(entries) => Some(to_env_block(entries)?),
        None => None,
    };

    // 3. Job Object propio, ANTES que ningún proceso.
    let job = JobObject::new()?;

    // 4. CreateProcessW suspendido.
    //    `CREATE_UNICODE_ENVIRONMENT` es OBLIGATORIO cuando se pasa un bloque
    //    de entorno personalizado (`options.env`): le declara a
    //    `CreateProcessW` que `lpEnvironment` es UTF-16. Sin él la llamada
    //    falla con `ERROR_INVALID_PARAMETER` (87) —comprobado en la capa de
    //    tarea—; con entorno heredado (`None`) no hay bloque que declarar y
    //    no se fija.
    let flags = CREATE_SUSPENDED
        | if options.env.is_some() {
            CREATE_UNICODE_ENVIRONMENT
        } else {
            0
        }
        | if options.hide_window {
            CREATE_NO_WINDOW
        } else {
            0
        };
    let mut si = STARTUPINFOW::default();
    si.cb = size_of::<STARTUPINFOW>() as u32;
    // El resto de campos quedan cero: sin ventana explícita ni redirecciones.
    let mut pi = PROCESS_INFORMATION::default();

    // SAFETY:
    // - `exe_wide`/`command_line_wide`/`working_dir_wide`/`env_block` son
    //   UTF-16 válidos, terminados en NUL, vivos durante toda la llamada;
    //   `command_line_wide` es mutable (lpCommandLine) como exige la API.
    // - `lpApplicationName` explícito y absoluto: no se busca en PATH.
    // - `bInheritHandles = FALSE`: el hijo no recibe ningún handle nuestro.
    // - atributos de seguridad nulos (sin heredabilidad); `lpEnvironment`:
    //   `None` = entorno heredado del padre; `Some` = bloque exacto (T1.5B).
    let created = unsafe {
        CreateProcessW(
            exe_wide.as_ptr(),
            command_line_wide.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            FALSE,
            flags,
            env_block
                .as_ref()
                .map_or(ptr::null(), |wide| wide.as_ptr() as *const std::ffi::c_void),
            working_dir_wide
                .as_ref()
                .map_or(ptr::null(), |wide| wide.as_ptr()),
            &si,
            &mut pi,
        )
    };
    if created == FALSE {
        let code = unsafe { GetLastError() };
        // ERROR_FILE_NOT_FOUND (2) es el caso habitual de ejecutable que no
        // existe; ERROR_PATH_NOT_FOUND (3) puede deberse también a una carpeta
        // de trabajo inexistente, así que no se traduce a "no existe".
        return Err(match code {
            ERROR_FILE_NOT_FOUND => ProcessError::ExecutableNotFound,
            _ => ProcessError::Native {
                api: "CreateProcessW",
                code,
            },
        });
    }
    // Desde aquí el sistema nos dio dos handles nuevos: toda salida posterior
    // DEBE cerrarlos (y terminando primero al candidato si ya no va a vivir).

    // 5. Asignación al job (aún suspendido).
    #[cfg(test)]
    if consume_fail_point(FailPoint::JobAssign) {
        // SAFETY: handles recién abiertos, únicos dueños.
        unsafe { cleanup_created(&pi) };
        return Err(ProcessError::Injected("AssignProcessToJobObject"));
    }
    // SAFETY: ambos handles son válidos (job vivo, proceso recién creado).
    let assigned = unsafe { AssignProcessToJobObject(job.get(), pi.hProcess) };
    if assigned == FALSE {
        let err = win_last_error("AssignProcessToJobObject");
        // SAFETY: handles recién abiertos, únicos dueños.
        unsafe { cleanup_created(&pi) };
        return Err(err);
    }

    // 6. Reanudación, ya contenido.
    #[cfg(test)]
    if consume_fail_point(FailPoint::JobResume) {
        // SAFETY: handles recién abiertos, únicos dueños.
        unsafe { cleanup_created(&pi) };
        return Err(ProcessError::Injected("ResumeThread"));
    }
    // SAFETY: hThread es un handle de hilo recién creado, suspendido 1 nivel.
    let resumed = unsafe { ResumeThread(pi.hThread) };
    if resumed == u32::MAX {
        let err = win_last_error("ResumeThread");
        // SAFETY: handles recién abiertos, únicos dueños.
        unsafe { cleanup_created(&pi) };
        return Err(err);
    }

    Ok(unsafe {
        // SAFETY: hProcess/hThread fueron abiertos por CreateProcessW para el
        // pid indicado y este objeto pasa a ser su único dueño.
        OwnedProcess::from_parts(
            pi.dwProcessId,
            job,
            Handle::from_raw(pi.hProcess),
            Handle::from_raw(pi.hThread),
        )
    })
}

/// Lanza un proceso propio con stdout y stderr capturados en conductos
/// anónimos independientes (Fase 2.1D.3A).
///
/// Garantías adicionales frente a [`spawn`]:
/// - stdout y stderr del hijo van cada uno a un pipe distinto; el lector es
///   exclusivo de esta aplicación mediante [`LogPipes`] (contrato de propiedad:
///   `PipeReadHandle` no puede construirse desde fuera de este módulo, así que
///   la captura nunca puede aplicarse a un proceso externo);
/// - el hijo solo puede heredar los tres handles listados en
///   `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` (extremos de escritura y NUL): ningún
///   otro handle nuestro puede pasarle, aunque en el futuro alguien marque uno
///   como heredable;
/// - nuestras copias de los extremos de escritura y del NUL se cierran
///   inmediatamente después de `CreateProcessW` (éxito o fallo), de modo que
///   el EOF del lado de lectura depende solo de la vida del hijo;
/// - si la asignación al job o la reanudación fallan, se limpia igual que en
///   [`spawn`] (terminar al candidato suspendido + cerrar sus handles + job
///   por RAII) y los conductos se cierran con sus wrappers: no queda ningún
///   recurso vivo ni proceso lanzado;
/// - `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` sigue activo: el job se crea antes
///   que nada y contiene al hijo antes de reanudarlo.
///
/// La lectura de los conductos se hace con [`PipeReadHandle::read_available`]
/// (no bloqueante) o [`PipeReadHandle::read_blocking`] (hilos lectores
/// dedicados, nunca bajo mutex).
pub fn spawn_captured(options: SpawnOptions) -> Result<SpawnedProcess, ProcessError> {
    let (process, pipes, _) = launch(options, None)?;
    Ok(SpawnedProcess { process, pipes })
}

/// Un proceso propio al que se le puede escribir (T9, fase 2a).
pub struct ConfinedProcess {
    pub process: OwnedProcess,
    pub stdin: PipeWriteHandle,
    pub pipes: LogPipes,
}

/// [`spawn_captured`], además con entrada propia y con los límites que se le den: tope
/// de memoria y contenedor (T9, fase 2a). Es como arranca una aplicación.
///
/// Si no se puede poner alguno de los límites, no arranca: nunca se queda sin ellos.
pub(crate) fn spawn_confined(
    options: SpawnOptions,
    confinement: &Confinement,
) -> Result<ConfinedProcess, ProcessError> {
    let (process, pipes, stdin) = launch(options, Some(confinement))?;
    Ok(ConfinedProcess {
        process,
        stdin: stdin.ok_or(ProcessError::PipeSetup)?,
        pipes,
    })
}

/// Lo común de [`spawn_captured`] y [`spawn_confined`]. Sin `confinement`, el stdin
/// del hijo es NUL y no hay más límite que morir con la app.
fn launch(
    options: SpawnOptions,
    confinement: Option<&Confinement>,
) -> Result<(OwnedProcess, LogPipes, Option<PipeWriteHandle>), ProcessError> {
    // 1. Validación estricta idéntica a `spawn`.
    validate_path(&options.program)?;
    for arg in &options.args {
        if arg.contains('\0') {
            return Err(ProcessError::InvalidUnicode);
        }
    }
    if let Some(working_dir) = &options.working_dir {
        validate_path(working_dir)
            .map_err(|_| ProcessError::InvalidWorkingDir(working_dir.clone()))?;
    }

    // 2. Buffers UTF-16 terminados en NUL (mismo formateador validado).
    let exe_wide = to_wide_os(options.program.as_os_str())?;
    let command_line = join_command_line(&options.program, &options.args);
    let mut command_line_wide = to_wide(&command_line)?;
    let working_dir_wide = options
        .working_dir
        .as_ref()
        .map(|path| to_wide_os(path.as_os_str()))
        .transpose()?;
    // T1.5B: entorno del hijo (Some = bloque exacto saneado; None = heredado).
    let env_block = match &options.env {
        Some(entries) => Some(to_env_block(entries)?),
        None => None,
    };

    // 3. Job Object propio, ANTES que ningún proceso (misma red de seguridad).
    let job = JobObject::with_limits(confinement)?;

    // 4. Conductos de redirección: si esto falla, todavía no hay proceso.
    let mut red = crear_redirección(confinement.is_some())?;

    // 5. Lista de atributos que limita la heredabilidad a los tres handles de
    //    la redirección y, si va encerrado, dice en qué contenedor nace. `attrs`,
    //    `list_handles` y `security` deben seguir vivos durante CreateProcessW (la
    //    lista guarda punteros a los elementos).
    let mut list_handles = [red.input.get(), red.out_write.get(), red.err_write.get()];
    let container = confinement.and_then(|limits| limits.container.as_ref());
    let mut capabilities: Vec<SID_AND_ATTRIBUTES> = container
        .into_iter()
        .flat_map(|container| &container.capabilities)
        .map(|sid| SID_AND_ATTRIBUTES {
            Sid: sid.as_ptr(),
            Attributes: SE_GROUP_ENABLED,
        })
        .collect();
    let security = container.map(|container| SECURITY_CAPABILITIES {
        AppContainerSid: container.sid.as_ptr(),
        Capabilities: if capabilities.is_empty() {
            ptr::null_mut()
        } else {
            capabilities.as_mut_ptr()
        },
        CapabilityCount: capabilities.len() as u32,
        Reserved: 0,
    });
    let mut attrs = AttrList::new(&mut list_handles, security.as_ref())?;
    // Encerrada, además nace donde no se ve la pantalla y sin poder llegar a ella.
    let desktop = container.map(|_| offstage::desktop()).transpose()?;
    let token = container.map(|_| offstage::token()).transpose()?;
    let mut siex = STARTUPINFOEXW::default();
    if let Some(desktop) = desktop {
        siex.StartupInfo.lpDesktop = desktop.as_ptr().cast_mut();
    }
    siex.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    siex.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    siex.StartupInfo.hStdInput = red.input.get();
    siex.StartupInfo.hStdOutput = red.out_write.get();
    siex.StartupInfo.hStdError = red.err_write.get();
    siex.lpAttributeList = attrs.get();

    // 6. CreateProcessW suspendido, con STARTUPINFOEXW y handle list.
    //    `CREATE_UNICODE_ENVIRONMENT` al pasar un bloque de entorno
    //    personalizado: mismo requisito que en `spawn` (sin él,
    //    `CreateProcessW` rechaza `lpEnvironment` con
    //    `ERROR_INVALID_PARAMETER`/87).
    let flags = CREATE_SUSPENDED
        | EXTENDED_STARTUPINFO_PRESENT
        | if options.env.is_some() {
            CREATE_UNICODE_ENVIRONMENT
        } else {
            0
        }
        | if options.hide_window {
            CREATE_NO_WINDOW
        } else {
            0
        };
    let mut pi = PROCESS_INFORMATION::default();

    // SAFETY:
    // - `token` es el de este proceso con menos permisos: por eso no hace falta
    //   ningún privilegio para usarlo.
    // - `exe_wide`/`command_line_wide`/`working_dir_wide`/`env_block` son
    //   UTF-16 válidos, terminados en NUL y vivos durante la llamada;
    //   `command_line_wide` es mutable (lpCommandLine) como exige la API.
    // - `lpStartupinfo` apunta a un STARTUPINFOEXW vivo cuyo `cb` declara el
    //   tamaño de STARTUPINFOEXW y cuyo `lpAttributeList` apunta a la lista
    //   recién inicializada y todavía viva (`attrs`).
    // - `bInheritHandles = TRUE` con `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`: la
    //   heredabilidad queda RESTRINGIDA a los tres handles listados.
    // - `lpApplicationName` explícito y absoluto; `lpEnvironment`: `None` =
    //   entorno heredado del padre, `Some` = bloque exacto (T1.5B); sin
    //   atributos de seguridad adicionales.
    let created = unsafe {
        let (exe, line) = (exe_wide.as_ptr(), command_line_wide.as_mut_ptr());
        let env = env_block
            .as_ref()
            .map_or(ptr::null(), |wide| wide.as_ptr() as *const std::ffi::c_void);
        let folder = working_dir_wide
            .as_ref()
            .map_or(ptr::null(), |wide| wide.as_ptr());
        let (none, info) = (ptr::null(), ptr::from_ref(&siex).cast());
        match &token {
            Some(token) => CreateProcessAsUserW(
                token.get(),
                exe,
                line,
                none,
                none,
                TRUE,
                flags,
                env,
                folder,
                info,
                &mut pi,
            ),
            None => CreateProcessW(
                exe, line, none, none, TRUE, flags, env, folder, info, &mut pi,
            ),
        }
    };
    // 7. Sea cual sea el resultado, desheredamos y cerramos YA nuestras
    //    copias de los extremos que son del hijo (los de escritura y su
    //    entrada): el hijo (si nació) ya tiene las suyas, y desde aquí el EOF
    //    del lector solo depende del hijo. Se deshereda primero porque hasta aquí los handles listados
    //    debían permanecer heredables.
    let desheredado = red.desheredar();
    red.out_write.close_now();
    red.err_write.close_now();
    red.input.close_now();
    drop(attrs); // la lista y el array de handles ya no se necesitan.
    if created == FALSE {
        let code = unsafe { GetLastError() };
        return Err(match code {
            ERROR_FILE_NOT_FOUND => ProcessError::ExecutableNotFound,
            _ => ProcessError::Native {
                api: "CreateProcessW",
                code,
            },
        });
    }
    if !desheredado {
        // Las copias ya están cerradas: ningún handle nuestro puede heredarse
        // pese a la bandera. Conservamos el código nativo para diagnóstico.
        return Err(win_last_error("SetHandleInformation"));
    }
    // Desde aquí el sistema nos dio dos handles nuevos: toda salida posterior
    // DEBE cerrarlos (y terminando primero al candidato suspendido).

    // 8. Asignación al job (aún suspendido), misma política que `spawn`.
    #[cfg(test)]
    if consume_fail_point(FailPoint::JobAssign) {
        // SAFETY: handles recién abiertos, únicos dueños.
        unsafe { cleanup_created(&pi) };
        return Err(ProcessError::Injected("AssignProcessToJobObject"));
    }
    // SAFETY: ambos handles son válidos (job vivo, proceso recién creado).
    let assigned = unsafe { AssignProcessToJobObject(job.get(), pi.hProcess) };
    if assigned == FALSE {
        let err = win_last_error("AssignProcessToJobObject");
        // SAFETY: handles recién abiertos, únicos dueños.
        unsafe { cleanup_created(&pi) };
        return Err(err);
    }

    // 9. Reanudación, ya contenido.
    #[cfg(test)]
    if consume_fail_point(FailPoint::JobResume) {
        // SAFETY: handles recién abiertos, únicos dueños.
        unsafe { cleanup_created(&pi) };
        return Err(ProcessError::Injected("ResumeThread"));
    }
    // SAFETY: hThread es un handle de hilo recién creado, suspendido 1 nivel.
    let resumed = unsafe { ResumeThread(pi.hThread) };
    if resumed == u32::MAX {
        let err = win_last_error("ResumeThread");
        // SAFETY: handles recién abiertos, únicos dueños.
        unsafe { cleanup_created(&pi) };
        return Err(err);
    }

    let process = unsafe {
        // SAFETY: hProcess/hThread fueron abiertos por CreateProcessW para el
        // pid indicado y este objeto pasa a ser su único dueño.
        OwnedProcess::from_parts(
            pi.dwProcessId,
            job,
            Handle::from_raw(pi.hProcess),
            Handle::from_raw(pi.hThread),
        )
    };
    Ok((
        process,
        LogPipes {
            stdout: red.out_read,
            stderr: red.err_read,
        },
        red.in_write,
    ))
}

// --- utilidades solo de prueba ---

/// Puntos de fallo inyectables para ejercitar los caminos de limpieza de
/// forma determinista. Solo existen en compilaciones de prueba.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailPoint {
    /// Fallar la creación del Job Object.
    JobCreate,
    /// Fallar `SetInformationJobObject` (el job ya creado se cierra solo).
    JobSet,
    /// Fallar la asignación al job tras `CreateProcessW` satisfactorio.
    JobAssign,
    /// Fallar `ResumeThread` tras una asignación satisfactoria.
    JobResume,
    /// Fallar la preparación de conductos antes de cualquier `CreatePipe`
    /// (la categoría `pipeSetup`, sin proceso creado).
    PipeCreate,
    /// Fallar la segunda `CreatePipe`: ejercita el cierre del primer par de
    /// conductos ya creado cuando la redirección no puede completarse.
    PipeCreateSecond,
    /// Fallar la creación del hilo vigilante del supervisor (el arranque debe
    /// fallar limpiamente, sin dejar el proceso vivo ni el estado colgado).
    WatcherThread,
    /// Fallar la creación del primer hilo lector de una captura.
    ReaderThread,
    /// Fallar la creación del segundo hilo lector de una captura (ejercita la
    /// retirada del lector ya lanzado antes de devolver el error).
    ReaderThreadSecond,
}

#[cfg(test)]
thread_local! {
    static FAIL_POINT: Cell<Option<FailPoint>> = const { Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn set_fail_point(point: FailPoint) {
    FAIL_POINT.with(|cell| cell.set(Some(point)));
}

#[cfg(test)]
pub(crate) fn clear_fail_point() {
    FAIL_POINT.with(|cell| cell.set(None));
}

/// Comprueba si el punto de fallo activo es `point` y, si lo es, lo consume
/// (deja el hilo sin punto de fallo), para que cada lanzamiento solo pueda
/// fallar una vez. Compartido con los hilos de `capture` y del supervisor,
/// que se lanzan en el hilo llamante de `start`/`start_capture`.
#[cfg(test)]
pub(crate) fn consume_fail_point(point: FailPoint) -> bool {
    let matched = FAIL_POINT.with(|cell| cell.get() == Some(point));
    if matched {
        clear_fail_point();
    }
    matched
}

/// Prueba de anidación: intenta crear y configurar un job propio real.
/// `Err(código)` devuelve el `GetLastError` si el entorno (p. ej. un job
/// padre que prohíbe anidar) lo rechaza, y las pruebas usan ese dato para
/// elegir cómo lanzar a sus auxiliares. Solo en pruebas.
#[cfg(test)]
pub(crate) fn probe_nesting() -> Result<(), ProcessError> {
    JobObject::new().map(|_| ())
}

/// Nº de handles abiertos por el proceso actual (verificación de fugas en
/// pruebas). Solo en pruebas.
#[cfg(test)]
pub(crate) fn current_process_handle_count() -> u32 {
    use windows_sys::Win32::System::Threading::GetProcessHandleCount;
    let mut count = 0u32;
    // SAFETY: GetCurrentProcess() es un pseudo-handle siempre válido (nunca
    // se cierra); `&mut count` vivo durante la llamada.
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) };
    count
}
