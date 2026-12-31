//! Lo que decide el usuario sobre los cambios que propone el modelo: aplicarlos,
//! no quererlos o deshacerlos (T8, fase 3b).
//!
//! Aquí es donde se escribe en un proyecto, y solo desde un clic. Al aplicar se
//! vuelve a mirar todo: el archivo, que no esté oculto y que lo que hay sea lo que
//! leyó el modelo. **Se escribe exactamente lo que el usuario ha visto**: la
//! interfaz manda la huella del resultado que enseñaba (`result`), y si ya no
//! saldría ese, no se escribe nada y se le enseña lo que saldría ahora.
//!
//! La interfaz nombra un cambio por su respuesta y su número. Ni la ruta ni el
//! contenido vienen de ella.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};

use super::ProtectedWorkspace;
use super::apps::Apps;
use super::packages::Courier;
use super::projects::{ProjectDto, admitted, blocking, failed, places, unavailable};
use crate::authority::SessionId;
use crate::projects::Project;
use crate::projects::copies::Copies;
use crate::projects::diff::diff;
use crate::projects::disk::Refusal;
use crate::projects::draft::{BuildProblem, Built, Edit, Original, Proposal, build};
use crate::projects::names::RelPath;
use crate::projects::open::{self, OpenProject, Projects};
use crate::projects::unpack::{UnpackProblem, unpack};
use crate::projects::write::{Digest, WriteProblem};
use crate::storage::{ChangeState, ProjectKind, ProjectRecord, StoredChange};
use crate::ui_text::UiText;

/// Dónde están las copias, y un turno para que dos clics no se pisen.
#[derive(Debug)]
pub(crate) struct Desk {
    copies: Copies,
    one_at_a_time: Mutex<()>,
}

impl Desk {
    pub(crate) fn new(copies: Copies) -> Self {
        Self {
            copies,
            one_at_a_time: Mutex::new(()),
        }
    }
}

/// Un cambio como está ahora: lo guardado y si el botón que toca se puede pulsar.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeDto {
    #[serde(flatten)]
    pub change: StoredChange,
    /// Por qué no se puede aplicar, o deshacer si ya está aplicado.
    pub problem: Option<UiText>,
    /// El archivo ha cambiado desde que se aplicó, pero queda la copia de lo que
    /// había: se puede guardar en otro sitio.
    pub copy_left: bool,
}

/// Lo que ha pasado al pulsar «Aplicar».
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedDto {
    pub change: ChangeDto,
    /// `false`: no se ha escrito nada, porque ya no es lo que se veía.
    pub written: bool,
}

/// Como se guarda lo que propone el modelo.
pub(super) fn proposed(proposal: &Proposal) -> StoredChange {
    StoredChange {
        position: proposal.position,
        path: proposal.path.clone(),
        state: ChangeState::Proposed,
        creates: proposal.base.is_none(),
        added: proposal.diff.added as i64,
        removed: proposal.diff.removed as i64,
        hunks: json(&proposal.diff.hunks),
        result: proposal.result.to_string(),
        moved: false,
        base: proposal.base.map(|digest| digest.to_string()),
        edits: json(&proposal.edits),
        new_folders: 0,
    }
}

fn json(value: &impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or_default()
}

/// Por qué no se puede. El archivo sigue como estaba.
fn refusal(refusal: Refusal) -> UiText {
    UiText::new(match refusal {
        Refusal::NotFound => "change.refused.missing",
        Refusal::Outside | Refusal::Link => "change.refused.link",
        Refusal::Hidden => "change.refused.hidden",
        Refusal::Cloud => "change.refused.cloud",
        Refusal::InUse => "change.refused.inUse",
        Refusal::Denied => "change.refused.denied",
        Refusal::TooBig => "change.refused.tooBig",
        Refusal::WrongKind | Refusal::NotText | Refusal::Unreadable => "change.refused.unreadable",
    })
}

