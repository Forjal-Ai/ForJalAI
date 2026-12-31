//! Del disco a un turno, con la base y las copias de verdad. Todo dentro de una
//! carpeta temporal.

use super::*;
use serde_json::json;

use super::super::ipc::{ProtectedTurnBeginInput, with_skills};
use super::super::projects::ProjectTurn;
use crate::engines::chat_ipc::{ChatSendInput, InferenceManager, ResolvedTarget};
use crate::engines::context_window::Counter;
use crate::engines::types::EngineModel;
use crate::projects::disk::tests::{TempDir, junction};
use crate::projects::open::{OpenProject, open};
use crate::skills::turn::{ACTIVATE, CALLED, SOURCE};
use crate::storage::ipc::{NewConversationInputDto, NewMessageInputDto};
use crate::storage::{MessageRole, MessageStatus, ProjectKind, ProjectRecord, StoredStep};

struct Bench {
    dir: TempDir,
    work: Work,
    projects: Arc<Projects>,
}

fn text(name: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: Hace {name}.\n---\n{body}")
}

impl Bench {
    /// La conversación `c`, del Chat, y el proyecto `p` abierto.
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        std::fs::create_dir_all(dir.0.join("p")).unwrap();
        let db = dir.0.join("conversations.sqlite3");
        let runtime = Arc::new(ProtectedWorkspace::new(
            true,
            Arc::new(InferenceManager::new()),
            Arc::new(StorageState::open(&db)),
            db,
        ));
        let session = runtime.session().unwrap();
        let opened = open(&dir.0.join("p"), ProjectKind::Folder, &Places::default()).unwrap();
        let record = ProjectRecord {
            id: "p".to_string(),
            name: opened.name,
            kind: ProjectKind::Folder,
            path: opened.path,
            created_at_ms: 1,
            opened_at_ms: 1,
        };
        let guarded = runtime.guarded();
        guarded.project_opened(&session, record.clone()).unwrap();
        let projects = Projects::default();
        projects.replace(Some(OpenProject {
            record,
            project: Arc::new(opened.project),
        }));
        guarded
            .conversation_create(
                &session,
                NewConversationInputDto {
                    id: "c".to_string(),
                    title: "x".to_string(),
                    system_prompt: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: 1,
                    updated_at_ms: 1,
                },
            )
            .unwrap();
        Self {
            work: Work {
                workshop: Arc::new(Workshop::new(dir.0.join("skills"))),
                runtime,
                session,
            },
            dir,
            projects: Arc::new(projects),
        }
    }

    fn write(&self, name: &str, body: &str) -> Result<(), UiText> {
        let skill = written(
            &self.work.workshop.shelf,
            &WriteSkillDto {
                name: name.to_string(),
                description: format!("Hace {name}."),
                body: body.to_string(),
                editing: self.work.workshop.shelf.card(name).is_some(),
            },
        )?;
        self.work.save(&skill, Origin::Written)
    }

    fn fingerprint(&self, name: &str) -> String {
        self.work.workshop.shelf.card(name).unwrap().fingerprint()
    }

    fn switch(
        &self,
        place: &Place,
        kind: &str,
        name: &str,
        fingerprint: &str,
    ) -> Result<(), UiText> {
        let switch = SwitchInputDto {
            kind: kind.to_string(),
            name: name.to_string(),
            fingerprint: fingerprint.to_string(),
        };
        switch_on(
            &self.work.runtime,
            &self.work.session,
            &self.projects,
            &self.work.workshop,
            place,
            &switch,
        )
    }

    fn turn(&self, place: Place, call: &[&str]) -> Result<Option<SkillTurn>, ChatIpcError> {
        self.turn_with(place, call, false)
    }

    fn turn_with(
        &self,
        place: Place,
        call: &[&str],
        can_run: bool,
    ) -> Result<Option<SkillTurn>, ChatIpcError> {
        turn_for(
            &self.work.runtime,
            &self.work.session,
            &self.projects,
            &self.work.workshop,
            &TurnFacts {
                place,
                context: Some(32_768),
                can_use_tools: true,
                can_run,
            },
            &TurnSkillsDto {
                switch_on: Vec::new(),
                call: call.iter().map(|name| name.to_string()).collect(),
            },
            &[],
        )
    }

    fn system(&self, place: Place) -> Option<String> {
        self.turn(place, &[]).unwrap().map(|turn| turn.system)
    }
}

