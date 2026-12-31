//! Programar en la ruta protegida (T8, fases 2 y 3): los comandos de proyectos y
//! lo que se añade a un turno cuando su conversación es de uno. Lo que hace el
//! usuario con los cambios que propone el modelo está en [`super::changes`].
//!
//! La interfaz nombra un proyecto por su identificador. Las rutas del equipo solo
//! salen de la ventana de Windows que abre Rust, o de la base; las de dentro del
//! proyecto son relativas y las comprueba [`crate::projects`].

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use super::ipc::require_production_window_label;
use super::{ProtectedWorkspace, changes};
use crate::authority::SessionId;
use crate::documents::library::Library;
use crate::engines::chat::{ChatRole, MAX_MESSAGE_CHARS};
use crate::engines::chat_ipc::steps::{Ending, tool_fields};
use crate::engines::chat_ipc::{ChatIpcError, ChatMessageInputDto, ToolTurn};
use crate::engines::context_window::{Counter, Room};
use crate::engines::tool_loop::Step;
use crate::engines::types::EngineModel;
use crate::projects::TreeItem;
use crate::projects::disk::Places;
use crate::projects::draft::{Draft, Proposal};
use crate::projects::names::{RelPath, check_name};
use crate::projects::open::{HiddenCountDto, OpenProject, Opened, Projects, open, refusal_text};
use crate::projects::tools::{BRIEFING, Keep, Limits, SOURCE, tools};
use crate::runs::trial::Trial;
use crate::storage::guarded::{GuardedMutationError, GuardedMutations};
use crate::storage::ipc::NewConversationInputDto;
use crate::storage::{
    ChangeState, ConversationRecord, ConversationSummary, ConversationWithMessages, ProjectKind,
    ProjectRecord, StoredStep,
};
use crate::ui_text::UiText;

/// Letras del nombre de un proyecto nuevo.
const MAX_PROJECT_NAME: usize = 60;
/// Lo que se le recuerda de lo que ya ha mirado, como mucho.
const MAX_REMEMBERED: usize = 40;

/// Un proyecto elegido: abierto, o conocido pero sin poder leerse.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDto {
    #[serde(flatten)]
    pub record: ProjectRecord,
    /// Por qué no se puede leer ahora. Sus conversaciones siguen ahí.
    pub problem: Option<UiText>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsDto {
    pub projects: Vec<ProjectRecord>,
    /// El que está abierto, si hay alguno.
    pub open_id: Option<String>,
}

/// Textos de la ventana de Windows, en el idioma de la interfaz.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChooseProjectDto {
    /// `true` = un `.zip`; `false` = una carpeta.
    pub zip: bool,
    pub dialog_title: String,
    pub file_type: String,
    /// Identificador para el proyecto si es nuevo.
    pub new_id: String,
}

pub(super) fn unavailable(code: &str) -> UiText {
    UiText::new("project.error.unavailable").text("code", code)
}

pub(super) fn failed(error: impl std::fmt::Display) -> UiText {
    UiText::new("project.error.failed").text("error", error.to_string())
}

fn guarded(error: GuardedMutationError) -> UiText {
    unavailable(&error.code())
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Carpetas del equipo que no se abren.
pub(super) fn places(app: &AppHandle) -> Places {
    let paths = app.path();
    Places {
        windows: std::env::var_os("SystemRoot").map(PathBuf::from),
        profile: paths.home_dir().ok(),
        // `AppData\Local` → `AppData`, que también tiene `Roaming` y `LocalLow`.
        app_data: paths
            .local_data_dir()
            .ok()
            .and_then(|local| local.parent().map(PathBuf::from)),
    }
}

/// Comprobaciones de todo comando: la ventana, el modo y la recuperación.
pub(super) fn admitted(
    window: &tauri::WebviewWindow,
    runtime: &ProtectedWorkspace,
) -> Result<(), UiText> {
    let rejected = |error: ChatIpcError| unavailable(&error.code);
    require_production_window_label(window.label()).map_err(rejected)?;
    runtime.require_enabled().map_err(rejected)
}

pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, UiText> + Send + 'static,
) -> Result<T, UiText> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(failed)?
}

