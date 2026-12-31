//! llama.cpp como tercer motor (T7; decisiones 108 y 109): perfiles, arranque y
//! lectura del servicio.
//!
//! El `llama-server.exe` y el GGUF pueden ser los que instala y descarga ForJalAI
//! (`install`, `basalt_model_download`) u otros que ya estén en el disco.
//!
//! Hechos comprobados en la documentación de la versión 1.2.0
//! (`tools/server/README.md`, leída el 2026-12-22):
//! - `/health` contesta 503 mientras carga el modelo y 200 con
//!   `{"status":"ok"}` cuando está listo.
//! - `/v1/models` da en `data` el modelo cargado, con `owned_by: "llamacpp"` y
//!   sin `status`; su otra colección, `models`, no siempre lleva `id`.
//! - `/props` da en `default_generation_settings.n_ctx` el contexto con el que
//!   arrancó.
//! - Sin `--alias` el modelo se llama como la ruta de su archivo, y `--alias`
//!   separa nombres por comas.
//! - `/apply-template` enseña la petición que se escribiría con un nivel de
//!   pensamiento, sin contestarla.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{Manager, State};

use super::abilities;
use super::basalt;
use super::companions;
use super::config::{Severity, ValidationIssue};
use super::disk_memory::{self, DiskMemory};
use super::error::EngineError;
use super::free_memory;
use super::gguf::{self, GgufInfo, GgufProblem};
use super::http::{LocalHttpClient, MIN_PORT, build_url};
use super::model_folders::ModelFoldersStore;
use super::model_knowledge::CompanionRole;
use super::probe::{port_owned_by_job, sync_get};
use super::profile_origin::{ListedProfile, OwnFolders, contained};
use super::store;
use super::strata_models::{GB, Reserve};
use super::strata_serve::{check_weights_fit, strata_store_command_error};
use super::strata_service::{
    JsonProfileStore, MAX_NAME_LEN, SavedProfile, Stored, StrataProfileCommandError,
    StrataStoreError, create_unique,
};
use super::system_facts::SystemFacts;
use super::tuning::{self, Tuning};
use super::types::{EngineCheckResult, EngineModel, ServerIdentity};
use crate::processes::ipc::{SupervisorCommandError, SupervisorStatusDto, run_blocking};
use crate::processes::supervisor::{ManagedLaunch, Supervisor, SupervisorState, Turn};
use crate::processes::{CaptureConfig, JobHandle, ReadinessProbe, SpawnOptions, tcp_listen_pids};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

mod card;
pub mod versions;
pub(crate) mod vision;

pub(crate) use card::Backend;
use vision::Eyes;
pub(crate) use vision::VISION_OPTION;

pub const ENGINE_ID: &str = "llama-cpp";

/// Todos los identificadores de perfil de llama.cpp empiezan así. Los que la
/// app asigna a los de Basalt y Strata salen de un nombre y nunca llevan «_»,
/// así que con el identificador basta para saber de qué motor es un perfil.
pub const ID_PREFIX: &str = "llama_";

/// Lo que tiene que sobrar, además de los pesos, para leer el modelo
/// directamente del disco: la conversación, el trabajo del motor y Windows. Lo
/// que se lee así ya no se puede soltar de la RAM; como lo lee el motor por su
/// cuenta (`mmap`), sí. Criterio propio.
const DIRECT_READ_MARGIN_GB: f64 = 4.0;

/// Lo que no se deja a las copias de conversaciones ([`LlamaLaunchPlan::fit`]):
/// unos 4 GB de memoria de trabajo del motor (3,7 medidos con Qwen3.8 27B y 2,6
/// con gpt-oss 20B) y 3 para Windows y lo demás que haya abierto. Criterio
/// propio.
const COPIES_MARGIN_GB: f64 = 7.0;
/// Con menos que esto no cabe la copia de una conversación larga.
const MIN_COPIES_GB: f64 = 1.0;
/// Lo que puede llegar a usar el motor si no se le dice nada (`--cache-ram`).
const ENGINE_COPIES_GB: f64 = 8.0;

const SERVER_EXE: &str = "llama-server.exe";
const HOST: &str = "127.0.0.1";

/// ¿Es de llama.cpp este perfil?
pub fn owns(profile_id: &str) -> bool {
    profile_id.starts_with(ID_PREFIX)
}

// ---------------------------------------------------------------------------
// Perfil
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LlamaProfile {
    pub id: String,
    pub name: String,
    /// Ruta de `llama-server.exe`.
    pub exe_path: String,
    /// Ruta del GGUF (la primera parte, si está dividido).
    pub model_path: String,
    pub port: u16,
    /// Ajustes finos ([`super::tuning`]). Vacío = lo decide todo el motor.
    #[serde(default, skip_serializing_if = "Tuning::is_empty")]
    pub tuning: Tuning,
}

pub type LlamaProfileStore = JsonProfileStore<LlamaProfile>;
pub type StoredLlamaProfile = Stored<LlamaProfile>;