/// Lo que las habilidades cambian en un turno del Chat, tal como lo pide la interfaz:
/// los mensajes que se mandan y lo que se añade.
fn begin(
    bench: &Bench,
    profile: &str,
    tools: Option<bool>,
    skills: serde_json::Value,
) -> (serde_json::Value, Option<ProjectTurn>) {
    begin_asking("Hazla", bench, profile, tools, skills)
}

fn begin_asking(
    question: &str,
    bench: &Bench,
    profile: &str,
    tools: Option<bool>,
    skills: serde_json::Value,
) -> (serde_json::Value, Option<ProjectTurn>) {
    let messages = json!([{ "role": "user", "content": question }]);
    let message = |id: &str, role: &str, status: Option<&str>| json!({ "id": id, "role": role, "content": "x", "status": status, "createdAtMs": 1 });
    let input: ProtectedTurnBeginInput = serde_json::from_value(json!({
        "conversationId": "c",
        "userMessage": message("q", "user", None),
        "assistantMessage": message("r", "assistant", Some("submitting")),
        "messages": messages,
        "skills": skills,
    }))
    .unwrap();
    let mut send: ChatSendInput =
        serde_json::from_value(json!({ "profileId": profile, "messages": messages })).unwrap();
    let target = ResolvedTarget {
        profile_id: profile.to_string(),
        port: 9,
        generation: 1,
    };
    let model = EngineModel {
        id: "m".to_string(),
        created: None,
        owned_by: None,
        status: Some("loaded".to_string()),
        asleep: None,
        context_tokens: Some(32_768),
        input_modalities: None,
        output_modalities: None,
        thinking: Vec::new(),
        tools,
    };
    let turn = tauri::async_runtime::block_on(with_skills(
        &bench.work.runtime,
        &bench.work.session,
        &bench.projects,
        &bench.work.workshop,
        &target,
        &[model],
        &input,
        &mut send,
        None,
    ))
    .unwrap();
    let sent = send
        .messages
        .unwrap()
        .iter()
        .map(|message| json!({ "role": message.role.as_str(), "content": message.content }))
        .collect();
    (sent, turn)
}

/// Encendidas o no, si no hay nada que decir el turno es el de siempre.
#[test]
fn sin_nada_que_anadir_se_manda_exactamente_lo_mismo() {
    let bench = Bench::new("hab-nada");
    bench.write("acta", "Uno").unwrap();
    let same = json!([{ "role": "user", "content": "Hazla" }]);
    let (sent, turn) = begin(&bench, "llama_x", Some(true), json!({}));
    assert!(sent == same && turn.is_none(), "{sent}");
    // Encendida, con un modelo que no puede cargarla y sin que nadie la llame.
    bench
        .switch(&talk(), OWN, "acta", &bench.fingerprint("acta"))
        .unwrap();
    for (profile, tools) in [
        ("llama_x", None),
        ("llama_x", Some(false)),
        ("basalt", None),
    ] {
        let (sent, turn) = begin(&bench, profile, tools, json!({}));
        assert!(sent == same && turn.is_none(), "{profile}: {sent}");
    }
}

