//! Dónde y con qué permisos nace una aplicación encerrada, además de en su contenedor
//! (T9, fase 2).
//!
//! El contenedor protege los archivos y la red, pero no lo que hay en la pantalla: Windows
//! deja usar el escritorio del usuario a cualquiera que vaya encerrado, porque las
//! aplicaciones de la Tienda lo necesitan. Medido el 2026-12-24: desde dentro se podía leer
//! el portapapeles, ver las ventanas de otros y fotografiar la pantalla. Lo cierran tres
//! cosas. La segunda hace falta siempre; las otras dos se cubren entre sí, y con cualquiera
//! de ellas los ataques probados siguen fallando:
//! - **límites en el Job Object** ([`super::NOTHING_ON_SCREEN`]): ni portapapeles ni
//!   ventanas que no sean suyas;
//! - **otro escritorio** ([`desktop`]), que no se ve: su pantalla es esa;
//! - **sin la marca de la sesión** ([`token`]): con ella podría abrir por su nombre el que
//!   el usuario tiene delante.

use std::ptr;
use std::sync::{Mutex, PoisonError};

use windows_sys::Win32::Foundation::{FALSE, GENERIC_READ, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    CreateRestrictedToken, DACL_SECURITY_INFORMATION, DISABLE_MAX_PRIVILEGE, GetTokenInformation,
    GetUserObjectSecurity, SECURITY_ATTRIBUTES, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_GROUPS, TOKEN_QUERY, TokenLogonSid,
};
use windows_sys::Win32::System::StationsAndDesktops::{
    CreateDesktopExW, CreateWindowStationW, DESKTOP_CREATEWINDOW, GetProcessWindowStation,
    GetUserObjectInformationW, SetProcessWindowStation, UOI_NAME,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::WindowsAndMessaging::WINSTA_CREATEDESKTOP;

use super::{Handle, to_wide, win_last_error};
use crate::processes::error::ProcessError;

/// Memoria que se le reserva al escritorio, en KB. Al del usuario, 20 MB.
const HEAP: u32 = 512;
/// Todo para quien lo crea y para Windows; a los contenedores, estar en él. Los encerrados
/// son de integridad baja: sin la etiqueta del final no arrancan.
const RULES: &str = "D:P(A;;GA;;;OW)(A;;GA;;;SY)(A;;GA;;;WD)(A;;GA;;;AC)S:(ML;;NW;;;LW)";

/// El escritorio en el que nacen, como lo pide `STARTUPINFO`: `estación\escritorio`. Uno
/// para todas, desde la primera que hace falta hasta que se cierra ForJalAI. Entre ellas no
/// se ven: de eso se encarga el Job Object de cada una.
pub(super) fn desktop() -> Result<&'static [u16], ProcessError> {
    static MADE: Mutex<Option<&'static [u16]>> = Mutex::new(None);
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(name) = *made {
        return Ok(name);
    }
    let name: &'static [u16] = Vec::leak(make()?);
    *made = Some(name);
    Ok(name)
}

/// Lo que da Windows con `LocalAlloc`: se devuelve al soltarlo.
struct Local(*mut std::ffi::c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: lo reservó Windows para nosotros y se suelta aquí, una vez.
        unsafe { LocalFree(self.0) };
    }
}

fn attributes(descriptor: *mut std::ffi::c_void) -> SECURITY_ATTRIBUTES {
    SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: FALSE,
    }
}

