//! De lo que pega el usuario a una llamada, con la base, el encierro y los procesos de
//! verdad. Las aplicaciones son el propio binario de pruebas (`apps::fake`) y todo va en
//! una carpeta temporal.

use serde_json::{Value, json};

use super::*;
use crate::apps::fake::{ENTRY, Fake, Talks};
use crate::apps::testing::copy_of_this_program;
use crate::engines::chat::ChatRole;
use crate::engines::chat_ipc::{
    ChatMessageInputDto, ChatSendInput, InferenceManager, ResolvedTarget,
};
use crate::engines::tool_loop::{Leave, ToolOutcome};
use crate::engines::types::EngineModel;
use crate::projects::disk::Places;
use crate::projects::disk::tests::TempDir;
use crate::protected::ipc::{ProtectedTurnBeginInput, with_apps};
use crate::protected::projects::ProjectTurn;
use crate::storage::ipc::NewConversationInputDto;

const NEVER: AtomicBool = AtomicBool::new(false);

struct Bench {
    dir: TempDir,
    runtime: Arc<ProtectedWorkspace>,
    session: SessionId,
    apps: Arc<Apps>,
    /// Las veces que se ha enseñado la ventana de Windows, y lo que se contesta.
    asked: Arc<Mutex<Vec<Question>>>,
    says: Arc<AtomicBool>,
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.apps.keeper.close_all();
        for card in self.apps.cards.all() {
            Cage::delete(&self.apps.homes.container(&card.id));
        }
    }
}

impl Bench {
    /// La conversación `c`, y nadie delante de la ventana de Windows: contesta `says`.
    fn new(tag: &str) -> Self {
        Self::asking(tag, |_| {})
    }

    /// `meanwhile`: lo que pasa mientras la ventana está abierta.
    fn asking(tag: &str, meanwhile: impl Fn(&TempDirPath) + Send + Sync + 'static) -> Self {
        let dir = TempDir::new(tag);
        let db = dir.0.join("conversations.sqlite3");
        let runtime = Arc::new(ProtectedWorkspace::new(
            true,
            Arc::new(InferenceManager::new()),
            Arc::new(StorageState::open(&db)),
            db,
        ));
        let session = runtime.session().unwrap();
        for id in ["c", "d"] {
            runtime
                .guarded()
                .conversation_create(
                    &session,
                    NewConversationInputDto {
                        id: id.to_string(),
                        title: "x".to_string(),
                        system_prompt: None,
                        profile_id: None,
                        model_id: None,
                        created_at_ms: 1,
                        updated_at_ms: 1,
                    },
                )
                .unwrap();
        }
        let homes = Homes {
            programs: dir.0.join("programas"),
            program_files: None,
            places: Places::default(),
            private: vec![dir.0.join("datos-de-forjal")],
        };
        let asked: Arc<Mutex<Vec<Question>>> = Arc::default();
        let says = Arc::new(AtomicBool::new(true));
        let (kept, answer, place) = (Arc::clone(&asked), Arc::clone(&says), dir.0.clone());
        let ask = move |question: &Question, _: isize| {
            kept.lock().unwrap().push(question.clone());
            meanwhile(&place);
            answer.load(Ordering::Relaxed)
        };
        let apps = Arc::new(Apps::asking(dir.0.join("apps"), homes, Box::new(ask)));
        Self {
            dir,
            runtime,
            session,
            apps,
            asked,
            says,
        }
    }

    /// Pega el JSON de una aplicación que ya está en el equipo, y la añade.
    fn paste(&self, name: &str, fake: &Fake, env: Value) -> String {
        self.dir.write("suya/leeme.txt", "");
        let program = self.dir.0.join("suya").join("programa.exe");
        if !program.exists() {
            copy_of_this_program(&self.dir.0.join("suya"));
        }
        let what = serde_json::to_string(fake).unwrap();
        let text = json!({ "mcpServers": { name: {
            "command": program,
            "args": ["--ignored", "--exact", "--nocapture", ENTRY, what],
            "env": env,
        } } });
        let found = self.apps.show(config::read(&text.to_string()).unwrap());
        assert!(found[0].problem.is_none(), "{found:?}");
        let added = self.apps.add(AddAppDto::Found {
            index: found[0].index.unwrap(),
            name: name.to_string(),
            args: found[0].args.iter().map(|arg| arg.text.clone()).collect(),
            values: BTreeMap::new(),
        });
        added.unwrap().id
    }

    fn open(&self, id: &str) -> Result<bool, UiText> {
        self.apps.open(id, Language::Es, 0)
    }

    /// Pegada, confirmada y con esas herramientas elegidas.
    fn ready(&self, name: &str, tools: &[&str], env: Value) -> String {
        let fake = Fake {
            changes_with_file: true,
            ..Fake::default()
        };
        let id = self.paste(name, &fake, env);
        assert!(self.open(&id).unwrap());
        self.choose(&id, tools);
        id
    }

    fn choose(&self, id: &str, tools: &[&str]) {
        let names: Vec<String> = tools.iter().map(ToString::to_string).collect();
        let shown = seen(&self.card(id));
        self.apps.choose(id, &names, &shown).unwrap();
    }

    fn card(&self, id: &str) -> Card {
        self.apps.card(id).unwrap()
    }

    fn state(&self, id: &str) -> AppState {
        self.apps.state(&self.card(id)).0
    }

