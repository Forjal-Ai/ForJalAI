//! Lo que hay que preguntar o pedir a Windows.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_QUERY, TOKEN_STATISTICS, TokenStatistics,
};
use windows_sys::Win32::System::EventLog::{
    EVT_HANDLE, EVT_VARIANT, EvtClose, EvtCreateRenderContext, EvtNext, EvtQuery,
    EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderContextUser,
    EvtRenderEventValues, EvtVarTypeString,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
};

use super::Cause;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// La sesión de Windows en la que está abierta ForJalAI.
pub(super) fn session() -> Option<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: el proceso propio no hay que cerrarlo, y `token` solo se usa si se ha abierto.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let mut about = TOKEN_STATISTICS::default();
    let mut size = 0;
    // SAFETY: se escribe en `about`, que mide lo que se dice.
    let known = unsafe {
        let known = GetTokenInformation(
            token,
            TokenStatistics,
            (&raw mut about).cast::<c_void>(),
            size_of::<TOKEN_STATISTICS>() as u32,
            &mut size,
        );
        CloseHandle(token);
        known
    };
    let id = about.AuthenticationId;
    (known != 0).then(|| format!("{:x}-{:x}", id.HighPart, id.LowPart))
}

/// Algo del registro de sucesos, que se cierra solo.
struct Event(EVT_HANDLE);

impl Event {
    fn new(handle: EVT_HANDLE) -> Option<Self> {
        (handle != 0).then_some(Self(handle))
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: es suyo, y nadie más lo cierra.
        unsafe { EvtClose(self.0) };
    }
}

/// El fallo de este programa que haya apuntado Windows desde `since_ms`, si hay alguno. El último.
pub(super) fn crash_since(since_ms: u64) -> Option<Cause> {
    let program = std::env::current_exe().ok()?;
    let program = program.file_name()?.to_string_lossy().into_owned();
    let ago = crate::engines::basalt::now_ms().saturating_sub(since_ms);
    crash_of(&program, ago)
}

/// Lo mismo de cualquier programa, en los últimos `ago_ms`.
pub(super) fn crash_of(program: &str, ago_ms: u64) -> Option<Cause> {
    /// Dónde está cada cosa en un suceso 1000 de «Application Error».
    const PROGRAM: usize = 0;
    const MODULE: usize = 3;
    const CODE: usize = 6;
    let channel = wide("Application");
    let query = wide(&format!(
        "*[System[Provider[@Name='Application Error'] and EventID=1000 and \
         TimeCreated[timediff(@SystemTime) <= {ago_ms}]]]"
    ));
    // SAFETY: los textos acaban en cero y viven hasta el final; lo que se abre lo cierra `Event`.
    let (found, fields) = unsafe {
        let how = EvtQueryChannelPath | EvtQueryReverseDirection;
        (
            Event::new(EvtQuery(0, channel.as_ptr(), query.as_ptr(), how))?,
            Event::new(EvtCreateRenderContext(0, null(), EvtRenderContextUser))?,
        )
    };
    loop {
        let (mut next, mut how_many) = (0_isize, 0_u32);
        // SAFETY: cabe uno, que es lo que se pide.
        if unsafe { EvtNext(found.0, 1, &mut next, 1_000, 0, &mut how_many) } == 0 {
            return None;
        }
        let event = Event::new(next)?;
        let values = values_of(&event, &fields).unwrap_or_default();
        let is_it = |name: &String| name.eq_ignore_ascii_case(program);
        if values.get(PROGRAM).is_some_and(is_it) {
            return Some(Cause::Native {
                code: format!("0x{}", values.get(CODE)?.to_uppercase()),
                module: values.get(MODULE)?.clone(),
            });
        }
    }
}

/// Los datos de un suceso que son texto; los demás, vacíos.
fn values_of(event: &Event, fields: &Event) -> Option<Vec<String>> {
    let (mut size, mut count) = (0_u32, 0_u32);
    // SAFETY: sin sitio, dice cuánto hace falta.
    unsafe {
        EvtRender(
            fields.0,
            event.0,
            EvtRenderEventValues,
            0,
            null_mut(),
            &mut size,
            &mut count,
        );
    }
    // Como `EVT_VARIANT`, que es lo que hay al principio: así queda alineado.
    let room = (size as usize).div_ceil(size_of::<EVT_VARIANT>());
    let mut values = vec![EVT_VARIANT::default(); room];
    // SAFETY: `values` tiene al menos `size` bytes. Los textos están dentro de él y acaban en cero.
    unsafe {
        let done = EvtRender(
            fields.0,
            event.0,
            EvtRenderEventValues,
            size,
            values.as_mut_ptr().cast::<c_void>(),
            &mut size,
            &mut count,
        );
        if done == 0 {
            return None;
        }
        let known = values.iter().take(count as usize);
        Some(
            known
                .map(|value| {
                    if value.Type != EvtVarTypeString as u32 || value.Anonymous.StringVal.is_null()
                    {
                        return String::new();
                    }
                    let start = value.Anonymous.StringVal;
                    let length = (0..).take_while(|at| *start.add(*at) != 0).count();
                    String::from_utf16_lossy(std::slice::from_raw_parts(start, length))
                })
                .collect(),
        )
    }
}

