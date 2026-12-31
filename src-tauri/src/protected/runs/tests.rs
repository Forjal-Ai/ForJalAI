//! El modelo ejecuta y escribe en Programar, de punta a punta: la base, el bucle, el
//! contenedor de Windows y el disco de verdad, con un motor que pide lo que se le dice. El
//! binario de pruebas hace de Python.

use std::path::PathBuf;

use serde_json::json;

use super::super::projects::tests::{Bench, call};
use super::*;
use crate::apps::cage::share_with_caged;
use crate::apps::permit::Reply as Answered;
use crate::apps::testing::{copy_of_this_program, own};
use crate::engines::chat_ipc::InferenceEventDto;
use crate::projects::copies::Copies;
use crate::projects::disk::Places;
use crate::storage::StoredStep;
use crate::turns::engine::Reply;

/// Un programa que acaba con ese código; lo hace el propio binario de pruebas.
fn run(mode: &str) -> Reply {
    let helper = "runs::run::tests::helper_entry";
    call(
        "run_command",
        json!({ "command": format!("python --ignored --exact --nocapture {helper} {mode}") }),
    )
}

fn change(new: &str) -> Reply {
    call(
        "propose_change",
        json!({ "path": "src/rutas.ts", "replace": "/contato", "with": new }),
    )
}

struct Lab {
    bench: Bench,
    apps: Arc<Apps>,
    desk: Arc<changes::Desk>,
    courier: Arc<Courier>,
}

impl Lab {
    fn new(tag: &str, replies: Vec<Reply>) -> Self {
        let bench = Bench::new(tag, replies);
        let homes = Homes {
            programs: bench.dir.0.join("apps"),
            program_files: None,
            places: Places::default(),
            private: Vec::new(),
        };
        let desk = changes::Desk::new(Copies::new(bench.dir.0.join("copias")));
        let cards = bench.dir.0.join("fichas");
        let never = Box::new(|_: &_, _| panic!("aquí no se arranca ninguna aplicación"));
        Self {
            apps: Arc::new(Apps::asking(cards, homes, never)),
            desk: Arc::new(desk),
            courier: Arc::default(),
            bench,
        }
    }

    /// Pone el Python de ForJalAI, que aquí es el binario de pruebas.
    fn with_python(self) -> Self {
        let common = self.apps.homes().common().join("python");
        let folder = common.join("cpython-3.13.0-prueba");
        std::fs::create_dir_all(&folder).unwrap();
        share_with_caged(&own(&common)).unwrap();
        std::fs::rename(copy_of_this_program(&folder), folder.join("python.exe")).unwrap();
        self
    }

    fn set(&self, ability: Ability, on: bool) {
        let session = self.bench.runtime.session().unwrap();
        set(&self.bench.runtime, &session, "proyecto", ability, on).unwrap();
    }

    /// Hace la pregunta. A cada permiso que se pide se contesta con `reply`.
    fn ask(&self, reply: Option<Answered>) -> Vec<InferenceEventDto> {
        let runtime = &self.bench.runtime;
        let mut turn = self.bench.turn(Some(true)).unwrap();
        turn.tools.ending.after = Some(writes_at_the_end(
            runtime,
            &runtime.session().unwrap(),
            &self.bench.projects,
            &self.desk,
            "proyecto",
            "r",
            &turn.trial,
            &self.apps,
            &self.courier,
        ));
        with_run(runtime, &self.apps, "proyecto", &mut turn);
        self.bench.ask_with(turn, &|event| {
            if let InferenceEventDto::Permission { permission, .. } = event {
                let reply = reply.expect("no tenía que preguntar");
                self.apps.desk().answer(&permission.id, reply).unwrap();
            }
        })
    }

    fn steps(&self) -> Vec<StoredStep> {
        self.bench.conversation().steps.remove("r").unwrap()
    }

    fn change(&self) -> StoredChange {
        self.bench
            .conversation()
            .changes
            .remove("r")
            .unwrap()
            .remove(0)
    }

    fn on_disk(&self) -> String {
        std::fs::read_to_string(self.file()).unwrap()
    }

    fn file(&self) -> PathBuf {
        self.bench.dir.0.join("p").join("src").join("rutas.ts")
    }
}

const BEFORE: &str = "path: \"/contato\"\n";
const AFTER: &str = "path: \"/contacto\"\n";

