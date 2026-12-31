//! Que cada modelo se pase solo a la versión nueva de llama.cpp (T16, decisión 204).
//!
//! Al cargarlo se prueba con la más nueva que haya instalado ForJalAI. Si arranca, se queda con
//! ella. Si no, arranca con la suya y se apunta, para no probarla otra vez: el usuario lo ve, y puede
//! pedir que se vuelva a probar. Así un perfil no apunta nunca a una versión con la que no ha
//! arrancado, y la anterior no se puede quitar mientras alguno la necesite.
//!
//! Solo llama.cpp. Una versión de Basalt puede rechazar modelos preparados para las anteriores, y
//! Strata prepara cada modelo para la suya.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use super::{Backend, ENGINE_ID, LlamaProfile, LlamaProfileStore, StoredLlamaProfile};
use crate::engines::catalog::{compare_versions, parse_version};
use crate::engines::install;
use crate::engines::profile_origin::contained;
use crate::engines::speed_test_store::{ResultFile, SpeedStoreError};
use crate::engines::system_facts::SystemFacts;
use crate::processes::ipc::SupervisorCommandError;
use crate::processes::supervisor::{Started, Supervisor, SupervisorState, Turn};
use crate::system::cache::SystemFactsCache;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

pub const FILE_NAME: &str = "llama-versions.json";
const SCHEMA_VERSION: u32 = 1;
/// Cada cuánto se mira en qué ha quedado un arranque.
const POLL: Duration = Duration::from_millis(100);
/// Lo que se espera a que quede apuntado, cuando ya se sabe.
const NOTING: Duration = Duration::from_secs(2);

/// Una versión de llama.cpp que ha instalado ForJalAI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Installed {
    id: String,
    version: String,
    dir: PathBuf,
    exe: PathBuf,
}

/// De la más nueva a la más antigua. Las que ya no tienen su programa no cuentan.
fn installed(engines: &Path) -> Vec<Installed> {
    let mut found: Vec<_> = install::scan_receipts(engines)
        .receipts
        .into_iter()
        .filter(|receipt| receipt.engine_id == ENGINE_ID)
        .filter_map(|receipt| {
            let exe = receipt.exe_path().filter(|exe| exe.is_file())?;
            let order = parse_version(&receipt.version)?;
            let one = Installed {
                id: receipt.installation_id,
                version: receipt.version,
                dir: receipt.install_dir.into(),
                exe,
            };
            Some((order, one))
        })
        .collect();
    found.sort_by(|(one, _), (other, _)| compare_versions(other, one));
    found.into_iter().map(|(_, one)| one).collect()
}

/// La que usa ese perfil. `None` = un motor que no es de ForJalAI.
fn used_by<'a>(profile: &LlamaProfile, installed: &'a [Installed]) -> Option<&'a Installed> {
    installed
        .iter()
        .find(|one| contained(&profile.exe_path, &one.dir.to_string_lossy()))
}

// ---------------------------------------------------------------------------
// Los que no pasan a la nueva
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Why {
    /// No arrancó con ella, y con la suya sí.
    Failed,
    /// Lo ha decidido el usuario.
    Chosen,
}

/// Un perfil que no pasa a esa versión. A la siguiente, sí: cada una se prueba una vez.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stay {
    profile_id: String,
    version: String,
    why: Why,
    /// El usuario ya lo sabe.
    seen: bool,
}

/// Lo apuntado. Si el archivo se estropea se empieza otro: lo peor que pasa es que se vuelva a
/// probar una versión.
pub struct Versions {
    path: PathBuf,
    stays: ResultFile<Stay>,
    /// Se está siguiendo un arranque.
    following: AtomicBool,
}

impl Versions {
    pub fn new(path: PathBuf) -> Self {
        Self {
            stays: ResultFile::new(path.clone(), SCHEMA_VERSION..=SCHEMA_VERSION),
            path,
            following: AtomicBool::new(false),
        }
    }

