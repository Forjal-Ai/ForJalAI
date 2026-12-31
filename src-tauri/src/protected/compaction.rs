//! Resumir una conversación (T10, fase 2; decisión 151): lo que hace cada turno cuando ya no le
//! cabe todo, y lo que puede pedir el usuario con un botón.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;
use serde_json::Map;
use tauri::State;

use super::ProtectedWorkspace;
use super::documents::{Attachments, with_files};
use super::ipc::{blocking, guarded_error, require_production_window_label, storage_error};
use crate::authority::SessionId;
use crate::engines::chat_ipc::compact::{Job, Save, Scribe};
use crate::engines::chat_ipc::{
    ChatIpcError, ChatMessageInputDto, InferenceEventDto, Memory, query_target_models,
    request_to_compact,
};
use crate::engines::disk_memory::DiskMemory;
use crate::engines::llama::LlamaProfileStore;
use crate::engines::store::ProfileStore;
use crate::engines::strata_service::StrataProfileStore;
use crate::processes::Supervisor;
use crate::storage::StoredSummary;
use crate::turns::sink::ChannelSink;

/// Lo que se está resumiendo a petición del usuario: uno cada vez, y se puede parar.
#[derive(Default)]
pub(crate) struct Compacting(Mutex<Option<Arc<AtomicBool>>>);

impl Compacting {
    fn start(&self) -> Arc<AtomicBool> {
        let cancel = Arc::<AtomicBool>::default();
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *now = Some(Arc::clone(&cancel));
        cancel
    }

    fn stop(&self) {
        let now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cancel) = now.as_ref() {
            cancel.store(true, Ordering::SeqCst);
        }
    }
}

/// Los resúmenes que ya tiene la conversación, y cómo se guarda uno nuevo.
pub(super) async fn memory_of(
    runtime: &Arc<ProtectedWorkspace>,
    session: &SessionId,
    conversation_id: &str,
    model_id: Option<String>,
) -> Result<Memory, ChatIpcError> {
    let (storage, id) = (runtime.storage().clone(), conversation_id.to_string());
    let known = blocking(move || storage.summaries(&id).map_err(storage_error)).await?;
    let (guarded, session) = (Arc::clone(runtime.guarded()), session.clone());
    let save: Arc<Save> = Arc::new(move |upto, text| {
        let summary = StoredSummary {
            message_id: upto.to_string(),
            content: text.to_string(),
            model_id: model_id.clone(),
            created_at_ms: super::projects::now_ms(),
        };
        match guarded.summary_save(&session, &summary) {
            Ok(()) => Some(summary),
            Err(error) => {
                eprintln!("no se ha guardado el resumen: {}", error.code());
                None
            }
        }
    });
    Ok(Memory { known, save })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompactInput {
    conversation_id: String,
    profile_id: String,
    model: Option<String>,
    /// La conversación como se enviaría, sin ninguna pregunta nueva.
    messages: Vec<ChatMessageInputDto>,
}

/// «Compactar»: el modelo resume la conversación y desde entonces lee el resumen. Los
/// mensajes se quedan como estaban. Contesta al acabar; cómo va, por el canal.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn conversation_compact(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    supervisor: State<'_, Arc<Supervisor>>,
    profiles: State<'_, ProfileStore>,
    strata_profiles: State<'_, StrataProfileStore>,
    llama_profiles: State<'_, LlamaProfileStore>,
    compacting: State<'_, Arc<Compacting>>,
    disk_memory: State<'_, Arc<DiskMemory>>,
    attachments: State<'_, Arc<Attachments>>,
    input: CompactInput,
    on_event: tauri::ipc::Channel<InferenceEventDto>,
) -> Result<StoredSummary, ChatIpcError> {
    require_production_window_label(window.label())?;
    let runtime = runtime.inner();
    runtime.require_enabled()?;
    let session = runtime.session()?;
    let target = runtime.resolve_destination(
        supervisor.inner(),
        profiles.inner(),
        strata_profiles.inner(),
        llama_profiles.inner(),
        input.profile_id.trim(),
    )?;
    let models = query_target_models(&target).await?;
    let model = input.model.as_deref();
    // Con lo que decían sus archivos: si no, el resumen hablaría de ellos sin haberlos leído.
    let messages = with_files(
        runtime,
        attachments.inner(),
        &input.conversation_id,
        input.messages,
        models
            .iter()
            .find(|one| model.is_none_or(|id| id == one.id)),
    )
    .await?;
    let (mut request, ids, context) = request_to_compact(&models, model, messages)?;
    supervisor.mark_conversation(target.generation);
    let known_as = Some(request.model.clone());
    let memory = memory_of(runtime, &session, &input.conversation_id, known_as).await?;
    let scribe = Scribe {
        context,
        fields: Map::new(),
        save: memory.save,
    };
    let job = Job::of_everything(scribe, &mut request, &ids, &memory.known)
        .ok_or_else(|| ChatIpcError::new("nothingToCompact", "Ya está todo resumido."))?;
    let sink = Arc::new(ChannelSink { channel: on_event });
    let cancel = compacting.start();
    let manager = Arc::clone(runtime.gateway().manager());
    // T12: para resumirla también tiene que leerla.
    let watch = disk_memory.turn(target.generation, &input.conversation_id);
    if let Some(watch) = &watch {
        watch.prepare().await;
    }
    manager.compact(&target, &request, job, sink, &cancel).await
}

/// Deja de resumir: la conversación sigue como estaba.
#[tauri::command]
pub fn conversation_compact_stop(
    window: tauri::WebviewWindow,
    compacting: State<'_, Arc<Compacting>>,
) -> Result<(), ChatIpcError> {
    require_production_window_label(window.label())?;
    compacting.stop();
    Ok(())
}

/// El modelo vuelve a leer esa parte entera, si le cabe.
#[tauri::command]
pub async fn conversation_summary_remove(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    message_id: String,
) -> Result<(), ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.require_enabled()?;
    let session = runtime.session()?;
    let guarded = Arc::clone(runtime.guarded());
    blocking(move || {
        guarded
            .summary_delete(&session, &message_id)
            .map_err(guarded_error)
    })
    .await
}