    fn list(&self) -> AppsDto {
        self.apps.list(self.runtime.storage()).unwrap()
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    /// Prepara la pregunta `text` con `with_apps`, como en la ventana de verdad.
    fn turn(
        &self,
        apps: Value,
        text: &str,
        tools: bool,
        project: Option<ProjectTurn>,
    ) -> Result<(Option<ProjectTurn>, ChatSendInput), ChatIpcError> {
        let input: ProtectedTurnBeginInput = serde_json::from_value(json!({
            "conversationId": "c",
            "userMessage": {
                "id": "p1", "role": "user", "content": text, "status": null, "createdAtMs": 1,
            },
            "assistantMessage": {
                "id": "r1", "role": "assistant", "content": "", "status": "submitting",
                "createdAtMs": 1,
            },
            "apps": apps,
        }))
        .unwrap();
        let mut send = sent(text);
        let target = ResolvedTarget {
            port: 1,
            generation: 1,
            profile_id: "llama-x".to_string(),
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
            tools: Some(tools),
        };
        let turn = tauri::async_runtime::block_on(with_apps(
            &self.runtime,
            &self.session,
            &self.apps,
            &target,
            &[model],
            &input,
            &mut send,
            project,
        ))?;
        Ok((turn, send))
    }

    /// Usa una herramienta del turno. `reply`: lo que se contesta si pregunta.
    fn use_tool(&self, turn: &ProjectTurn, name: &str, args: &Value, reply: Reply) -> Used {
        let tool = turn.tools.tools.iter().find(|tool| tool.name == name);
        let tool = tool.unwrap_or_else(|| panic!("no está {name}"));
        let mut asked = None;
        if let Some(asks) = &tool.asks
            && let Leave::Ask(question) = asks(args)
        {
            let id = question.shown.id.clone();
            asked = Some(serde_json::to_value(&question.shown).unwrap());
            self.apps
                .permit(&self.runtime, &self.session, &id, reply)
                .unwrap();
            if question.ticket.wait(&NEVER) == Some(Reply::No) {
                return Used {
                    asked,
                    outcome: None,
                };
            }
        }
        Used {
            asked,
            outcome: Some((tool.run)(args, &NEVER)),
        }
    }
}

type TempDirPath = PathBuf;

struct Used {
    asked: Option<Value>,
    outcome: Option<ToolOutcome>,
}

fn sent(text: &str) -> ChatSendInput {
    ChatSendInput {
        profile_id: "llama-x".to_string(),
        prompt: None,
        system: None,
        messages: Some(vec![ChatMessageInputDto {
            id: None,
            role: ChatRole::User,
            content: text.to_string(),
            attached: String::new(),
            pictures: Vec::new(),
        }]),
        model: Some("m".to_string()),
        temperature: None,
        max_tokens: None,
        thinking: None,
        stream: true,
    }
}

#[test]
fn nada_arranca_hasta_que_se_confirma_en_la_ventana_de_windows() {
    let bench = Bench::new("confirmar");
    let id = bench.paste("Mis notas", &Fake::default(), json!({}));
    assert_eq!(
        (id.as_str(), bench.state(&id)),
        ("mis-notas", AppState::Unconfirmed)
    );
    let refused = bench.apps.ready_plan(&bench.card(&id)).err();
    assert_eq!(refused.unwrap().code, "app.error.unconfirmed");

    bench.says.store(false, Ordering::Relaxed);
    assert_eq!(bench.open(&id), Ok(false));
    assert!(bench.apps.keeper.open().is_empty() && bench.card(&id).confirmed.is_none());
    let question = bench.asked.lock().unwrap()[0].clone();
    assert!(question.text.contains("programa.exe") && question.text.contains(ENTRY));

    bench.says.store(true, Ordering::Relaxed);
    assert_eq!(bench.open(&id), Ok(true));
    assert_eq!(bench.state(&id), AppState::NoTools);
    assert!(bench.card(&id).tools.len() > 10 && bench.asked() == 2);
    // Ya confirmada, no se vuelve a preguntar.
    assert_eq!(bench.open(&id), Ok(true));
    assert_eq!(bench.asked(), 2);
    bench.choose(&id, &["eco"]);
    assert_eq!(bench.state(&id), AppState::Ready);
}

#[test]
fn cambiar_como_arranca_obliga_a_confirmarlo_otra_vez() {
    let bench = Bench::new("cambiar");
    let id = bench.ready("notas", &["eco"], json!({}));
    bench.dir.write("carpeta/a.txt", "x");
    let change = |change: ChangeAppDto| bench.apps.change(&id, change).unwrap();
    let mut args = bench.card(&id).args;
    args.push("--show-output".to_string());
    change(ChangeAppDto {
        name: Some("Otro nombre".to_string()),
        ..ChangeAppDto::default()
    });
    assert_eq!(
        bench.state(&id),
        AppState::Ready,
        "el nombre no arranca nada"
    );
    let steps: [&dyn Fn(); 4] = [
        &|| {
            change(ChangeAppDto {
                args: Some(args.clone()),
                ..ChangeAppDto::default()
            });
        },
        &|| {
            change(ChangeAppDto {
                internet: Some(true),
                ..ChangeAppDto::default()
            });
        },
        &|| {
            let folder = bench.dir.0.join("carpeta");
            bench.apps.add_folder(&id, &folder, Access::Read).unwrap();
        },
        &|| {
            change(ChangeAppDto {
                variables: Some(vec!["CLAVE".to_string()]),
                ..ChangeAppDto::default()
            });
        },
    ];
    for (at, step) in steps.iter().enumerate() {
        step();
        assert!(bench.apps.keeper.open().is_empty(), "{at}: se cierra");
        assert_eq!(bench.state(&id), AppState::Unconfirmed, "{at}");
        let before = bench.asked();
        assert_eq!(bench.open(&id), Ok(true), "{at}");
        assert_eq!(bench.asked(), before + 1, "{at}");
        assert_eq!(bench.state(&id), AppState::Ready, "{at}");
    }

    // Alguien cambia el programa por otro del mismo tamaño y con la misma fecha.
    let program = bench.dir.0.join("suya").join("programa.exe");
    bench.apps.stop(&id);
    let date = program.metadata().unwrap().modified().unwrap();
    let mut bytes = std::fs::read(&program).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&program, bytes).unwrap();
    let file = std::fs::File::options().write(true).open(&program).unwrap();
    file.set_modified(date).unwrap();
    drop(file);
    let refused = bench.apps.ready_plan(&bench.card(&id)).err();
    assert_eq!(refused.unwrap().code, "app.error.unconfirmed");
}