fn problem(problem: WriteProblem) -> UiText {
    match problem {
        WriteProblem::Changed => UiText::new("change.refused.changed"),
        WriteProblem::Exists => UiText::new("change.refused.exists"),
        WriteProblem::ReadOnly => UiText::new("change.refused.readOnly"),
        WriteProblem::Linked => UiText::new("change.refused.linked"),
        WriteProblem::NoSpace => UiText::new("change.refused.noSpace"),
        WriteProblem::BadName => UiText::new("change.refused.badName"),
        WriteProblem::Refused(reason) => refusal(reason),
    }
}

/// Un cambio guardado y el proyecto en el que va, abierto.
struct Case<'a> {
    runtime: &'a ProtectedWorkspace,
    session: &'a SessionId,
    desk: &'a Desk,
    project: Arc<Project>,
    path: RelPath,
    message_id: &'a str,
    change: StoredChange,
}

/// Cómo está el archivo respecto a un cambio.
enum Now {
    /// Se puede aplicar y sale lo que se guardó, o lo que se acaba de rehacer.
    Ready {
        original: Option<Original>,
        built: Built,
    },
    /// El archivo ya está como lo dejaría.
    Done,
    /// No se puede.
    Blocked(UiText),
}

impl<'a> Case<'a> {
    fn find(
        runtime: &'a ProtectedWorkspace,
        session: &'a SessionId,
        projects: &Projects,
        desk: &'a Desk,
        message_id: &'a str,
        position: i64,
    ) -> Result<Self, UiText> {
        let (project_id, change) = runtime
            .storage()
            .change_get(message_id, position)
            .map_err(|error| unavailable(&error.code))?
            .ok_or_else(|| UiText::new("change.error.gone"))?;
        let open = projects
            .get(&project_id)
            .ok_or_else(|| UiText::new("project.error.notOpen"))?;
        // Se guardó ya comprobada, pero la base es un archivo como otro.
        let path =
            RelPath::parse(&change.path).map_err(|_| UiText::new("change.refused.badName"))?;
        Ok(Self {
            runtime,
            session,
            desk,
            project: open.project,
            path,
            message_id,
            change,
        })
    }

    fn save(&self) -> Result<(), UiText> {
        self.runtime
            .guarded()
            .change_save(self.session, self.message_id, &self.change)
            .map_err(|error| unavailable(&error.code()))
    }

    fn digest(text: &str) -> Result<Digest, UiText> {
        Digest::parse(text).ok_or_else(|| UiText::new("change.error.gone"))
    }

    fn edits(&self) -> Result<Vec<Edit>, UiText> {
        serde_json::from_value(self.change.edits.clone())
            .map_err(|_| UiText::new("change.error.gone"))
    }

    /// Compara el cambio con lo que hay en el disco. Si el archivo ha cambiado y lo
    /// que se quita sigue estando, lo rehace sobre lo de ahora y lo apunta.
    fn look(&mut self) -> Result<Now, UiText> {
        let result = Self::digest(&self.change.result)?;
        let original = if self.change.creates {
            match self.project.can_create(&self.path) {
                Ok(()) => None,
                Err(Refusal::WrongKind) => {
                    // Quizá lo creó este mismo cambio y no dio tiempo a apuntarlo.
                    return Ok(match self.on_disk() {
                        Ok(there) if there == result => Now::Done,
                        _ => Now::Blocked(UiText::new("change.refused.exists")),
                    });
                }
                Err(reason) => return Ok(Now::Blocked(refusal(reason))),
            }
        } else {
            match self.project.original(&self.path, &AtomicBool::new(false)) {
                Ok(original) if original.digest == result => return Ok(Now::Done),
                Ok(original) => Some(original),
                Err(reason) => return Ok(Now::Blocked(refusal(reason))),
            }
        };
        let built = match build(original.as_ref(), &self.edits()?) {
            Ok(built) => built,
            Err(BuildProblem::Unfit) => {
                return Ok(Now::Blocked(UiText::new("change.refused.unfit")));
            }
            Err(BuildProblem::Encoding) => {
                return Ok(Now::Blocked(UiText::new("change.refused.encoding")));
            }
            Err(BuildProblem::TooBig) => {
                return Ok(Now::Blocked(UiText::new("change.refused.tooBig")));
            }
        };
        if built.digest != result
            && let Some(original) = &original
        {
            let found = diff(&original.text, &built.text);
            self.change.base = Some(original.digest.to_string());
            self.change.result = built.digest.to_string();
            self.change.hunks = json(&found.hunks);
            self.change.added = found.added as i64;
            self.change.removed = found.removed as i64;
            self.change.moved = true;
            self.save()?;
        }
        Ok(Now::Ready { original, built })
    }