    /// La interfaz pregunta en cuanto ve el modelo listo. Que no lo haga antes de que quede
    /// apuntado: solo se espera si ya se sabe cómo ha acabado el arranque.
    fn wait_noted(&self, still_starting: impl Fn() -> bool) {
        let limit = Instant::now() + NOTING;
        while self.following.load(Ordering::SeqCst) && !still_starting() && Instant::now() < limit {
            std::thread::sleep(POLL / 5);
        }
    }

    fn all(&self) -> Vec<Stay> {
        self.stays.list().unwrap_or_default()
    }

    fn change(&self, edit: impl Fn(&mut Vec<Stay>) -> bool) {
        if matches!(self.stays.change(&edit), Err(SpeedStoreError::Unusable)) {
            let _ = std::fs::remove_file(&self.path);
            let _ = self.stays.change(&edit);
        }
    }

    fn stay(&self, profile_id: &str, version: &str, why: Why) {
        self.change(|stays| {
            stays.retain(|stay| stay.profile_id != profile_id);
            stays.push(Stay {
                profile_id: profile_id.to_string(),
                version: version.to_string(),
                why,
                seen: why == Why::Chosen,
            });
            true
        });
    }

    /// También al crear o borrar un perfil: su identificador se puede repetir.
    pub(super) fn forget(&self, profile_id: &str) {
        self.change(|stays| {
            let before = stays.len();
            stays.retain(|stay| stay.profile_id != profile_id);
            stays.len() < before
        });
    }

    fn seen(&self, profile_id: &str) {
        self.change(|stays| {
            let mut stay = stays
                .iter_mut()
                .filter(|stay| stay.profile_id == profile_id);
            stay.next()
                .is_some_and(|stay| !std::mem::replace(&mut stay.seen, true))
        });
    }

    /// El usuario ha puesto a mano la versión de ese perfil. Si no es la más nueva, es que no la
    /// quiere.
    fn picked(&self, profile: &LlamaProfile, installed: &[Installed]) {
        match (used_by(profile, installed), installed.first()) {
            (Some(own), Some(newest)) if own != newest => {
                self.stay(&profile.id, &newest.version, Why::Chosen);
            }
            _ => self.forget(&profile.id),
        }
    }
}

/// Con cuál hay que probar: la más nueva, si no es la suya, si no se ha quedado fuera de ella y si
/// no es para otra tarjeta.
fn to_try<'a>(
    profile: &LlamaProfile,
    installed: &'a [Installed],
    stays: &[Stay],
    facts: Option<&SystemFacts>,
) -> Option<&'a Installed> {
    let newest = installed.first()?;
    let own = used_by(profile, installed)?;
    let refused = stays
        .iter()
        .any(|stay| stay.profile_id == profile.id && stay.version == newest.version);
    let idle = |one: &Installed| {
        facts.is_some_and(|facts| Backend::of(&one.exe).idle_card(facts).is_some())
    };
    (own != newest && !refused && (!idle(newest) || idle(own))).then_some(newest)
}

// ---------------------------------------------------------------------------
// El arranque
// ---------------------------------------------------------------------------

/// Arranca un perfil y dice en qué queda. En las pruebas, uno de mentira.
pub(super) trait Starter {
    /// Vuelve con el arranque aceptado: su generación.
    fn start(&self, profile: &LlamaProfile, turn: Turn) -> Result<u64, SupervisorCommandError>;
    fn started(&self, generation: u64) -> Started;
    fn no_spare(&self, generation: u64);

    /// Espera a que se sepa. Acaba siempre: el supervisor pone un plazo a cada arranque.
    fn settled(&self, generation: u64) -> Started {
        loop {
            match self.started(generation) {
                Started::Pending => std::thread::sleep(POLL),
                known => return known,
            }
        }
    }
}