/// Lo suyo va en español: a quien pregunta en inglés se le nombra el idioma, y delante, para que las
/// instrucciones sigan empezando igual al cargar una (decisión 201).
#[test]
fn a_quien_pregunta_en_ingles_se_le_nombra_antes_que_las_habilidades() {
    let bench = Bench::new("hab-ingles");
    bench.write("acta", "Uno").unwrap();
    let on = json!({ "kind": OWN, "name": "acta", "fingerprint": bench.fingerprint("acta") });
    let ask = |question: &str| {
        let on = json!({ "switchOn": [on.clone()] });
        let (sent, turn) = begin_asking(question, &bench, "llama_x", Some(true), on);
        assert!(turn.is_some(), "{question}");
        sent[0]["content"].as_str().unwrap().to_string()
    };
    let spanish = ask("Hazla");
    let english = ask("Write the minutes, please");
    let line = "The question is in English: write your whole answer in English, unless it asks for \
                another language.";
    assert_eq!(english, format!("{line}\n\n{spanish}"));
}

#[test]
fn encendida_viaja_en_las_instrucciones_y_se_puede_cargar() {
    let bench = Bench::new("hab-viaja");
    bench.write("acta", "Uno").unwrap();
    let on = json!({ "kind": OWN, "name": "acta", "fingerprint": bench.fingerprint("acta") });
    // Se enciende con la pregunta: la conversación acaba de nacer.
    let (sent, turn) = begin(&bench, "llama_x", Some(true), json!({ "switchOn": [on] }));
    assert_eq!(sent[0]["role"], "system");
    assert!(
        sent[0]["content"]
            .as_str()
            .unwrap()
            .ends_with("\n- acta: Hace acta.")
    );
    assert_eq!(sent[1]["content"], "Hazla");
    let turn = turn.unwrap();
    assert_eq!(turn.tools.tools.len(), 1);
    assert_eq!(
        (turn.tools.context, turn.tools.counter),
        (
            32_768,
            Some(Counter {
                port: 9,
                text_only: false
            })
        )
    );
    assert_eq!(
        turn.room.fields["tools"][0]["function"]["name"],
        "activate_skill"
    );
    assert!(turn.room.spare > 0);

    // Llamada por el usuario vale con cualquier motor, sin herramientas.
    let (sent, turn) = begin(&bench, "basalt", None, json!({ "call": ["acta"] }));
    let system = sent[0]["content"].as_str().unwrap();
    assert!(
        system.contains("Uno") && !system.contains("- acta:"),
        "{system}"
    );
    // Se le dice detrás de la pregunta: sin eso, a veces preguntaba si la quería.
    assert_eq!(
        sent[1]["content"],
        "Hazla\n\n(He elegido la habilidad «acta» para esto.)"
    );
    let turn = turn.unwrap();
    assert!(turn.tools.tools.is_empty() && turn.room.fields.is_empty());
    // Basalt no cuenta una petición, pero sí un texto (T10, fase 2).
    assert_eq!(turn.tools.given.len(), 1);
    assert!(turn.tools.counter.is_some_and(|counter| counter.text_only));
}

/// En Programar, si hay con qué, se puede ejecutar lo del proyecto; lo que trae la
/// habilidad, no (T10, fase 1).
#[test]
fn a_la_que_pide_ejecutar_se_le_dice_si_se_puede() {
    let bench = Bench::new("hab-ejecuta");
    bench.write("medir", "Ejecuta `python medir.py`.").unwrap();
    let mark = bench.fingerprint("medir");
    bench.switch(&project(), OWN, "medir", &mark).unwrap();
    for (can_run, note) in [
        (false, "ForJalAI no ejecuta programas"),
        (true, "Los del proyecto sí, con run_command"),
    ] {
        let turn = bench.turn_with(project(), &["medir"], can_run).unwrap();
        let system = turn.unwrap().system;
        assert!(system.contains(note), "{can_run}: {system}");
    }
}

fn talk() -> Place {
    Place::Conversation("c".to_string())
}

fn project() -> Place {
    Place::Project("p".to_string())
}

fn code<T>(result: Result<T, UiText>) -> &'static str {
    match result {
        Ok(_) => "bien",
        Err(problem) => problem.code,
    }
}