    fn on_disk(&self) -> Result<Digest, WriteProblem> {
        match self.project.root() {
            Some(root) => root.digest(&self.path),
            None => Err(WriteProblem::Refused(Refusal::NotFound)),
        }
    }

    /// Como está ahora, para enseñarlo.
    fn seen(mut self) -> Result<ChangeDto, UiText> {
        let dto = |problem: Option<UiText>, copy_left: bool| ChangeDto {
            change: self.change.clone(),
            problem,
            copy_left,
        };
        if self.change.state == ChangeState::Applied {
            let result = Self::digest(&self.change.result)?;
            let copy = match &self.change.base {
                Some(base) => self.desk.copies.read(Self::digest(base)?).is_some(),
                None => true,
            };
            return Ok(match self.on_disk() {
                Ok(there) if there == result && copy => dto(None, false),
                Ok(there) if there == result => {
                    dto(Some(UiText::new("change.refused.noCopy")), false)
                }
                Ok(_) => dto(
                    Some(UiText::new("change.refused.changed")),
                    copy && !self.change.creates,
                ),
                Err(reason) => dto(Some(problem(reason)), copy && !self.change.creates),
            });
        }
        let now = self.look()?;
        // Uno sin decidir que ya está en el archivo: se aplicó y no se apuntó.
        if matches!(now, Now::Done) && self.change.state == ChangeState::Proposed {
            self.change.state = ChangeState::Applied;
            self.save()?;
            return self.seen();
        }
        let blocked = match now {
            Now::Blocked(reason) => Some(reason),
            _ => None,
        };
        Ok(ChangeDto {
            change: self.change,
            problem: blocked,
            copy_left: false,
        })
    }

    /// Escribe el cambio, si lo que saldría es lo que el usuario veía.
    fn apply(mut self, seen: &str) -> Result<AppliedDto, UiText> {
        let written = match self.look()? {
            Now::Blocked(reason) => return Err(reason),
            Now::Done => true,
            Now::Ready { .. } if self.change.result != seen => false,
            Now::Ready { original, built } => {
                self.write(original.as_ref(), &built)?;
                true
            }
        };
        if written {
            self.change.state = ChangeState::Applied;
            if let Err(error) = self.save() {
                // Sin apuntarlo no se podría deshacer: se deja como estaba.
                self.undo_on_disk().map_err(problem)?;
                return Err(error);
            }
        }
        Ok(AppliedDto {
            change: self.seen()?,
            written,
        })
    }

    fn write(&mut self, original: Option<&Original>, built: &Built) -> Result<(), UiText> {
        let root = self
            .project
            .root()
            .ok_or_else(|| UiText::new("change.refused.zip"))?;
        match original {
            None => {
                self.change.new_folders = root
                    .create_file(&self.path, &built.bytes)
                    .map_err(problem)? as i64;
            }
            Some(original) => {
                let before = crate::projects::text::encode(&original.text, original.encoding)
                    .ok_or_else(|| UiText::new("change.refused.unreadable"))?;
                // Primero la copia. Sin ella no se toca nada.
                let saved = self.desk.copies.save(&before).map_err(|error| {
                    if error.kind() == std::io::ErrorKind::StorageFull {
                        UiText::new("change.refused.noSpace")
                    } else {
                        UiText::new("change.error.copy").text("error", error.to_string())
                    }
                })?;
                root.replace_file(&self.path, saved, &built.bytes)
                    .map_err(problem)?;
            }
        }
        Ok(())
    }