impl SavedProfile for LlamaProfile {
    fn id(&self) -> &str {
        &self.id
    }
    fn set_id(&mut self, id: String) {
        self.id = id;
    }
    fn name(&self) -> &str {
        &self.name
    }
    /// Sin tocar el disco: un perfil cuyo modelo se ha movido se puede seguir
    /// leyendo y corrigiendo. Los archivos los mira [`check_files`].
    fn problems(&self) -> Vec<UiText> {
        let mut issues = Vec::new();
        if !store::is_valid_id(&self.id) || !owns(&self.id) {
            issues
                .push(UiText::new("strataProfile.issue.invalidId").text("id", self.id.to_string()));
        }
        let name = self.name.trim();
        if name.is_empty() {
            issues.push(UiText::new("strataProfile.issue.nameEmpty"));
        } else if name.chars().count() > MAX_NAME_LEN {
            issues.push(UiText::new("strataProfile.issue.nameTooLong").int("limit", MAX_NAME_LEN));
        }
        for (field, path) in [
            ("llamaProfile.field.exe", &self.exe_path),
            ("llamaProfile.field.model", &self.model_path),
        ] {
            let path = Path::new(path);
            if !path.is_absolute() {
                issues.push(
                    UiText::new("strataProfile.issue.notAbsolute").ui("field", UiText::new(field)),
                );
            } else if path.components().any(|c| c == Component::ParentDir) {
                issues.push(
                    UiText::new("strataProfile.issue.traversal").ui("field", UiText::new(field)),
                );
            }
        }
        if !is_server_exe(&self.exe_path) {
            issues.push(UiText::new("llamaProfile.issue.notLlamaServer"));
        }
        if self.port < MIN_PORT {
            issues.push(UiText::new("llamaProfile.issue.port").int("minimum", MIN_PORT));
        }
        if !tuning::known_to_llama(&self.tuning) {
            issues.push(UiText::new("strataProfile.issue.unknownTuning"));
        }
        issues
    }
}

fn is_server_exe(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(SERVER_EXE))
}

/// Lo que dicen los archivos de un perfil: qué modelo es, qué se le puede
/// ajustar y qué falla en cada campo (`exePath`, `modelPath` o un ajuste).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlamaProfileCheck {
    pub model: Option<GgufInfo>,
    pub tuning: Vec<tuning::KnobDto>,
    pub issues: Vec<ValidationIssue>,
    /// Aviso sobre el reparto ([`idle_card_notice`]). No impide guardar ni
    /// arrancar.
    pub notice: Option<UiText>,
}

/// Con los ajustes elegidos, la tarjeta queda casi vacía por debajo de esta
/// parte de su memoria.
const IDLE_CARD_SHARE: f64 = 0.25;
/// Y la RAM casi llena si, tras los pesos y lo que se reserva para Windows
/// (decisión 106), queda menos que esto.
const FULL_RAM_LEFT_GB: f64 = 2.0;

/// ¿El reparto pedido deja la tarjeta casi vacía y la RAM casi llena? Pasa,
/// por ejemplo, con una sola capa en la tarjeta: arranca, pero va mucho más
/// lento de lo que el equipo puede (T7, §3).
///
/// Es una estimación con lo que pesa cada capa y lo que puede llegar a ocupar
/// la conversación. Los dos umbrales son criterio propio. No se dice nada si
/// el reparto es automático, si no se sabe cuánto pesa cada capa o si no se
/// conoce la memoria de todas las tarjetas que usa el motor.
pub fn idle_card_notice(
    model: &GgufInfo,
    tuning: &Tuning,
    backend: Backend,
    facts: &SystemFacts,
) -> Option<UiText> {
    let split = tuning::llama_split(tuning)?;
    let weights = model.weights.as_ref()?;
    let card_total = backend.sum_cards(facts, |card| card.memory_total_bytes)?;
    let ram_total = facts.ram_total_bytes?;

    let layers = u32::try_from(weights.layers.len()).ok()?;
    let card_layers = split.card_layers.unwrap_or(u32::MAX);
    // El motor llena la tarjeta desde el final: la salida y las últimas capas.
    let first_on_card = layers.saturating_sub(card_layers.saturating_sub(1));
    let tokens = u64::from(split.context_tokens.or(model.context_length).unwrap_or(0));
    let conversation = (model.conversation_bytes.unwrap_or(0).saturating_mul(tokens) as f64
        * split.conversation_scale) as u64;
    let (mut card, mut ram, mut ram_experts) = (0u64, weights.input, 0u64);
    *(if card_layers > 0 { &mut card } else { &mut ram }) += weights.output;
    for (index, layer) in (0u32..).zip(&weights.layers) {
        let on_card = card_layers > 0 && index >= first_on_card;
        let mut put = |bytes: u64, on_card: bool| {
            *(if on_card { &mut card } else { &mut ram }) += bytes;
        };
        put(layer.rest, on_card);
        put(conversation, on_card && split.conversation_on_card);
        let experts_on_card = on_card && index >= split.ram_expert_layers;
        put(layer.experts, experts_on_card);
        if !experts_on_card {
            ram_experts += layer.experts;
        }
    }
    card += split.expert_cache_bytes.min(ram_experts);

    let gb = |bytes: u64| bytes as f64 / GB;
    let idle = gb(card) < gb(card_total) * IDLE_CARD_SHARE;
    let reserve = Reserve::of(facts.system_ram_bytes).gb();
    let full = gb(ram_total) - reserve - gb(ram) < FULL_RAM_LEFT_GB;
    (idle && full).then(|| {
        UiText::new("llamaProfile.notice.idleCard")
            .num("cardGb", gb(card))
            .num("cardTotalGb", gb(card_total))
            .num("ramGb", gb(ram))
            .num("ramTotalGb", gb(ram_total))
    })
}