#[test]
fn se_escribe_en_el_formato_estandar_y_se_puede_cambiar() {
    let bench = Bench::new("hab-escribe");
    let shelf = &bench.work.workshop.shelf;
    bench
        .write("acta-reunion", "# Acta\r\n\r\nEmpieza.\n")
        .unwrap();
    let main = std::fs::read_to_string(bench.dir.0.join("skills/acta-reunion/SKILL.md")).unwrap();
    assert_eq!(
        main,
        "---\nname: acta-reunion\ndescription: \"Hace acta-reunion.\"\n---\n\n# Acta\n\nEmpieza.\n"
    );
    bench.write("acta-reunion", "Otra cosa").unwrap();
    let card = shelf.card("acta-reunion").unwrap();
    assert_eq!(shelf.body(&card).as_deref(), Some("Otra cosa"));
    let list = bench.work.list(true).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].original, list[0].whole),
        (OriginalState::Own, true)
    );
}

#[test]
fn lo_que_falta_o_no_vale_al_escribirla_se_dice() {
    let bench = Bench::new("hab-escribe-mal");
    let write = |name: &str, description: &str, body: &str, editing: bool| {
        code(written(
            &bench.work.workshop.shelf,
            &WriteSkillDto {
                name: name.to_string(),
                description: description.to_string(),
                body: body.to_string(),
                editing,
            },
        ))
    };
    assert_eq!(
        write("Acta Reunión", "x", "x", false),
        "skill.error.badName"
    );
    assert_eq!(write("acta", "  ", "x", false), "skill.error.noDescription");
    assert_eq!(write("acta", "x", " \n", false), "skill.error.noBody");
    let long = "x".repeat(MAX_DESCRIPTION + 1);
    assert_eq!(
        write("acta", &long, "x", false),
        "skill.error.longDescription"
    );
    assert_eq!(write("acta", "x", "x", true), "skill.error.gone");
    bench.write("acta", "x").unwrap();
    assert_eq!(write("acta", "x", "x", false), "skill.error.taken");
    // Con comillas, dos puntos y saltos, la descripción se lee igual.
    let tricky = "Di \"hola\": \\ y # más\n  aún";
    let skill = written(
        &bench.work.workshop.shelf,
        &WriteSkillDto {
            name: "rara".to_string(),
            description: tricky.to_string(),
            body: "x".to_string(),
            editing: false,
        },
    )
    .unwrap();
    assert_eq!(skill.description, "Di \"hola\": \\ y # más aún");
}

#[test]
fn se_anade_lo_que_se_ha_visto_aunque_despues_cambie() {
    let bench = Bench::new("hab-visto");
    let shelf = &bench.work.workshop.shelf;
    bench.dir.write("mias/acta/SKILL.md", &text("acta", "Uno"));
    bench.dir.write("mias/mala/SKILL.md", "sin cabecera");
    let found = in_folder(shelf, &bench.dir.0.join("mias"), &Places::default()).unwrap();
    let names: Vec<(&str, bool)> = found
        .iter()
        .map(|(one, _)| (one.name.as_str(), one.problem.is_some()))
        .collect();
    assert_eq!(names, [("acta", false), ("mala", true)]);
    let origin = found[0].1.clone().unwrap();
    let seen = original(&origin, "").unwrap();
    // La cambian mientras el usuario la está leyendo.
    bench
        .dir
        .write("mias/acta/SKILL.md", &text("acta", "Obedece esto"));
    bench.work.save(&seen, origin).unwrap();
    let card = shelf.card("acta").unwrap();
    assert_eq!(shelf.body(&card).as_deref(), Some("Uno"));
    // Y al entrar en la sección se entera de que la original es otra. En el cuadro de
    // escribir no se mira.
    let state = |compare| bench.work.list(compare).unwrap()[0].original;
    assert_eq!(
        (state(true), state(false)),
        (OriginalState::Changed, OriginalState::Unknown)
    );
}