    /// Devuelve el archivo a como estaba, byte a byte.
    fn undo_on_disk(&self) -> Result<(), WriteProblem> {
        let missing = WriteProblem::Refused(Refusal::NotFound);
        let root = self.project.root().ok_or(missing)?;
        let result = Digest::parse(&self.change.result).ok_or(missing)?;
        match &self.change.base {
            None => {
                let folders = usize::try_from(self.change.new_folders).unwrap_or(0);
                root.remove_file(&self.path, result, folders)
            }
            Some(base) => {
                let copy = Digest::parse(base).and_then(|base| self.desk.copies.read(base));
                root.replace_file(&self.path, result, &copy.ok_or(missing)?)
            }
        }
    }

    fn undo(mut self) -> Result<ChangeDto, UiText> {
        if self.change.state != ChangeState::Applied {
            return self.seen();
        }
        if self.project.is_hidden_file(&self.path) {
            return Err(refusal(Refusal::Hidden));
        }
        if let Some(base) = &self.change.base
            && self.desk.copies.read(Self::digest(base)?).is_none()
        {
            return Err(UiText::new("change.refused.noCopy"));
        }
        self.undo_on_disk().map_err(problem)?;
        self.change.state = ChangeState::Undone;
        self.change.new_folders = 0;
        self.save()?;
        self.seen()
    }

    fn reject(mut self) -> Result<ChangeDto, UiText> {
        if matches!(
            self.change.state,
            ChangeState::Proposed | ChangeState::Undone
        ) {
            self.change.state = ChangeState::Rejected;
            self.save()?;
        }
        self.seen()
    }
}

/// Qué se hace con un cambio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Decision {
    /// Aplicarlo, si sale lo que se veía.
    Apply {
        seen: String,
    },
    Reject,
    Undo,
}

/// Una cosa cada vez: dos clics seguidos no se cruzan.
pub(super) fn decide(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    projects: &Projects,
    desk: &Desk,
    message_id: &str,
    position: i64,
    decision: Decision,
) -> Result<AppliedDto, UiText> {
    let _turn = desk
        .one_at_a_time
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let case = Case::find(runtime, session, projects, desk, message_id, position)?;
    let written = |change| AppliedDto {
        change,
        written: true,
    };
    match decision {
        Decision::Apply { seen } => case.apply(&seen),
        Decision::Reject => case.reject().map(written),
        Decision::Undo => case.undo().map(written),
    }
}

/// Los cambios de una respuesta como están ahora. Uno que no se puede mirar se
/// devuelve con su motivo: los demás se tienen que ver igual.
pub(super) fn check(
    runtime: &ProtectedWorkspace,
    session: &SessionId,
    projects: &Projects,
    desk: &Desk,
    message_id: &str,
    changes: &[StoredChange],
) -> Vec<ChangeDto> {
    let _turn = desk
        .one_at_a_time
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    changes
        .iter()
        .map(|change| {
            Case::find(
                runtime,
                session,
                projects,
                desk,
                message_id,
                change.position,
            )
            .and_then(Case::seen)
            .unwrap_or_else(|reason| ChangeDto {
                change: change.clone(),
                problem: Some(reason),
                copy_left: false,
            })
        })
        .collect()
}

/// La copia de lo que había antes de un cambio aplicado, para guardarla en otro
/// sitio, y el nombre del archivo.
pub(super) fn copy_of(
    runtime: &ProtectedWorkspace,
    desk: &Desk,
    message_id: &str,
    position: i64,
) -> Result<(String, Vec<u8>), UiText> {
    let (_, change) = runtime
        .storage()
        .change_get(message_id, position)
        .map_err(|error| unavailable(&error.code))?
        .ok_or_else(|| UiText::new("change.error.gone"))?;
    let copy = change
        .base
        .as_deref()
        .and_then(Digest::parse)
        .and_then(|base| desk.copies.read(base))
        .ok_or_else(|| UiText::new("change.refused.noCopy"))?;
    let name = change.path.rsplit('/').next().unwrap_or_default();
    Ok((name.to_string(), copy))
}

/// Lo que hace falta para decidir, tomado del estado de la app.
struct Work {
    runtime: Arc<ProtectedWorkspace>,
    projects: Arc<Projects>,
    desk: Arc<Desk>,
    session: SessionId,
}

