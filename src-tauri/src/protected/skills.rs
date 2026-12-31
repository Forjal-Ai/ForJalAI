//! Habilidades en la ruta protegida (T9, fase 1): añadirlas, escribirlas, mirarlas,
//! encenderlas y prepararlas para un turno.
//!
//! La interfaz nombra una habilidad por su nombre y su huella. Las rutas del equipo
//! salen de la ventana de Windows, de las carpetas de otros programas o de la ficha. **Se
//! añade exactamente lo que el usuario ha visto**: queda en memoria desde que se le
//! enseña, y es eso lo que se guarda.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use super::ProtectedWorkspace;
use super::projects::{admitted, blocking, failed, places, unavailable};
use crate::authority::SessionId;
use crate::engines::chat::ChatRole;
use crate::engines::chat_ipc::{ChatIpcError, ChatMessageInputDto};
use crate::projects::archive::Archive;
use crate::projects::diff::{Hunk, diff};
use crate::projects::disk::{Places, Root, check_file};
use crate::projects::names::RelPath;
use crate::projects::open::{Projects, root_problem, zip_file_problem, zip_problem};
use crate::projects::text;
use crate::projects::{Project, Source};
use crate::skills::shelf::{Card, Origin, Shelf, original};
use crate::skills::turn::{Active, NoRoom, Reach, SkillTurn, UNKNOWN_CONTEXT, loads, prepare};
use crate::skills::{MAIN_FILE, MAX_DESCRIPTION, Skill, Warning, beginning, read, slug};
use crate::storage::{ConversationWithMessages, Place, StorageState, Switch};
use crate::ui_text::UiText;

/// Las clases de lo que se enciende.
const OWN: &str = "skill";
const FROM_PROJECT: &str = "projectSkill";
/// Lo que se enseña de cada archivo, y de todos juntos.
const SHOWN_BYTES: usize = 64 * 1024;
const SHOWN_IN_ALL: usize = 1024 * 1024;
/// Donde las guardan otros programas, en la carpeta del usuario y en un proyecto: `.programa/skills`.
/// Se reconocen por esa forma, así que vale cualquiera, también los que vengan.
const SKILLS: &str = "skills";

fn is_from_a_program(folder: &str) -> bool {
    folder.starts_with('.')
}

/// Estado gestionado de la app.
pub(crate) struct Workshop {
    shelf: Shelf,
    /// Lo que se ha encontrado al mirar un sitio, por su orden.
    found: Mutex<Vec<Option<Origin>>>,
    /// Lo que el usuario tiene delante y puede añadir.
    pending: Mutex<Option<(Skill, Origin)>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Workshop {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self {
            shelf: Shelf::new(folder),
            found: Mutex::default(),
            pending: Mutex::default(),
        }
    }
}

/// Cómo está la de la que salió.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OriginalState {
    /// Se escribió aquí: no hay otra.
    Own,
    Same,
    Changed,
    /// Ya no está donde estaba.
    Gone,
    /// No se ha mirado.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDto {
    pub name: String,
    pub description: String,
    pub compatibility: Option<String>,
    pub origin: Origin,
    pub files: Vec<String>,
    pub warnings: Vec<Warning>,
    pub left_out: usize,
    pub fingerprint: String,
    /// Lo que ocupa cargada, estimado.
    pub tokens: usize,
    /// La copia de ForJalAI está como se guardó. Si no, no se usa hasta que se mire.
    pub whole: bool,
    pub original: OriginalState,
    /// En cuántas conversaciones y proyectos está encendida.
    pub conversations: i64,
    pub projects: i64,
}

/// Una de las que hay en el sitio que se ha mirado.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundSkillDto {
    pub name: String,
    pub description: String,
    /// Dónde está, para enseñarlo.
    pub from: String,
    /// Ya se tiene, igual.
    pub known: bool,
    /// Por qué no se puede añadir.
    pub problem: Option<UiText>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillFileDto {
    pub path: String,
    pub bytes: usize,
    /// Lo que dice: el modelo puede leerlo, así que el usuario también. `None` = no
    /// es texto.
    pub text: Option<String>,
    /// Es más largo: solo va el principio.
    pub cut: bool,
}