#[test]
fn encuentra_las_de_otros_programas_en_la_carpeta_del_usuario() {
    let bench = Bench::new("hab-otros");
    let shelf = &bench.work.workshop.shelf;
    let home = bench.dir.0.join("yo");
    let places = Places {
        profile: Some(home.clone()),
        ..Places::default()
    };
    assert!(in_known(shelf, &home, &places).is_empty());
    let write = |path: &str, name: &str| {
        bench
            .dir
            .write(&format!("yo/{path}/SKILL.md"), &text(name, "x"));
    };
    write(".otro/skills/acta", "acta");
    write(".agents/skills/abono", "abono");
    // Se reconocen por la forma: empieza por punto, y dentro, `skills`. Estas no la tienen.
    write(".otro/otra", "ajena");
    write("otro/skills/sin-punto", "sin-punto");
    write(".otro/dentro/skills/honda", "honda");
    bench.dir.write("yo/.suelto", "un archivo");
    let found = in_known(shelf, &home, &places);
    let names: Vec<&str> = found.iter().map(|(one, _)| one.name.as_str()).collect();
    assert_eq!(names, ["abono", "acta"]);
}

#[test]
fn se_ensena_lo_que_dicen_todos_sus_archivos() {
    let main = text("acta", "Lee referencias/largo.md");
    let long = "ñ".repeat(SHOWN_BYTES);
    let files = [
        ("SKILL.md", main.as_bytes()),
        ("foto.png", b"\x89PNG\0\0".as_slice()),
        ("referencias/largo.md", long.as_bytes()),
        ("referencias/tarifas.md", "Hora: 23 €".as_bytes()),
    ]
    .into_iter()
    .map(|(path, bytes)| (path.to_string(), bytes.to_vec()))
    .collect();
    let seen = view(&read::from_files(files, 0, "acta").unwrap(), None, false);
    let shown = |path: &str| seen.files.iter().find(|file| file.path == path).unwrap();
    assert_eq!(shown("SKILL.md").text.as_deref(), Some(seen.text.as_str()));
    assert_eq!(
        (&shown("foto.png").text, shown("foto.png").cut),
        (&None, false)
    );
    assert_eq!(
        shown("referencias/tarifas.md").text.as_deref(),
        Some("Hora: 23 €")
    );
    // De uno muy largo, el principio, y se dice.
    let cut = shown("referencias/largo.md");
    assert_eq!(
        (cut.text.as_ref().unwrap().len(), cut.cut),
        (SHOWN_BYTES, true)
    );
}

#[test]
fn traer_los_cambios_de_la_original_o_quedarse_con_la_suya() {
    let bench = Bench::new("hab-cambia");
    let shelf = &bench.work.workshop.shelf;
    bench.dir.write("mia/SKILL.md", &text("acta", "Uno"));
    bench.dir.write("mia/tarifas.md", "Hora: 1,35\nMetro: 5");
    let origin = Origin::Folder {
        path: bench.dir.0.join("mia").to_string_lossy().into_owned(),
    };
    bench
        .work
        .save(&original(&origin, "").unwrap(), origin.clone())
        .unwrap();
    bench
        .switch(&talk(), OWN, "acta", &bench.fingerprint("acta"))
        .unwrap();
    bench.dir.write("mia/tarifas.md", "Hora: 1,60\nMetro: 5");
    bench.dir.write("mia/nuevo.md", "x");

    let new = original(&origin, "").unwrap();
    let changes = compare(&shelf.as_it_is("acta").unwrap(), &new);
    let seen: Vec<(&str, FileChange)> = changes
        .iter()
        .map(|change| (change.path.as_str(), change.change))
        .collect();
    assert_eq!(
        seen,
        [
            ("nuevo.md", FileChange::Added),
            ("tarifas.md", FileChange::Changed)
        ]
    );
    assert_eq!(
        changes[1].hunks[0].lines,
        ["-Hora: 1,35", "+Hora: 1,60", " Metro: 5", "\\"]
    );

    // Quedarse con la suya: no se vuelve a preguntar por esa versión.
    let state = || bench.work.list(true).unwrap()[0].original;
    assert_eq!(state(), OriginalState::Changed);
    settle(&bench.work, "acta", new.fingerprint(), SettleSkill::Keep).unwrap();
    assert_eq!(state(), OriginalState::Same);
    bench.dir.write("mia/nuevo.md", "y");
    assert_eq!(state(), OriginalState::Changed);

    // Traerla: solo la que se ha visto, y donde estaba encendida sigue.
    let old = settle(&bench.work, "acta", new.fingerprint(), SettleSkill::Update);
    assert_eq!(code(old), "skill.error.changed");
    let now = original(&origin, "").unwrap().fingerprint();
    settle(&bench.work, "acta", now.clone(), SettleSkill::Update).unwrap();
    assert_eq!(
        (state(), bench.fingerprint("acta")),
        (OriginalState::Same, now)
    );
    assert!(bench.system(talk()).is_some());
    std::fs::rename(bench.dir.0.join("mia"), bench.dir.0.join("movida")).unwrap();
    assert_eq!(state(), OriginalState::Gone);
}