/// Comprueba los archivos en disco sin ejecutar nada, y si `chosen` vale para
/// ese modelo. Una ruta vacía no produce hallazgos.
pub fn check_files(exe_path: &str, model_path: &str, chosen: &Tuning) -> LlamaProfileCheck {
    let issue = |field: &str, code: &str, message: UiText| ValidationIssue {
        field: field.to_string(),
        code: code.to_string(),
        message,
        severity: Severity::Error,
    };
    let mut check = LlamaProfileCheck {
        model: None,
        tuning: Vec::new(),
        issues: Vec::new(),
        notice: None,
    };
    if !exe_path.trim().is_empty() {
        if !is_server_exe(exe_path) {
            check.issues.push(issue(
                "exePath",
                "notLlamaServer",
                UiText::new("llamaProfile.issue.notLlamaServer"),
            ));
        } else if !Path::new(exe_path).is_file() {
            check.issues.push(issue(
                "exePath",
                "exeMissing",
                UiText::new("llamaProfile.issue.exeMissing"),
            ));
        }
    }
    if model_path.trim().is_empty() {
        return check;
    }
    match read_model(Path::new(model_path)) {
        Ok(model) => {
            check.tuning = tuning::llama_options(&model);
            check.issues.extend(tuning::validate_llama(&model, chosen));
            check.model = Some(model);
        }
        Err(problem) => {
            let (code, message) = problem_text(problem);
            check.issues.push(issue("modelPath", code, message));
        }
    }
    check
}

/// La cabecera del modelo y lo que lo acompaña, si está a su lado (T12).
pub(crate) fn read_model(path: &Path) -> Result<GgufInfo, GgufProblem> {
    let mut model = gguf::read(path)?;
    model.draft_file = companions::beside(path, model.size_bytes, CompanionRole::Draft);
    Ok(model)
}

/// Código estable y texto de un GGUF que no vale.
pub(crate) fn problem_text(problem: GgufProblem) -> (&'static str, UiText) {
    match problem {
        GgufProblem::Unreadable => (
            "modelUnreadable",
            UiText::new("llamaProfile.issue.modelUnreadable"),
        ),
        GgufProblem::NotGguf => ("notGguf", UiText::new("llamaProfile.issue.notGguf")),
        GgufProblem::NotAModel => ("notAModel", UiText::new("llamaProfile.issue.notAModel")),
        GgufProblem::NotFirstShard => (
            "notFirstShard",
            UiText::new("llamaProfile.issue.notFirstShard"),
        ),
        GgufProblem::MissingShard(name) => (
            "missingShard",
            UiText::new("llamaProfile.issue.missingShard").text("name", name),
        ),
    }
}

/// Antes de guardar: si el modelo se puede leer, los ajustes tienen que valer
/// para él. (Al arrancar se vuelve a comprobar.)
fn settle(profile: &LlamaProfile) -> Result<(), StrataStoreError> {
    let Ok(model) = read_model(Path::new(&profile.model_path)) else {
        return Ok(());
    };
    let issues = tuning::validate_llama(&model, &profile.tuning);
    if issues.is_empty() {
        return Ok(());
    }
    Err(StrataStoreError::InvalidProfile(
        issues.into_iter().map(|issue| issue.message).collect(),
    ))
}

// ---------------------------------------------------------------------------
// Arranque
// ---------------------------------------------------------------------------

/// Arranque ya resuelto y comprobado; no se ha creado ningún proceso.
#[derive(Debug)]
pub struct LlamaLaunchPlan {
    pub options: SpawnOptions,
    pub port: u16,
    pub profile_id: String,
    /// Lo que ocupan los pesos, si no caben en memoria no se arranca. `None` =
    /// el perfil pide leerlos del disco.
    pub weights_bytes: Option<u64>,
    /// Elegir cómo se lee el modelo según la memoria que sobre. `None` = lo
    /// dice el perfil, o el motor no es de ForJalAI.
    direct_read: Option<SpareMemory>,
    /// Poner tope a las copias de conversaciones que guarda el motor. `None` =
    /// no es de ForJalAI, y puede no conocer la opción.
    copies: Option<SpareMemory>,
    /// Puede elegir con cuántos hilos se lee: lo deja el perfil, y el motor es de
    /// ForJalAI.
    read_threads: bool,
    /// Para qué tarjetas es el motor.
    backend: Backend,
    /// Los ajustes del perfil, si el motor es de ForJalAI y se le puede preparar para
    /// la tarjeta ([`Backend::adapt`]).
    adapts: Option<Tuning>,
    /// Lo que pesa la tabla de entrada: se queda siempre en la RAM.
    input_bytes: u64,
    /// Con qué puede ver imágenes. `None` = no ve, no se ha bajado, o el motor no es de ForJalAI.
    vision: Option<Eyes>,
}

