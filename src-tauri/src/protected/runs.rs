//! Qué puede hacer el modelo en un proyecto sin preguntar cada vez (T10, fase 1): escribir
//! sus cambios al acabar de contestar, y ejecutar programas en una copia.
//!
//! Las dos cosas empiezan apagadas. Las enciende el usuario, proyecto a proyecto, y se
//! guardan en `switched_on` como las habilidades. Rust las mira en el momento de hacerlo, no
//! al empezar la respuesta: lo que se apaga a mitad está apagado.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::State;

use super::ProtectedWorkspace;
use super::apps::{Apps, download_bytes, is_allowed};
use super::changes::{self, Decision};
use super::packages::Courier;
use super::projects::{ProjectTurn, admitted, blocking, unavailable};
use crate::apps::install::{self, Installer, Stage};
use crate::apps::permit::Subject;
use crate::apps::plan::Homes;
use crate::apps::ready::Runtime;
use crate::authority::SessionId;
use crate::engines::chat_ipc::steps::{After, tool_fields};
use crate::projects::open::Projects;
use crate::projects::tools::Limits;
use crate::runs::run::{BRIEFING, Programs, Runner, tool};
use crate::runs::table::CAPS;
use crate::runs::trial::Trial;
use crate::storage::{ChangeState, Place, ProjectKind, StorageState, StoredChange, Switch};
use crate::ui_text::UiText;

/// Con esta clase se guardan en `switched_on`.
const KIND: &str = "ability";
/// Lo que se le explicó al usuario al encenderlas. Si cambia lo que hacen, cambia este
/// número, y hay que volver a encenderlas.
const TERMS: &str = "2";

/// Lo que se puede dejar hacer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ability {
    /// Aplicar sus cambios al acabar de contestar.
    Write,
    /// Ejecutar programas en la copia.
    Run,
}

impl Ability {
    fn name(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Run => "run",
        }
    }

    fn subject(self, project_id: &str) -> Subject {
        Subject {
            place: Place::Project(project_id.to_string()),
            kind: KIND,
            tool: self.name().to_string(),
            fingerprint: TERMS.to_string(),
        }
    }

    pub(super) fn is_on(self, storage: &StorageState, project_id: &str) -> bool {
        is_allowed(storage, &self.subject(project_id))
    }
}