/// Una habilidad entera, para mirarla.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillViewDto {
    pub name: String,
    pub description: String,
    pub compatibility: Option<String>,
    /// Su `SKILL.md` tal cual, con la cabecera y los comentarios.
    pub text: String,
    /// Solo las instrucciones, para cambiarlas.
    pub body: String,
    pub files: Vec<SkillFileDto>,
    pub warnings: Vec<Warning>,
    pub left_out: usize,
    pub fingerprint: String,
    pub tokens: usize,
    /// De dónde sale.
    pub from: Option<String>,
    /// Ya hay una con ese nombre: al añadirla, la sustituye.
    pub replaces: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileChange {
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChangeDto {
    pub path: String,
    pub change: FileChange,
    /// Las líneas que cambian; vacío si no es texto.
    pub(crate) hunks: Vec<Hunk>,
}

/// En qué se diferencia la de ForJalAI de la original.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillChangesDto {
    pub name: String,
    /// La huella de la original como está ahora: es lo que se acepta.
    pub fingerprint: String,
    pub from: String,
    pub files: Vec<FileChangeDto>,
}

/// Lo que hay para encender en un sitio.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsHereDto {
    pub on: Vec<Switch>,
    /// Las que trae el propio proyecto.
    pub from_project: Vec<ProjectSkillDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSkillDto {
    pub name: String,
    pub description: String,
    /// Su carpeta dentro del proyecto.
    pub path: String,
    pub fingerprint: String,
    pub warnings: Vec<Warning>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Para decir lo que ocupa sin saber con qué modelo se usará.
fn usual_reach() -> Reach {
    Reach::of(UNKNOWN_CONTEXT, true)
}

fn gone() -> UiText {
    UiText::new("skill.error.gone")
}

fn from_text(origin: &Origin) -> Option<String> {
    match origin {
        Origin::Written => None,
        Origin::Folder { path } => Some(path.clone()),
        Origin::Zip { path, inside } if inside.is_empty() => Some(path.clone()),
        Origin::Zip { path, inside } => Some(format!("{path} › {inside}")),
    }
}

fn view(skill: &Skill, from: Option<String>, replaces: bool) -> SkillViewDto {
    let mut left = SHOWN_IN_ALL;
    let mut shown = |bytes: &[u8]| {
        let Some((text, _)) = text::read(bytes) else {
            return (None, false);
        };
        let start = beginning(&text, left.min(SHOWN_BYTES));
        left -= start.len();
        (Some(start.to_string()), start.len() < text.len())
    };
    SkillViewDto {
        name: skill.name.clone(),
        description: skill.description.clone(),
        compatibility: skill.compatibility.clone(),
        text: skill.main_text(),
        body: skill.body.clone(),
        files: skill
            .files
            .iter()
            .map(|(path, bytes)| {
                let (text, cut) = shown(bytes);
                SkillFileDto {
                    path: path.clone(),
                    bytes: bytes.len(),
                    text,
                    cut,
                }
            })
            .collect(),
        warnings: skill.warnings.clone(),
        left_out: skill.left_out,
        fingerprint: skill.fingerprint(),
        tokens: active_of(skill.clone()).tokens(usual_reach()),
        from,
        replaces,
    }
}

/// Una habilidad leída entera, lista para usarse. Sus archivos van en memoria.
fn active_of(skill: Skill) -> Active {
    let Skill {
        name,
        description,
        body,
        files,
        warnings,
        ..
    } = skill;
    Active {
        name,
        description,
        body,
        files: files
            .keys()
            .filter(|path| *path != MAIN_FILE)
            .cloned()
            .collect(),
        runs: warnings.contains(&Warning::Runs),
        can_run: false,
        read: Box::new(move |path| files.get(path).cloned()),
    }
}

/// Una de ForJalAI, si su copia sigue como se guardó. Cada archivo se comprueba al
/// leerlo.
fn active_of_card(shelf: &Shelf, card: Card) -> Option<Active> {
    let body = shelf.body(&card)?;
    let shelf = shelf.clone();
    Some(Active {
        name: card.name.clone(),
        description: card.description.clone(),
        body,
        files: card
            .files
            .keys()
            .filter(|path| *path != MAIN_FILE)
            .cloned()
            .collect(),
        runs: card.warnings.contains(&Warning::Runs),
        can_run: false,
        read: Box::new(move |path| shelf.file(&card, path)),
    })
}

fn listed(
    shelf: &Shelf,
    storage: &StorageState,
    card: Card,
    compare: bool,
) -> Result<SkillDto, UiText> {
    let fingerprint = card.fingerprint();
    let state = match &card.origin {
        Origin::Written => OriginalState::Own,
        _ if !compare => OriginalState::Unknown,
        origin => match original(origin, &card.name).map(|skill| skill.fingerprint()) {
            None => OriginalState::Gone,
            Some(now) if now == fingerprint || Some(&now) == card.ignored.as_ref() => {
                OriginalState::Same
            }
            Some(_) => OriginalState::Changed,
        },
    };
    let (conversations, projects) = storage
        .switched_places(OWN, &card.name)
        .map_err(|error| unavailable(&error.code))?;
    let whole = shelf.is_whole(&card);
    let tokens =
        active_of_card(shelf, card.clone()).map_or(0, |active| active.tokens(usual_reach()));
    Ok(SkillDto {
        name: card.name,
        description: card.description,
        compatibility: card.compatibility,
        origin: card.origin,
        files: card.files.into_keys().collect(),
        warnings: card.warnings,
        left_out: card.left_out,
        fingerprint,
        tokens,
        whole,
        original: state,
        conversations,
        projects,
    })
}

/// Las que hay en un sitio, ya abierto. `origin` dice de dónde sale cada una.
fn look_in(
    shelf: &Shelf,
    project: &Project,
    inside: &RelPath,
    name: &str,
    origin: impl Fn(&RelPath) -> Origin,
) -> Vec<(FoundSkillDto, Option<Origin>)> {
    read::find(project, inside)
        .into_iter()
        .map(|folder| {
            let fallback = folder.parts().last().map_or(name, String::as_str);
            let origin = origin(&folder);
            let from = from_text(&origin).unwrap_or_default();
            match read::read(project, &folder, fallback) {
                Ok(skill) => {
                    let known = shelf
                        .card(&skill.name)
                        .is_some_and(|card| card.fingerprint() == skill.fingerprint());
                    let found = FoundSkillDto {
                        name: skill.name,
                        description: skill.description,
                        from,
                        known,
                        problem: None,
                    };
                    (found, Some(origin))
                }
                Err(problem) => {
                    let found = FoundSkillDto {
                        name: fallback.to_string(),
                        description: String::new(),
                        from,
                        known: false,
                        problem: Some(problem),
                    };
                    (found, None)
                }
            }
        })
        .collect()
}

fn in_folder(
    shelf: &Shelf,
    folder: &Path,
    places: &Places,
) -> Result<Vec<(FoundSkillDto, Option<Origin>)>, UiText> {
    let root = Root::open(folder, places).map_err(root_problem)?;
    let path = root.path();
    let name = path.rsplit('\\').next().unwrap_or_default().to_string();
    let project = Project::new(Source::Folder(root));
    let top = RelPath::default();
    Ok(look_in(shelf, &project, &top, &name, |inside| {
        Origin::Folder {
            path: inside
                .parts()
                .iter()
                .fold(path.clone(), |path, part| format!("{path}\\{part}")),
        }
    }))
}

/// Las que hay donde las guardan otros programas, en la carpeta del usuario.
fn in_known(shelf: &Shelf, home: &Path, places: &Places) -> Vec<(FoundSkillDto, Option<Origin>)> {
    let inside = std::fs::read_dir(home).into_iter().flatten().flatten();
    let mut folders: Vec<PathBuf> = inside
        .filter(|entry| is_from_a_program(&entry.file_name().to_string_lossy()))
        .map(|entry| entry.path().join(SKILLS))
        .filter(|folder| folder.is_dir())
        .collect();
    folders.sort_unstable();
    folders
        .iter()
        .filter_map(|folder| in_folder(shelf, folder, places).ok())
        .flatten()
        .collect()
}

fn in_zip(shelf: &Shelf, path: &Path) -> Result<Vec<(FoundSkillDto, Option<Origin>)>, UiText> {
    check_file(path).map_err(zip_file_problem)?;
    let limits = read::zip_limits();
    let archive = Archive::open(path, &limits, &AtomicBool::new(false))
        .map_err(|error| zip_problem(&error, &limits))?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let project = Project::new(Source::Zip(archive));
    let top = RelPath::default();
    Ok(look_in(shelf, &project, &top, &name, |inside| {
        Origin::Zip {
            path: path.to_string_lossy().into_owned(),
            inside: inside.to_string(),
        }
    }))
}

/// Compara dos versiones, archivo a archivo.
fn compare(before: &Skill, after: &Skill) -> Vec<FileChangeDto> {
    let mut paths: Vec<&String> = before.files.keys().chain(after.files.keys()).collect();
    paths.sort();
    paths.dedup();
    let lines = |bytes: Option<&Vec<u8>>| match bytes {
        None => Some(String::new()),
        Some(bytes) => text::read(bytes).map(|(text, _)| text),
    };
    paths
        .into_iter()
        .filter_map(|path| {
            let (old, new) = (before.files.get(path), after.files.get(path));
            let change = match (old, new) {
                (None, _) => FileChange::Added,
                (_, None) => FileChange::Removed,
                (Some(old), Some(new)) if old == new => return None,
                _ => FileChange::Changed,
            };
            let hunks = match (lines(old), lines(new)) {
                (Some(old), Some(new)) => diff(&old, &new).hunks,
                _ => Vec::new(),
            };
            Some(FileChangeDto {
                path: path.clone(),
                change,
                hunks,
            })
        })
        .collect()
}

/// Lo que se escribe en ForJalAI, en el formato estándar.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteSkillDto {
    pub name: String,
    pub description: String,
    pub body: String,
    /// Cambia una que ya está.
    pub editing: bool,
}