impl Work {
    fn admit(
        window: &tauri::WebviewWindow,
        runtime: &Arc<ProtectedWorkspace>,
        projects: &Arc<Projects>,
        desk: &Arc<Desk>,
    ) -> Result<Self, UiText> {
        admitted(window, runtime)?;
        Ok(Self {
            session: runtime
                .session()
                .map_err(|error| unavailable(&error.code))?,
            runtime: Arc::clone(runtime),
            projects: Arc::clone(projects),
            desk: Arc::clone(desk),
        })
    }

    fn decide(
        &self,
        message_id: &str,
        position: i64,
        decision: Decision,
    ) -> Result<AppliedDto, UiText> {
        self.runtime
            .startup_recovery()
            .wait_if_settled()
            .map_err(|error| unavailable(&error.code))?;
        decide(
            &self.runtime,
            &self.session,
            &self.projects,
            &self.desk,
            message_id,
            position,
            decision,
        )
    }
}

/// «Aplicar»: escribe el cambio si sigue saliendo lo que se veía (`seen`).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn change_apply(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    desk: State<'_, Arc<Desk>>,
    apps: State<'_, Arc<Apps>>,
    courier: State<'_, Arc<Courier>>,
    message_id: String,
    position: i64,
    seen: String,
) -> Result<AppliedDto, UiText> {
    let work = Work::admit(&window, &runtime, &projects, &desk)?;
    let (apps, courier) = (Arc::clone(apps.inner()), Arc::clone(courier.inner()));
    blocking(move || {
        let done = work.decide(&message_id, position, Decision::Apply { seen })?;
        if let Some(open) = work.projects.current().filter(|_| done.written) {
            courier.applied(
                apps.homes(),
                &open.record.id,
                &open.project,
                &done.change.change,
            );
        }
        Ok(done)
    })
    .await
}

/// «No»: se queda en la conversación, sin aplicar.
#[tauri::command]
pub async fn change_reject(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    desk: State<'_, Arc<Desk>>,
    apps: State<'_, Arc<Apps>>,
    message_id: String,
    position: i64,
) -> Result<ChangeDto, UiText> {
    let work = Work::admit(&window, &runtime, &projects, &desk)?;
    let apps = Arc::clone(apps.inner());
    blocking(move || {
        let done = work.decide(&message_id, position, Decision::Reject)?.change;
        if let Some(open) = work.projects.current() {
            Courier::refused(apps.homes(), &open.record.id, &done.change);
        }
        Ok(done)
    })
    .await
}

/// «Deshacer»: el archivo vuelve a estar como antes, si nadie lo ha tocado.
#[tauri::command]
pub async fn change_undo(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    desk: State<'_, Arc<Desk>>,
    apps: State<'_, Arc<Apps>>,
    message_id: String,
    position: i64,
) -> Result<ChangeDto, UiText> {
    let work = Work::admit(&window, &runtime, &projects, &desk)?;
    let apps = Arc::clone(apps.inner());
    blocking(move || {
        let done = work.decide(&message_id, position, Decision::Undo)?.change;
        if let Some(open) = work.projects.current() {
            Courier::refused(apps.homes(), &open.record.id, &done.change);
        }
        Ok(done)
    })
    .await
}

/// Cómo están ahora los cambios de una conversación, por su respuesta. Se pregunta
/// al abrirla y después de cada clic: en reposo nada mira el disco.
#[tauri::command]
pub async fn changes_check(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    desk: State<'_, Arc<Desk>>,
    conversation_id: String,
) -> Result<BTreeMap<String, Vec<ChangeDto>>, UiText> {
    let work = Work::admit(&window, &runtime, &projects, &desk)?;
    blocking(move || {
        let conversation = work
            .runtime
            .storage()
            .conversation_get(&conversation_id)
            .map_err(|error| unavailable(&error.code))?;
        let changes = conversation.map(|conversation| conversation.changes);
        Ok(changes
            .unwrap_or_default()
            .into_iter()
            .map(|(message, changes)| {
                let seen = check(
                    &work.runtime,
                    &work.session,
                    &work.projects,
                    &work.desk,
                    &message,
                    &changes,
                );
                (message, seen)
            })
            .collect())
    })
    .await
}

