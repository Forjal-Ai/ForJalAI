//! Lo común de las pruebas de ejecutar: un proyecto de verdad, con sus contenedores, y el
//! propio binario de pruebas haciendo de Python. A él los datos le llegan tal cual.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::PLACE;
use super::packages::{New, Shelf, key_of};
use super::run::{Programs, Runner, run};
use super::table::{CAPS, Caps, installer, runner_of};
use crate::apps::cage::{Access, Cage};
use crate::apps::permit;
use crate::apps::plan::Homes;
use crate::apps::testing::{copy_of_this_program, own};
use crate::engines::tool_loop::ToolOutcome;
use crate::projects::disk::tests::TempDir;
use crate::projects::disk::{Places, Root};
use crate::projects::draft::Draft;
use crate::projects::names::RelPath;
use crate::projects::open::open;
use crate::storage::{ChangeState, Place, ProjectKind, StoredChange};

pub(super) static NEVER: AtomicBool = AtomicBool::new(false);
/// La prueba que hace de programa ([`super::run`]).
pub(super) const HELPER: &str = "runs::run::tests::helper_entry";

pub(super) struct Lab {
    pub dir: TempDir,
    pub runner: Runner,
    pub draft: Draft,
}

impl Lab {
    pub(super) fn new(tag: &str) -> Self {
        Self::with(tag, &[])
    }

    /// Con esos archivos en el proyecto, además de `a.txt`.
    pub(super) fn with(tag: &str, files: &[(&str, &str)]) -> Self {
        let dir = TempDir::new(tag);
        let project = dir.0.join("proyecto");
        for (name, text) in files.iter().chain(&[("a.txt", "uno\n")]) {
            let path = project.join(name);
            std::fs::create_dir_all(path.parent().expect("carpeta")).expect("crear");
            std::fs::write(path, text).expect("escribir");
        }
        let homes = Homes {
            programs: dir.0.join("apps"),
            program_files: None,
            places: Places::default(),
            private: Vec::new(),
        };
        // El contenedor se llama siempre igual: el permiso le vale aunque se borre y se
        // vuelva a crear.
        let programs = dir.0.join("programa");
        std::fs::create_dir_all(&programs).expect("crear");
        let cage = Cage::named(&runner_of(&homes, &key_of("p"))).expect("contenedor");
        cage.allow(&own(&programs), Access::Read).expect("permiso");
        let python = copy_of_this_program(&programs);
        let runner = Runner {
            homes,
            programs: Programs {
                node: None,
                python: Some(python),
            },
            project_id: "p".to_string(),
            desk: Arc::default(),
            subject: permit::Subject {
                place: Place::Project("p".to_string()),
                kind: "ability",
                tool: "run".to_string(),
                fingerprint: "1".to_string(),
            },
            allowed: Arc::new(|| false),
            trial: Arc::default(),
            keep: Arc::new(|proposal| {
                Some(StoredChange {
                    position: proposal.position,
                    path: proposal.path.clone(),
                    state: ChangeState::Proposed,
                    creates: proposal.base.is_none(),
                    added: proposal.diff.added as i64,
                    removed: proposal.diff.removed as i64,
                    hunks: serde_json::Value::Null,
                    result: proposal.result.to_string(),
                    moved: false,
                    base: None,
                    edits: serde_json::Value::Null,
                    new_folders: 0,
                })
            }),
            progress: Arc::default(),
            bytes: 4_000,
            caps: Caps {
                time: Duration::from_secs(40),
                slow: Duration::from_secs(120),
                ..CAPS
            },
        };
        Self {
            draft: Draft::new(Arc::new(
                open(&project, ProjectKind::Folder, &Places::default())
                    .expect("abrir")
                    .project,
            )),
            dir,
            runner,
        }
    }

    /// Sigue con otro proyecto.
    pub(super) fn open(&mut self, folder: &Path) {
        let opened = open(folder, ProjectKind::Folder, &Places::default());
        self.draft = Draft::new(Arc::new(opened.expect("abrir").project));
    }

    pub(super) fn project(&self) -> PathBuf {
        self.dir.0.join("proyecto")
    }

    pub(super) fn write(&self, name: &str, text: &str) {
        let path = self.project().join(name);
        std::fs::create_dir_all(path.parent().expect("carpeta")).expect("crear");
        std::fs::write(path, text).expect("escribir");
    }

    pub(super) fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.project().join(name)).ok()
    }

    pub(super) fn shelf(&self) -> Shelf {
        Shelf::of(&self.runner.homes.programs, &key_of("p"))
    }

    pub(super) fn run(&self, command: &str) -> ToolOutcome {
        run(&self.runner, &self.draft, command, &NEVER)
    }

    /// Nada de lo que se hizo para ejecutar sigue ahí.
    pub(super) fn is_clean(&self) -> bool {
        let place = self.runner.homes.programs.join(PLACE);
        std::fs::read_dir(place).is_ok_and(|mut left| left.next().is_none())
    }

    pub(super) fn is_failing(&self) -> bool {
        self.runner.trial.is_failing()
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        Cage::delete(&runner_of(&self.runner.homes, &key_of("p")));
        Cage::delete(&installer(&self.runner.homes));
    }
}

/// Lo que haría npm: deja en la copia un paquete más, `nuevo`.
pub(crate) fn leave_installed(homes: &Homes, id: &str, project: Option<&Root>, manifest: &str) {
    let (shelf, root) = (Shelf::of(&homes.programs, &key_of(id)), RelPath::default());
    let file = shelf.modules(&root).join("nuevo").join("index.js");
    std::fs::create_dir_all(file.parent().expect("carpeta")).expect("crear");
    std::fs::write(file, "nuevo").expect("escribir");
    let new = New {
        project,
        places: std::slice::from_ref(&root),
        folder: &root,
        manifest,
        lock: "{\"nuevo\":1}",
        base: Path::new(r"V:\proyecto"),
    };
    shelf.installed(&new, &NEVER).expect("apuntar");
}

/// Lo que hay que pedir para que ese programa haga eso.
pub(super) fn asked(mode: &str) -> String {
    format!("python --ignored --exact --nocapture {HELPER} {mode}")
}