fn written(shelf: &Shelf, input: &WriteSkillDto) -> Result<Skill, UiText> {
    let name = input.name.trim();
    if slug(name).as_deref() != Some(name) {
        return Err(UiText::new("skill.error.badName"));
    }
    let description = input
        .description
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if description.is_empty() {
        return Err(UiText::new("skill.error.noDescription"));
    }
    if description.chars().count() > MAX_DESCRIPTION {
        return Err(UiText::new("skill.error.longDescription"));
    }
    if input.body.trim().is_empty() {
        return Err(UiText::new("skill.error.noBody"));
    }
    let known = shelf.card(name);
    if known.is_some() != input.editing {
        return Err(if input.editing {
            gone()
        } else {
            UiText::new("skill.error.taken")
        });
    }
    let mut files = match known {
        Some(card) if card.origin == Origin::Written => shelf.as_it_is(name)?.files,
        // Una que viene de fuera se cambia allí: aquí se perdería al actualizarla.
        Some(_) => return Err(UiText::new("skill.error.notYours")),
        None => Default::default(),
    };
    // Un texto entre comillas de JSON también lo es de YAML.
    let quoted = serde_json::to_string(&description).map_err(failed)?;
    let main = format!(
        "---\nname: {name}\ndescription: {quoted}\n---\n\n{}\n",
        input.body.replace("\r\n", "\n").trim()
    );
    files.insert(MAIN_FILE.to_string(), main.into_bytes());
    read::from_files(files, 0, name)
}