/// Lo que falta por ver cuando el arranque ya está aceptado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum After {
    Nothing,
    /// Si arranca con la nueva.
    Newer(u64),
    /// Si arranca con la suya: con la nueva no se pudo ni intentar.
    Own(u64),
}

/// ¿Es del motor ese rechazo? Lo demás (no cabe, el puerto está ocupado) pasaría igual con la suya.
fn blames_the_engine(error: &SupervisorCommandError) -> bool {
    ["pathsInvalid", "invalidProfile", "spawnFailed"].contains(&error.code.as_str())
}

pub(super) fn begin(
    starter: &impl Starter,
    profile: &LlamaProfile,
    newer: Option<&Installed>,
) -> Result<After, SupervisorCommandError> {
    let Some(newer) = newer else {
        starter.start(profile, Turn::Only)?;
        return Ok(After::Nothing);
    };
    let with_newer = LlamaProfile {
        exe_path: newer.exe.to_string_lossy().into_owned(),
        ..profile.clone()
    };
    match starter.start(&with_newer, Turn::WithSpare) {
        Ok(generation) => Ok(After::Newer(generation)),
        Err(error) if blames_the_engine(&error) => {
            starter.start(profile, Turn::Only).map(After::Own)
        }
        Err(error) => Err(error),
    }
}

/// Ve en qué queda y lo apunta. Bloquea lo que tarde en cargar el modelo.
pub(super) fn follow(
    starter: &impl Starter,
    versions: &Versions,
    store: &LlamaProfileStore,
    profile: &LlamaProfile,
    newer: &Installed,
    after: After,
) {
    let own = match after {
        After::Nothing => return,
        After::Own(generation) => generation,
        After::Newer(generation) => match starter.settled(generation) {
            Started::Ready => {
                move_to(store, profile, newer);
                versions.forget(&profile.id);
                return;
            }
            Started::Failed => match starter.start(profile, Turn::Instead(generation)) {
                Ok(own) => own,
                // El fallo que cuenta es el primero.
                Err(_) => return starter.no_spare(generation),
            },
            // Lo ha parado el usuario, o ha cargado otro.
            Started::Pending | Started::Gone => return,
        },
    };
    // Si con la suya tampoco arranca, no es cosa de la versión.
    if starter.settled(own) == Started::Ready {
        versions.stay(&profile.id, &newer.version, Why::Failed);
    }
}

/// El perfil, con esa versión. Solo si sigue con la que tenía: el usuario puede haberlo cambiado.
fn move_to(store: &LlamaProfileStore, profile: &LlamaProfile, to: &Installed) {
    let Ok(StoredLlamaProfile { profile: now, .. }) = store.get(&profile.id) else {
        return;
    };
    if now.exe_path == profile.exe_path {
        let _ = store.update(&with_version(now, to));
    }
}

/// El nombre que pone ForJalAI empieza por la versión («llama.cpp 1.2.0 · Gemma 4»), y también
/// cambia. Uno que haya puesto el usuario se queda como está.
fn with_version(profile: LlamaProfile, to: &Installed) -> LlamaProfile {
    let model = profile
        .name
        .strip_prefix("llama.cpp ")
        .and_then(|rest| rest.split_once(" · "))
        .filter(|(version, _)| parse_version(version).is_some())
        .map(|(_, model)| format!("llama.cpp {} · {model}", to.version));
    LlamaProfile {
        name: model.unwrap_or(profile.name),
        exe_path: to.exe.to_string_lossy().into_owned(),
        ..profile
    }
}

// ---------------------------------------------------------------------------
// Con la app
// ---------------------------------------------------------------------------

/// El arranque de verdad.
pub(super) struct Live {
    pub(super) app: tauri::AppHandle,
    pub(super) wish: super::Wish,
}

impl Starter for Live {
    fn start(&self, profile: &LlamaProfile, turn: Turn) -> Result<u64, SupervisorCommandError> {
        super::start_one(&self.app, profile, turn, self.wish)
    }

