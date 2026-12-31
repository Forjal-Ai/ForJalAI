//! Los paquetes de un proyecto, en la carpeta del usuario (T10, fase 2).
//!
//! Lo que el modelo instala con permiso se queda en la copia. Llega a la carpeta cuando el
//! usuario aplica el `package.json` que lo pide. Y si a un proyecto le faltan los que ya pide,
//! se ponen con un botón, sin que intervenga ningún modelo.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::State;

use super::ProtectedWorkspace;
use super::apps::Apps;
use super::projects::{admitted, blocking};
use crate::apps::permit::Subject;
use crate::apps::plan::Homes;
use crate::engines::chat_ipc::WorkingDto;
use crate::engines::tool_loop::Progress;
use crate::projects::Project;
use crate::projects::draft::Draft;
use crate::projects::names::RelPath;
use crate::projects::open::{OpenProject, Projects};
use crate::runs::command::other_manager;
use crate::runs::install::{self, Asked};
use crate::runs::run::{Programs, Runner, seen};
use crate::runs::table::CAPS;
use crate::storage::{Place, StoredChange};
use crate::ui_text::UiText;

/// Los que se nombran de los que faltan.
const MAX_NAMED: usize = 12;

/// Cómo están los paquetes de un proyecto.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackagesDto {
    /// Los que pide su `package.json`; `0`: no lo tiene, o no pide ninguno.
    pub asked: usize,
    /// Los que no están.
    pub missing: usize,
    /// Los primeros de esos, por su nombre.
    pub names: Vec<String>,
    /// Con qué los instala el usuario, si no es con npm: ahí ForJalAI no toca.
    pub manager: Option<&'static str>,
    /// Hay Node con el que instalarlos.
    pub can_install: bool,
    /// Lo que se está haciendo.
    pub working: Option<WorkingDto>,
    /// Por qué no se pudo.
    pub problem: Option<UiText>,
}

/// Lo que se está haciendo con los paquetes de un proyecto. De uno en uno.
#[derive(Default)]
pub(crate) struct Courier {
    work: Mutex<Option<Work>>,
}

struct Work {
    project_id: String,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    /// Ya no se está haciendo: acabó mal.
    problem: Option<UiText>,
}

impl Courier {
    fn now(&self) -> MutexGuard<'_, Option<Work>> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hace un trabajo aparte. Si ya hay uno en marcha, no: devuelve si lo ha empezado.
    fn start(
        self: &Arc<Self>,
        project_id: &str,
        job: impl FnOnce(&Arc<Progress>, &AtomicBool) -> Result<(), UiText> + Send + 'static,
    ) -> bool {
        let (progress, cancel) = (Arc::<Progress>::default(), Arc::<AtomicBool>::default());
        {
            let mut now = self.now();
            if now.as_ref().is_some_and(|work| work.problem.is_none()) {
                return false;
            }
            *now = Some(Work {
                project_id: project_id.to_string(),
                progress: Arc::clone(&progress),
                cancel: Arc::clone(&cancel),
                problem: None,
            });
        }
        let courier = Arc::clone(self);
        std::thread::spawn(move || {
            let done = job(&progress, &cancel);
            let mut now = courier.now();
            match done {
                Err(problem) if !cancel.load(Ordering::Relaxed) => {
                    if let Some(work) = now.as_mut() {
                        work.problem = Some(problem);
                    }
                }
                _ => *now = None,
            }
        });
        true
    }

    /// Un cambio que se acaba de aplicar. Si es el `package.json` con el que se instaló algo en
    /// la copia, sus paquetes van a la carpeta del usuario.
    pub(super) fn applied(
        self: &Arc<Self>,
        homes: &Homes,
        project_id: &str,
        project: &Arc<Project>,
        change: &StoredChange,
    ) {
        let wanted = project
            .root()
            .is_some_and(|root| install::is_wanted(homes, project_id, root));
        if folder_of(change).is_none() || !wanted {
            return;
        }
        let (homes, id, project) = (homes.clone(), project_id.to_string(), Arc::clone(project));
        self.start(project_id, move |progress, cancel| match project.root() {
            Some(root) => install::give(&homes, &id, root, progress, cancel),
            None => Ok(()),
        });
    }

    /// Un cambio que el usuario no quiere, o que ha deshecho.
    pub(super) fn refused(homes: &Homes, project_id: &str, change: &StoredChange) {
        if let Some(folder) = folder_of(change) {
            let (homes, id) = (homes.clone(), project_id.to_string());
            // Puede haber un programa usándolos: espera a que acabe.
            std::thread::spawn(move || install::refuse(&homes, &id, &folder));
        }
    }