/// Llama a `failed` cuando la ventana deja de funcionar para siempre, y le dice si fue por falta de
/// memoria. De los fallos que WebView2 arregla solo no avisa.
pub(super) fn on_failure(
    webview: &tauri::webview::PlatformWebview,
    failed: impl Fn(bool) + 'static,
) -> windows_core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_REASON_OUT_OF_MEMORY, ICoreWebView2ProcessFailedEventArgs2,
    };
    use windows_core::Interface as _;
    let once = std::cell::Cell::new(false);
    let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, about| {
        let Some(about) = about else { return Ok(()) };
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
        // SAFETY: WebView2 da un objeto vivo mientras dura el aviso.
        unsafe { about.ProcessFailedKind(&mut kind)? };
        let for_good = [
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        ];
        if !for_good.contains(&kind) || once.replace(true) {
            return Ok(());
        }
        let mut reason = Default::default();
        // Un WebView2 antiguo no da el motivo.
        if let Ok(more) = about.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
            // SAFETY: igual que arriba.
            let _ = unsafe { more.Reason(&mut reason) };
        }
        failed(reason == COREWEBVIEW2_PROCESS_FAILED_REASON_OUT_OF_MEMORY);
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: Tauri llama a esto en el hilo de la ventana, que es donde vive WebView2.
    unsafe {
        webview
            .controller()
            .CoreWebView2()?
            .add_ProcessFailed(&handler, &mut token)
    }
}

/// El idioma de Windows: sin ventana no se sabe el que se eligió en Ajustes.
fn in_spanish() -> bool {
    const SPANISH: u16 = 0x0a;
    // SAFETY: solo pregunta. Los diez primeros bits son el idioma; los demás, el país.
    unsafe { GetUserDefaultUILanguage() & 0x3ff == SPANISH }
}

fn box_with(text: &str, buttons: u32) -> i32 {
    let (text, title) = (wide(text), wide("ForJalAI"));
    let look = buttons | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST;
    // SAFETY: los textos acaban en cero y viven hasta que se contesta.
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), look) }
}

pub(super) fn say_it_could_not_open(reason: &str) {
    box_with(&could_not_open_text(in_spanish(), reason), MB_OK);
}

pub(super) fn could_not_open_text(spanish: bool, reason: &str) -> String {
    if spanish {
        format!(
            "ForJalAI no ha podido abrirse.\n\nTus conversaciones, ajustes y modelos siguen donde \
             estaban. Prueba a abrirla otra vez y, si no funciona, a reiniciar el equipo.\n\nLo que \
             ha fallado: {reason}"
        )
    } else {
        format!(
            "ForJalAI could not open.\n\nYour conversations, settings and models are still where they \
             were. Try opening it again and, if that does not work, restart the computer.\n\nWhat \
             failed: {reason}"
        )
    }
}

/// `true` = quiere volver a abrirla.
pub(super) fn offer_to_reopen(out_of_memory: bool) -> bool {
    box_with(&window_failed_text(in_spanish(), out_of_memory), MB_YESNO) == IDYES
}

pub(super) fn window_failed_text(spanish: bool, out_of_memory: bool) -> String {
    let (what, then) = match (spanish, out_of_memory) {
        (true, true) => (
            "La ventana de ForJalAI ha dejado de funcionar porque el equipo se ha quedado sin memoria.",
            "Tus conversaciones están guardadas. El modelo se parará, y tendrás que volver a \
             cargarlo.\n\n¿Quieres volver a abrir ForJalAI?",
        ),
        (true, false) => (
            "La ventana de ForJalAI ha dejado de funcionar.",
            "Tus conversaciones están guardadas. El modelo se parará, y tendrás que volver a \
             cargarlo.\n\n¿Quieres volver a abrir ForJalAI?",
        ),
        (false, true) => (
            "The ForJalAI window has stopped working because the computer ran out of memory.",
            "Your conversations are saved. The model will stop, and you will have to load it \
             again.\n\nDo you want to reopen ForJalAI?",
        ),
        (false, false) => (
            "The ForJalAI window has stopped working.",
            "Your conversations are saved. The model will stop, and you will have to load it \
             again.\n\nDo you want to reopen ForJalAI?",
        ),
    };
    format!("{what}\n\n{then}")
}
