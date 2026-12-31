//! El proyecto abierto (T8, fase 2a): uno cada vez, y dónde está. Todo vive en
//! Rust: la interfaz habla de un proyecto por su identificador y nunca manda una
//! ruta del equipo.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde::Serialize;

use super::archive::{Archive, limits};
use super::disk::{FileProblem, Places, Refusal, Root, RootProblem, check_file};
use super::{Project, Source, locked};
use crate::engines::extract::{ExtractError, ExtractLimits};
use crate::storage::{ProjectKind, ProjectRecord};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// El proyecto abierto y su ficha.
#[derive(Debug, Clone)]
pub(crate) struct OpenProject {
    pub record: ProjectRecord,
    pub project: Arc<Project>,
}

/// Estado gestionado de la app.
#[derive(Debug, Default)]
pub(crate) struct Projects(Mutex<Option<OpenProject>>);

impl Projects {
    /// Abre uno y cierra el que hubiera: lo que se enseñó en él se olvida.
    pub(crate) fn replace(&self, project: Option<OpenProject>) {
        *locked(&self.0) = project;
    }

    /// Cierra ese proyecto, si es el abierto.
    pub(crate) fn close(&self, id: &str) {
        let mut open = locked(&self.0);
        if open.as_ref().is_some_and(|open| open.record.id == id) {
            *open = None;
        }
    }

    pub(crate) fn current(&self) -> Option<OpenProject> {
        locked(&self.0).clone()
    }

    /// El abierto, si es ese.
    pub(crate) fn get(&self, id: &str) -> Option<OpenProject> {
        self.current().filter(|open| open.record.id == id)
    }
}

/// Un proyecto recién abierto, sin apuntar todavía en la base.
#[derive(Debug)]
pub(crate) struct Opened {
    pub project: Project,
    pub kind: ProjectKind,
    pub path: String,
    pub name: String,
}

/// Abre la carpeta o el `.zip` de esa ruta. Hay que llamarla fuera del hilo de la
/// interfaz: un `.zip` se comprueba entero.
pub(crate) fn open(path: &Path, kind: ProjectKind, places: &Places) -> Result<Opened, UiText> {
    let (source, path) = match kind {
        ProjectKind::Folder => {
            let root = Root::open(path, places).map_err(root_problem)?;
            let real = root.path();
            (Source::Folder(root), real)
        }
        ProjectKind::Zip => {
            check_file(path).map_err(zip_file_problem)?;
            let archive = Archive::open(path, &limits(), &AtomicBool::new(false))
                .map_err(|error| zip_problem(&error, &limits()))?;
            (Source::Zip(archive), path.to_string_lossy().into_owned())
        }
    };
    let shown = Path::new(&path);
    let name = match kind {
        ProjectKind::Folder => shown.file_name(),
        ProjectKind::Zip => shown.file_stem(),
    };
    Ok(Opened {
        project: Project::new(source),
        kind,
        name: name.unwrap_or_default().to_string_lossy().into_owned(),
        path,
    })
}

/// Por qué no se abre un `.zip`, antes de mirarlo por dentro.
pub(crate) fn zip_file_problem(problem: FileProblem) -> UiText {
    UiText::new(match problem {
        FileProblem::Missing => "project.error.missingZip",
        FileProblem::Network => "project.zip.network",
        FileProblem::Cloud => "project.zip.cloud",
        FileProblem::Unreadable => "project.zip.unreadable",
    })
}

/// Los motivos de los paquetes de los motores, dichos de un `.zip` del usuario.
pub(crate) fn zip_problem(error: &ExtractError, limits: &ExtractLimits) -> UiText {
    let reason = |text: &UiText| text.code;
    match error {
        ExtractError::UnsafeEntryPath(_) => UiText::new("project.zip.unsafePath"),
        ExtractError::SymlinkEntry(_) => UiText::new("project.zip.link"),
        ExtractError::EncryptedEntry(_) => UiText::new("project.zip.encrypted"),
        ExtractError::TooLarge(text) if reason(text) == "extract.reason.entryCount" => {
            UiText::new("project.zip.tooMany").int("limit", limits.max_entries)
        }
        ExtractError::TooLarge(_) => {
            UiText::new("project.zip.tooBig").int("mb", limits.max_total_bytes >> 20)
        }
        ExtractError::InvalidArchive(text) if reason(text) == "extract.reason.repeated" => {
            UiText::new("project.error.badZip").ui("reason", text.clone())
        }
        _ => UiText::new("project.zip.broken"),
    }
}

pub(crate) fn root_problem(problem: RootProblem) -> UiText {
    UiText::new(match problem {
        RootProblem::WholeDrive => "project.error.wholeDrive",
        RootProblem::Windows => "project.error.windows",
        RootProblem::WholeUser => "project.error.wholeUser",
        RootProblem::AppData => "project.error.appData",
        RootProblem::Credentials => "project.error.credentials",
        RootProblem::Network => "project.error.network",
        RootProblem::Missing => "project.error.missing",
        RootProblem::NotFolder => "project.error.notFolder",
        RootProblem::Unreadable => "project.error.unreadable",
    })
}