/// Las que trae un proyecto abierto. Son texto suyo: no se copian. Se encienden por su nombre y su
/// huella, así que la misma en dos carpetas sale una vez.
fn in_project(project: &Project) -> Vec<(RelPath, Skill)> {
    let top = RelPath::default();
    let mut seen = HashSet::new();
    project
        .tree(&top)
        .unwrap_or_default()
        .into_iter()
        .filter(|item| item.folder && is_from_a_program(&item.name))
        .flat_map(|item| read::find(project, &top.join(&item.name).join(SKILLS)))
        .filter_map(|folder| {
            let fallback = folder.parts().last()?.clone();
            let skill = read::read(project, &folder, &fallback).ok()?;
            Some((folder, skill))
        })
        .filter(|(_, skill)| seen.insert((skill.name.clone(), skill.fingerprint())))
        .collect()
}

fn here(
    storage: &StorageState,
    projects: &Projects,
    place: &Place,
) -> Result<SkillsHereDto, UiText> {
    let on = storage
        .switches(place)
        .map_err(|error| unavailable(&error.code))?;
    let from_project = match place {
        Place::Conversation(_) => Vec::new(),
        Place::Project(id) => projects
            .get(id)
            .map(|open| in_project(&open.project))
            .unwrap_or_default()
            .into_iter()
            .map(|(folder, skill)| ProjectSkillDto {
                fingerprint: skill.fingerprint(),
                name: skill.name,
                description: skill.description,
                path: folder.to_string(),
                warnings: skill.warnings,
            })
            .collect(),
    };
    Ok(SkillsHereDto { on, from_project })
}