#[test]
fn de_entrada_pregunta_antes_de_ejecutar_y_no_escribe_nada() {
    let lab = Lab::new(
        "ejecutar-pregunta",
        vec![
            change("/contacto"),
            run("lee src/rutas.ts"),
            Reply::Say("Hecho."),
        ],
    )
    .with_python();
    let seen = lab.ask(Some(Answered::Once));
    let steps = lab.steps();
    let ran = &steps[1];
    assert_eq!(
        (ran.source.as_str(), ran.tool.as_str()),
        ("run", "run_command")
    );
    assert_eq!((ran.status.as_str(), ran.total), ("done", Some(0)));
    assert_eq!(ran.decision.as_deref(), Some("once"));
    // Se ejecutó con el cambio puesto, y lo que escribió el programa no se guarda.
    let said = seen.iter().rev().find_map(|event| match event {
        InferenceEventDto::Step { step, .. } => step.reads.clone(),
        _ => None,
    });
    assert!(said.is_some_and(|said| said.contains("/contacto")));
    let stored = serde_json::to_string(&steps).unwrap();
    assert!(!stored.contains("/contacto"), "{stored}");
    // El proyecto sigue igual, y el cambio espera al usuario.
    assert_eq!(lab.on_disk(), BEFORE);
    assert_eq!(lab.change().state, ChangeState::Proposed);
    // «Permitir una vez» no enciende nada.
    assert!(!Ability::Run.is_on(lab.bench.runtime.storage(), "proyecto"));
}

#[test]
fn si_se_le_deja_ejecuta_y_escribe_sin_preguntar_y_se_puede_deshacer() {
    let lab = Lab::new(
        "ejecutar-solo",
        vec![change("/contacto"), run("nada"), Reply::Say("Hecho.")],
    )
    .with_python();
    lab.set(Ability::Run, true);
    lab.set(Ability::Write, true);
    let seen = lab.ask(None);
    // No pregunta, y el paso dice que ya estaba permitido.
    assert_eq!(lab.steps()[1].decision.as_deref(), Some("before"));
    assert_eq!(lab.on_disk(), AFTER);
    let change = lab.change();
    assert_eq!(change.state, ChangeState::Applied);
    // La pantalla se entera antes de que acabe la respuesta.
    let applied = seen.iter().position(|event| {
        matches!(event, InferenceEventDto::Change { change, .. } if change.state == ChangeState::Applied)
    });
    let finished = seen
        .iter()
        .position(|event| matches!(event, InferenceEventDto::Finish { .. }));
    assert!(
        applied.is_some() && applied < finished,
        "{applied:?} {finished:?}"
    );

    let runtime = &lab.bench.runtime;
    changes::decide(
        runtime,
        &runtime.session().unwrap(),
        &lab.bench.projects,
        &lab.desk,
        "r",
        change.position,
        Decision::Undo,
    )
    .unwrap();
    assert_eq!(lab.on_disk(), BEFORE);
}

#[test]
fn si_lo_ultimo_que_probo_falla_no_se_escribe() {
    let replies = |orders: [&str; 2]| {
        let [first, last] = orders.map(run);
        vec![change("/contacto"), first, last, Reply::Say("Hecho.")]
    };
    for (tag, orders, state) in [
        ("ejecutar-mal", ["falla", "falla"], ChangeState::Proposed),
        ("ejecutar-al-fin", ["falla", "nada"], ChangeState::Applied),
        // Sin sus paquetes no se puede probar: cuenta lo último que sí se probó.
        (
            "ejecutar-paquete",
            ["nada", "paquete x"],
            ChangeState::Applied,
        ),
    ] {
        let last = orders[1];
        let lab = Lab::new(tag, replies(orders)).with_python();
        lab.set(Ability::Run, true);
        lab.set(Ability::Write, true);
        lab.ask(None);
        assert_eq!(lab.change().state, state, "{last}");
    }
}

/// Los modelos se olvidan de probar, y ahí es donde más fallan.
#[test]
fn si_acaba_sin_probar_un_programa_se_le_recuerda() {
    let create = |path: &str| {
        call(
            "propose_file",
            json!({ "path": path, "text": "print(1)\n" }),
        )
    };
    let say = || Reply::Say("Hecho.");
    for (tag, replies, reply, requests) in [
        (
            "recordar",
            vec![create("a.py"), say(), run("nada"), say()],
            Answered::Once,
            4,
        ),
        // Ya lo ha probado, o ha querido y no se le ha dejado: no se insiste.
        (
            "ya-probado",
            vec![create("a.py"), run("nada"), say()],
            Answered::Once,
            3,
        ),
        (
            "sin-permiso",
            vec![create("a.py"), run("nada"), say()],
            Answered::No,
            3,
        ),
        // Un texto no se ejecuta.
        ("no-recordar", vec![create("a.md"), say()], Answered::No, 2),
    ] {
        let lab = Lab::new(tag, replies).with_python();
        lab.ask(Some(reply));
        assert_eq!(lab.bench.requests(), requests, "{tag}");
    }
}

/// Lo que se quedó a medias lo decide el usuario.
#[test]
fn si_la_respuesta_no_llega_al_final_no_se_escribe() {
    let cut = Reply::Write {
        name: "propose_file",
        arguments: json!({ "path": "b.ts", "text": "x".repeat(400) }).to_string(),
        pieces: 4,
        pause: std::time::Duration::ZERO,
        cut: true,
    };
    let lab = Lab::new(
        "escribir-cortado",
        vec![
            change("/contacto"),
            cut.clone(),
            cut,
            Reply::Say("No me cabe."),
        ],
    );
    lab.set(Ability::Write, true);
    lab.ask(None);
    assert_eq!(lab.change().state, ChangeState::Proposed);
    assert_eq!(lab.on_disk(), BEFORE);
}