    fn started(&self, generation: u64) -> Started {
        self.app.state::<Arc<Supervisor>>().started(generation)
    }

    fn no_spare(&self, generation: u64) {
        self.app.state::<Arc<Supervisor>>().no_spare(generation);
    }
}

fn installed_here(app: &tauri::AppHandle) -> Vec<Installed> {
    install::app_installation_root(app)
        .map(|root| installed(&root))
        .unwrap_or_default()
}

/// La versión con la que hay que probar ese perfil, si hay alguna.
pub(super) async fn newer_for(app: &tauri::AppHandle, profile: &LlamaProfile) -> Option<Installed> {
    let here = app.clone();
    let installed = tauri::async_runtime::spawn_blocking(move || installed_here(&here))
        .await
        .ok()?;
    // Con una sola versión no hay nada que mirar, y es lo normal.
    if installed.len() < 2 {
        return None;
    }
    let cache = app.state::<SystemFactsCache>();
    let facts = crate::system::ipc::resolve_system_facts(app, &cache, false).await;
    let stays = app.state::<Versions>().all();
    let facts = facts.as_ref().ok().map(|now| &now.facts);
    to_try(profile, &installed, &stays, facts).cloned()
}

/// Sigue el arranque aceptado, aparte.
pub(super) fn follow_aside(live: Live, profile: LlamaProfile, newer: Installed, after: After) {
    if after == After::Nothing {
        return;
    }
    let app = live.app.clone();
    app.state::<Versions>()
        .following
        .store(true, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let (versions, store) = (app.state::<Versions>(), app.state::<LlamaProfileStore>());
        follow(&live, &versions, &store, &profile, &newer, after);
        versions.following.store(false, Ordering::SeqCst);
    });
}

/// El usuario ha cambiado a mano la versión de ese perfil.
pub(super) fn picked(app: &tauri::AppHandle, profile: &LlamaProfile) {
    app.state::<Versions>()
        .picked(profile, &installed_here(app));
}

// ---------------------------------------------------------------------------
// Lo que ve y decide el usuario
// ---------------------------------------------------------------------------

/// Qué pasa con la versión más nueva y un modelo que no la usa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NewerState {
    /// Se probará la próxima vez que se cargue.
    Next,
    Failed,
    Chosen,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledVersionDto {
    pub installation_id: String,
    pub version: String,
    /// Lo que ocupa en el disco.
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelVersionDto {
    pub profile_id: String,
    pub version: String,
    /// `None` = ya usa la más nueva, o la más nueva no es para la tarjeta de este equipo.
    pub newer: Option<NewerState>,
    /// Falta contárselo al usuario.
    pub news: bool,
}

/// Las versiones de llama.cpp que ha instalado ForJalAI y qué modelo usa cada una.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlamaVersionsDto {
    /// De la más nueva a la más antigua.
    pub installed: Vec<InstalledVersionDto>,
    pub models: Vec<ModelVersionDto>,
}

fn describe(
    installed: &[Installed],
    profiles: &[StoredLlamaProfile],
    stays: &[Stay],
    facts: Option<&SystemFacts>,
) -> LlamaVersionsDto {
    let newest = installed.first();
    let models = profiles.iter().filter_map(|stored| {
        let profile = &stored.profile;
        let own = used_by(profile, installed)?;
        let stay = stays.iter().find(|stay| {
            Some(own) != newest
                && stay.profile_id == profile.id
                && newest.is_some_and(|newest| newest.version == stay.version)
        });
        let newer = match stay.map(|stay| stay.why) {
            Some(Why::Failed) => Some(NewerState::Failed),
            Some(Why::Chosen) => Some(NewerState::Chosen),
            None => to_try(profile, installed, stays, facts).map(|_| NewerState::Next),
        };
        Some(ModelVersionDto {
            profile_id: profile.id.clone(),
            version: own.version.clone(),
            newer,
            news: stay.is_some_and(|stay| !stay.seen),
        })
    });
    LlamaVersionsDto {
        models: models.collect(),
        installed: installed
            .iter()
            .map(|one| InstalledVersionDto {
                installation_id: one.id.clone(),
                version: one.version.clone(),
                bytes: bytes_in(&one.dir),
            })
            .collect(),
    }
}