/// Lo encendido en un sitio, comprobado: lo que ya no es lo que el usuario vio al
/// encenderlo no cuenta.
fn active(
    shelf: &Shelf,
    storage: &StorageState,
    projects: &Projects,
    place: &Place,
) -> Result<Vec<Active>, crate::storage::ipc::StorageCommandError> {
    let on = storage.switches(place)?;
    let mut from_project = match place {
        Place::Project(id) if on.iter().any(|switch| switch.kind == FROM_PROJECT) => projects
            .get(id)
            .map(|open| in_project(&open.project))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let mut found = Vec::new();
    for switch in on {
        let one = if switch.kind == FROM_PROJECT {
            from_project
                .iter()
                .position(|(_, skill)| {
                    skill.name == switch.name && skill.fingerprint() == switch.fingerprint
                })
                .map(|place| active_of(from_project.swap_remove(place).1))
        } else {
            shelf
                .card(&switch.name)
                .filter(|card| card.fingerprint() == switch.fingerprint)
                .and_then(|card| active_of_card(shelf, card))
        };
        found.extend(one);
    }
    Ok(found)
}

/// Las que se cargaron antes en esa rama de la conversación, hasta el mensaje `after`
/// incluido (`Some(None)` = la pregunta es la primera; `None` = hasta el final).
pub(super) fn loaded_before(
    conversation: &ConversationWithMessages,
    after: Option<Option<&str>>,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if after == Some(None) {
        return names;
    }
    for message in &conversation.messages {
        for step in conversation.steps.get(&message.id).into_iter().flatten() {
            if let Some(name) = loads(step)
                && !names.iter().any(|known| known == name)
            {
                names.push(name.to_string());
            }
        }
        if after == Some(Some(message.id.as_str())) {
            break;
        }
    }
    names
}

/// Lo que la interfaz dice de las habilidades en una pregunta.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSkillsDto {
    /// Lo que se encendió antes de que existiera la conversación.
    #[serde(default)]
    pub switch_on: Vec<SwitchInputDto>,
    /// Las que llama el usuario por su nombre.
    #[serde(default)]
    pub call: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchInputDto {
    pub kind: String,
    pub name: String,
    pub fingerprint: String,
}

/// De quién es el turno y con qué modelo.
pub(super) struct TurnFacts {
    pub place: Place,
    pub context: Option<u64>,
    pub can_use_tools: bool,
    /// Puede ejecutar lo del proyecto (T10, fase 1).
    pub can_run: bool,
}

/// Lo que añaden las habilidades a un turno; `None` si no hay ninguna encendida.
pub(super) fn turn_for(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    projects: &Projects,
    workshop: &Workshop,
    facts: &TurnFacts,
    asked: &TurnSkillsDto,
    before: &[String],
) -> Result<Option<SkillTurn>, ChatIpcError> {
    let storage = runtime.storage();
    for switch in &asked.switch_on {
        switch_on(runtime, session, projects, workshop, &facts.place, switch).map_err(|_| {
            ChatIpcError::new(
                "skillChanged",
                "Una habilidad encendida ha cambiado: hay que mirarla otra vez.",
            )
        })?;
    }
    let mut on = active(&workshop.shelf, storage, projects, &facts.place)
        .map_err(super::ipc::storage_error)?;
    if let Some(name) = asked
        .call
        .iter()
        .find(|name| !on.iter().any(|active| active.name == **name))
    {
        return Err(ChatIpcError::new(
            "skillOff",
            format!("La habilidad «{name}» no está encendida o ha cambiado."),
        ));
    }
    let ask = matches!(facts.place, Place::Project(_));
    for active in &mut on {
        active.can_run = facts.can_run;
    }
    prepare(
        on,
        before,
        &asked.call,
        facts.context,
        facts.can_use_tools,
        ask,
    )
    .map_err(|NoRoom { name, tokens, room }| {
        ChatIpcError::new("skillTooLong", format!("{name}: {tokens} > {room} tokens"))
    })
}

/// Pone lo de las habilidades detrás de las instrucciones que ya hubiera.
pub(super) fn brief(messages: &mut Vec<ChatMessageInputDto>, text: &str) {
    if text.is_empty() {
        return;
    }
    match messages.first_mut() {
        Some(first) if first.role == ChatRole::System => {
            first.content = format!("{}\n\n{text}", first.content);
        }
        _ => messages.insert(
            0,
            ChatMessageInputDto {
                id: None,
                role: ChatRole::System,
                content: text.to_string(),
                attached: String::new(),
                pictures: Vec::new(),
            },
        ),
    }
}

/// Le dice al modelo, detrás de la pregunta, cuáles ha elegido el usuario para ella. Con
/// una pregunta ambigua contestaba a veces «¿quieres que haga el acta?»: 11 de 12 sin
/// decírselo y 12 de 12 así (2026-12-23). No se guarda con el mensaje.
pub(super) fn chosen(messages: &mut [ChatMessageInputDto], names: &[String]) {
    let Some(question) = messages
        .last_mut()
        .filter(|last| last.role == ChatRole::User && !names.is_empty())
    else {
        return;
    };
    let quoted: Vec<String> = names.iter().map(|name| format!("«{name}»")).collect();
    let what = if names.len() == 1 {
        "la habilidad"
    } else {
        "las habilidades"
    };
    question.content.push_str(&format!(
        "\n\n(He elegido {what} {} para esto.)",
        quoted.join(" y ")
    ));
}

/// Enciende una, si sigue siendo la que el usuario ha visto.
fn switch_on(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    projects: &Projects,
    workshop: &Workshop,
    place: &Place,
    switch: &SwitchInputDto,
) -> Result<(), UiText> {
    let same = match (switch.kind.as_str(), place) {
        (OWN, _) => workshop.shelf.card(&switch.name).is_some_and(|card| {
            card.fingerprint() == switch.fingerprint && workshop.shelf.is_whole(&card)
        }),
        (FROM_PROJECT, Place::Project(id)) => projects.get(id).is_some_and(|open| {
            in_project(&open.project).iter().any(|(_, skill)| {
                skill.name == switch.name && skill.fingerprint() == switch.fingerprint
            })
        }),
        _ => false,
    };
    if !same {
        return Err(UiText::new("skill.error.changed"));
    }
    runtime
        .guarded()
        .switch_on(
            session,
            place,
            &Switch {
                kind: switch.kind.clone(),
                name: switch.name.clone(),
                fingerprint: switch.fingerprint.clone(),
            },
        )
        .map_err(|error| unavailable(&error.code()))
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

/// Lo que comparten todos: la ventana comprobada, la sesión y el estado.
struct Work {
    runtime: Arc<ProtectedWorkspace>,
    workshop: Arc<Workshop>,
    session: SessionId,
}

impl Work {
    fn admit(
        window: &tauri::WebviewWindow,
        runtime: &Arc<ProtectedWorkspace>,
        workshop: &Arc<Workshop>,
    ) -> Result<Self, UiText> {
        admitted(window, runtime)?;
        Ok(Self {
            session: runtime
                .session()
                .map_err(|error| unavailable(&error.code))?,
            runtime: Arc::clone(runtime),
            workshop: Arc::clone(workshop),
        })
    }

    /// `compare`: también se mira si las originales han cambiado.
    fn list(&self, compare: bool) -> Result<Vec<SkillDto>, UiText> {
        self.workshop
            .shelf
            .cards()
            .into_iter()
            .map(|card| listed(&self.workshop.shelf, self.runtime.storage(), card, compare))
            .collect()
    }

    /// Guarda una y, donde estuviera encendida, sigue: el usuario la acaba de ver.
    fn save(&self, skill: &Skill, origin: Origin) -> Result<(), UiText> {
        let card = self.workshop.shelf.save(skill, origin, now_ms())?;
        self.follow(&card.name, Some(&card.fingerprint()))
    }

    fn follow(&self, name: &str, fingerprint: Option<&str>) -> Result<(), UiText> {
        self.runtime
            .guarded()
            .switches_follow(&self.session, OWN, name, fingerprint)
            .map_err(|error| unavailable(&error.code()))
    }
}

/// Las guardadas y cómo están. Con las originales solo se comparan al entrar en la
/// sección (`compare`): pueden estar en otro disco. En reposo nada vigila nada.
#[tauri::command]
pub async fn skills_list(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    compare: bool,
) -> Result<Vec<SkillDto>, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    blocking(move || work.list(compare)).await
}

/// Dónde se buscan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LookWhere {
    Folder,
    Zip,
    /// Las carpetas en las que las guardan otros programas.
    Known,
}