/// Por qué no se puede ver una carpeta del árbol, o enseñar un archivo.
pub(crate) fn refusal_text(refusal: Refusal) -> UiText {
    UiText::new(match refusal {
        Refusal::NotFound => "project.refusal.notFound",
        Refusal::Outside | Refusal::Link => "project.refusal.link",
        Refusal::Cloud => "project.refusal.cloud",
        Refusal::Denied => "project.refusal.denied",
        Refusal::InUse => "project.refusal.inUse",
        Refusal::Hidden
        | Refusal::WrongKind
        | Refusal::TooBig
        | Refusal::NotText
        | Refusal::Unreadable => "project.refusal.unreadable",
    })
}

/// Lo que hay oculto en un proyecto, para el pie del árbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HiddenCountDto {
    pub hidden: usize,
    /// El proyecto es enorme y no se ha contado entero.
    pub cut: bool,
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("project.error.wholeDrive", &[]),
    UiCode::new("project.error.windows", &[]),
    UiCode::new("project.error.wholeUser", &[]),
    UiCode::new("project.error.appData", &[]),
    UiCode::new("project.error.credentials", &[]),
    UiCode::new("project.error.network", &[]),
    UiCode::new("project.error.missing", &[]),
    UiCode::new("project.error.missingZip", &[]),
    UiCode::new("project.error.notFolder", &[]),
    UiCode::new("project.error.unreadable", &[]),
    UiCode::new("project.error.badZip", &[("reason", ParamKind::UiText)]),
    UiCode::new("project.zip.unsafePath", &[]),
    UiCode::new("project.zip.link", &[]),
    UiCode::new("project.zip.encrypted", &[]),
    UiCode::new("project.zip.tooMany", &[("limit", ParamKind::Int)]),
    UiCode::new("project.zip.tooBig", &[("mb", ParamKind::Int)]),
    UiCode::new("project.zip.broken", &[]),
    UiCode::new("project.zip.network", &[]),
    UiCode::new("project.zip.cloud", &[]),
    UiCode::new("project.zip.unreadable", &[]),
    UiCode::new("project.error.notOpen", &[]),
    UiCode::new("project.error.badName", &[]),
    UiCode::new("project.error.unavailable", &[("code", ParamKind::Text)]),
    UiCode::new("project.error.failed", &[("error", ParamKind::Text)]),
    UiCode::new("project.refusal.notFound", &[]),
    UiCode::new("project.refusal.link", &[]),
    UiCode::new("project.refusal.cloud", &[]),
    UiCode::new("project.refusal.denied", &[]),
    UiCode::new("project.refusal.inUse", &[]),
    UiCode::new("project.refusal.unreadable", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::disk::tests::TempDir;

    #[test]
    fn abre_una_carpeta_con_su_nombre_y_dice_por_que_no() {
        let dir = TempDir::new("abrir");
        dir.write("mi-web/a.txt", "x");
        let open_at = |name: &str, kind| open(&dir.0.join(name), kind, &Places::default());
        let opened = open_at("mi-web", ProjectKind::Folder).unwrap();
        assert_eq!(opened.name, "mi-web");
        assert!(opened.path.ends_with("\\mi-web"));
        let code = |result: Result<Opened, UiText>| result.unwrap_err().code;
        assert_eq!(
            code(open_at("no", ProjectKind::Folder)),
            "project.error.missing"
        );
        assert_eq!(
            code(open_at("no.zip", ProjectKind::Zip)),
            "project.error.missingZip"
        );
        assert_eq!(
            code(open_at("mi-web/a.txt", ProjectKind::Zip)),
            "project.zip.broken"
        );
        assert_eq!(
            code(open(
                Path::new("C:\\"),
                ProjectKind::Folder,
                &Places::default()
            )),
            "project.error.wholeDrive"
        );
    }

    #[test]
    fn solo_hay_uno_abierto_y_se_pide_por_su_identificador() {
        let dir = TempDir::new("abierto");
        let project = |id: &str| OpenProject {
            record: ProjectRecord {
                id: id.to_string(),
                name: String::new(),
                kind: ProjectKind::Folder,
                path: String::new(),
                created_at_ms: 0,
                opened_at_ms: 0,
            },
            project: Arc::new(
                open(&dir.0, ProjectKind::Folder, &Places::default())
                    .unwrap()
                    .project,
            ),
        };
        let projects = Projects::default();
        projects.replace(Some(project("a")));
        projects.replace(Some(project("b")));
        assert!(projects.get("a").is_none() && projects.get("b").is_some());
        projects.close("a");
        assert!(projects.current().is_some());
        projects.close("b");
        assert!(projects.current().is_none());
    }
}