/// Crea la estación de ventanas y el escritorio. Los dos se dejan abiertos a propósito:
/// existen mientras alguien los tenga así.
fn make() -> Result<Vec<u16>, ProcessError> {
    let rules = to_wide(RULES)?;
    let desktop_name = to_wide(&format!("Forjal-{}", std::process::id()))?;
    let mut descriptor = ptr::null_mut();
    // SAFETY: `rules` acaba en NUL; `descriptor` se suelta con LocalFree.
    let read = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rules.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    };
    if read == FALSE {
        return Err(win_last_error("ConvertStringSecurityDescriptor"));
    }
    let descriptor = Local(descriptor);
    // SAFETY: lo que se pasa vive durante cada llamada, y las medidas son las suyas. La
    // estación de este proceso se cambia solo mientras se crea el escritorio, como hacen
    // los navegadores, y se devuelve siempre.
    unsafe {
        let ours = GetProcessWindowStation();
        // Los permisos de la nuestra. Sin ser administrador el nombre lo pone Windows, y es
        // el mismo para todos los programas de la sesión: un navegador puede haberla creado
        // ya, y con estos. Así da igual quién llegue primero.
        let mut security = [0u64; 512];
        let (what, mut used) = (DACL_SECURITY_INFORMATION, 0u32);
        let size = size_of_val(&security) as u32;
        if GetUserObjectSecurity(ours, &what, security.as_mut_ptr().cast(), size, &mut used)
            == FALSE
        {
            return Err(win_last_error("GetUserObjectSecurity"));
        }
        let station = CreateWindowStationW(
            ptr::null(),
            0,
            GENERIC_READ | WINSTA_CREATEDESKTOP as u32,
            &attributes(security.as_mut_ptr().cast()),
        );
        if station.is_null() {
            return Err(win_last_error("CreateWindowStationW"));
        }
        let mut name = vec![0u16; 256];
        let size = size_of_val(name.as_slice()) as u32;
        if GetUserObjectInformationW(station, UOI_NAME, name.as_mut_ptr().cast(), size, &mut used)
            == FALSE
        {
            return Err(win_last_error("GetUserObjectInformationW"));
        }
        if SetProcessWindowStation(station) == FALSE {
            return Err(win_last_error("SetProcessWindowStation"));
        }
        let desktop = CreateDesktopExW(
            desktop_name.as_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            DESKTOP_CREATEWINDOW,
            &attributes(descriptor.0),
            HEAP,
            ptr::null(),
        );
        let problem = win_last_error("CreateDesktopExW");
        SetProcessWindowStation(ours);
        if desktop.is_null() {
            return Err(problem);
        }
        name.truncate(name.iter().position(|c| *c == 0).unwrap_or_default());
        name.push(u16::from(b'\\'));
        name.extend(desktop_name);
        Ok(name)
    }
}

/// Los permisos del usuario, menos el de estar en su sesión y sin ningún privilegio.
pub(super) fn token() -> Result<Handle, ProcessError> {
    let mut own: HANDLE = ptr::null_mut();
    let wanted = TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY;
    // SAFETY: el identificador del proceso actual no se cierra; `own` es memoria propia.
    if unsafe { OpenProcessToken(GetCurrentProcess(), wanted, &mut own) } == FALSE {
        return Err(win_last_error("OpenProcessToken"));
    }
    // SAFETY: recién abierto, y es solo de aquí.
    let own = unsafe { Handle::from_raw(own) };
    // En `u64`, por la alineación.
    let mut buffer = [0u64; 64];
    let mut used = 0u32;
    let mut less: HANDLE = ptr::null_mut();
    // SAFETY: `buffer` es memoria propia de ese tamaño. Si sale bien, dentro queda un
    // TOKEN_GROUPS con los SID a los que apunta, y vive hasta después de usarlo.
    unsafe {
        let size = size_of_val(&buffer) as u32;
        let to = buffer.as_mut_ptr().cast();
        if GetTokenInformation(own.get(), TokenLogonSid, to, size, &mut used) == FALSE {
            return Err(win_last_error("GetTokenInformation"));
        }
        let session: *const TOKEN_GROUPS = buffer.as_ptr().cast();
        let made = CreateRestrictedToken(
            own.get(),
            DISABLE_MAX_PRIVILEGE,
            (*session).GroupCount,
            (&raw const (*session).Groups).cast(),
            0,
            ptr::null(),
            0,
            ptr::null(),
            &mut less,
        );
        if made == FALSE {
            return Err(win_last_error("CreateRestrictedToken"));
        }
        Ok(Handle::from_raw(less))
    }
}