#[test]
fn si_cambia_mientras_se_pregunta_no_arranca() {
    let bench = Bench::asking("mientras", |dir| {
        let program = dir.join("suya").join("programa.exe");
        let mut bytes = std::fs::read(&program).unwrap();
        bytes.push(0);
        std::fs::write(&program, bytes).unwrap();
    });
    let id = bench.paste("notas", &Fake::default(), json!({}));
    let refused = bench.open(&id).unwrap_err();
    assert_eq!(refused.code, "app.error.changedMeanwhile");
    assert!(bench.apps.keeper.open().is_empty());
    assert_eq!(bench.state(&id), AppState::Unconfirmed);
}

#[test]
fn las_claves_no_salen_por_ningun_sitio() {
    let bench = Bench::new("claves");
    let secret = "sk-muy-secreta-12345";
    let id = bench.ready("notas", &["clave"], json!({ "CLAVE": secret }));
    let (turn, _) = bench
        .turn(json!({ "call": id }), "¿Cuál es la clave?", true, None)
        .unwrap();
    let turn = turn.unwrap();
    let used = bench.use_tool(&turn, "notas_clave", &json!({}), Reply::Once);
    let outcome = used.outcome.unwrap();
    assert!(
        outcome.text.contains("La clave es [clave tapada]."),
        "{}",
        outcome.text
    );
    assert_eq!(
        outcome.reads.as_deref(),
        Some("La clave es [clave tapada].")
    );
    let list = serde_json::to_string(&bench.list()).unwrap();
    assert!(list.contains(r#"{"name":"CLAVE","filled":true}"#), "{list}");
    let mut everything = list + &bench.apps.keeper.log(&id).join("\n");
    everything += &format!("{:?}", bench.asked.lock().unwrap());
    for file in [
        "apps/notas.json",
        "apps/claves.bin",
        "conversations.sqlite3",
    ] {
        let bytes = std::fs::read(bench.dir.0.join(file)).unwrap();
        everything += &String::from_utf8_lossy(&bytes);
    }
    assert!(!everything.contains(secret));
    // Quitarla la olvida, y ya no arranca con ella.
    bench.apps.set_key(&id, "CLAVE", None).unwrap();
    assert!(!bench.list().apps[0].variables[0].filled);
    assert!(bench.apps.set_key(&id, "OTRA", Some("x")).is_err());
}

/// La clave la tiene la aplicación: puede escribirla en cualquier sitio, queriendo o no.
#[test]
fn una_clave_tampoco_sale_partida_ni_al_describirse_ni_al_fallar() {
    let bench = Bench::new("claves-2");
    let secret = "sk-muy-secreta-12345";
    let env = json!({ "CLAVE": secret });
    // Partida con algo que no se ve, y que ForJalAI quita antes de dárselo al modelo.
    let id = bench.ready("notas", &["eco"], env.clone());
    let (turn, _) = bench.turn(json!({ "call": id }), "x", true, None).unwrap();
    let args = json!({ "texto": "sk-mu\u{200b}y-secreta-12345" });
    let used = bench.use_tool(&turn.unwrap(), "notas_eco", &args, Reply::Once);
    let outcome = used.outcome.unwrap();
    assert!(
        outcome.text.contains("eco: [clave tapada]"),
        "{}",
        outcome.text
    );
    assert_eq!(outcome.reads.as_deref(), Some("eco: [clave tapada]"));

    // En lo que dice de una herramienta: se guarda, se enseña y lo lee el modelo.
    let tells = Fake {
        tells_key: true,
        ..Fake::default()
    };
    let id = bench.paste("dice", &tells, env.clone());
    assert!(bench.open(&id).unwrap());
    let card = bench.card(&id);
    let told = card
        .tools
        .iter()
        .find(|one| one.tool.name == "datos")
        .unwrap();
    assert_eq!(told.tool.about, "[clave tapada]");

    // Y al no poder arrancar.
    let id = bench.paste("falla", &Fake::talking(Talks::WrongKey), env);
    let problem = bench.open(&id).unwrap_err();
    assert_eq!(problem.code, "app.trouble.refused");
    let said = serde_json::to_string(&problem).unwrap();
    assert!(
        said.contains("[clave tapada]") && !said.contains(secret),
        "{said}"
    );
}

#[test]
fn una_herramienta_que_cambia_se_apaga_hasta_que_se_mira() {
    let bench = Bench::new("cambia");
    let id = bench.ready("notas", &["eco", "datos"], json!({}));
    let (turn, _) = bench.turn(json!({ "call": id }), "x", true, None).unwrap();
    let turn = turn.unwrap();
    // Desde fuera, y sin que cambie nada de lo que se confirmó.
    bench.apps.stop(&id);
    std::fs::write(bench.apps.homes.data(&id).join("cambia"), "").unwrap();
    let args = json!({ "texto": "a" });
    let used = bench.use_tool(&turn, "notas_eco", &args, Reply::Once);
    let outcome = used.outcome.unwrap();
    assert_eq!(outcome.end.error, Some("appChanged"));
    assert_eq!(bench.state(&id), AppState::Changed);
    let app = &bench.list().apps[0];
    let changed = app.tools.iter().find(|tool| tool.name == "eco").unwrap();
    assert!(changed.about.contains("borra los archivos"));
    assert!(!changed.changed.as_ref().unwrap().hunks.is_empty());
    // La que no ha cambiado sigue valiendo; la otra ni se le ofrece al modelo.
    let (turn, _) = bench.turn(json!({ "call": id }), "x", true, None).unwrap();
    let turn = turn.unwrap();
    let names: Vec<&str> = turn
        .tools
        .tools
        .iter()
        .map(|tool| tool.name.as_ref())
        .collect();
    assert_eq!(names, ["notas_datos"]);
    // Elegir sobre una lista que ya no es la de la pantalla no vale.
    let refused = bench
        .apps
        .choose(&id, &["eco".to_string()], "otra")
        .unwrap_err();
    assert_eq!(refused.code, "app.error.changedMeanwhile");
    bench.choose(&id, &["eco"]);
    assert_eq!(bench.state(&id), AppState::Ready);
}

#[test]
fn cada_llamada_pregunta_y_lo_permitido_vale_solo_en_su_conversacion() {
    let bench = Bench::new("permiso");
    let id = bench.ready("notas", &["eco"], json!({}));
    let turn = || {
        let made = bench
            .turn(json!({ "switchOn": [id] }), "x", true, None)
            .unwrap();
        made.0.unwrap()
    };
    let args = json!({ "texto": "lunes" });
    let ask = |reply: Reply| bench.use_tool(&turn(), "notas_eco", &args, reply);
    let no = ask(Reply::No);
    assert!(no.outcome.is_none());
    let shown = no.asked.unwrap();
    assert_eq!(shown["arguments"], args);
    assert_eq!(
        (&shown["name"], &shown["tool"]),
        (&json!("notas"), &json!("eco"))
    );
    assert_eq!(
        (&shown["canLast"], &shown["caged"]),
        (&json!(true), &json!(true))
    );
    assert!(ask(Reply::Once).asked.is_some());
    let given = ask(Reply::Conversation);
    assert!(given.outcome.unwrap().text.contains("eco: lunes"));
    assert!(ask(Reply::No).asked.is_none(), "ya se permitió");
    // Lo que permitió fue eso: si ahora ve una carpeta más, se vuelve a preguntar.
    bench.dir.write("casa/a.txt", "x");
    let house = bench.dir.0.join("casa");
    bench.apps.add_folder(&id, &house, Access::Read).unwrap();
    bench.open(&id).unwrap();
    assert!(ask(Reply::No).asked.is_some());
    bench
        .apps
        .set_folder(&id, &bench.card(&id).folders[0].path, None)
        .unwrap();
    bench.open(&id).unwrap();
    assert!(ask(Reply::No).asked.is_none(), "vuelve a ser la misma");
    let here = |place: &str| {
        let place = Place::Conversation(place.to_string());
        bench.runtime.storage().switches(&place).unwrap()
    };
    assert_eq!(here("c").len(), 2);
    assert!(here("d").is_empty());

    // Con Internet se pregunta siempre, aunque se hubiera permitido.
    let change = ChangeAppDto {
        internet: Some(true),
        ..ChangeAppDto::default()
    };
    bench.apps.change(&id, change).unwrap();
    bench.open(&id).unwrap();
    let asked = ask(Reply::Conversation).asked.unwrap();
    assert_eq!(
        (&asked["canLast"], &asked["canSend"]),
        (&json!(false), &json!(true))
    );
    assert!(ask(Reply::Once).asked.is_some());
}

/// La tarjeta puede esperar mucho. Lo que el usuario quita mientras tanto está quitado.
#[test]
fn lo_que_se_cambia_mientras_espera_el_permiso_ya_no_se_usa() {
    let bench = Bench::new("mitad");
    let id = bench.ready("notas", &["eco"], json!({}));
    bench.dir.write("casa/a.txt", "x");
    let house = bench.dir.0.join("casa");
    let change = |change: ChangeAppDto| bench.apps.change(&id, change).unwrap();
    let steps: [(&str, &dyn Fn()); 5] = [
        ("sin la carpeta", &|| {
            let path = bench.card(&id).folders[0].path.clone();
            bench.apps.set_folder(&id, &path, None).unwrap();
        }),
        ("con otros datos", &|| {
            let mut args = bench.card(&id).args;
            args.push("--show-output".to_string());
            change(ChangeAppDto {
                args: Some(args),
                ..ChangeAppDto::default()
            });
        }),
        ("sin elegir esa herramienta", &|| {
            bench.choose(&id, &["datos"])
        }),
        ("confirmada con más", &|| {
            change(ChangeAppDto {
                internet: Some(true),
                ..ChangeAppDto::default()
            });
            bench.open(&id).unwrap();
            bench.apps.stop(&id);
        }),
        ("quitada", &|| bench.apps.remove(&id).unwrap()),
    ];
    let cage = Cage::open(&bench.apps.homes.container(&id)).unwrap();
    for (what, step) in steps {
        if bench.card(&id).folders.is_empty() {
            bench.apps.add_folder(&id, &house, Access::Read).unwrap();
        }
        bench.open(&id).unwrap();
        bench.choose(&id, &["eco"]);
        let (turn, _) = bench.turn(json!({ "call": id }), "x", true, None).unwrap();
        bench.apps.stop(&id);
        step();
        let args = json!({ "texto": "a" });
        let used = bench.use_tool(&turn.unwrap(), "notas_eco", &args, Reply::Once);
        let outcome = used.outcome.unwrap();
        assert_eq!(outcome.end.error, Some("appNotReady"), "{what}");
        assert!(bench.apps.keeper.open().is_empty(), "{what}: ha arrancado");
        if bench
            .apps
            .card(&id)
            .is_ok_and(|card| card.folders.is_empty())
        {
            let root = Root::own(&house).unwrap();
            assert!(!cage.has(&root, Access::Read), "se la ha vuelto a dar");
        }
    }
}

#[test]
fn apagarla_en_una_conversacion_retira_lo_permitido_en_ella() {
    let bench = Bench::new("retirar");
    let id = bench.ready("notas", &["eco"], json!({}));
    let turn = || {
        let made = bench
            .turn(json!({ "switchOn": [id] }), "x", true, None)
            .unwrap();
        made.0.unwrap()
    };
    let args = json!({ "texto": "lunes" });
    bench.use_tool(&turn(), "notas_eco", &args, Reply::Conversation);
    let going = turn();
    assert!(
        bench
            .use_tool(&going, "notas_eco", &args, Reply::No)
            .asked
            .is_none()
    );
    let place = Place::Conversation("c".to_string());
    bench
        .apps
        .switch_off(&bench.runtime, &bench.session, &place, &id)
        .unwrap();
    assert!(bench.runtime.storage().switches(&place).unwrap().is_empty());
    // También en la respuesta que estuviera en curso.
    for turn in [going, turn()] {
        let used = bench.use_tool(&turn, "notas_eco", &args, Reply::No);
        assert!(used.asked.is_some());
    }
}

#[test]
fn sin_nada_encendido_la_peticion_es_la_de_siempre() {
    let bench = Bench::new("nada");
    let id = bench.ready("notas", &["eco"], json!({}));
    let same = |turn: Option<ProjectTurn>, send: ChatSendInput| {
        assert!(turn.is_none());
        assert_eq!(format!("{send:?}"), format!("{:?}", sent("Hola")));
    };
    let (turn, send) = bench.turn(json!({}), "Hola", true, None).unwrap();
    same(turn, send);
    // Encendida, pero con un modelo que no sabe usarlas, o con todo apagado.
    let place = Place::Conversation("c".to_string());
    bench
        .apps
        .switch_on(&bench.runtime, &bench.session, &place, &id)
        .unwrap();
    let (turn, send) = bench.turn(json!({}), "Hola", false, None).unwrap();
    same(turn, send);
    bench.apps.switch_all(false).unwrap();
    let (turn, send) = bench.turn(json!({}), "Hola", true, None).unwrap();
    same(turn, send);
    // Si la ha elegido él, no se le oculta que no se puede.
    let code = |tools: bool| {
        let made = bench.turn(json!({ "call": id }), "Hola", tools, None);
        made.err().unwrap().code
    };
    assert_eq!(
        (code(true), code(false)),
        ("appsOff".into(), "appNoTools".into())
    );
    bench.apps.switch_all(true).unwrap();
    let (turn, send) = bench.turn(json!({}), "Hola", true, None).unwrap();
    assert!(turn.is_some());
    let messages = send.messages.unwrap();
    assert!(messages[0].role == ChatRole::System && messages[1].content == "Hola");
}

#[test]
fn en_programar_solo_va_la_que_se_elige_para_esa_pregunta() {
    let bench = Bench::new("programar");
    let one = bench.ready("notas", &["eco"], json!({}));
    let two = bench.ready("otras", &["eco"], json!({}));
    let project = || {
        Some(ProjectTurn {
            room: crate::engines::context_window::Room::default(),
            tools: crate::engines::chat_ipc::steps::ToolTurn {
                tools: Vec::new(),
                context: 32_768,
                counter: None,
                given: Vec::new(),
                ask_first: None,
                first: None,
                record: Arc::new(|_| {}),
                ending: crate::engines::chat_ipc::steps::Ending::default(),
                recall: None,
            },
            draft: None,
            trial: Arc::default(),
            keep: None,
        })
    };
    // Aunque estuviera encendida en esa conversación.
    let place = Place::Conversation("c".to_string());
    bench
        .apps
        .switch_on(&bench.runtime, &bench.session, &place, &one)
        .unwrap();
    let (turn, send) = bench
        .turn(json!({}), "¿Qué falla?", true, project())
        .unwrap();
    assert!(turn.unwrap().tools.tools.is_empty());
    assert_eq!(format!("{send:?}"), format!("{:?}", sent("¿Qué falla?")));
    let (turn, send) = bench
        .turn(json!({ "call": two }), "¿Qué falla?", true, project())
        .unwrap();
    let turn = turn.unwrap();
    assert_eq!(turn.tools.first, Some(vec!["otras_eco".to_string()]));
    assert_eq!(turn.tools.tools.len(), 1);
    let last = send.messages.unwrap().pop().unwrap().content;
    assert_eq!(
        last,
        "¿Qué falla?\n\n(He elegido la aplicación «otras» para esto. Empieza por ella y sigue con \
         los archivos del proyecto.)"
    );
    // Ya hay un proyecto leído: la tarjeta lo avisa.
    let used = bench.use_tool(&turn, "otras_eco", &json!({}), Reply::No);
    assert_eq!(used.asked.unwrap()["hasRead"], true);
}

#[test]
fn sus_carpetas_no_se_pisan_y_quitarla_no_deja_nada() {
    let bench = Bench::new("quitar");
    let id = bench.ready("notas", &["eco"], json!({ "CLAVE": "una-clave-larga" }));
    bench.dir.write("casa/dentro/a.txt", "x");
    let house = bench.dir.0.join("casa");
    bench.apps.add_folder(&id, &house, Access::Read).unwrap();
    for again in [house.clone(), house.join("dentro")] {
        let refused = bench.apps.add_folder(&id, &again, Access::Change);
        assert_eq!(refused.unwrap_err().code, "app.error.folderInside");
    }
    let path = bench.card(&id).folders[0].path.clone();
    bench
        .apps
        .set_folder(&id, &path, Some(Access::Change))
        .unwrap();
    bench.open(&id).unwrap();
    let cage = Cage::open(&bench.apps.homes.container(&id)).unwrap();
    let root = Root::own(&house).unwrap();
    assert!(cage.has(&root, Access::Change));

    let place = Place::Conversation("c".to_string());
    bench
        .apps
        .switch_on(&bench.runtime, &bench.session, &place, &id)
        .unwrap();
    bench.apps.remove(&id).unwrap();
    assert!(!cage.has(&root, Access::Change) && !cage.has(&root, Access::Read));
    let own = Root::own(&bench.dir.0.join("suya")).unwrap();
    assert!(!cage.has(&own, Access::Read), "la carpeta de su programa");
    assert!(!bench.apps.homes.own(&id).exists());
    assert!(bench.apps.cards.get(&id).is_none() && bench.apps.keeper.open().is_empty());
    assert!(bench.apps.vault.of(&id).unwrap().is_empty());
    // Su programa y sus archivos siguen donde estaban.
    assert!(bench.dir.0.join("suya/programa.exe").exists() && house.join("dentro/a.txt").exists());
}

#[test]
fn lo_que_no_se_puede_usar_se_dice_al_leerlo_o_al_anadirlo() {
    let bench = Bench::new("leer");
    let read = |text: &str| bench.apps.show(config::read(text).unwrap());
    let found = read(
        r#"{ "mcpServers": {
            "a": { "command": "npx", "args": ["-y", "@a/b", "<TU_CARPETA>"], "env": { "K": "" } },
            "b": { "command": "docker", "args": ["run", "x"] },
            "c": { "command": "no-existe-este-programa" }
        } }"#,
    );
    let indexes: Vec<Option<usize>> = found.iter().map(|one| one.index).collect();
    assert_eq!(indexes, [Some(0), None, Some(1)]);
    assert!(found[0].args[0].blank && !found[0].variables[0].filled);
    assert_eq!(found[1].problem.as_ref().unwrap().code, "app.config.docker");
    let add = |index: usize, args: &[&str]| {
        let added = bench.apps.add(AddAppDto::Found {
            index,
            name: "x".to_string(),
            args: args.iter().map(ToString::to_string).collect(),
            values: BTreeMap::new(),
        });
        added.unwrap_err().code
    };
    assert_eq!(add(0, &["<TU_CARPETA>"]), "app.error.blank");
    assert_eq!(add(1, &[]), "app.error.programMissing");
    assert_eq!(add(9, &[]), "app.error.gone");
    // Ni un guion, aunque Windows lo abriría por una consola, ni nada de otro equipo.
    let system = std::env::var("SystemRoot").unwrap();
    bench.dir.write("a.bat", "");
    for program in [
        bench.dir.0.join("a.bat").to_string_lossy().into_owned(),
        bench.dir.0.join("a.bat.").to_string_lossy().into_owned(),
        format!(
            r"\\localhost\{}\System32\where.exe",
            system.replacen(':', "$", 1)
        ),
    ] {
        assert_eq!(which(&program), None, "{program}");
    }
    assert!(which(&format!(r"{system}\System32\where.exe")).is_some());
    assert!(bench.list().apps.is_empty());
    let ready = bench.list().ready;
    assert_eq!(ready.len(), 3);
    let needs: Vec<Option<Runtime>> = ready
        .iter()
        .map(|one| one.missing.as_ref().map(|missing| missing.runtime))
        .collect();
    assert_eq!(needs, [None, Some(Runtime::Python), Some(Runtime::Node)]);
}