/// Apunta el proyecto en la base y lo deja abierto.
fn keep(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    projects: &Projects,
    opened: Opened,
    new_id: String,
) -> Result<ProjectDto, UiText> {
    runtime
        .startup_recovery()
        .wait_if_settled()
        .map_err(|error| unavailable(&error.code))?;
    let now = now_ms();
    let record = runtime
        .guarded()
        .project_opened(
            session,
            ProjectRecord {
                id: new_id,
                name: opened.name,
                kind: opened.kind,
                path: opened.path,
                created_at_ms: now,
                opened_at_ms: now,
            },
        )
        .map_err(guarded)?;
    projects.replace(Some(OpenProject {
        record: record.clone(),
        project: Arc::new(opened.project),
    }));
    Ok(ProjectDto {
        record,
        problem: None,
    })
}

#[tauri::command]
pub async fn projects_list(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
) -> Result<ProjectsDto, UiText> {
    admitted(&window, runtime.inner())?;
    let runtime = Arc::clone(runtime.inner());
    let open_id = projects.current().map(|open| open.record.id);
    blocking(move || {
        let projects = runtime
            .storage()
            .projects_list()
            .map_err(|error| unavailable(&error.code))?;
        Ok(ProjectsDto { projects, open_id })
    })
    .await
}

/// Pregunta qué carpeta o qué `.zip` y lo abre. `None` = se canceló. La ruta solo
/// puede salir de la ventana de Windows.
#[tauri::command]
pub async fn project_choose(
    app: AppHandle,
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    request: ChooseProjectDto,
) -> Result<Option<ProjectDto>, UiText> {
    use tauri_plugin_dialog::DialogExt;
    admitted(&window, runtime.inner())?;
    let session = runtime
        .session()
        .map_err(|error| unavailable(&error.code))?;
    let (runtime, projects) = (Arc::clone(runtime.inner()), Arc::clone(projects.inner()));
    let places = places(&app);
    blocking(move || {
        let dialog = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(&request.dialog_title);
        let chosen = if request.zip {
            dialog
                .add_filter(&request.file_type, &["zip"])
                .blocking_pick_file()
        } else {
            dialog.blocking_pick_folder()
        };
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        let kind = if request.zip {
            ProjectKind::Zip
        } else {
            ProjectKind::Folder
        };
        let opened = open(&chosen.into_path().map_err(failed)?, kind, &places)?;
        keep(&runtime, &session, &projects, opened, request.new_id).map(Some)
    })
    .await
}

/// Donde van los proyectos que nacen en ForJalAI, dentro de Documentos, si no se dice otra cosa.
const OWN_FOLDER: &str = "ForJalAI";

/// La carpeta en la que nacen los proyectos nuevos, si el usuario ha elegido otra (T10, fase
/// 2). Se recuerda de una vez para otra. La ruta sale siempre de la ventana de Windows y se
/// queda en Rust: la interfaz solo la enseña.
#[derive(Debug)]
pub(crate) struct Birthplace {
    file: PathBuf,
    chosen: Mutex<Option<PathBuf>>,
}

/// Dónde se creará el siguiente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BirthplaceDto {
    pub path: String,
    /// La de siempre: `Documentos\ForJalAI`.
    pub usual: bool,
}

impl Birthplace {
    pub(crate) fn new(file: PathBuf) -> Self {
        let chosen = std::fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice::<PathBuf>(&text).ok());
        Self {
            file,
            chosen: Mutex::new(chosen),
        }
    }

    fn now(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.chosen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// La elegida, si sigue ahí; si no, la de siempre.
    fn folder(&self, documents: &Path) -> (PathBuf, bool) {
        match self.now().clone().filter(|folder| folder.is_dir()) {
            Some(folder) => (folder, false),
            None => (documents.join(OWN_FOLDER), true),
        }
    }

    fn seen(&self, documents: &Path) -> BirthplaceDto {
        let (folder, usual) = self.folder(documents);
        BirthplaceDto {
            path: folder.to_string_lossy().into_owned(),
            usual,
        }
    }

    /// `None`: la de siempre. Que no se pueda guardar solo hace que haya que elegirla otra
    /// vez.
    fn set(&self, folder: Option<PathBuf>) {
        let _ = match &folder {
            Some(folder) => serde_json::to_vec(folder)
                .map_err(std::io::Error::from)
                .and_then(|text| std::fs::write(&self.file, text)),
            None => std::fs::remove_file(&self.file),
        };
        *self.now() = folder;
    }
}