/// Busca habilidades en una carpeta o un `.zip` que se elige en una ventana de
/// Windows, o en las carpetas de otros programas. No añade ninguna. `None` = se
/// canceló.
#[tauri::command]
pub async fn skills_look(
    app: AppHandle,
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    place: LookWhere,
    dialog_title: String,
    file_type: String,
) -> Result<Option<Vec<FoundSkillDto>>, UiText> {
    use tauri_plugin_dialog::DialogExt;
    let work = Work::admit(&window, &runtime, &workshop)?;
    let places = places(&app);
    let home = app.path().home_dir().ok();
    blocking(move || {
        let shelf = &work.workshop.shelf;
        let dialog = || {
            window
                .dialog()
                .file()
                .set_parent(&window)
                .set_title(&dialog_title)
        };
        let found = match place {
            LookWhere::Folder => match dialog().blocking_pick_folder() {
                None => return Ok(None),
                Some(chosen) => in_folder(shelf, &chosen.into_path().map_err(failed)?, &places)?,
            },
            LookWhere::Zip => {
                let chosen = dialog()
                    .add_filter(&file_type, &["zip"])
                    .blocking_pick_file();
                match chosen {
                    None => return Ok(None),
                    Some(chosen) => in_zip(shelf, &chosen.into_path().map_err(failed)?)?,
                }
            }
            LookWhere::Known => home.map_or_else(Vec::new, |home| in_known(shelf, &home, &places)),
        };
        let (found, origins): (Vec<_>, Vec<_>) = found.into_iter().unzip();
        *locked(&work.workshop.found) = origins;
        Ok(Some(found))
    })
    .await
}