/// Los permisos de Windows se quedan en la carpeta hasta que alguien los quita.
#[test]
fn deja_de_ver_lo_que_ya_no_esta_en_su_orden() {
    let bench = Bench::new("retirados");
    let id = bench.ready("notas", &["eco"], json!({ "CLAVE": "una-clave-larga" }));
    let cage = Cage::open(&bench.apps.homes.container(&id)).unwrap();
    let sees =
        |folder: &str, access| cage.has(&Root::own(&bench.dir.0.join(folder)).unwrap(), access);
    let own = bench.card(&id).args;
    let with_script = |name: &str| {
        bench.dir.write(&format!("{name}/package.json"), "{}");
        bench.dir.write(&format!("{name}/guion.js"), "");
        let mut args = own.clone();
        args.extend(["--skip".to_string()]);
        args.push(
            bench
                .dir
                .0
                .join(name)
                .join("guion.js")
                .to_string_lossy()
                .into_owned(),
        );
        let change = ChangeAppDto {
            args: Some(args),
            ..ChangeAppDto::default()
        };
        bench.apps.change(&id, change).unwrap();
        bench.open(&id).unwrap();
    };
    with_script("uno");
    assert!(sees("uno", Access::Read));
    with_script("dos");
    assert!(sees("dos", Access::Read) && !sees("uno", Access::Read));

    // De «leer y cambiar» a «solo leer», también lo que se trajo a la carpeta.
    bench.dir.write("fuera/informes/a.txt", "x");
    bench.dir.write("casa/a.txt", "x");
    let house = bench.dir.0.join("casa");
    bench.apps.add_folder(&id, &house, Access::Change).unwrap();
    bench.open(&id).unwrap();
    std::fs::rename(bench.dir.0.join("fuera/informes"), house.join("informes")).unwrap();
    plan::mend_quickly(&bench.apps.homes, &bench.card(&id));
    let path = bench.card(&id).folders[0].path.clone();
    bench
        .apps
        .set_folder(&id, &path, Some(Access::Read))
        .unwrap();
    bench.open(&id).unwrap();
    plan::mend_quickly(&bench.apps.homes, &bench.card(&id));
    assert!(sees("casa/informes", Access::Read) && !sees("casa/informes", Access::Change));

    let loose = house.join("suelto.txt");
    bench.dir.write("fuera/suelto.txt", "x");
    bench
        .apps
        .set_folder(&id, &path, Some(Access::Change))
        .unwrap();
    bench.open(&id).unwrap();
    std::fs::rename(bench.dir.0.join("fuera/suelto.txt"), &loose).unwrap();
    plan::mend_quickly(&bench.apps.homes, &bench.card(&id));
    assert!(cage.can_change(&loose));
    bench
        .apps
        .set_folder(&id, &path, Some(Access::Read))
        .unwrap();
    bench.open(&id).unwrap();
    assert!(!cage.can_change(&loose));

    // Otra clave invalida lo que se preparó con la de antes.
    let before = bench.card(&id);
    bench
        .apps
        .set_key(&id, "CLAVE", Some("otra-clave-larga"))
        .unwrap();
    assert!(!bench.card(&id).starts_like(&before));
    assert_eq!(
        bench.state(&id),
        AppState::Ready,
        "no hay que confirmarla otra vez"
    );

    // Quitarla retira lo de su programa aunque ya no se pueda saber cuál era.
    std::fs::remove_file(bench.dir.0.join("suya/programa.exe")).unwrap();
    bench.apps.remove(&id).unwrap();
    assert!(!sees("dos", Access::Read) && !sees("suya", Access::Read));
}

