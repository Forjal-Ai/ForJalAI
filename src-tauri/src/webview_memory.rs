//! Con la ventana minimizada nadie la mira: WebView2 puede soltar la memoria de dibujarla (T12,
//! parte D). Es lo que Microsoft recomienda para una aplicación en segundo plano, y no la para:
//! una respuesta a medias sigue escribiéndose.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Manager, WindowEvent};

/// Lo último que se le ha pedido: solo se le habla cuando cambia.
static LOW: AtomicBool = AtomicBool::new(false);

pub fn follow(window: &tauri::Window, event: &WindowEvent) {
    if !matches!(event, WindowEvent::Resized(_) | WindowEvent::Focused(_)) {
        return;
    }
    let low = window.is_minimized().unwrap_or(false);
    if LOW.swap(low, Ordering::Relaxed) == low {
        return;
    }
    if let Some(webview) = window.app_handle().get_webview_window(window.label()) {
        let _ = webview.with_webview(move |webview| {
            // Un WebView2 antiguo no lo conoce: se queda como estaba.
            let _ = set(&webview, low);
        });
    }
}

#[cfg(windows)]
fn set(webview: &tauri::webview::PlatformWebview, low: bool) -> windows_core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    use windows_core::Interface as _;
    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // SAFETY: Tauri llama a esto en el hilo de la ventana, que es donde vive WebView2.
    unsafe {
        webview
            .controller()
            .CoreWebView2()?
            .cast::<ICoreWebView2_19>()?
            .SetMemoryUsageTargetLevel(level)
    }
}

#[cfg(not(windows))]
fn set(_webview: &tauri::webview::PlatformWebview, _low: bool) -> Result<(), ()> {
    Ok(())
}