/// Con qué memoria se cuenta al arrancar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpareMemory {
    /// El motor llena la tarjeta y deja el resto en la RAM.
    CardAndRam,
    /// Reparto a mano: no se sabe cuánto va a la tarjeta.
    Ram,
}

impl LlamaLaunchPlan {
    /// Lo que depende del equipo en ese momento: que el modelo quepa (decisión
    /// 106), cómo leerlo del disco (decisión 116), cuánta memoria puede usar el
    /// motor para guardar copias (decisión 120), cuánta de la tarjeta (T11) y con
    /// cuántos hilos lee (T12).
    pub(crate) fn fit(&mut self, facts: &SystemFacts) -> Result<(), SupervisorCommandError> {
        if !self
            .vision
            .as_ref()
            .is_some_and(|eyes| self.has_room_for(eyes, facts))
        {
            self.only_see_if_wanted();
        }
        let sight = self.vision.as_ref().map_or(0, Eyes::bytes);
        let weights = self.weights_bytes.map(|bytes| bytes + sight);
        check_free_memory(weights, self.backend, facts)?;
        if let Some(tuning) = &self.adapts {
            self.backend.adapt(&mut self.options.args, tuning, facts);
        }
        if self
            .spare_gb(self.direct_read, facts)
            .is_some_and(|spare| spare >= DIRECT_READ_MARGIN_GB)
        {
            self.options
                .args
                .extend(["--load-mode", "dio"].map(str::to_string));
        }
        if let Some(mib) = self.copies_mib(facts) {
            self.options
                .args
                .extend(["--cache-ram".to_string(), mib.to_string()]);
        }
        if let Some(threads) = self.all_threads(facts) {
            self.options
                .args
                .extend(["--threads-batch".to_string(), threads.to_string()]);
        }
        Ok(())
    }

    /// Todos los hilos del procesador, para leer, si es él quien lee. Escribir lo frena
    /// la RAM y con más hilos va igual; leer lo frenan las cuentas. Medido con gpt-oss
    /// 20B sin tarjeta en un Ryzen 5 5600X (6 núcleos y 12 hilos, 2026-12-26): de 48 a
    /// 64 tokens por segundo. Con una tarjeta lee ella, y no se nota.
    fn all_threads(&self, facts: &SystemFacts) -> Option<u32> {
        let (all, cores) = (facts.logical_cores?, facts.physical_cores?);
        (self.read_threads && all > cores && self.backend.has_no_card(facts)).then_some(all)
    }

    /// Que pueda guardar en esa carpeta lo que lea ([`disk_memory`]). Solo el de ForJalAI: otro
    /// puede no conocer la opción, y no arrancaría.
    ///
    /// Sin más, el motor atiende a cualquier página web abierta en el navegador, y así podría pedirle
    /// que llenara el disco. Con `--cors-origins localhost` le contesta 403 (comprobado con b13368).
    /// A los programas, que no dicen venir de ninguna página, les contesta como siempre.
    fn remember_in(&mut self, folder: &Path) {
        if self.adapts.is_some() {
            let folder = folder.to_string_lossy();
            let more = [
                disk_memory::SAVE_OPTION,
                &folder,
                "--cors-origins",
                "localhost",
            ];
            self.options.args.extend(more.map(str::to_string));
        }
    }

    /// ¿Es el motor para la tarjeta de este equipo?
    fn check_card(&self, facts: &SystemFacts) -> Result<(), SupervisorCommandError> {
        match self.backend.idle_card(facts) {
            Some(_) => Err(SupervisorCommandError::new(
                "wrongCard",
                UiText::new("llamaProfile.error.wrongCard"),
                Vec::new(),
            )),
            None => Ok(()),
        }
    }

    /// Memoria libre que quedaría tras cargar los pesos. `None` = no hay que
    /// mirarla, o no se sabe.
    fn spare_gb(&self, memory: Option<SpareMemory>, facts: &SystemFacts) -> Option<f64> {
        let card = match memory? {
            SpareMemory::CardAndRam => self.backend.free_memory(facts).unwrap_or(0),
            SpareMemory::Ram => 0,
        };
        let free = facts.ram_available_bytes? + card;
        Some((free as f64 - self.weights_bytes? as f64) / GB)
    }

