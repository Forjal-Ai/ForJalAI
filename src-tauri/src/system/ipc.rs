//! IPC del sondeo de hechos del sistema (T1.4B): comando
//! `system_facts_get` y resolvedor compartido con `engine_compatibility`.
//!
//! Política (decisión de T1.4B): el frontend solo envía un booleano
//! (`refresh`); la carpeta de datos la fija el backend (el frontend nunca
//! elige rutas). Todo el sondeo discurre por `spawn_blocking` (sysinfo/NVML
//! son lecturas bloqueantes): el hilo del runtime de Tauri nunca se bloquea.
//!
//! T0.I3.3-B: en la compilación experimental el comando NO se registra (el
//! `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
//! sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
//! la exclusión deliberada sin tocar la compilación normal.

use std::sync::Arc;

use tauri::{Manager, State};

use super::cache::{CachedSystemFacts, SystemFactsCache};
use crate::processes::{Supervisor, SupervisorState};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Resuelve los hechos del sistema con la política de bajo demanda de
/// [`SystemFactsCache::resolve`]: lo leído hace un momento, si no se pide
/// `refresh`; si no, sondeo real. El sondeo se ejecuta SIEMPRE por
/// `spawn_blocking` (nunca en el hilo del runtime).
///
/// El único error posible es técnico (la tarea de sondeo no pudo completarse
/// porque el runtime se está apagando): los fallos del propio sondeo son
/// hechos parciales con motivo declarados, nunca errores.
pub async fn resolve_system_facts(
    app: &tauri::AppHandle,
    cache: &SystemFactsCache,
    refresh: bool,
) -> Result<CachedSystemFacts, UiText> {
    // La carpeta de datos la fija el backend; si no se puede resolver, el
    // sondeo la reporta como no determinada (campo de disco desconocido
    // con motivo), nunca falla.
    let data_dir = app.path().app_data_dir().ok();
    // La caché es clonable con estado compartido: la copia viaja al hilo
    // bloqueante y sigue siendo la MISMA caché del estado gestionado
    // (clonación explícita del interior: clonar `&SystemFactsCache` a
    // secas clonaría la referencia).
    let cache = SystemFactsCache::clone(cache);
    let engine_on = app
        .try_state::<Arc<Supervisor>>()
        .is_some_and(|supervisor| {
            !matches!(
                supervisor.status().state,
                SupervisorState::Stopped | SupervisorState::Error
            )
        });
    tauri::async_runtime::spawn_blocking(move || {
        cache.resolve(refresh, engine_on, data_dir.as_deref())
    })
    .await
    .map_err(|error| UiText::new("probe.error.failed").text("error", error.to_string()))
}

/// Comando IPC: hechos del sistema de este equipo sondeados bajo demanda
/// (T1.4B, solo lectura). `refresh = false` se conforma con lo leído hace un
/// momento; `refresh = true` vuelve a sondear. Sin red, sin histórico, sin
/// métricas: una lectura del equipo en el instante del sondeo.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn system_facts_get(
    app: tauri::AppHandle,
    cache: State<'_, SystemFactsCache>,
    refresh: bool,
) -> Result<CachedSystemFacts, UiText> {
    resolve_system_facts(&app, &cache, refresh).await
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[UiCode::new(
    "probe.error.failed",
    &[("error", ParamKind::Text)],
)];