/// Se mira en el momento de escribir. Y lo que ya no saldría como se propuso, no se escribe.
#[test]
fn vale_lo_que_diga_el_interruptor_al_acabar_y_lo_que_haya_en_el_disco() {
    let lab = Lab::new(
        "escribir-apagado",
        vec![change("/contacto"), Reply::Say("Hecho.")],
    );
    lab.set(Ability::Write, true);
    lab.set(Ability::Write, false);
    lab.ask(None);
    assert_eq!(
        (lab.change().state, lab.on_disk().as_str()),
        (ChangeState::Proposed, BEFORE)
    );

    let lab = Lab::new(
        "escribir-otro",
        vec![change("/contacto"), Reply::Say("Hecho.")],
    );
    lab.set(Ability::Write, true);
    let turn = lab.bench.turn(Some(true)).unwrap();
    let runtime = &lab.bench.runtime;
    let after = writes_at_the_end(
        runtime,
        &runtime.session().unwrap(),
        &lab.bench.projects,
        &lab.desk,
        "proyecto",
        "r",
        &turn.trial,
        &lab.apps,
        &lab.courier,
    );
    lab.bench.ask_with(turn, &|_| {});
    // Otro programa lo cambia antes de que se escriba.
    std::fs::write(lab.file(), "otra cosa\n").unwrap();
    assert!(
        after()
            .iter()
            .all(|change| change.state == ChangeState::Proposed)
    );
    assert_eq!(lab.on_disk(), "otra cosa\n");
}

#[test]
fn un_no_no_ejecuta_nada_y_el_permiso_para_siempre_se_queda() {
    let lab = Lab::new("ejecutar-no", vec![run("nada"), Reply::Say("Vale.")]).with_python();
    lab.ask(Some(Answered::No));
    assert_eq!(lab.steps()[0].error.as_deref(), Some("denied"));

    // Lo que guarda la mesa al contestar «Siempre en este proyecto».
    let storage = lab.bench.runtime.storage();
    let subject = Ability::Run.subject("proyecto");
    assert!(!is_allowed(storage, &subject));
    lab.set(Ability::Run, true);
    assert!(is_allowed(storage, &subject) && !Ability::Write.is_on(storage, "proyecto"));
    // Es de ese proyecto, y de lo que se le explicó: antes no se usaban los paquetes.
    assert!(!Ability::Run.is_on(storage, "otro"));
    let later = Subject {
        fingerprint: "1".to_string(),
        ..subject
    };
    assert!(!is_allowed(storage, &later));
}

/// Sin Node ni Python no se le ofrece: no podría hacer nada con ello.
#[test]
fn si_no_hay_con_que_ejecutar_no_se_le_dice_que_puede() {
    let lab = Lab::new("ejecutar-sin-nada", Vec::new());
    let mut turn = lab.bench.turn(Some(true)).unwrap();
    let before = turn.tools.tools.len();
    let more = with_run(&lab.bench.runtime, &lab.apps, "proyecto", &mut turn);
    assert_eq!((more, turn.tools.tools.len()), (None, before));
}

/// Lo que lee la interfaz (`lib/projects.ts`).
#[test]
fn golden_de_los_permisos_de_un_proyecto() {
    let language = |id, ready| LanguageDto {
        id,
        ready,
        can_remove: ready,
        download_bytes: 37_000_000,
    };
    let asking = AbilitiesDto {
        write: true,
        run: false,
        can_write: true,
        languages: vec![
            language(Runtime::Node, true),
            language(Runtime::Python, false),
        ],
        adding: Some(AddingDto {
            id: Runtime::Python,
            received: 23,
            total: 46,
        }),
        problem: None,
    };
    let failed = AbilitiesDto {
        adding: None,
        problem: Some(UiText::new("app.error.noSpace")),
        ..asking.clone()
    };
    crate::engines::golden::assert_golden("project_abilities", &[asking, failed]);
}

#[test]
fn se_baja_uno_cada_vez_y_un_fallo_se_puede_repetir() {
    let shop = Shop::default();
    let cancel = shop.reserve(Runtime::Python).unwrap();
    assert!(shop.reserve(Runtime::Node).is_none());
    shop.cancel();
    assert!(cancel.load(Ordering::Relaxed));
    let homes = Homes {
        programs: PathBuf::from("no-importa"),
        program_files: None,
        places: Places::default(),
        private: Vec::new(),
    };
    // Detenido no es un fallo: se queda como si no se hubiera pedido.
    shop.add(&homes, Runtime::Python, cancel);
    assert!(shop.now().is_none());
    shop.reserve(Runtime::Node).unwrap();
    shop.now().as_mut().unwrap().problem = Some(UiText::new("app.error.noSpace"));
    assert!(shop.reserve(Runtime::Node).is_some());
}