    /// Tope a las copias que el motor guarda en la RAM de cada conversación
    /// distinta, para no releerla al volver. De fábrica llega a 8 GB: con Qwen3.8
    /// 27B, cuatro conversaciones largas dejaban el equipo sin memoria. `None` =
    /// lo de fábrica vale, o no se sabe.
    fn copies_mib(&self, facts: &SystemFacts) -> Option<u64> {
        let room = self.spare_gb(self.copies, facts)? - COPIES_MARGIN_GB;
        if room >= ENGINE_COPIES_GB {
            return None;
        }
        Some(if room < MIN_COPIES_GB {
            0
        } else {
            (room * GB) as u64 >> 20
        })
    }
}

/// ¿Lo instaló ForJalAI? De un motor ajeno no se sabe qué opciones admite, y una
/// que no conozca le impide arrancar.
pub(crate) fn own_engine(app: &tauri::AppHandle, exe_path: &str) -> bool {
    super::install::app_installation_root(app)
        .is_some_and(|root| contained(exe_path, &root.to_string_lossy()))
}

/// Nombre con el que el motor anuncia el modelo: el de su archivo.
fn alias(model_path: &Path) -> String {
    let stem = model_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().replace(',', " "))
        .unwrap_or_default();
    // «modelo-00001-of-00004» → «modelo».
    let name = match stem.rsplit_once("-00001-of-") {
        Some((name, total)) if total.len() == 5 => name,
        _ => &stem,
    };
    name.trim().to_string()
}

fn server_args(profile: &LlamaProfile, model: &GgufInfo, own: bool) -> Vec<String> {
    let mut args = vec!["--model".to_string(), profile.model_path.clone()];
    let alias = alias(Path::new(&profile.model_path));
    if !alias.is_empty() {
        args.extend(["--alias".to_string(), alias]);
    }
    args.extend([
        "--host".to_string(),
        HOST.to_string(),
        "--port".to_string(),
        profile.port.to_string(),
        // Ni descargas ni la página web propia del motor.
        "--offline".to_string(),
        "--no-ui".to_string(),
    ]);
    args.extend(tuning::llama_args(model, &profile.tuning, own));
    args
}

/// El entorno saneado de siempre, sin las variables `LLAMA_ARG_*` del usuario,
/// que cambiarían el arranque sin que el perfil lo diga. Con las bibliotecas de
/// AMD, si `program` las necesita.
pub(crate) fn launch_environment(program: &Path) -> Vec<(String, String)> {
    let mut env = super::prepare::sanitized_environment();
    env.extend(super::strata::inherited_system_path_env());
    card::add_libraries(&mut env, program);
    env
}

/// [`plan_for`] de un perfil guardado.
#[cfg(test)]
fn build_launch_plan(
    store: &LlamaProfileStore,
    profile_id: &str,
    own_engine: &dyn Fn(&str) -> bool,
) -> Result<LlamaLaunchPlan, SupervisorCommandError> {
    let profile = store
        .get(profile_id)
        .map_err(|err| strata_store_command_error(&err))?
        .profile;
    let own = own_engine(&profile.exe_path);
    plan_for(profile, own)
}

/// Preflight del arranque: perfil, archivos, ajustes y puerto, en ese orden. El
/// perfil puede no estar guardado (el otro reparto de una comparación). Con un
/// motor propio (`own`), ForJalAI elige en lo que el perfil deja en automático.
pub(crate) fn plan_for(
    profile: LlamaProfile,
    own: bool,
) -> Result<LlamaLaunchPlan, SupervisorCommandError> {
    let invalid = |message: UiText| {
        UiText::new("supervisor.error.invalidProfileBecause")
            .text("id", profile.id.clone())
            .ui("message", message)
    };
    let problems = profile.problems();
    if let Some(first) = problems.first().cloned() {
        let mut error = strata_store_command_error(&StrataStoreError::InvalidProfile(problems));
        error.message = invalid(first);
        return Err(error);
    }

    let check = check_files(&profile.exe_path, &profile.model_path, &profile.tuning);
    let (None, Some(model)) = (check.issues.first(), &check.model) else {
        let code = if check
            .issues
            .iter()
            .any(|issue| matches!(issue.field.as_str(), "exePath" | "modelPath"))
        {
            "pathsInvalid"
        } else {
            "invalidProfile"
        };
        let first = check.issues.first().map_or_else(
            || UiText::new("strataProfile.issue.notValid"),
            |issue| issue.message.clone(),
        );
        return Err(SupervisorCommandError::new(
            code,
            invalid(first),
            check.issues,
        ));
    };

    let occupied = |text: &'static str| {
        SupervisorCommandError::new(
            "portOccupied",
            UiText::new(text).int("port", profile.port),
            Vec::new(),
        )
    };
    match tcp_listen_pids(profile.port) {
        Ok(pids) if pids.is_empty() => {}
        Ok(_) => return Err(occupied("supervisor.error.portInUse")),
        Err(_) => return Err(occupied("supervisor.error.portNotChecked")),
    }

    let program = PathBuf::from(&profile.exe_path);
    // En la carpeta de un motor ajeno no se escribe.
    #[cfg(windows)]
    if own {
        super::vc_runtime::lend(&program);
    }
    let args = server_args(&profile, model, own);
    let backend = Backend::of(&program);
    let options = SpawnOptions {
        args,
        working_dir: program.parent().map(Path::to_path_buf),
        env: Some(launch_environment(&program)),
        program,
        hide_window: true,
    };
    let memory = if tuning::llama_split(&profile.tuning).is_some() {
        SpareMemory::Ram
    } else {
        SpareMemory::CardAndRam
    };
    Ok(LlamaLaunchPlan {
        options,
        port: profile.port,
        weights_bytes: (!tuning::llama_reads_from_disk(&profile.tuning))
            .then_some(model.size_bytes),
        direct_read: (own && tuning::llama_load_is_automatic(&profile.tuning)).then_some(memory),
        copies: own.then_some(memory),
        read_threads: own && tuning::llama_read_threads_are_automatic(&profile.tuning),
        backend,
        input_bytes: model.weights.as_ref().map_or(0, |weights| weights.input),
        vision: None,
        adapts: own.then_some(profile.tuning),
        profile_id: profile.id,
    })
}

