//! Memoria en disco (T12, segunda parte): lo que ve y puede hacer la interfaz, y guardar al cerrar.
//! Lo demás, en [`crate::engines::disk_memory`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use serde::Serialize;
use tauri::{Manager as _, State, WindowEvent};

use super::ipc::{blocking, require_production_window_label};
use crate::engines::chat_ipc::ChatIpcError;
use crate::engines::disk_memory::shelf::{CHOICES_GB, Shelf, free_bytes};
use crate::engines::disk_memory::{AboutDto, CLOSING, DiskMemory, FOLDER, SETTINGS_FILE};
use crate::processes::Supervisor;
use crate::processes::supervisor::SupervisorState;
use crate::storage::StorageState;

/// Lo que enseña la tarjeta de Ajustes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskMemoryDto {
    /// 0 = apagada.
    pub max_gb: u32,
    pub choices_gb: [u32; CHOICES_GB.len()],
    pub bytes: u64,
    pub conversations: usize,
    /// Hoy ya no escribe más en el disco.
    pub enough_today: bool,
    /// Queda tan poco sitio en el disco que no guarda nada.
    pub disk_is_full: bool,
    /// El motor en marcha no sabe guardar.
    pub other_engine: bool,
    /// Lo que ocupan las que guarda Strata por su cuenta, solo con Inkling.
    pub strata_bytes: u64,
}

/// La prepara al abrir ForJalAI, y quita lo que ya no es de ninguna conversación.
pub fn start(app: &tauri::App, storage: &Arc<StorageState>) -> tauri::Result<Arc<DiskMemory>> {
    let shelf = Shelf::new(
        app.path().app_local_data_dir()?.join(FOLDER),
        app.path().app_data_dir()?.join(SETTINGS_FILE),
        Box::new(free_bytes),
    );
    let memory = Arc::new(DiskMemory::new(shelf));
    let (sweeping, storage) = (Arc::clone(&memory), Arc::clone(storage));
    tauri::async_runtime::spawn_blocking(move || {
        // Si la base no contesta, no se da ninguna por borrada.
        sweeping.sweep(|conversation| storage.conversation_exists(conversation).unwrap_or(true));
    });
    Ok(memory)
}

/// Las conversaciones de Strata: una carpeta por modelo (`strata_control/paths.py`).
fn strata_folder(app: &tauri::AppHandle) -> Option<PathBuf> {
    let base = app.path().local_data_dir().ok()?;
    Some(base.join("Strata").join("conversations"))
}

/// Los archivos de esas carpetas, sin entrar en nada más.
fn strata_files(folder: &Path) -> Vec<PathBuf> {
    let inside = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten();
    inside(folder)
        .filter(|model| model.file_type().is_ok_and(|kind| kind.is_dir()))
        .flat_map(|model| inside(&model.path()))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .collect()
}

/// Lo que hace falta para contar cómo está.
struct Place {
    memory: Arc<DiskMemory>,
    supervisor: Arc<Supervisor>,
    strata: Option<PathBuf>,
}

impl Place {
    fn of(window: &tauri::WebviewWindow) -> Result<Self, ChatIpcError> {
        require_production_window_label(window.label())?;
        Ok(Self {
            memory: Arc::clone(window.state::<Arc<DiskMemory>>().inner()),
            supervisor: Arc::clone(window.state::<Arc<Supervisor>>().inner()),
            strata: strata_folder(window.app_handle()),
        })
    }

    fn status(&self) -> DiskMemoryDto {
        let is_running = matches!(
            self.supervisor.status().state,
            SupervisorState::Starting | SupervisorState::Ready
        );
        let other_engine = is_running && !self.memory.is_ready();
        status_of(&self.memory, other_engine, self.strata.as_deref())
    }
}

fn status_of(memory: &DiskMemory, other_engine: bool, strata: Option<&Path>) -> DiskMemoryDto {
    let usage = memory.usage();
    let files = strata.map(strata_files).unwrap_or_default();
    let size = |path: &PathBuf| std::fs::metadata(path).map_or(0, |meta| meta.len());
    DiskMemoryDto {
        max_gb: usage.max_gb,
        choices_gb: CHOICES_GB,
        bytes: usage.bytes,
        conversations: usage.conversations,
        enough_today: usage.enough_today,
        disk_is_full: usage.disk_is_full,
        other_engine,
        strata_bytes: files.iter().map(size).sum(),
    }
}

fn not_written(error: std::io::Error) -> ChatIpcError {
    ChatIpcError::new("diskMemoryFailed", error.to_string())
}

/// Lo que ocupa, y hasta cuánto puede.
#[tauri::command]
pub async fn disk_memory_status(
    window: tauri::WebviewWindow,
) -> Result<DiskMemoryDto, ChatIpcError> {
    let place = Place::of(&window)?;
    blocking(move || Ok(place.status())).await
}