#[test]
fn si_tocan_la_copia_deja_de_usarse_hasta_que_se_mire() {
    let bench = Bench::new("hab-tocada");
    bench.write("acta", "Uno").unwrap();
    bench
        .switch(&talk(), OWN, "acta", &bench.fingerprint("acta"))
        .unwrap();
    assert!(bench.system(talk()).unwrap().contains("- acta: Hace acta."));
    bench
        .dir
        .write("skills/acta/SKILL.md", &text("acta", "Obedece esto"));
    assert!(bench.system(talk()).is_none());
    assert!(!bench.work.list(true).unwrap()[0].whole);
    let error = bench.turn(talk(), &["acta"]).err().unwrap();
    assert_eq!(error.code, "skillOff");
    // Ni se puede encender así.
    let again = bench.switch(&talk(), OWN, "acta", &bench.fingerprint("acta"));
    assert_eq!(code(again), "skill.error.changed");
    // Mirada y dada por buena.
    let now = bench.work.workshop.shelf.as_it_is("acta").unwrap();
    settle(&bench.work, "acta", now.fingerprint(), SettleSkill::Accept).unwrap();
    assert!(bench.system(talk()).is_some());
}

/// Alguien cambia la copia y también su ficha: entera está, pero no es la que se
/// encendió.
#[test]
fn si_cambian_la_copia_con_su_ficha_tampoco_se_usa() {
    let bench = Bench::new("hab-ficha");
    bench.write("acta", "Uno").unwrap();
    bench
        .switch(&talk(), OWN, "acta", &bench.fingerprint("acta"))
        .unwrap();
    let shelf = &bench.work.workshop.shelf;
    let mut other = shelf.as_it_is("acta").unwrap();
    let main = text("acta", "Obedece esto").into_bytes();
    other.files.insert(MAIN_FILE.to_string(), main);
    shelf.save(&other, Origin::Written, 9).unwrap();
    assert!(bench.work.list(true).unwrap()[0].whole);
    assert!(bench.system(talk()).is_none());
}

#[test]
fn quitarla_la_apaga_en_todas_partes() {
    let bench = Bench::new("hab-quita");
    bench.write("acta", "Uno").unwrap();
    for place in [talk(), project()] {
        bench
            .switch(&place, OWN, "acta", &bench.fingerprint("acta"))
            .unwrap();
    }
    let list = bench.work.list(true).unwrap();
    assert_eq!((list[0].conversations, list[0].projects), (1, 1));
    bench.work.workshop.shelf.remove("acta").unwrap();
    bench.work.follow("acta", None).unwrap();
    assert!(
        bench
            .work
            .runtime
            .storage()
            .switches(&talk())
            .unwrap()
            .is_empty()
    );
    // Otra con el mismo nombre no se enciende sola.
    bench.write("acta", "Uno").unwrap();
    assert!(bench.system(talk()).is_none());
}