/// La misma regla que con Strata: un modelo que no cabe en la memoria libre se
/// relee del disco sin parar y bloquea el equipo. Solo cuentan las tarjetas que
/// usa ese motor: con uno que no es para la de este equipo, el modelo va entero
/// a la RAM (T11). Si no se sabe qué tarjetas hay, no se afirma que no quepa.
fn check_free_memory(
    weights_bytes: Option<u64>,
    backend: Backend,
    facts: &SystemFacts,
) -> Result<(), SupervisorCommandError> {
    let Some(bytes) = weights_bytes else {
        return Ok(());
    };
    let card = match (backend.free_memory(facts), backend.idle_card(facts)) {
        (Some(free), _) => free,
        (None, Some(_)) => 0,
        (None, None) => return Ok(()),
    };
    check_weights_fit(bytes as f64 / GB, facts.ram_available_bytes, card)
}

/// Listo = el puerto es de un proceso del motor lanzado y `/health` dice
/// `ok`. Se comprueba de quién es el puerto antes y después de preguntar.
#[derive(Debug, Clone)]
struct LlamaReadinessProbe {
    port: u16,
}

impl ReadinessProbe for LlamaReadinessProbe {
    fn is_ready(&self, pid: u32, job: &JobHandle) -> bool {
        port_owned_by_job(self.port, pid, job)
            && sync_get(self.port, "/health").is_ok_and(|response| {
                response.status == 200
                    && serde_json::from_slice::<Value>(&response.body)
                        .is_ok_and(|json| json.get("status").and_then(Value::as_str) == Some("ok"))
            })
            && port_owned_by_job(self.port, pid, job)
    }
}

/// Lanza el plan en el supervisor (bloqueante).
pub(crate) fn launch(
    supervisor: &Supervisor,
    plan: &LlamaLaunchPlan,
    turn: Turn,
) -> Result<(), SupervisorCommandError> {
    if let Some(eyes) = &plan.vision {
        eyes.read_ahead();
    }
    supervisor.start_in_turn(
        &plan.options,
        Arc::new(LlamaReadinessProbe { port: plan.port }),
        CaptureConfig::default(),
        Some(ManagedLaunch {
            profile_id: plan.profile_id.clone(),
            port: plan.port,
        }),
        turn,
    )?;
    Ok(())
}

/// Cómo se ha pedido el arranque ([`llama_service_start`]).
#[derive(Debug, Clone, Copy)]
struct Wish {
    automatic: bool,
    images: bool,
}

/// Arranca ese perfil con el motor que dice (bloqueante). Vuelve con el arranque
/// aceptado: su generación.
fn start_one(
    app: &tauri::AppHandle,
    profile: &LlamaProfile,
    turn: Turn,
    wish: Wish,
) -> Result<u64, SupervisorCommandError> {
    let own = own_engine(app, &profile.exe_path);
    let mut plan = plan_for(profile.clone(), own)?;
    plan.look_with(vision::models_folder(app).as_deref(), wish.images);
    let supervisor = app.state::<Arc<Supervisor>>();
    // Con otro motor en marcha manda el rechazo del supervisor
    // (`alreadyActive`), no el de la memoria que ese motor ocupa.
    let free = matches!(turn, Turn::Instead(_))
        || matches!(
            supervisor.status().state,
            SupervisorState::Stopped | SupervisorState::Error
        );
    let facts =
        free.then(|| tauri::async_runtime::block_on(free_memory::before_start(app, &supervisor)));
    if let Some(facts) = facts.flatten() {
        if wish.automatic {
            plan.check_card(&facts)?;
        }
        plan.fit(&facts)?;
    } else {
        plan.only_see_if_wanted();
    }
    plan.open_eyes();
    let disk_memory = app.state::<Arc<DiskMemory>>();
    if let Some(folder) = disk_memory.folder() {
        plan.remember_in(folder);
    }
    let launched = launch(&supervisor, &plan, turn);
    let generation = supervisor.last_run_generation();
    launched.inspect_err(|_| {
        // No se ha llegado a crear: quien lo pidió ya lo sabe.
        if turn == Turn::WithSpare {
            supervisor.no_spare(generation);
        }
    })?;
    let options = &plan.options;
    disk_memory.started(generation, plan.port, &options.program, &options.args);
    Ok(generation)
}