/// Enseña entera una de las encontradas. Lo que se enseña es lo que se añadirá.
#[tauri::command]
pub async fn skill_preview(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    index: usize,
) -> Result<SkillViewDto, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    blocking(move || {
        let origin = locked(&work.workshop.found)
            .get(index)
            .cloned()
            .flatten()
            .ok_or_else(gone)?;
        let skill = original(&origin, "").ok_or_else(gone)?;
        let replaces = work.workshop.shelf.card(&skill.name).is_some();
        let seen = view(&skill, from_text(&origin), replaces);
        *locked(&work.workshop.pending) = Some((skill, origin));
        Ok(seen)
    })
    .await
}

/// Añade la que se está enseñando.
#[tauri::command]
pub async fn skill_add(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    fingerprint: String,
) -> Result<Vec<SkillDto>, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    blocking(move || {
        let (skill, origin) = locked(&work.workshop.pending)
            .take()
            .filter(|(skill, _)| skill.fingerprint() == fingerprint)
            .ok_or_else(gone)?;
        work.save(&skill, origin)?;
        work.list(true)
    })
    .await
}

/// Escribe una nueva, o cambia una que se escribió aquí.
#[tauri::command]
pub async fn skill_write(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    input: WriteSkillDto,
) -> Result<Vec<SkillDto>, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    blocking(move || {
        let skill = written(&work.workshop.shelf, &input)?;
        work.save(&skill, Origin::Written)?;
        work.list(true)
    })
    .await
}

/// Una guardada, como está ahora en el disco.
#[tauri::command]
pub async fn skill_view(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    name: String,
) -> Result<SkillViewDto, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    blocking(move || {
        let card = work.workshop.shelf.card(&name).ok_or_else(gone)?;
        let skill = work.workshop.shelf.as_it_is(&name)?;
        Ok(view(&skill, from_text(&card.origin), true))
    })
    .await
}