/// Qué se hace con el sitio de los proyectos nuevos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BirthplaceAction {
    See,
    Choose,
    /// Volver a la de siempre.
    Reset,
}

/// Dónde se creará el siguiente proyecto, y cambiarlo con la ventana de Windows.
#[tauri::command]
pub async fn project_birthplace(
    app: AppHandle,
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    birthplace: State<'_, Arc<Birthplace>>,
    action: BirthplaceAction,
    dialog_title: String,
) -> Result<BirthplaceDto, UiText> {
    use tauri_plugin_dialog::DialogExt;
    admitted(&window, runtime.inner())?;
    let birthplace = Arc::clone(birthplace.inner());
    let documents = app.path().document_dir().map_err(failed)?;
    blocking(move || {
        match action {
            BirthplaceAction::See => {}
            BirthplaceAction::Reset => birthplace.set(None),
            BirthplaceAction::Choose => {
                let chosen = window
                    .dialog()
                    .file()
                    .set_parent(&window)
                    .set_title(&dialog_title)
                    .set_directory(birthplace.folder(&documents).0)
                    .blocking_pick_folder();
                if let Some(chosen) = chosen {
                    birthplace.set(Some(chosen.into_path().map_err(failed)?));
                }
            }
        }
        Ok(birthplace.seen(&documents))
    })
    .await
}
/// `web`, `web (2)`… hasta aquí.
const MAX_SAME_NAME: usize = 100;

/// Empieza un proyecto de cero (T10, fase 1): una carpeta vacía en `Documentos\ForJalAI`, o
/// donde haya elegido el usuario ([`Birthplace`]), con ese nombre, o con un número detrás si
/// ya hay una.
#[tauri::command]
pub async fn project_create(
    app: AppHandle,
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    birthplace: State<'_, Arc<Birthplace>>,
    name: String,
    new_id: String,
) -> Result<ProjectDto, UiText> {
    admitted(&window, runtime.inner())?;
    let session = runtime
        .session()
        .map_err(|error| unavailable(&error.code))?;
    let (runtime, projects) = (Arc::clone(runtime.inner()), Arc::clone(projects.inner()));
    let places = places(&app);
    let documents = app.path().document_dir().map_err(failed)?;
    let (place, _) = birthplace.folder(&documents);
    blocking(move || {
        let folder = new_folder(&place, &name)?;
        open(&folder, ProjectKind::Folder, &places)
            .and_then(|opened| keep(&runtime, &session, &projects, opened, new_id))
            .inspect_err(|_| {
                // Está vacía: si no, no se borra.
                let _ = std::fs::remove_dir(&folder);
            })
    })
    .await
}

/// Crea la carpeta de un proyecto nuevo. Nunca usa una que ya esté.
fn new_folder(place: &Path, name: &str) -> Result<PathBuf, UiText> {
    let name = name.trim();
    // Con un punto delante, ForJalAI la trataría como oculta.
    let fine = !name.is_empty()
        && !name.starts_with('.')
        && check_name(name).is_ok()
        && name.chars().count() <= MAX_PROJECT_NAME;
    if !fine {
        return Err(UiText::new("project.error.badName"));
    }
    std::fs::create_dir_all(place).map_err(failed)?;
    for number in 1..=MAX_SAME_NAME {
        let folder = place.join(match number {
            1 => name.to_string(),
            number => format!("{name} ({number})"),
        });
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(failed(error)),
        }
    }
    Err(UiText::new("project.error.badName"))
}

/// Vuelve a abrir uno conocido, con las mismas comprobaciones. Si ya no se puede
/// leer, se dice por qué y no se abre nada.
#[tauri::command]
pub async fn project_open(
    app: AppHandle,
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    project_id: String,
) -> Result<ProjectDto, UiText> {
    admitted(&window, runtime.inner())?;
    let session = runtime
        .session()
        .map_err(|error| unavailable(&error.code))?;
    let (runtime, projects) = (Arc::clone(runtime.inner()), Arc::clone(projects.inner()));
    let places = places(&app);
    blocking(move || {
        let record = runtime
            .storage()
            .projects_list()
            .map_err(|error| unavailable(&error.code))?
            .into_iter()
            .find(|project| project.id == project_id)
            .ok_or_else(|| UiText::new("project.error.notOpen"))?;
        match open(&PathBuf::from(&record.path), record.kind, &places) {
            Ok(opened) => keep(&runtime, &session, &projects, opened, record.id),
            Err(problem) => {
                projects.replace(None);
                Ok(ProjectDto {
                    record,
                    problem: Some(problem),
                })
            }
        }
    })
    .await
}