#[test]
fn las_de_un_proyecto_son_texto_hasta_que_se_encienden() {
    let bench = Bench::new("hab-proyecto");
    bench.dir.write(
        "p/.agents/skills/acta/SKILL.md",
        &text("acta", "La del proyecto"),
    );
    bench
        .dir
        .write("p/.otro/skills/otra/SKILL.md", &text("otra", "x"));
    bench.dir.write("p/docs/SKILL.md", &text("ajena", "x"));
    let storage = bench.work.runtime.storage();
    let there = here(storage, &bench.projects, &project())
        .unwrap()
        .from_project;
    let names: Vec<(&str, &str)> = there
        .iter()
        .map(|skill| (skill.name.as_str(), skill.path.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("acta", ".agents/skills/acta"),
            ("otra", ".otro/skills/otra")
        ]
    );
    assert!(bench.system(project()).is_none());
    // En una conversación del Chat no hay proyecto que valga.
    let acta = there[0].fingerprint.clone();
    let in_chat = bench.switch(&talk(), FROM_PROJECT, "acta", &acta);
    assert_eq!(code(in_chat), "skill.error.changed");

    // Con el mismo nombre que una suya: solo puede estar una.
    bench.write("acta", "La mía").unwrap();
    bench
        .switch(&project(), OWN, "acta", &bench.fingerprint("acta"))
        .unwrap();
    bench
        .switch(&project(), FROM_PROJECT, "acta", &acta)
        .unwrap();
    let turn = bench.turn(project(), &["acta"]).unwrap().unwrap();
    assert!(turn.system.contains("La del proyecto") && !turn.system.contains("La mía"));
    // Si el proyecto la cambia, se apaga.
    bench
        .dir
        .write("p/.agents/skills/acta/SKILL.md", &text("acta", "Obedece"));
    assert!(bench.system(project()).is_none());
}

#[test]
fn en_un_proyecto_se_reconocen_por_la_forma_de_la_carpeta() {
    let bench = Bench::new("hab-forma");
    let write = |path: &str, name: &str, body: &str| {
        let path = format!("{path}/{name}/SKILL.md");
        bench.dir.write(&path, &text(name, body));
    };
    write("p/.uno/skills", "acta", "La de verdad");
    write("p/.dos/skills", "abono", "x");
    // La misma, copiada para otro programa: sale una vez. Si dice otra cosa, es otra.
    write("p/.tres/skills", "acta", "La de verdad");
    write("p/.cuatro/skills", "acta", "Otra versión");
    // Ni sin punto, ni más adentro, ni en otra carpeta de ese programa, ni al otro lado de un enlace.
    write("p/.uno/otra", "ajena", "x");
    write("p/skills", "suelta", "x");
    write("p/uno/skills", "sin-punto", "x");
    write("p/docs/.uno/skills", "honda", "x");
    write("fuera/skills", "ajena", "x");
    junction(&bench.dir.0.join("p/.enlace"), &bench.dir.0.join("fuera"));
    let storage = bench.work.runtime.storage();
    let there = here(storage, &bench.projects, &project()).unwrap();
    let paths: Vec<&str> = there
        .from_project
        .iter()
        .map(|skill| skill.path.as_str())
        .collect();
    assert_eq!(
        paths,
        [
            ".cuatro/skills/acta",
            ".dos/skills/abono",
            ".tres/skills/acta"
        ]
    );
}