/// Lo que se enseña de un proyecto.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbilitiesDto {
    pub write: bool,
    pub run: bool,
    /// En un `.zip` no se escribe.
    pub can_write: bool,
    /// Con qué se puede ejecutar en este equipo.
    pub languages: Vec<LanguageDto>,
    /// Lo que se está bajando.
    pub adding: Option<AddingDto>,
    /// Por qué no se pudo bajar.
    pub problem: Option<UiText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageDto {
    pub id: Runtime,
    pub ready: bool,
    /// Lo bajó ForJalAI para esto, y no lo usa nadie más.
    pub can_remove: bool,
    pub download_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddingDto {
    pub id: Runtime,
    pub received: u64,
    /// `0`: ya no se está bajando, sino preparando.
    pub total: u64,
}

/// Node o Python, mientras se bajan para Programar. De uno en uno.
#[derive(Default)]
pub(crate) struct Shop {
    work: Mutex<Option<Adding>>,
}

struct Adding {
    dto: AddingDto,
    cancel: Arc<AtomicBool>,
    /// Ya no se está haciendo: acabó mal.
    problem: Option<UiText>,
}

impl Shop {
    fn now(&self) -> MutexGuard<'_, Option<Adding>> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Apunta que se va a bajar. `None` si ya se está bajando algo.
    fn reserve(&self, id: Runtime) -> Option<Arc<AtomicBool>> {
        let mut now = self.now();
        if now.as_ref().is_some_and(|work| work.problem.is_none()) {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *now = Some(Adding {
            dto: AddingDto {
                id,
                received: 0,
                total: download_bytes(id),
            },
            cancel: Arc::clone(&cancel),
            problem: None,
        });
        Some(cancel)
    }

    fn cancel(&self) {
        if let Some(work) = self.now().as_ref() {
            work.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Lo baja y lo prepara. Tarda.
    fn add(&self, homes: &Homes, id: Runtime, cancel: Arc<AtomicBool>) {
        let tell = |_: Stage, received: u64, total: u64| {
            if let Some(work) = self.now().as_mut() {
                (work.dto.received, work.dto.total) = (received, total);
            }
        };
        let installer = Installer {
            homes,
            tell: &tell,
            cancel: Arc::clone(&cancel),
        };
        let done = installer.language(id);
        let mut now = self.now();
        match done {
            Err(problem) if !cancel.load(Ordering::Relaxed) => {
                if let Some(work) = now.as_mut() {
                    work.problem = Some(problem);
                }
            }
            _ => *now = None,
        }
    }
}

/// Lo que se puede hacer con uno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LanguageAction {
    Add,
    Cancel,
    Remove,
}

/// Le da al modelo con qué ejecutar, si el equipo lo tiene. Devuelve lo que hay que añadir a
/// la explicación.
pub(super) fn with_run(
    runtime: &Arc<ProtectedWorkspace>,
    apps: &Apps,
    project_id: &str,
    turn: &mut ProjectTurn,
) -> Option<&'static str> {
    let draft = Arc::clone(turn.draft.as_ref()?);
    let keep = Arc::clone(turn.keep.as_ref()?);
    let programs = Programs::find(apps.homes(), draft.root());
    if !programs.any() {
        return None;
    }
    turn.tools.ending.remind = Some({
        let (trial, programs) = (Arc::clone(&turn.trial), programs.clone());
        Arc::new(move || trial.reminder(|runtime| programs.has(runtime)))
    });
    let runner = Runner {
        homes: apps.homes().clone(),
        programs,
        project_id: project_id.to_string(),
        desk: Arc::clone(apps.desk()),
        subject: Ability::Run.subject(project_id),
        allowed: {
            let (runtime, id) = (Arc::clone(runtime), project_id.to_string());
            Arc::new(move || Ability::Run.is_on(runtime.storage(), &id))
        },
        trial: Arc::clone(&turn.trial),
        keep,
        progress: Arc::default(),
        bytes: Limits::for_context(turn.tools.context).bytes / 2,
        caps: CAPS,
    };
    turn.tools.tools.push(tool(runner, draft));
    turn.room.fields = tool_fields(&turn.tools.tools);
    Some(BRIEFING)
}

/// Lo que hay que hacer al acabar la respuesta: aplicar lo que propone, si el usuario lo dejó.
///
/// Se aplica con las mismas comprobaciones que un clic, y se deshace igual. Si lo último que
/// probó falló, no: que lo decida el usuario.
#[allow(clippy::too_many_arguments)]
pub(super) fn writes_at_the_end(
    runtime: &Arc<ProtectedWorkspace>,
    session: &SessionId,
    projects: &Arc<Projects>,
    desk: &Arc<changes::Desk>,
    project_id: &str,
    answer_id: &str,
    trial: &Arc<Trial>,
    apps: &Arc<Apps>,
    courier: &Arc<Courier>,
) -> Arc<After> {
    let (runtime, session) = (Arc::clone(runtime), session.clone());
    let (projects, desk, trial) = (Arc::clone(projects), Arc::clone(desk), Arc::clone(trial));
    let (project_id, answer_id) = (project_id.to_string(), answer_id.to_string());
    let (apps, courier) = (Arc::clone(apps), Arc::clone(courier));
    Arc::new(move || {
        if trial.is_failing() || !Ability::Write.is_on(runtime.storage(), &project_id) {
            return Vec::new();
        }
        let proposed = proposed_in(runtime.storage(), &answer_id);
        proposed
            .into_iter()
            .filter_map(|change| {
                let decision = Decision::Apply {
                    seen: change.result.clone(),
                };
                let done = changes::decide(
                    &runtime,
                    &session,
                    &projects,
                    &desk,
                    &answer_id,
                    change.position,
                    decision,
                );
                // El que no se puede se queda propuesto, y su tarjeta dice por qué.
                let change = done.ok()?.change.change;
                if let Some(open) = projects.get(&project_id) {
                    courier.applied(apps.homes(), &project_id, &open.project, &change);
                }
                Some(change)
            })
            .collect()
    })
}

/// Lo que propone una respuesta y nadie ha decidido.
fn proposed_in(storage: &StorageState, answer_id: &str) -> Vec<StoredChange> {
    (1..)
        .map_while(|position| storage.change_get(answer_id, position).ok().flatten())
        .map(|(_, change)| change)
        .filter(|change| change.state == ChangeState::Proposed && !is_empty(change))
        .collect()
}

/// El modelo deshizo lo que proponía: no queda nada que escribir.
fn is_empty(change: &StoredChange) -> bool {
    !change.creates && change.added == 0 && change.removed == 0
}

/// Lo que hace falta para contestar a las pantallas.
#[derive(Clone)]
struct Work {
    runtime: Arc<ProtectedWorkspace>,
    projects: Arc<Projects>,
    apps: Arc<Apps>,
    shop: Arc<Shop>,
}

type Runtimes<'a> = State<'a, Arc<ProtectedWorkspace>>;
type Opened<'a> = State<'a, Arc<Projects>>;
type Installed<'a> = State<'a, Arc<Apps>>;
type Shops<'a> = State<'a, Arc<Shop>>;

impl Work {
    fn admit(
        window: &tauri::WebviewWindow,
        runtime: &Runtimes<'_>,
        projects: &Opened<'_>,
        apps: &Installed<'_>,
        shop: &Shops<'_>,
    ) -> Result<Self, UiText> {
        admitted(window, runtime.inner())?;
        Ok(Self {
            runtime: Arc::clone(runtime.inner()),
            projects: Arc::clone(projects.inner()),
            apps: Arc::clone(apps.inner()),
            shop: Arc::clone(shop.inner()),
        })
    }

    /// Lo del proyecto que está abierto: es el que el usuario tiene delante.
    fn abilities(&self, project_id: &str) -> Result<AbilitiesDto, UiText> {
        let open = self
            .projects
            .get(project_id)
            .ok_or_else(|| UiText::new("project.error.notOpen"))?;
        let storage = self.runtime.storage();
        let homes = self.apps.homes();
        let programs = Programs::find(homes, open.project.root());
        let cards = self.apps.all_cards();
        let languages = [
            (Runtime::Node, programs.node.is_some()),
            (Runtime::Python, programs.python.is_some()),
        ]
        .map(|(id, ready)| LanguageDto {
            id,
            ready,
            can_remove: ready && install::can_drop(homes, &cards, id),
            download_bytes: download_bytes(id),
        });
        let now = self.shop.now();
        let (adding, problem) = match now.as_ref() {
            Some(work) if work.problem.is_none() => (Some(work.dto), None),
            Some(work) => (None, work.problem.clone()),
            None => (None, None),
        };
        Ok(AbilitiesDto {
            write: Ability::Write.is_on(storage, project_id),
            run: Ability::Run.is_on(storage, project_id),
            can_write: open.record.kind == ProjectKind::Folder,
            languages: languages.to_vec(),
            adding,
            problem,
        })
    }
}

/// Qué puede hacer el modelo en un proyecto sin preguntar, y con qué se ejecuta.
#[tauri::command]
pub async fn project_abilities(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    projects: Opened<'_>,
    apps: Installed<'_>,
    shop: Shops<'_>,
    project_id: String,
) -> Result<AbilitiesDto, UiText> {
    let work = Work::admit(&window, &runtime, &projects, &apps, &shop)?;
    blocking(move || work.abilities(&project_id)).await
}

/// El usuario le deja hacer algo sin preguntar, o deja de dejarle.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn project_ability_set(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    projects: Opened<'_>,
    apps: Installed<'_>,
    shop: Shops<'_>,
    project_id: String,
    ability: Ability,
    on: bool,
) -> Result<AbilitiesDto, UiText> {
    let work = Work::admit(&window, &runtime, &projects, &apps, &shop)?;
    let session = runtime
        .session()
        .map_err(|error| unavailable(&error.code))?;
    blocking(move || {
        work.abilities(&project_id)?;
        set(&work.runtime, &session, &project_id, ability, on)?;
        work.abilities(&project_id)
    })
    .await
}

/// Baja Node o Python para ForJalAI, deja de bajarlo o lo quita.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn project_language(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    projects: Opened<'_>,
    apps: Installed<'_>,
    shop: Shops<'_>,
    project_id: String,
    id: Runtime,
    action: LanguageAction,
) -> Result<AbilitiesDto, UiText> {
    let work = Work::admit(&window, &runtime, &projects, &apps, &shop)?;
    let started = work.clone();
    let (dto, cancel) = blocking(move || {
        let cancel = match action {
            LanguageAction::Add => work.shop.reserve(id),
            LanguageAction::Cancel => {
                work.shop.cancel();
                None
            }
            LanguageAction::Remove => {
                install::drop_language(work.apps.homes(), &work.apps.all_cards(), id);
                None
            }
        };
        Ok((work.abilities(&project_id)?, cancel))
    })
    .await?;
    if let Some(cancel) = cancel {
        tauri::async_runtime::spawn_blocking(move || {
            started.shop.add(started.apps.homes(), id, cancel);
        });
    }
    Ok(dto)
}

fn set(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    project_id: &str,
    ability: Ability,
    on: bool,
) -> Result<(), UiText> {
    let Subject {
        place,
        kind,
        tool,
        fingerprint,
    } = ability.subject(project_id);
    let guarded = runtime.guarded();
    let done = if on {
        let switch = Switch {
            kind: kind.to_string(),
            name: tool,
            fingerprint,
        };
        guarded.switch_on(session, &place, &switch)
    } else {
        guarded.switch_off(session, &place, kind, &tool)
    };
    done.map_err(|error| unavailable(&error.code()))
}

#[cfg(test)]
mod tests;