#[tauri::command]
pub fn project_close(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    project_id: String,
) -> Result<(), UiText> {
    admitted(&window, runtime.inner())?;
    projects.close(&project_id);
    Ok(())
}

/// Quita un proyecto de la lista (T9, fase 1c). La carpeta no se toca y sus
/// conversaciones se guardan: vuelven al abrirla otra vez. Devuelve cuántas son.
#[tauri::command]
pub async fn project_unlist(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    apps: State<'_, Arc<super::apps::Apps>>,
    project_id: String,
) -> Result<i64, UiText> {
    admitted(&window, runtime.inner())?;
    let session = runtime
        .session()
        .map_err(|error| unavailable(&error.code))?;
    let (runtime, projects) = (Arc::clone(runtime.inner()), Arc::clone(projects.inner()));
    let apps = Arc::clone(apps.inner());
    blocking(move || {
        projects.close(&project_id);
        let conversations = runtime
            .guarded()
            .project_unlist(&session, &project_id)
            .map_err(guarded)?;
        super::packages::Courier::gone(apps.homes(), &project_id);
        Ok(conversations)
    })
    .await
}

fn opened(projects: &Projects, id: &str) -> Result<OpenProject, UiText> {
    projects
        .get(id)
        .ok_or_else(|| UiText::new("project.error.notOpen"))
}

fn relative(path: &str) -> Result<RelPath, UiText> {
    RelPath::parse(path).map_err(|_| UiText::new("project.refusal.notFound"))
}

/// Una carpeta del árbol, cuando el usuario la abre.
#[tauri::command]
pub async fn project_tree(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    project_id: String,
    path: String,
) -> Result<Vec<TreeItem>, UiText> {
    admitted(&window, runtime.inner())?;
    let open = opened(&projects, &project_id)?;
    blocking(move || open.project.tree(&relative(&path)?).map_err(refusal_text)).await
}

/// El usuario enseña un archivo oculto, hasta que cierre el proyecto.
#[tauri::command]
pub async fn project_show(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    project_id: String,
    path: String,
) -> Result<(), UiText> {
    admitted(&window, runtime.inner())?;
    let open = opened(&projects, &project_id)?;
    blocking(move || open.project.show(&relative(&path)?).map_err(refusal_text)).await
}

#[tauri::command]
pub async fn project_hidden_count(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    project_id: String,
) -> Result<HiddenCountDto, UiText> {
    admitted(&window, runtime.inner())?;
    let open = opened(&projects, &project_id)?;
    blocking(move || {
        let walked = open
            .project
            .walk(&RelPath::default(), &AtomicBool::new(false), &mut |_, _| {
                true
            })
            .map_err(refusal_text)?;
        Ok(HiddenCountDto {
            hidden: walked.hidden,
            cut: walked.cut,
        })
    })
    .await
}

/// Las conversaciones de un proyecto. Se leen aunque la carpeta ya no esté.
#[tauri::command]
pub async fn project_conversations_list(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    project_id: String,
) -> Result<Vec<ConversationSummary>, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.require_enabled()?;
    let runtime = Arc::clone(runtime.inner());
    super::ipc::blocking(move || {
        runtime.startup_recovery().wait_if_settled()?;
        runtime
            .storage()
            .project_conversations(&project_id)
            .map_err(super::ipc::storage_error)
    })
    .await
}

#[tauri::command]
pub async fn project_conversation_create(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    project_id: String,
    input: NewConversationInputDto,
) -> Result<ConversationRecord, ChatIpcError> {
    require_production_window_label(window.label())?;
    runtime.require_enabled()?;
    let session = runtime.session()?;
    let runtime = Arc::clone(runtime.inner());
    super::ipc::blocking(move || {
        runtime.startup_recovery().wait_if_settled()?;
        runtime
            .guarded()
            .conversation_create_in(&session, &project_id, input)
            .map_err(super::ipc::guarded_error)
    })
    .await
}

// ---------------------------------------------------------------------------
// El turno
// ---------------------------------------------------------------------------