// ---------------------------------------------------------------------------
// Lectura del servicio
// ---------------------------------------------------------------------------

/// Modelos de la respuesta de `/v1/models`.
///
/// El motor no dice en qué estado está cada modelo: si contesta aquí, es que
/// ya lo cargó (mientras carga da 503). Dormido no se declara: despierta solo
/// con el siguiente mensaje.
fn parse_models(body: &Value) -> Result<Vec<EngineModel>, EngineError> {
    let data = body.get("data").ok_or(EngineError::BadStructure)?;
    let mut models = basalt::parse_models(&json!({ "data": data }))?;
    for model in &mut models {
        model.status = Some("loaded".to_string());
        model.asleep = None;
    }
    Ok(models)
}

async fn read_models(
    http: &LocalHttpClient,
    port: u16,
) -> Result<(u16, Vec<EngineModel>, Option<Value>), EngineError> {
    let response = http.get_json(port, basalt::MODELS_PATH).await?;
    let mut models = parse_models(&response.json)?;
    // Mejor esfuerzo: sin esto solo falta decir cuánto contexto hay.
    let props = abilities::props(http, port).await;
    let context = props
        .as_ref()
        .and_then(|props| props.pointer("/default_generation_settings/n_ctx"))
        .and_then(Value::as_i64);
    let tools = props.as_ref().and_then(abilities::uses_tools);
    let sees = props.as_ref().is_some_and(abilities::sees);
    for model in &mut models {
        model.context_tokens = context;
        model.tools = tools;
        if sees {
            model.input_modalities = Some(["text", "image"].map(str::to_string).to_vec());
        }
    }
    Ok((response.status, models, props))
}

/// Lista viva de modelos, para resolver a cuál va un mensaje del chat.
pub(crate) async fn live_models(port: u16) -> Result<Vec<EngineModel>, EngineError> {
    Ok(read_models(&LocalHttpClient::new(), port).await?.1)
}

/// Compilación que declara el motor («b13368-…»), si la dice.
pub(crate) async fn build_info(port: u16) -> Option<String> {
    let props = LocalHttpClient::new().get_json(port, "/props").await.ok()?;
    let build = props.json.get("build_info")?.as_str()?.trim();
    (!build.is_empty()).then(|| build.chars().take(64).collect())
}

/// Comprueba el servicio, solo leyendo. Los fallos viajan en el resultado.
pub async fn check(port: u16) -> EngineCheckResult {
    let mut result = EngineCheckResult {
        engine: ENGINE_ID.to_string(),
        url: build_url(port, basalt::MODELS_PATH),
        reachable: true,
        http_status: None,
        identity: ServerIdentity::NotChecked,
        models: Vec::new(),
        checked_at_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        error_code: None,
        error: None,
    };
    let http = LocalHttpClient::new();
    match read_models(&http, port).await {
        Ok((status, mut models, props)) => {
            result.http_status = Some(status);
            let is_llama = !models.is_empty()
                && models
                    .iter()
                    .all(|model| model.owned_by.as_deref() == Some("llamacpp"));
            result.identity = if is_llama {
                ServerIdentity::Verified
            } else {
                ServerIdentity::Mismatch
            };
            if let (true, Some(props)) = (is_llama, props) {
                let options = abilities::by_writing(&http, port, &props).await;
                for model in &mut models {
                    model.thinking.clone_from(&options);
                }
            }
            result.models = models;
        }
        Err(error) => {
            result.reachable = !matches!(error, EngineError::Unreachable | EngineError::Timeout);
            if let EngineError::HttpStatus(code) = error {
                result.http_status = Some(code);
            }
            result.error_code = Some(error.code().to_string());
            result.error = Some(error.text());
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

/// Perfiles de llama.cpp guardados, con su procedencia.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn llama_profiles_list(
    app: tauri::AppHandle,
    store: State<'_, LlamaProfileStore>,
    folders: State<'_, ModelFoldersStore>,
) -> Result<Vec<ListedProfile<StoredLlamaProfile>>, StrataProfileCommandError> {
    let own = OwnFolders::resolve(&app, &folders);
    Ok(store
        .scan()?
        .profiles
        .into_iter()
        .map(|stored| ListedProfile {
            // La misma regla que Basalt: motor y modelo en carpetas de la app.
            origin: own.basalt(&stored.profile.exe_path, &stored.profile.model_path),
            stored,
        })
        .collect())
}

/// Crea un perfil. Con `id` vacío lo asigna Rust; nunca sobrescribe otro.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn llama_profiles_create(
    app: tauri::AppHandle,
    profile: LlamaProfile,
    store: State<'_, LlamaProfileStore>,
) -> Result<StoredLlamaProfile, StrataProfileCommandError> {
    settle(&profile)?;
    let created = create_unique(store.inner(), &profile, ID_PREFIX)?;
    versions::picked(&app, &created.profile);
    Ok(created)
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn llama_profiles_update(
    app: tauri::AppHandle,
    profile: LlamaProfile,
    store: State<'_, LlamaProfileStore>,
) -> Result<StoredLlamaProfile, StrataProfileCommandError> {
    settle(&profile)?;
    let before = store.get(&profile.id)?.profile;
    let updated = store.update(&profile)?;
    if before.exe_path != profile.exe_path {
        versions::picked(&app, &profile);
    }
    Ok(updated)
}

/// Borra el perfil, también si está dañado. Nunca toca el motor ni el modelo.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn llama_profiles_delete(
    id: String,
    store: State<'_, LlamaProfileStore>,
    versions: State<'_, versions::Versions>,
) -> Result<Option<StoredLlamaProfile>, StrataProfileCommandError> {
    let deleted = store.delete(&id)?;
    versions.forget(&id);
    Ok(deleted)
}

/// Comando IPC de [`check_files`], con el aviso sobre el reparto. En un hilo
/// aparte: la cabecera de un GGUF puede ocupar varios MB y estar en un disco
/// lento.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn llama_profile_check(
    app: tauri::AppHandle,
    cache: State<'_, crate::system::cache::SystemFactsCache>,
    exe_path: String,
    model_path: String,
    tuning: Tuning,
) -> Result<LlamaProfileCheck, SupervisorCommandError> {
    let facts = crate::system::ipc::resolve_system_facts(&app, &cache, false).await;
    run_blocking(UiText::new("supervisor.work.checkLlama"), move || {
        let mut check = check_files(&exe_path, &model_path, &tuning);
        // Con ajustes que no valen se dice primero lo que hay que corregir.
        if let (Some(model), Ok(now), true) = (&check.model, &facts, check.issues.is_empty()) {
            let backend = Backend::of(Path::new(&exe_path));
            check.notice = idle_card_notice(model, &tuning, backend, &now.facts);
        }
        Ok(check)
    })
    .await
}