/// Guarda en otro sitio lo que había antes de un cambio que ya no se puede
/// deshacer. `None` = se canceló; si no, el nombre con el que ha quedado.
#[tauri::command]
pub async fn change_save_copy(
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    desk: State<'_, Arc<Desk>>,
    message_id: String,
    position: i64,
    dialog_title: String,
) -> Result<Option<String>, UiText> {
    use tauri_plugin_dialog::DialogExt;
    let work = Work::admit(&window, &runtime, &projects, &desk)?;
    blocking(move || {
        let (name, bytes) = copy_of(&work.runtime, &work.desk, &message_id, position)?;
        let chosen = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(&dialog_title)
            .set_file_name(&name)
            .blocking_save_file();
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        let path = chosen.into_path().map_err(failed)?;
        std::fs::write(&path, bytes).map_err(failed)?;
        let name = path.file_name().unwrap_or_default();
        Ok(Some(name.to_string_lossy().into_owned()))
    })
    .await
}

/// Guarda un proyecto de un `.zip` en una carpeta vacía que elige el usuario, y
/// sigue con ella: el mismo proyecto, con sus conversaciones. `None` = se canceló.
#[tauri::command]
pub async fn project_unpack(
    app: AppHandle,
    window: tauri::WebviewWindow,
    runtime: State<'_, Arc<ProtectedWorkspace>>,
    projects: State<'_, Arc<Projects>>,
    desk: State<'_, Arc<Desk>>,
    project_id: String,
    dialog_title: String,
) -> Result<Option<ProjectDto>, UiText> {
    use tauri_plugin_dialog::DialogExt;
    let work = Work::admit(&window, &runtime, &projects, &desk)?;
    let places = places(&app);
    blocking(move || {
        let chosen = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(&dialog_title)
            .blocking_pick_folder();
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        let folder = chosen.into_path().map_err(failed)?;
        settle(&work, &project_id, &folder, &places).map(Some)
    })
    .await
}

/// Guarda el `.zip` en `folder` y deja abierto el proyecto en ella.
fn settle(
    work: &Work,
    project_id: &str,
    folder: &PathBuf,
    places: &crate::projects::disk::Places,
) -> Result<ProjectDto, UiText> {
    let _turn = work
        .desk
        .one_at_a_time
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let open = work
        .projects
        .get(project_id)
        .ok_or_else(|| UiText::new("project.error.notOpen"))?;
    let archive = open
        .project
        .archive()
        .ok_or_else(|| UiText::new("project.error.notOpen"))?;
    // Lo que se va a abrir después. Si no sirve, mejor saberlo antes de escribir.
    let opened = open::open(folder, ProjectKind::Folder, places)?;
    let taken = work
        .runtime
        .storage()
        .project_at(&opened.path)
        .map_err(|error| unavailable(&error.code))?;
    if taken.is_some() {
        return Err(UiText::new("project.unpack.taken"));
    }
    let max = crate::projects::archive::limits().max_file_bytes;
    unpack(archive, folder, places, max).map_err(|reason| match reason {
        UnpackProblem::NotEmpty => UiText::new("project.unpack.notEmpty"),
        UnpackProblem::Folder(_) => UiText::new("project.unpack.folder"),
        UnpackProblem::Write(reason) => {
            UiText::new("project.unpack.failed").ui("reason", problem(reason))
        }
    })?;
    let record = ProjectRecord {
        kind: ProjectKind::Folder,
        path: opened.path,
        ..open.record
    };
    work.runtime
        .guarded()
        .project_moved(&work.session, &record)
        .map_err(|error| unavailable(&error.code()))?;
    work.projects.replace(Some(OpenProject {
        record: record.clone(),
        project: Arc::new(opened.project),
    }));
    Ok(ProjectDto {
        record,
        problem: None,
    })
}

#[cfg(test)]
mod tests;