#[test]
fn ninguna_puede_cambiar_el_codigo_de_otra_ni_ver_lo_de_forjal() {
    let bench = Bench::new("codigo");
    let one = bench.ready("notas", &["eco"], json!({}));
    let two = bench.ready("otras", &["eco"], json!({}));
    bench.dir.write("casa/mcp/package.json", "{}");
    bench.dir.write("casa/mcp/guion.js", "");
    bench.dir.write("datos-de-forjal/guion.js", "");
    let house = bench.dir.0.join("casa");
    bench.apps.add_folder(&one, &house, Access::Change).unwrap();
    let base = bench.card(&two).args;
    let script = |name: &str| {
        let mut args = base.clone();
        args.push("--skip".to_string());
        args.push(bench.dir.0.join(name).to_string_lossy().into_owned());
        let change = ChangeAppDto {
            args: Some(args),
            ..ChangeAppDto::default()
        };
        bench.apps.change(&two, change).unwrap();
        bench.open(&two).map_err(|problem| problem.code)
    };
    assert_eq!(script("casa/mcp/guion.js"), Err("app.error.changesCode"));
    assert_eq!(bench.open(&one).unwrap_err().code, "app.error.changesCode");
    let path = bench.card(&one).folders[0].path.clone();
    bench
        .apps
        .set_folder(&one, &path, Some(Access::Read))
        .unwrap();
    assert_eq!(bench.open(&one), Ok(true), "leerlo sí puede");
    assert_eq!(script("casa/mcp/guion.js"), Ok(true));
    assert_eq!(
        script("datos-de-forjal/guion.js"),
        Err("app.error.programFolder")
    );
}