/// Cambia el tope; con 0 se apaga y se borra lo guardado.
#[tauri::command]
pub async fn disk_memory_limit(
    window: tauri::WebviewWindow,
    max_gb: u32,
) -> Result<DiskMemoryDto, ChatIpcError> {
    let place = Place::of(&window)?;
    blocking(move || {
        place.memory.set_max_gb(max_gb).map_err(not_written)?;
        Ok(place.status())
    })
    .await
}

/// «Vaciar»: también las de Strata. Las que tenga abiertas no se dejan, y no pasa nada.
#[tauri::command]
pub async fn disk_memory_clear(
    window: tauri::WebviewWindow,
) -> Result<DiskMemoryDto, ChatIpcError> {
    let place = Place::of(&window)?;
    blocking(move || {
        place.memory.clear().map_err(not_written)?;
        for file in place
            .strata
            .as_deref()
            .map(strata_files)
            .unwrap_or_default()
        {
            let _ = std::fs::remove_file(file);
        }
        Ok(place.status())
    })
    .await
}

/// El usuario tiene delante esa conversación, o una nueva: se guarda la que deja y se recupera esta.
/// Contesta al acabar.
#[tauri::command]
pub async fn conversation_opened(
    window: tauri::WebviewWindow,
    memory: State<'_, Arc<DiskMemory>>,
    conversation_id: Option<String>,
) -> Result<(), ChatIpcError> {
    require_production_window_label(window.label())?;
    memory.open(conversation_id.as_deref()).await;
    Ok(())
}

/// Lo que se cuenta de ella en Detalles.
#[tauri::command]
pub async fn conversation_memory(
    window: tauri::WebviewWindow,
    memory: State<'_, Arc<DiskMemory>>,
    conversation_id: String,
) -> Result<AboutDto, ChatIpcError> {
    require_production_window_label(window.label())?;
    let memory = Arc::clone(memory.inner());
    blocking(move || Ok(memory.about(&conversation_id))).await
}

static IS_CLOSING: AtomicBool = AtomicBool::new(false);

/// ¿Se está cerrando? Quien abra otra vez ForJalAI no tiene que ver esta ventana, sino la suya.
pub fn is_closing() -> bool {
    IS_CLOSING.load(Ordering::Relaxed)
}

/// Al cerrar con algo por guardar, la ventana se va ya y ForJalAI acaba enseguida: como mucho,
/// [`CLOSING`]. Si no da tiempo, vale lo que hubiera guardado de antes.
pub fn on_close(window: &tauri::Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let Some(memory) = window.try_state::<Arc<DiskMemory>>() else {
        return;
    };
    if window.label() != super::PRODUCTION_WINDOW_LABEL || !memory.has_news() {
        return;
    }
    let memory = Arc::clone(memory.inner());
    let closing = window.clone();
    let save = move || {
        let (done, saved) = mpsc::channel();
        tauri::async_runtime::spawn(async move {
            memory.leave(CLOSING).await;
            let _ = done.send(());
        });
        let _ = saved.recv_timeout(CLOSING);
        let _ = closing.destroy();
    };
    // Sin hilo se cierra como siempre.
    if std::thread::Builder::new().spawn(save).is_ok() {
        IS_CLOSING.store(true, Ordering::Relaxed);
        api.prevent_close();
        let _ = window.hide();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::engines::golden::assert_golden;

    #[test]
    fn lo_que_recibe_la_interfaz() {
        let root = std::env::temp_dir().join(format!("forjal-estado-{}", std::process::id()));
        let shelf = Shelf::new(
            root.join("memoria"),
            root.join("ajuste.json"),
            Box::new(|_| Some(500_000_000_000)),
        );
        let memory = DiskMemory::new(shelf);
        let empty = status_of(&memory, true, None);
        assert_golden(
            "disk_memory",
            &json!({
                "empty": empty,
                "used": DiskMemoryDto {
                    bytes: 3_200_000_000,
                    conversations: 9,
                    enough_today: true,
                    disk_is_full: true,
                    other_engine: false,
                    strata_bytes: 1_200_000_000,
                    ..empty
                },
                "unknown": AboutDto::default(),
                "recovered": AboutDto {
                    works: true,
                    bytes: Some(391_000_000),
                    recovered_ms: Some(520),
                    reread_ms: Some(8_210),
                },
            }),
        );
    }

    #[test]
    fn de_strata_solo_cuenta_los_archivos_de_sus_modelos() {
        let root = std::env::temp_dir().join(format!("forjal-strata-{}", std::process::id()));
        assert!(strata_files(&root).is_empty(), "no existe");
        let model = root.join("Inkling.gguf");
        std::fs::create_dir_all(model.join("dentro")).expect("carpetas");
        for (path, text) in [
            (model.join("una.bin"), "1234"),
            (model.join("dentro").join("otra.bin"), "12"),
            (root.join("suelto.txt"), "1"),
        ] {
            std::fs::write(path, text).expect("escribir");
        }
        assert_eq!(strata_files(&root), [model.join("una.bin")]);
        std::fs::remove_dir_all(&root).expect("limpiar");
    }
}
