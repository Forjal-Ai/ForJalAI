//! Que el modelo vea imágenes (T13): el archivo que lo hace posible (`--mmproj`), cuándo se carga con
//! él, y qué modelos del usuario pueden.
//!
//! Tenerlo siempre cargado no sale gratis en todas las tarjetas: solo va con el modelo si cabe de sobra.
//! Si no, cuando hay una imagen esperando.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;

use super::super::model_downloads::DownloadTargetDto;
use super::super::model_knowledge::{GgufDownload, memory_to_see};
use super::super::system_facts::SystemFacts;
use super::super::{basalt_model_download, companions, disk_memory, tuning};
use super::{LlamaLaunchPlan, LlamaProfile, LlamaProfileStore, SpareMemory, own_engine};
use crate::processes::ipc::{SupervisorCommandError, run_blocking};
use crate::ui_text::UiText;

/// Con esto el motor ve imágenes.
pub(crate) const VISION_OPTION: &str = "--mmproj";
/// Lo que ocupa trabajar, además del modelo y la conversación, y lo que se deja libre: por encima de
/// lo medido con Ornith 9B (0,6 GB).
const WORKING_BYTES: u64 = 1_200_000_000;

/// Con qué ve el modelo que se arranca (T13).
#[derive(Debug, Clone)]
pub(super) struct Eyes {
    file: PathBuf,
    pack: &'static GgufDownload,
    detail_tokens: Option<u32>,
    /// Hay una imagen esperando. Si no, solo se carga si no le quita sitio al modelo.
    wanted: bool,
}

impl Eyes {
    pub(super) fn bytes(&self) -> u64 {
        file_size(&self.file)
    }

    /// Trae a la memoria el archivo entero, leyéndolo seguido. El motor lo lee en trozos diminutos: la
    /// primera vez en el día, el arranque de Ornith 9B tardaba 17 segundos en vez de 5, y así son 0,7
    /// más (RTX 3060, 2026-12-27).
    pub(super) fn read_ahead(&self) {
        let file = self.file.clone();
        std::thread::spawn(move || {
            let Ok(mut file) = std::fs::File::open(file) else {
                return;
            };
            let mut piece = vec![0; 8 << 20];
            while file.read(&mut piece).is_ok_and(|read| read > 0) {}
        });
    }
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

impl LlamaLaunchPlan {
    /// Con qué ve imágenes el modelo, si puede y ya se ha bajado. `wanted`: hay una esperando.
    pub(super) fn look_with(&mut self, models: Option<&Path>, wanted: bool) {
        let (Some(_), Some(model)) = (
            &self.adapts,
            disk_memory::given(&self.options.args, "--model"),
        ) else {
            return;
        };
        let model = PathBuf::from(model);
        self.vision = companions::vision(&model, file_size(&model), models).and_then(|vision| {
            Some(Eyes {
                file: vision.file?,
                pack: vision.pack,
                detail_tokens: vision.known.detail_tokens,
                wanted,
            })
        });
    }

    /// No cabe con el modelo, o no se sabe: solo si hay una imagen esperando.
    pub(super) fn only_see_if_wanted(&mut self) {
        self.vision = self.vision.take().filter(|eyes| eyes.wanted);
    }

    /// ¿Cabe en la tarjeta con el modelo entero y su conversación llena? Entonces verlo no cuesta
    /// nada: medido con Ornith 9B en una RTX 3060 de 12 GB, 1,1 GB más y la misma velocidad. En una de
    /// 8 GB escribía a 29 tokens por segundo en vez de a 45.
    pub(super) fn has_room_for(&self, eyes: &Eyes, facts: &SystemFacts) -> bool {
        // Con el reparto a mano no se sabe cuánto va a la tarjeta.
        let (Some(SpareMemory::CardAndRam), Some(tuning)) = (self.copies, &self.adapts) else {
            return false;
        };
        let (Some(free), Some(weights)) = (self.backend.free_memory(facts), self.weights_bytes)
        else {
            return false;
        };
        let tokens = tuning::llama_context(tuning).map_or(0, u64::from);
        let conversation = tokens * eyes.pack.max_conversation_bytes_per_token();
        let needed = (weights - self.input_bytes.min(weights))
            .saturating_add(conversation)
            .saturating_add(memory_to_see(eyes.bytes()))
            .saturating_add(WORKING_BYTES);
        tokens > 0 && needed <= free
    }

    /// Le dice al motor con qué ver.
    pub(super) fn open_eyes(&mut self) {
        let Some(eyes) = &self.vision else { return };
        let mut more = vec![
            VISION_OPTION.to_string(),
            eyes.file.to_string_lossy().into_owned(),
        ];
        if let Some(tokens) = eyes.detail_tokens {
            for option in ["--image-min-tokens", "--image-max-tokens"] {
                more.extend([option.to_string(), tokens.to_string()]);
            }
        }
        self.options.args.extend(more);
    }
}

/// Un perfil cuyo modelo puede ver imágenes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileVisionDto {
    pub profile_id: String,
    /// Cómo se llama el modelo: «Ornith 1.5 9B».
    pub model_name: String,
    /// Con este nombre se pide la descarga de lo que le falta.
    pub pack_id: String,
    /// Lo que pesa.
    pub bytes: u64,
    /// Ya está bajado.
    pub ready: bool,
    /// Lee bien la letra pequeña.
    pub small_print: bool,
}

/// `None` = no ve, no está en la tabla, o su motor no es de ForJalAI y no se sabe si puede.
pub(super) fn of_profile(
    profile: &LlamaProfile,
    own: bool,
    models: Option<&Path>,
) -> Option<ProfileVisionDto> {
    let model = Path::new(&profile.model_path);
    let vision = companions::vision(model, file_size(model), models).filter(|_| own)?;
    Some(ProfileVisionDto {
        profile_id: profile.id.clone(),
        model_name: DownloadTargetDto::pack(vision.pack.file_stem).model_name,
        pack_id: vision.pack.vision_id(),
        bytes: vision.known.size_bytes,
        ready: vision.file.is_some(),
        small_print: vision.known.small_print,
    })
}

/// Dónde baja ForJalAI los modelos de llama.cpp.
pub(super) fn models_folder(app: &tauri::AppHandle) -> Option<PathBuf> {
    let paths = basalt_model_download::app_model_paths(app).ok()?;
    Some(paths.gguf_dir())
}

/// Los perfiles que pueden ver imágenes. Solo mira el disco.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn llama_vision_profiles(
    app: tauri::AppHandle,
    store: State<'_, LlamaProfileStore>,
) -> Result<Vec<ProfileVisionDto>, SupervisorCommandError> {
    // Uno que no se puede leer no esconde los demás.
    let scan = store
        .scan()
        .map_err(|error| super::strata_store_command_error(&error))?;
    let profiles = scan.profiles;
    run_blocking(UiText::new("supervisor.work.checkLlama"), move || {
        let models = models_folder(&app);
        Ok(profiles
            .iter()
            .map(|stored| &stored.profile)
            .filter_map(|it| of_profile(it, own_engine(&app, &it.exe_path), models.as_deref()))
            .collect())
    })
    .await
}