/// Arranca el motor con un perfil guardado. Solo viaja el identificador.
/// Vuelve con el arranque aceptado (`starting`), nunca afirmando que ya
/// contesta. Se para con `supervisor_stop`, como los demás. Si hay una versión
/// del motor más nueva que la suya, prueba antes con ella ([`versions`]).
///
/// `automatic` = lo pide ForJalAI al abrirse, no el usuario. Entonces no arranca un
/// motor hecho para otra tarjeta, que llenaría la RAM para ir mucho más despacio
/// (T11): el usuario verá por qué, y podrá cambiarlo o arrancarlo así.
///
/// `images` = hay una imagen esperando: que vea, aunque escriba más despacio (T13).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn llama_service_start(
    app: tauri::AppHandle,
    profile_id: String,
    automatic: Option<bool>,
    images: Option<bool>,
    supervisor: State<'_, Arc<Supervisor>>,
    store: State<'_, LlamaProfileStore>,
) -> Result<SupervisorStatusDto, SupervisorCommandError> {
    let profile = store
        .get(&profile_id)
        .map_err(|err| strata_store_command_error(&err))?
        .profile;
    let newer = versions::newer_for(&app, &profile).await;
    let live = versions::Live {
        app,
        wish: Wish {
            automatic: automatic == Some(true),
            images: images == Some(true),
        },
    };
    let supervisor = Arc::clone(supervisor.inner());
    let status = run_blocking(UiText::new("supervisor.work.startLlama"), move || {
        let after = versions::begin(&live, &profile, newer.as_ref())?;
        let status = supervisor.status();
        if let Some(newer) = newer {
            versions::follow_aside(live, profile, newer, after);
        }
        Ok(status)
    })
    .await?;
    Ok(SupervisorStatusDto::from_status(&status))
}

#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("llamaProfile.error.wrongCard", &[]),
    UiCode::new("llamaProfile.field.exe", &[]),
    UiCode::new("llamaProfile.field.model", &[]),
    UiCode::new("llamaProfile.issue.notLlamaServer", &[]),
    UiCode::new("llamaProfile.issue.exeMissing", &[]),
    UiCode::new("llamaProfile.issue.modelUnreadable", &[]),
    UiCode::new("llamaProfile.issue.notGguf", &[]),
    UiCode::new("llamaProfile.issue.notAModel", &[]),
    UiCode::new("llamaProfile.issue.notFirstShard", &[]),
    UiCode::new(
        "llamaProfile.issue.missingShard",
        &[("name", ParamKind::Text)],
    ),
    UiCode::new("llamaProfile.issue.port", &[("minimum", ParamKind::Int)]),
    UiCode::new(
        "llamaProfile.notice.idleCard",
        &[
            ("cardGb", ParamKind::Number),
            ("cardTotalGb", ParamKind::Number),
            ("ramGb", ParamKind::Number),
            ("ramTotalGb", ParamKind::Number),
        ],
    ),
];

#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod tests;
