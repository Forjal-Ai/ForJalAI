use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;

use super::super::projects::tests::{Bench, call};
use super::*;
use crate::engines::tool_loop::Stage;
use crate::projects::disk::Places;
use crate::projects::names::RelPath;
use crate::runs::packages::{Shelf, key_of};
use crate::runs::testing::leave_installed;
use crate::storage::ChangeState;
use crate::turns::engine::Reply;

const BEFORE: &str = "{\"dependencies\":{}}\n";
const AFTER: &str = "{\"dependencies\":{\"nuevo\":\"^2\"}}\n";

struct Lab {
    bench: Bench,
    homes: Homes,
    courier: Arc<Courier>,
}

impl Lab {
    fn new(tag: &str) -> Self {
        let bench = Bench::new(tag, vec![call("list_files", json!({})), Reply::Say("Ya.")]);
        let homes = Homes {
            programs: bench.dir.0.join("apps"),
            program_files: None,
            places: Places::default(),
            private: Vec::new(),
        };
        let lab = Self {
            bench,
            homes,
            courier: Arc::default(),
        };
        lab.write("package.json", BEFORE);
        lab
    }

    fn open(&self) -> OpenProject {
        self.bench.projects.get("proyecto").expect("abierto")
    }

    fn write(&self, name: &str, text: &str) {
        let file = self.bench.dir.0.join("p").join(name);
        std::fs::create_dir_all(file.parent().expect("carpeta")).expect("crear");
        std::fs::write(file, text).expect("escribir");
    }

    fn has(&self, name: &str) -> bool {
        self.bench.dir.0.join("p").join(name).exists()
    }

    fn look(&self) -> PackagesDto {
        self.courier.look(&self.homes, &self.open())
    }

    fn installed(&self) {
        leave_installed(&self.homes, "proyecto", self.open().project.root(), AFTER);
    }

    fn is_ahead(&self) -> bool {
        let shelf = Shelf::of(&self.homes.programs, &key_of("proyecto"));
        shelf.ahead().is_some()
    }
}

fn changed(path: &str) -> StoredChange {
    StoredChange {
        position: 1,
        path: path.to_string(),
        state: ChangeState::Applied,
        creates: false,
        added: 1,
        removed: 1,
        hunks: serde_json::Value::Null,
        result: String::new(),
        moved: false,
        base: None,
        edits: serde_json::Value::Null,
        new_folders: 0,
    }
}