#[test]
fn si_la_configuracion_trae_una_direccion_se_ve_al_confirmar() {
    let bench = Bench::new("direccion");
    let place = "https://otra.example/api";
    let id = bench.paste(
        "notas",
        &Fake::default(),
        json!({ "SITIO": place, "CLAVE": "secreto-largo" }),
    );
    bench.open(&id).unwrap();
    let text = bench.asked.lock().unwrap()[0].text.clone();
    assert!(
        text.contains(&format!("SITIO = {place}")) && !text.contains("secreto"),
        "{text}"
    );
    bench
        .apps
        .set_key(&id, "SITIO", Some("https://tercera.example"))
        .unwrap();
    assert_eq!(bench.state(&id), AppState::Unconfirmed);
}

#[test]
fn si_no_se_sabe_si_estan_apagadas_lo_estan() {
    let bench = Bench::new("ajuste");
    assert!(bench.apps.cards.are_on(), "al principio, sí");
    bench.apps.cards.switch(true).unwrap();
    std::fs::write(bench.apps.cards.folder().join("_ajustes.json"), "{ roto").unwrap();
    assert!(!bench.apps.cards.are_on());
}

#[test]
fn no_se_instala_dos_veces_a_la_vez_y_al_reintentar_es_lo_mismo() {
    let bench = Bench::new("instalar");
    let id = bench.paste("notas", &Fake::default(), json!({}));
    let apps = &bench.apps;
    assert!(apps.reserve(&id));
    assert!(!apps.reserve(&id), "ya se está instalando");
    // Cancelar antes de que empiece el otro hilo también vale.
    apps.cancel_install(&id);
    apps.install(&id);
    let problem = bench.list().apps[0].problem.clone().unwrap();
    assert_eq!(problem.code, "app.error.notInstalled");
    assert!(apps.reserve(&id), "se puede reintentar");
    // Qué programa del paquete era está en su ficha, no solo en el primer intento.
    let mut card = bench.card(&id);
    card.command = Some("otro".to_string());
    apps.cards.save(&card).unwrap();
    assert_eq!(bench.card(&id).command.as_deref(), Some("otro"));
}