/// Una de las que trae el proyecto abierto, para encenderla con su contenido delante.
#[tauri::command]
pub async fn project_skill_view(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    project_id: String,
    path: String,
) -> Result<SkillViewDto, UiText> {
    admitted(&window, runtime.inner())?;
    let open = projects
        .get(&project_id)
        .ok_or_else(|| UiText::new("project.error.notOpen"))?;
    blocking(move || {
        let (folder, skill) = in_project(&open.project)
            .into_iter()
            .find(|(folder, _)| folder.to_string() == path)
            .ok_or_else(gone)?;
        Ok(view(&skill, Some(folder.to_string()), false))
    })
    .await
}

/// Qué ha cambiado en la original desde que se añadió.
#[tauri::command]
pub async fn skill_compare(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    name: String,
) -> Result<SkillChangesDto, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    blocking(move || {
        let card = work.workshop.shelf.card(&name).ok_or_else(gone)?;
        let own = work.workshop.shelf.as_it_is(&name)?;
        let new = original(&card.origin, &name).ok_or_else(gone)?;
        Ok(SkillChangesDto {
            fingerprint: new.fingerprint(),
            from: from_text(&card.origin).unwrap_or_default(),
            files: compare(&own, &new),
            name,
        })
    })
    .await
}

/// Qué se hace con una que ha cambiado, aquí o en su original. Solo vale sobre la
/// versión que se ha visto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettleSkill {
    /// Traer la original como está ahora.
    Update,
    /// Quedarse con la de ForJalAI y no volver a preguntar por esa versión.
    Keep,
    /// Dar por buena la copia de ForJalAI como la ha dejado alguien.
    Accept,
}

#[tauri::command]
pub async fn skill_settle(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    name: String,
    fingerprint: String,
    how: SettleSkill,
) -> Result<Vec<SkillDto>, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    blocking(move || {
        settle(&work, &name, fingerprint, how)?;
        work.list(true)
    })
    .await
}

fn settle(work: &Work, name: &str, fingerprint: String, how: SettleSkill) -> Result<(), UiText> {
    let shelf = &work.workshop.shelf;
    let card = shelf.card(name).ok_or_else(gone)?;
    let skill = match how {
        SettleSkill::Keep => return shelf.ignore(name, fingerprint),
        SettleSkill::Accept => shelf.as_it_is(name)?,
        SettleSkill::Update => Skill {
            // Aunque allí se llame ya de otra manera, aquí es la misma.
            name: name.to_string(),
            ..original(&card.origin, name).ok_or_else(gone)?
        },
    };
    if skill.fingerprint() != fingerprint {
        return Err(UiText::new("skill.error.changed"));
    }
    work.save(
        &Skill {
            name: name.to_string(),
            ..skill
        },
        card.origin,
    )
}

/// Quita una de ForJalAI y la apaga donde estuviera. La original no se toca.
#[tauri::command]
pub async fn skill_remove(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    workshop: State<'_, Arc<Workshop>>,
    name: String,
) -> Result<Vec<SkillDto>, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    blocking(move || {
        work.workshop.shelf.remove(&name)?;
        work.follow(&name, None)?;
        work.list(true)
    })
    .await
}

/// Lo encendido en una conversación o un proyecto, y las que trae el proyecto.
#[tauri::command]
pub async fn skills_here(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    place: Place,
) -> Result<SkillsHereDto, UiText> {
    admitted(&window, runtime.inner())?;
    let (runtime, projects) = (Arc::clone(runtime.inner()), Arc::clone(projects.inner()));
    blocking(move || here(runtime.storage(), &projects, &place)).await
}

#[tauri::command]
pub async fn skill_switch(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    workshop: State<'_, Arc<Workshop>>,
    place: Place,
    switch: SwitchInputDto,
    on: bool,
) -> Result<SkillsHereDto, UiText> {
    let work = Work::admit(&window, &runtime, &workshop)?;
    let projects = Arc::clone(projects.inner());
    blocking(move || {
        if on {
            switch_on(
                &work.runtime,
                &work.session,
                &projects,
                &work.workshop,
                &place,
                &switch,
            )?;
        } else {
            work.runtime
                .guarded()
                .switch_off(&work.session, &place, &switch.kind, &switch.name)
                .map_err(|error| unavailable(&error.code()))?;
        }
        here(work.runtime.storage(), &projects, &place)
    })
    .await
}

#[cfg(test)]
mod tests;