    /// El proyecto ya no está en la lista: su copia sobra.
    pub(super) fn gone(homes: &Homes, project_id: &str) {
        let (homes, id) = (homes.clone(), project_id.to_string());
        std::thread::spawn(move || install::forget(&homes, &id));
    }

    fn cancel(&self, project_id: &str) {
        if let Some(work) = self.now().as_ref()
            && work.project_id == project_id
        {
            work.cancel.store(true, Ordering::SeqCst);
        }
    }

    fn look(&self, homes: &Homes, open: &OpenProject) -> PackagesDto {
        let draft = Draft::new(Arc::clone(&open.project));
        let Asked { asked, missing } = install::asked(&draft);
        let manager = other_manager(&RelPath::default(), &|path| {
            seen(&draft, path, &AtomicBool::new(false))
        });
        let programs = Programs::find(homes, open.project.root());
        let now = self.now();
        let mine = now
            .as_ref()
            .filter(|work| work.project_id == open.record.id);
        PackagesDto {
            asked,
            missing: missing.len(),
            names: missing.into_iter().take(MAX_NAMED).collect(),
            manager,
            can_install: programs.node.is_some(),
            working: mine
                .filter(|work| work.problem.is_none())
                .map(|work| WorkingDto::of(&work.progress)),
            problem: mine.and_then(|work| work.problem.clone()),
        }
    }

    /// Instala los que pide `package.json`, porque lo ha pedido el usuario.
    fn install(self: &Arc<Self>, homes: &Homes, open: OpenProject) {
        let (homes, project) = (homes.clone(), open.project);
        let id = open.record.id;
        let draft = Draft::new(Arc::clone(&project));
        let project_id = id.clone();
        let runner = move |progress: Arc<Progress>| Runner {
            programs: Programs::find(&homes, project.root()),
            homes,
            subject: Subject {
                place: Place::Project(project_id.clone()),
                kind: "packages",
                tool: String::new(),
                fingerprint: String::new(),
            },
            project_id,
            desk: Arc::default(),
            allowed: Arc::new(|| false),
            trial: Arc::default(),
            keep: Arc::new(|_| None),
            progress,
            bytes: 0,
            caps: CAPS,
        };
        self.start(&id, move |progress, cancel| {
            install::by_hand(&runner(Arc::clone(progress)), &draft, cancel)
        });
    }
}

/// La carpeta del `package.json` que cambia; `None` si cambia otro archivo.
fn folder_of(change: &StoredChange) -> Option<RelPath> {
    let path = RelPath::parse(&change.path).ok()?;
    let (last, folder) = path.parts().split_last()?;
    last.eq_ignore_ascii_case("package.json")
        .then(|| RelPath::from_parts(folder.to_vec()))
}

/// Lo que se puede hacer con ellos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackagesAction {
    Install,
    Cancel,
}

fn opened(projects: &Projects, id: &str) -> Result<OpenProject, UiText> {
    projects
        .get(id)
        .ok_or_else(|| UiText::new("project.error.notOpen"))
}

/// Cómo están los paquetes del proyecto abierto.
#[tauri::command]
pub async fn project_packages(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    apps: State<'_, Arc<Apps>>,
    courier: State<'_, Arc<Courier>>,
    project_id: String,
) -> Result<PackagesDto, UiText> {
    admitted(&window, runtime.inner())?;
    let open = opened(&projects, &project_id)?;
    let (apps, courier) = (Arc::clone(apps.inner()), Arc::clone(courier.inner()));
    blocking(move || Ok(courier.look(apps.homes(), &open))).await
}

/// El usuario instala los que faltan, o deja de instalarlos.
#[tauri::command]
pub async fn project_packages_do(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    apps: State<'_, Arc<Apps>>,
    courier: State<'_, Arc<Courier>>,
    project_id: String,
    action: PackagesAction,
) -> Result<PackagesDto, UiText> {
    admitted(&window, runtime.inner())?;
    let open = opened(&projects, &project_id)?;
    let (apps, courier) = (Arc::clone(apps.inner()), Arc::clone(courier.inner()));
    blocking(move || {
        match action {
            PackagesAction::Install => courier.install(apps.homes(), open.clone()),
            PackagesAction::Cancel => courier.cancel(&project_id),
        }
        Ok(courier.look(apps.homes(), &open))
    })
    .await
}

#[cfg(test)]
mod tests;