/// Lo que ocupa una carpeta, sin seguir enlaces.
fn bytes_in(dir: &Path) -> u64 {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| Some((entry.metadata().ok()?, entry.path())))
        .map(|(meta, path)| {
            if meta.is_dir() {
                bytes_in(&path)
            } else {
                meta.len()
            }
        })
        .sum()
}

fn cannot(code: &'static str, message: UiText) -> SupervisorCommandError {
    SupervisorCommandError::new(code, message, Vec::new())
}

/// El usuario elige la versión de un modelo. La más nueva se prueba al cargarlo, como siempre; con
/// otra se queda, y ya no se prueba la más nueva.
fn choose(
    versions: &Versions,
    store: &LlamaProfileStore,
    installed: &[Installed],
    profile_id: &str,
    version: &str,
) -> Result<(), SupervisorCommandError> {
    let gone = || {
        let message = UiText::new("llamaVersions.error.versionGone").text("version", version);
        cannot("versionGone", message)
    };
    let chosen = installed.iter().find(|one| one.version == version);
    let chosen = chosen.ok_or_else(gone)?;
    if Some(chosen) == installed.first() {
        versions.forget(profile_id);
        return Ok(());
    }
    let failed = |error| super::strata_store_command_error(&error);
    let profile = store.get(profile_id).map_err(failed)?.profile;
    let profile = with_version(profile, chosen);
    store.update(&profile).map_err(failed)?;
    versions.picked(&profile, installed);
    Ok(())
}

async fn now(app: &tauri::AppHandle) -> Result<LlamaVersionsDto, SupervisorCommandError> {
    let cache = app.state::<SystemFactsCache>();
    let facts = crate::system::ipc::resolve_system_facts(app, &cache, false).await;
    let app = app.clone();
    super::run_blocking(UiText::new("supervisor.work.llamaVersions"), move || {
        let supervisor = app.state::<Arc<Supervisor>>();
        app.state::<Versions>()
            .wait_noted(|| supervisor.status().state == SupervisorState::Starting);
        let profiles = app.state::<LlamaProfileStore>().scan();
        let profiles = profiles.map_err(|error| super::strata_store_command_error(&error))?;
        let facts = facts.as_ref().ok().map(|now| &now.facts);
        let stays = app.state::<Versions>().all();
        Ok(describe(
            &installed_here(&app),
            &profiles.profiles,
            &stays,
            facts,
        ))
    })
    .await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn llama_versions(
    app: tauri::AppHandle,
) -> Result<LlamaVersionsDto, SupervisorCommandError> {
    now(&app).await
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn llama_version_choose(
    app: tauri::AppHandle,
    profile_id: String,
    version: String,
) -> Result<LlamaVersionsDto, SupervisorCommandError> {
    let here = app.clone();
    super::run_blocking(UiText::new("supervisor.work.llamaVersions"), move || {
        let (versions, store) = (here.state::<Versions>(), here.state::<LlamaProfileStore>());
        choose(
            &versions,
            &store,
            &installed_here(&here),
            &profile_id,
            &version,
        )
    })
    .await?;
    now(&app).await
}

/// El usuario ya sabe que ese modelo no arranca con la más nueva.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn llama_version_seen(profile_id: String, versions: State<'_, Versions>) {
    versions.seen(&profile_id);
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new(
        "llamaVersions.error.versionGone",
        &[("version", ParamKind::Text)],
    ),
    UiCode::new("supervisor.work.llamaVersions", &[]),
];

#[cfg(test)]
mod tests;