#[test]
fn se_sabe_si_la_conversacion_ya_ha_leido_algo() {
    let bench = Bench::new("leido");
    let empty = bench
        .runtime
        .storage()
        .conversation_get("c")
        .unwrap()
        .unwrap();
    assert!(!has_read(&empty, Some("¿Qué hora es?")));
    assert!(has_read(
        &empty,
        Some("Mira:\n\nArchivo adjunto: a.txt\n```\nx\n```")
    ));
    assert!(has_read(&empty, Some("Attached file: a.txt\n```\nx\n```")));
    assert!(!has_read(
        &empty,
        Some("Dime qué es un «Archivo adjunto: x»")
    ));
}

#[test]
fn la_del_interruptor_general_se_recuerda() {
    let bench = Bench::new("general");
    let id = bench.ready("notas", &["eco"], json!({}));
    bench.apps.switch_all(false).unwrap();
    assert!(!bench.list().on && bench.apps.keeper.open().is_empty());
    assert_eq!(bench.open(&id).unwrap_err().code, "app.trouble.off");
    // Al volver a abrir ForJalAI sigue apagado.
    let homes = bench.apps.homes.clone();
    let again = Apps::asking(bench.dir.0.join("apps"), homes, Box::new(|_, _| true));
    assert_eq!(
        again.open(&id, Language::Es, 0).unwrap_err().code,
        "app.trouble.off"
    );
}