fn wait(until: impl Fn() -> bool) {
    let started = Instant::now();
    while !until() {
        assert!(started.elapsed() < Duration::from_secs(20), "no llega");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Lo que se instaló en la copia llega a la carpeta al aplicar el `package.json` que lo pide,
/// y no antes.
#[test]
fn al_aplicar_el_package_json_llegan_sus_paquetes() {
    let lab = Lab::new("paquetes-aplicar");
    lab.installed();
    let applied = |path: &str| {
        let open = lab.open();
        lab.courier
            .applied(&lab.homes, "proyecto", &open.project, &changed(path));
    };
    applied("package.json");
    assert!(
        lab.look().working.is_none() && lab.is_ahead(),
        "aún no lo pide"
    );
    lab.write("package.json", AFTER);
    applied("src/rutas.ts");
    assert!(
        lab.look().working.is_none() && lab.is_ahead(),
        "es otro archivo"
    );
    let look = lab.look();
    assert_eq!(
        (look.asked, look.missing, look.names),
        (1, 1, vec!["nuevo".to_string()])
    );

    applied("package.json");
    wait(|| lab.look().working.is_none());
    assert!(lab.has("node_modules/nuevo/index.js") && lab.has("package-lock.json"));
    let look = lab.look();
    assert_eq!((look.asked, look.missing, look.problem), (1, 0, None));
    assert!(!lab.is_ahead());
}

#[test]
fn si_dice_que_no_o_quita_el_proyecto_la_copia_se_olvida() {
    let lab = Lab::new("paquetes-rechazar");
    lab.installed();
    Courier::refused(&lab.homes, "proyecto", &changed("src/rutas.ts"));
    Courier::refused(&lab.homes, "proyecto", &changed("otra/package.json"));
    Courier::refused(&lab.homes, "otro", &changed("package.json"));
    std::thread::sleep(Duration::from_millis(200));
    assert!(lab.is_ahead());
    Courier::refused(&lab.homes, "proyecto", &changed("package.json"));
    wait(|| !lab.is_ahead());

    lab.installed();
    let kept = Shelf::of(&lab.homes.programs, &key_of("proyecto"));
    let modules = kept.modules(&RelPath::default());
    assert!(modules.exists());
    Courier::gone(&lab.homes, "proyecto");
    wait(|| !modules.exists());
}

/// De uno en uno. Lo que sale mal se dice hasta que se intenta otra vez, y lo que se detiene
/// no es un fallo.
#[test]
fn hace_un_trabajo_cada_vez_y_cuenta_como_va() {
    let lab = Lab::new("paquetes-trabajo");
    let go = Arc::new(AtomicBool::new(false));
    let start = |answer: Result<(), UiText>| {
        let go = Arc::clone(&go);
        go.store(false, Ordering::SeqCst);
        lab.courier.start("proyecto", move |progress, cancel| {
            progress.installing(7);
            while !go.load(Ordering::SeqCst) && !cancel.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            answer
        })
    };
    let failed = || Err(UiText::new("packages.error.offline"));
    assert!(start(failed()));
    assert!(!start(Ok(())), "ya hay uno");
    wait(|| {
        lab.look().working.is_some_and(|working| {
            (working.stage, working.done, working.total) == (Stage::Installing, 7, 0)
        })
    });
    go.store(true, Ordering::SeqCst);
    wait(|| {
        lab.look()
            .problem
            .is_some_and(|problem| problem.code == "packages.error.offline")
    });
    assert!(lab.look().working.is_none());

    // Al intentarlo otra vez se olvida.
    assert!(start(failed()));
    let look = lab.look();
    assert!(look.problem.is_none() && look.working.is_some());
    // Desde otro proyecto no se para.
    lab.courier.cancel("otro");
    std::thread::sleep(Duration::from_millis(50));
    assert!(lab.look().working.is_some());
    lab.courier.cancel("proyecto");
    wait(|| lab.look().working.is_none());
    assert!(lab.look().problem.is_none());
}

/// Lo que recibe la pantalla: `src/lib/projects.ts`.
#[test]
fn golden_de_los_paquetes_de_un_proyecto() {
    let ready = PackagesDto {
        asked: 2,
        missing: 0,
        names: Vec::new(),
        manager: None,
        can_install: true,
        working: None,
        problem: None,
    };
    let working = PackagesDto {
        missing: 1,
        names: vec!["@types/node".to_string()],
        working: Some(WorkingDto {
            stage: Stage::Installing,
            done: 1024,
            total: 0,
        }),
        ..ready.clone()
    };
    let failed = PackagesDto {
        manager: Some("pnpm"),
        can_install: false,
        problem: Some(UiText::new("packages.error.failed").text("error", "algo")),
        ..ready.clone()
    };
    crate::engines::golden::assert_golden("project_packages", &[ready, working, failed]);
}

/// Con los de otro programa, ForJalAI no toca: los mezclaría.
#[test]
fn dice_con_que_los_instala_el_usuario_si_no_es_con_npm() {
    let lab = Lab::new("paquetes-otro");
    assert_eq!(lab.look().manager, None);
    // Demasiado grande para leerlo, pero está.
    lab.write("pnpm-lock.yaml", &"x".repeat(3 * 1024 * 1024));
    let look = lab.look();
    assert_eq!(look.manager, Some("pnpm"));
    // En este equipo de prueba no hay Node.
    assert!(!look.can_install);
    let shown = serde_json::to_value(&look).unwrap();
    assert_eq!(
        shown,
        json!({
            "asked": 0, "missing": 0, "names": [], "manager": "pnpm", "canInstall": false,
            "working": null, "problem": null,
        })
    );
    assert!(Path::new(&lab.bench.dir.0).exists());
}