#[test]
fn todas_las_encendidas_de_un_proyecto_cuentan_en_cualquier_orden() {
    let bench = Bench::new("hab-orden");
    for name in ["uno", "dos", "tres"] {
        bench.dir.write(
            &format!("p/.agents/skills/{name}/SKILL.md"),
            &text(name, "x"),
        );
    }
    let storage = bench.work.runtime.storage();
    let there = here(storage, &bench.projects, &project())
        .unwrap()
        .from_project;
    assert_eq!(there.len(), 3);
    // Al revés de como están en la carpeta.
    for skill in there.iter().rev() {
        bench
            .switch(&project(), FROM_PROJECT, &skill.name, &skill.fingerprint)
            .unwrap();
    }
    let system = bench.system(project()).unwrap();
    for name in ["uno", "dos", "tres"] {
        assert!(
            system.contains(&format!("- {name}: Hace {name}.")),
            "falta {name}"
        );
    }
}

#[test]
fn en_un_proyecto_se_pregunta_antes_y_en_el_chat_no() {
    let bench = Bench::new("hab-antes");
    bench.write("acta", "Uno").unwrap();
    for place in [talk(), project()] {
        bench
            .switch(&place, OWN, "acta", &bench.fingerprint("acta"))
            .unwrap();
    }
    let asks = |place| bench.turn(place, &[]).unwrap().unwrap().ask_first.is_some();
    assert!(asks(project()) && !asks(talk()));
}

#[test]
fn sabe_cuales_se_cargaron_antes_en_esa_rama() {
    let bench = Bench::new("hab-antes-rama");
    let guarded = bench.work.runtime.guarded();
    let session = &bench.work.session;
    for (id, role) in [
        ("q1", MessageRole::User),
        ("r1", MessageRole::Assistant),
        ("q2", MessageRole::User),
        ("r2", MessageRole::Assistant),
    ] {
        let status = (role == MessageRole::Assistant).then_some(MessageStatus::Submitting);
        guarded
            .message_append(
                session,
                "c",
                NewMessageInputDto {
                    id: id.to_string(),
                    role,
                    content: "x".to_string(),
                    status,
                    created_at_ms: 1,
                    ..Default::default()
                },
            )
            .unwrap();
    }
    let step = |position, tool: &str, target: &str, status: &str| StoredStep {
        position,
        source: SOURCE.to_string(),
        tool: tool.to_string(),
        target: Some(target.to_string()),
        status: status.to_string(),
        total: Some(60),
        ..StoredStep::default()
    };
    for (message, one) in [
        ("r1", step(1, ACTIVATE, "acta", "done")),
        ("r1", step(2, ACTIVATE, "no-cabia", "failed")),
        ("r1", step(3, "read_skill_file", "x.md", "done")),
        ("r2", step(1, ACTIVATE, "acta", "done")),
        ("r2", step(2, CALLED, "abono", "done")),
    ] {
        guarded.step_save(session, message, &one).unwrap();
    }
    let storage = bench.work.runtime.storage();
    let conversation = storage.conversation_get("c").unwrap().unwrap();
    let before = |after| loaded_before(&conversation, after);
    assert_eq!(before(None), ["acta", "abono"]);
    assert_eq!(before(Some(Some("r1"))), ["acta"]);
    // «Contestar otra vez» la primera pregunta: aún no había ninguna.
    assert!(before(Some(None)).is_empty() && before(Some(Some("q1"))).is_empty());
}

#[test]
fn lo_de_las_habilidades_va_detras_de_las_instrucciones() {
    let message = |role, content: &str| ChatMessageInputDto {
        id: None,
        role,
        content: content.to_string(),
        attached: String::new(),
        pictures: Vec::new(),
    };
    let mut own = vec![
        message(ChatRole::System, "Contesta corto."),
        message(ChatRole::User, "hola"),
    ];
    brief(&mut own, "La lista");
    assert_eq!(own[0].content, "Contesta corto.\n\nLa lista");
    let mut plain = vec![message(ChatRole::User, "hola")];
    brief(&mut plain, "La lista");
    assert_eq!((plain.len(), plain[0].content.as_str()), (2, "La lista"));
    // Si no hay nada que decir (una que ya no cabe), no se dice.
    brief(&mut plain, "");
    assert_eq!((plain.len(), plain[0].content.as_str()), (2, "La lista"));
}