/// Lo que un turno de Programar lleva además de la conversación.
pub(super) struct ProjectTurn {
    pub room: Room,
    pub tools: ToolTurn,
    /// El proyecto como lo ve el modelo. `None` si la conversación es del Chat.
    pub draft: Option<Arc<Draft>>,
    /// Si ha probado lo que propone (T10, fase 1).
    pub trial: Arc<Trial>,
    /// Guarda una propuesta. `None` si la conversación es del Chat.
    pub keep: Option<Arc<Keep>>,
}

/// Prepara el turno de una conversación de `project_id`. El proyecto tiene que
/// estar abierto y el modelo, saber usar herramientas: lo dice el motor. `library`: quien abre
/// los documentos, si en el proyecto hay alguno.
#[allow(clippy::too_many_arguments)]
pub(super) fn turn_for(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    projects: &Projects,
    project_id: &str,
    models: &[EngineModel],
    counter: Counter,
    answer_id: &str,
    library: Option<Arc<Library>>,
) -> Result<ProjectTurn, ChatIpcError> {
    let open = projects.get(project_id).ok_or_else(|| {
        ChatIpcError::new(
            "projectNotOpen",
            "El proyecto de esta conversación no está abierto.",
        )
    })?;
    let model = models.iter().find(|model| model.tools == Some(true));
    let context = model
        .and_then(|model| u64::try_from(model.context_tokens?).ok())
        .filter(|tokens| *tokens > 0);
    let Some(context) = context else {
        return Err(ChatIpcError::new(
            "toolsUnsupported",
            "El modelo cargado no sabe usar herramientas: no puede leer un proyecto.",
        ));
    };
    let (guarded, session) = (Arc::clone(runtime.guarded()), session.clone());
    let answer_id = answer_id.to_string();
    let draft = Arc::new(Draft::new(Arc::clone(&open.project)));
    let trial: Arc<Trial> = Arc::default();
    let keep: Arc<Keep> = Arc::new({
        let (guarded, session, answer_id) =
            (Arc::clone(&guarded), session.clone(), answer_id.clone());
        let (draft, trial) = (Arc::clone(&draft), Arc::clone(&trial));
        move |proposal: &Proposal| {
            if let Ok(path) = RelPath::parse(&proposal.path)
                && let Ok(text) = draft.text(&path, &AtomicBool::new(false))
            {
                trial.changed(&proposal.path, &text);
            }
            let change = changes::proposed(proposal);
            match guarded.change_save(&session, &answer_id, &change) {
                Ok(()) => Some(change),
                Err(error) => {
                    eprintln!("no se ha guardado un cambio: {}", error.code());
                    None
                }
            }
        }
    });
    let tools = tools(
        &draft,
        Limits::for_context(context),
        Arc::clone(&keep),
        library,
    );
    Ok(ProjectTurn {
        draft: Some(draft),
        trial,
        keep: Some(keep),
        room: Room {
            fields: tool_fields(&tools),
            // La mitad, para lo que lea.
            spare: u64::MAX,
            ..Room::default()
        },
        tools: ToolTurn {
            tools,
            context,
            counter: Some(counter),
            given: Vec::new(),
            ask_first: None,
            first: None,
            record: recorder(guarded, session, answer_id),
            ending: Ending::default(),
            recall: None,
        },
    })
}

/// Guarda los pasos de una respuesta.
pub(super) fn recorder(
    guarded: Arc<GuardedMutations>,
    session: SessionId,
    answer_id: String,
) -> Arc<dyn Fn(&Step) + Send + Sync> {
    Arc::new(move |step| {
        if let Err(error) = guarded.step_save(&session, &answer_id, &stored(step)) {
            eprintln!("no se ha guardado un paso: {}", error.code());
        }
    })
}

fn stored(step: &Step) -> StoredStep {
    StoredStep {
        position: step.position,
        source: step.source.clone(),
        tool: step.tool.clone(),
        target: step.target.clone(),
        query: step.query.clone(),
        status: step.status.as_str().to_string(),
        error: step.error.clone(),
        first_line: step.first_line,
        last_line: step.last_line,
        total: step.total,
        cut: step.cut,
        dropped: step.dropped,
        elapsed_ms: step.elapsed_ms,
        arguments: step.arguments.clone(),
        decision: step.decision.clone(),
    }
}