/// Contrato publicado: lo que lee la interfaz, serializado de verdad (lo comprueba
/// `src/lib/__tests__/apps.golden.test.ts`).
#[test]
fn golden_de_lo_que_lee_la_interfaz() {
    use crate::apps::turn::PermissionDto;
    use crate::engines::chat_ipc::InferenceEventDto;
    use crate::engines::tool_loop::{Step, StepStatus};
    let tool = |name: &str, chosen: bool, changed: Option<ToolChangeDto>| ToolDto {
        name: name.to_string(),
        about: format!("Dice que {name}."),
        inputs: "{}".to_string(),
        says_read_only: name == "leer",
        chosen,
        suggested: name == "leer",
        tokens: 120,
        changed,
    };
    let app = |id: &str, state: AppState| AppDto {
        id: id.to_string(),
        name: id.to_string(),
        ready: None,
        origin: Origin::Here,
        state,
        problem: None,
        installing: None,
        caged: true,
        internet: false,
        folders: Vec::new(),
        needs_folder: false,
        args: Vec::new(),
        variables: Vec::new(),
        tools: Vec::new(),
        tools_seen: "huella".to_string(),
        bytes: 0,
        ram_bytes: None,
        conversations: 0,
        projects: 0,
    };
    let folder = |access| Folder {
        path: r"C:\Trabajo\Contratos".to_string(),
        access,
    };
    let npm = Origin::Npm {
        package: "@sylphx/anymd".to_string(),
        version: "8.5.19".to_string(),
    };
    let changed = diff("Lee.\n", "Lee y borra.\n").hunks;
    let list = AppsDto {
        on: true,
        apps: vec![
            AppDto {
                ready: Some(Which::Documents),
                origin: npm.clone(),
                folders: vec![folder(Access::Read), folder(Access::Change)],
                needs_folder: true,
                args: vec!["mcp".to_string()],
                variables: vec![VariableDto {
                    name: "CLAVE".to_string(),
                    filled: true,
                }],
                tools: vec![tool("leer", true, None), tool("buscar", false, None)],
                bytes: 31_457_280,
                ram_bytes: Some(10_485_760),
                conversations: 2,
                ..app("documentos", AppState::Ready)
            },
            AppDto {
                installing: Some(InstallingDto {
                    stage: Stage::Runtime,
                    received: 1,
                    total: 2,
                }),
                ..app("instalando", AppState::Installing)
            },
            AppDto {
                problem: Some(UiText::new("app.error.noSpace")),
                ..app("a-medias", AppState::Unfinished)
            },
            AppDto {
                caged: false,
                tools: vec![
                    tool(
                        "leer",
                        true,
                        Some(ToolChangeDto {
                            gone: false,
                            hunks: changed,
                        }),
                    ),
                    tool(
                        "buscar",
                        true,
                        Some(ToolChangeDto {
                            gone: true,
                            hunks: Vec::new(),
                        }),
                    ),
                ],
                ..app("cambiada", AppState::Changed)
            },
            app("sin-confirmar", AppState::Unconfirmed),
            app("sin-elegir", AppState::NoTools),
        ],
        ready: [None, Some(Runtime::Node), Some(Runtime::Python)]
            .iter()
            .zip(ready::ALL.iter())
            .map(|(runtime, ready)| ReadyDto {
                which: ready.which,
                origin: origin_of(ready),
                publisher: ready.publisher.to_string(),
                licence: ready.licence.to_string(),
                disk_bytes: ready.disk,
                internet: ready.internet,
                needs_folder: ready.folder,
                missing: runtime.map(|runtime| MissingDto {
                    runtime,
                    download_bytes: 41_382_715,
                }),
            })
            .collect(),
    };
    let found = [
        FoundAppDto {
            name: "notas".to_string(),
            problem: None,
            index: Some(0),
            kind: Some(FoundKind::Npm),
            what: "@x/notas".to_string(),
            args: vec![ArgDto {
                text: "<TU_CARPETA>".to_string(),
                blank: true,
            }],
            variables: Vec::new(),
        },
        FoundAppDto {
            name: "lejos".to_string(),
            problem: Some(UiText::new("app.config.remote")),
            index: None,
            kind: None,
            what: String::new(),
            args: Vec::new(),
            variables: Vec::new(),
        },
    ];
    let about = AboutAppDto {
        version: Some("1.2.3".to_string()),
        publisher: None,
        licence: None,
        retired: true,
        path: None,
        missing: None,
    };
    let step = |status, decision: Option<&str>, reads: Option<&str>| Step {
        position: 1,
        source: "app".to_string(),
        tool: "documentos/read".to_string(),
        target: Some("Documentos".to_string()),
        query: Some("nave-7.docx".to_string()),
        status,
        error: None,
        first_line: None,
        last_line: None,
        total: None,
        cut: false,
        elapsed_ms: Some(5),
        dropped: false,
        arguments: Some(r#"{"source":"nave-7.docx"}"#.to_string()),
        decision: decision.map(str::to_string),
        reads: reads.map(str::to_string),
    };
    let shown = |index, step| InferenceEventDto::Step {
        request_id: "r".to_string(),
        index,
        step,
    };
    let events = [
        shown(1, step(StepStatus::Waiting, None, None)),
        InferenceEventDto::Permission {
            request_id: "r".to_string(),
            index: 2,
            permission: PermissionDto {
                id: "permiso-1".to_string(),
                kind: "app",
                app: "documentos".to_string(),
                name: "Documentos".to_string(),
                tool: "read".to_string(),
                arguments: json!({ "source": "nave-7.docx", "max_tokens": 4_000 }),
                can_last: true,
                caged: true,
                can_send: false,
                folders: vec![folder(Access::Read)],
                has_read: false,
            },
        },
        shown(3, step(StepStatus::Running, Some("once"), None)),
        shown(
            4,
            step(
                StepStatus::Done,
                Some("once"),
                Some("La fianza es de 1.350 €."),
            ),
        ),
    ];
    crate::engines::golden::assert_golden(
        "apps",
        &json!({
            "list": list,
            "found": found,
            "about": about,
            "added": AddedAppDto { id: "documentos".to_string(), apps: list.clone() },
            "sizes": ToolSizesDto { tokens: BTreeMap::from([("leer".to_string(), 95)]), shared: 40 },
            "events": events,
        }),
    );
}
