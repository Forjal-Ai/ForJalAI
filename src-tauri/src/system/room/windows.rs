//! Lo que Windows cuenta de los programas abiertos, sin permisos de administrador, y la única
//! petición que se les hace.

use std::path::{Path, PathBuf};
use std::ptr;

use sysinfo::{Pid, ProcessRefreshKind, System, UpdateKind};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SC_CLOSE, WM_SYSCOMMAND,
    WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows_sys::core::BOOL;

use super::{Folders, Process, Window};

/// Todos los procesos. `None` = no se ve el nuestro, y sin él no se sabe cuáles son del usuario.
pub fn look(me: u32, card: bool) -> Option<Vec<Process>> {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessRefreshKind::new()
            .with_exe(UpdateKind::Always)
            .with_user(UpdateKind::Always),
    );
    let ours = system.process(Pid::from_u32(me))?;
    let (user, session) = (ours.user_id()?.clone(), ours.session_id()?);
    // La sesión 0 es la de los servicios: desde ella no hay nada del usuario.
    if session.as_u32() == 0 {
        return None;
    }
    let on_card = if card {
        crate::system::live::card_by_process()
    } else {
        Vec::new()
    };
    let windows = windows();
    let all = system.processes().iter().map(|(pid, one)| {
        let pid = pid.as_u32();
        let mine = one.session_id() == Some(session) && one.user_id() == Some(&user);
        // De los que no son del usuario no hace falta saber nada.
        let memory = if mine { memory(pid) } else { None };
        let (ram, loaded) = memory.unwrap_or_default();
        Process {
            pid,
            parent: one.parent().map(Pid::as_u32),
            born: one.start_time(),
            mine,
            exe: one.exe().map(Path::to_path_buf),
            ram,
            loaded,
            card: on_card
                .iter()
                .find(|(it, _)| *it == pid)
                .map(|(_, bytes)| *bytes),
            windows: windows.iter().filter(|it| it.pid == pid).copied().collect(),
        }
    });
    Some(all.collect())
}

/// La RAM de un proceso: la que no comparte con otros, y toda la que tiene cargada.
fn memory(pid: u32) -> Option<(u64, u64)> {
    // SAFETY: solo se pide leer datos; el identificador se cierra abajo.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: es una estructura de números; todo a cero es válido.
    let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = unsafe { std::mem::zeroed() };
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    counters.cb = size;
    let counters_ptr = ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
    // SAFETY: `counters` mide lo que dice `size` y empieza igual que la estructura básica.
    let read = unsafe { K32GetProcessMemoryInfo(handle, counters_ptr, size) } != 0;
    let known = if read {
        Some((
            counters.PrivateWorkingSetSize as u64,
            counters.WorkingSetSize as u64,
        ))
    } else {
        // Antes de Windows 10 22H2 no separa lo compartido: vale lo menor de lo que tiene cargado
        // y lo que ha reservado para él solo.
        let basic = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        // SAFETY: lo mismo, con la estructura básica.
        let read = unsafe { K32GetProcessMemoryInfo(handle, counters_ptr, basic) } != 0;
        read.then(|| {
            let loaded = counters.WorkingSetSize as u64;
            (loaded.min(counters.PagefileUsage as u64), loaded)
        })
    };
    // SAFETY: abierto arriba y cerrado una sola vez.
    unsafe { CloseHandle(handle) };
    known
}

/// ¿Es una ventana de las que tienen su X, abierta o minimizada? Fuera las que cuelgan de otra,
/// las barras flotantes y las que solo existen por dentro. No se lee su título.
fn has_close_button(window: HWND) -> bool {
    // SAFETY: son consultas; con una ventana que ya no existe devuelven 0.
    unsafe {
        if IsWindowVisible(window) == 0 || !GetWindow(window, GW_OWNER).is_null() {
            return false;
        }
        let extra = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if extra & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
            return false;
        }
        let mut place = RECT::default();
        let has_size = GetWindowRect(window, &mut place) != 0
            && place.right > place.left
            && place.bottom > place.top;
        has_size || IsIconic(window) != 0
    }
}

fn windows() -> Vec<Window> {
    unsafe extern "system" fn add(window: HWND, found: LPARAM) -> BOOL {
        if has_close_button(window) {
            // SAFETY: `found` es el vector que pasa la llamada de abajo, que espera aquí.
            let found = unsafe { &mut *(found as *mut Vec<Window>) };
            if let Some(pid) = owner_of(window) {
                found.push(Window {
                    pid,
                    handle: window as isize,
                });
            }
        }
        1
    }
    let mut found: Vec<Window> = Vec::new();
    // SAFETY: `add` solo usa el vector mientras dura la llamada.
    unsafe { EnumWindows(Some(add), ptr::from_mut(&mut found) as LPARAM) };
    found
}

fn owner_of(window: HWND) -> Option<u32> {
    let mut pid = 0;
    // SAFETY: `pid` es válido; una ventana que no existe deja 0.
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    (pid != 0).then_some(pid)
}

/// Pide a esas ventanas que se cierren, como al pulsar su X. No espera ni insiste.
///
/// `SC_CLOSE` y no `WM_CLOSE`: es lo que manda la X. Con `WM_CLOSE` a secas algunos programas
/// entienden que los cierra el Administrador de tareas y no preguntan por lo que hay sin guardar.
pub fn ask(windows: &[Window]) -> bool {
    let mut asked = false;
    for window in windows {
        let handle = window.handle as HWND;
        // Entre mirar y pedir puede haberse cerrado, y otra haber heredado su número.
        if owner_of(handle) != Some(window.pid) || !has_close_button(handle) {
            asked = true;
            continue;
        }
        // Con un aviso abierto espera una respuesta, y su X no hace nada.
        // SAFETY: es una consulta.
        if unsafe { GetWindowLongW(handle, GWL_STYLE) } as u32 & WS_DISABLED != 0 {
            asked = true;
            continue;
        }
        // SAFETY: deja un mensaje en la cola de la ventana; no toca memoria de nadie.
        asked |= unsafe { PostMessageW(handle, WM_SYSCOMMAND, SC_CLOSE as usize, 0) } != 0;
    }
    asked
}

pub fn folders() -> Option<Folders> {
    let mut buffer = [0u16; 260];
    // SAFETY: `buffer` mide lo que se dice.
    let length = unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    let windows = buffer.get(..length as usize).filter(|it| !it.is_empty())?;
    let known = |name: &str| std::env::var_os(name).map(PathBuf::from);
    Some(Folders {
        windows: PathBuf::from(String::from_utf16_lossy(windows)),
        programs: ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .into_iter()
            .filter_map(known)
            .collect(),
        data: known("ProgramData"),
    })
}

/// Cómo se llama un programa, según su propio archivo («Google Chrome»).
pub fn name(exe: &Path) -> Option<String> {
    crate::system::file_details::description(exe)
}