/// Lo que se le dice al modelo: qué está haciendo, delante de las instrucciones
/// del usuario, y qué ha mirado ya, delante de la pregunta. Así el principio de
/// la petición es siempre el mismo y el motor no lo relee.
///
/// `more`: lo que se añade a la explicación, si además puede ejecutar (T10, fase 1).
pub(super) fn brief(
    messages: &mut Vec<ChatMessageInputDto>,
    more: Option<&str>,
    looked: Option<String>,
) {
    let briefing = more.map_or_else(|| BRIEFING.to_string(), |more| format!("{BRIEFING} {more}"));
    match messages.first_mut() {
        Some(first) if first.role == ChatRole::System => {
            first.content = format!("{briefing}\n\n{}", first.content);
        }
        _ => messages.insert(
            0,
            ChatMessageInputDto {
                id: None,
                role: ChatRole::System,
                content: briefing,
                attached: String::new(),
                pictures: Vec::new(),
            },
        ),
    }
    if let (Some(looked), Some(question)) = (looked, messages.last_mut()) {
        let noted = format!("({looked})\n\n{}", question.content);
        // Con una pregunta larguísima, la nota sobra: haría que se rechazara.
        if noted.chars().count() <= MAX_MESSAGE_CHARS {
            question.content = noted;
        }
    }
}

/// Un nombre o una búsqueda dentro de la nota: corto y sin cerrar las comillas. Lo
/// eligió el modelo, quizá porque se lo pidió un archivo.
fn noted(text: &str, max: usize) -> String {
    let plain = text.replace(['«', '»'], "'");
    if plain.chars().count() <= max {
        return plain;
    }
    let start: String = plain.chars().take(max).collect();
    format!("{start}…")
}

/// Lo que el modelo miró y propuso antes en esa conversación, hasta el mensaje
/// `after` incluido (`Some(None)` = la pregunta es la primera; `None` = hasta el
/// final). De lo que miró, la lista y no el contenido: si lo necesita, lo vuelve a
/// leer, ya al día. De lo que propuso, qué se hizo con ello.
pub(super) fn looked_at(
    conversation: &ConversationWithMessages,
    after: Option<Option<&str>>,
) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut decided: Vec<(String, &str)> = Vec::new();
    if after != Some(None) {
        for message in &conversation.messages {
            for change in conversation.changes.get(&message.id).into_iter().flatten() {
                let path = noted(&change.path, 200);
                // De un archivo, lo último.
                decided.retain(|(before, _)| *before != path);
                decided.push((
                    path,
                    match change.state {
                        ChangeState::Applied => "aplicado: el archivo ya está así",
                        ChangeState::Rejected => "el usuario no lo quiso",
                        ChangeState::Undone => "el usuario lo aplicó y lo deshizo",
                        ChangeState::Proposed => "sin decidir: el archivo sigue como estaba",
                    },
                ));
            }
            for step in conversation.steps.get(&message.id).into_iter().flatten() {
                if step.source != SOURCE || step.status != "done" {
                    continue;
                }
                let place = noted(step.target.as_deref().unwrap_or("."), 200);
                let line = match (step.tool.as_str(), &step.query) {
                    ("read_lines", _) => format!(
                        "{place}, líneas {} a {}",
                        step.first_line.unwrap_or(1),
                        step.last_line.unwrap_or(1)
                    ),
                    ("search_text", Some(query)) => {
                        format!("la búsqueda «{}»", noted(query, 60))
                    }
                    _ => continue,
                };
                seen.retain(|before| *before != line);
                seen.push(line);
            }
            if after == Some(Some(message.id.as_str())) {
                break;
            }
        }
    }
    let mut notes = Vec::new();
    if !seen.is_empty() {
        let start = seen.len().saturating_sub(MAX_REMEMBERED);
        notes.push(format!(
            "en esta conversación ya has mirado {}. No tienes delante su contenido: vuelve a \
             leerlo si lo necesitas.",
            seen[start..].join("; ")
        ));
    }
    if !decided.is_empty() {
        let start = decided.len().saturating_sub(MAX_REMEMBERED);
        let list: Vec<String> = decided[start..]
            .iter()
            .map(|(path, what)| format!("{path}, {what}"))
            .collect();
        notes.push(format!(
            "de los cambios que propusiste: {}.",
            list.join("; ")
        ));
    }
    (!notes.is_empty()).then(|| format!("Nota de la aplicación: {}", notes.join(" Y ")))
}

#[cfg(test)]
pub(super) mod tests;
