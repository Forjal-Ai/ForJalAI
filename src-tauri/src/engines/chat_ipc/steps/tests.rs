//! El bucle, contra el motor de pruebas y con el manager de producción.

use std::sync::Mutex;
use std::time::Duration;

use super::super::{ChatEventSink, InferenceManager, SinkClosed};
use super::*;
use crate::storage::{ChangeState, StoredChange};
use crate::turns::engine::{EngineScenario, ExperimentalEngine, Reply};

/// Que conteste sin herramientas, y que el motor no le diga nada más. llama.cpp 1.3.0 añade por su
/// cuenta una frase en inglés a la última pregunta, y lo leído después habría que releerlo.
fn without_tools(request: &Value) -> bool {
    request["tool_choice"] == "none" && request["prompt_hints"] == false
}

#[derive(Default)]
struct Seen(Mutex<Vec<InferenceEventDto>>);

impl ChatEventSink for Seen {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        self.0.lock().unwrap().push(event.clone());
        Ok(())
    }
}

impl Seen {
    fn all(&self) -> Vec<InferenceEventDto> {
        self.0.lock().unwrap().clone()
    }
    fn end(&self) -> Option<InferenceEventDto> {
        self.all().into_iter().find(|event| {
            matches!(
                event,
                InferenceEventDto::Completed { .. }
                    | InferenceEventDto::Cancelled { .. }
                    | InferenceEventDto::Failed { .. }
                    | InferenceEventDto::Disconnected { .. }
            )
        })
    }
    fn steps(&self) -> Vec<Step> {
        self.all()
            .into_iter()
            .filter_map(|event| match event {
                InferenceEventDto::Step { step, .. } => Some(step),
                _ => None,
            })
            .collect()
    }
    fn text(&self) -> String {
        self.all()
            .into_iter()
            .filter_map(|event| match event {
                InferenceEventDto::Delta { text, .. } => text,
                _ => None,
            })
            .collect()
    }
    fn reason(&self) -> Option<String> {
        self.all().into_iter().find_map(|event| match event {
            InferenceEventDto::Finish { reason, .. } => Some(reason),
            _ => None,
        })
    }
}

/// Una herramienta de mentira: devuelve `size` letras y tarda lo que se le diga.
fn echo(size: usize, wait: Duration) -> Tool {
    Tool {
        source: "project",
        name: "read_lines".into(),
        label: None,
        writes: None,
        definition: json!({ "type": "function", "function": { "name": "read_lines" } }),
        aim: Box::new(|args| Aim {
            target: Aim::shown(args.get("path")),
            query: None,
        }),
        asks: None,
        progress: None,
        run: Box::new(move |args, cancel| {
            let started = Instant::now();
            while started.elapsed() < wait && !cancel.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let path = args.get("path").and_then(Value::as_str).unwrap_or("?");
            let failed = path == "falla";
            ToolOutcome {
                text: format!("{path}:{}", "z".repeat(size)),
                brief: format!("leído {path}"),
                end: StepEnd {
                    error: failed.then_some("notFound"),
                    first_line: Some(1),
                    last_line: Some(400),
                    total: Some(400),
                    ..StepEnd::default()
                },
                changes: Vec::new(),
                adds: None,
                reads: None,
            }
        }),
    }
}

/// Carga una habilidad de mentira: su texto va a las instrucciones.
fn loader() -> Tool {
    Tool {
        source: "skill",
        name: "activate_skill".into(),
        run: Box::new(|args, _| {
            let name = args["name"].as_str().unwrap_or_default();
            ToolOutcome {
                text: "Cargada.".to_string(),
                brief: format!("cargada {name}"),
                end: StepEnd::default(),
                changes: Vec::new(),
                adds: Some(format!("Sigue {name}.")),
                reads: None,
            }
        }),
        ..echo(1, NOW)
    }
}

pub(in crate::engines::chat_ipc) struct Run {
    pub engine: ExperimentalEngine,
    seen: Arc<Seen>,
    saved: Arc<Mutex<Vec<Step>>>,
    manager: Arc<InferenceManager>,
    request_id: String,
}

fn start(replies: Vec<Reply>, tool: Tool, context: u64) -> Run {
    start_with(replies, tool, context, None, None)
}

/// Con instrucciones, y preguntando algo antes.
fn start_with(
    replies: Vec<Reply>,
    tool: Tool,
    context: u64,
    system: Option<&str>,
    ask_first: Option<AskFirst>,
) -> Run {
    let ending = Ending::default();
    start_all(
        replies,
        vec![tool],
        context,
        system,
        ask_first,
        None,
        ending,
    )
}

/// Con varias herramientas y, si el usuario ha elegido una aplicación, las suyas.
fn start_all(
    replies: Vec<Reply>,
    tools: Vec<Tool>,
    context: u64,
    system: Option<&str>,
    ask_first: Option<AskFirst>,
    first: Option<Vec<String>>,
    ending: Ending,
) -> Run {
    let turn = ToolTurn {
        tools,
        context,
        counter: None,
        given: Vec::new(),
        ask_first,
        first,
        record: Arc::new(|_| {}),
        ending,
        recall: None,
    };
    let messages = system
        .map(|system| (ChatRole::System, system.to_string()))
        .into_iter()
        .chain([(ChatRole::User, "¿por qué?".to_string())])
        .collect();
    start_turn(replies, turn, messages, None)
}

/// Ese turno, con esa conversación y lo que haya que resumir antes.
pub(in crate::engines::chat_ipc) fn start_turn(
    replies: Vec<Reply>,
    turn: ToolTurn,
    messages: Vec<(ChatRole, String)>,
    compaction: Option<compact::Job>,
) -> Run {
    let engine = ExperimentalEngine::spawn(EngineScenario::Script(replies));
    let seen = Arc::new(Seen::default());
    let saved: Arc<Mutex<Vec<Step>>> = Arc::default();
    let manager = Arc::new(InferenceManager::new());
    let record = Arc::clone(&saved);
    let ticket = manager.reserve_admission(1, false).unwrap();
    let ack = ticket
        .commit_with(
            "perfil",
            engine.port(),
            ChatRequest {
                model: "m".to_string(),
                messages: messages
                    .into_iter()
                    .map(|(role, content)| ChatMessage::new(role, content))
                    .collect(),
                temperature: None,
                max_tokens: None,
                thinking: None,
            },
            true,
            Arc::clone(&seen) as Arc<dyn ChatEventSink>,
            crate::engines::chat_ipc::Extra {
                tools: Some(ToolTurn {
                    counter: Some(Counter {
                        port: engine.port(),
                        text_only: false,
                    }),
                    record: Arc::new(move |step| record.lock().unwrap().push(step.clone())),
                    ..turn
                }),
                compaction,
                memory: None,
            },
        )
        .unwrap();
    Run {
        engine,
        seen,
        saved,
        manager,
        request_id: ack.request_id,
    }
}

impl Run {
    fn wait(&self) -> InferenceEventDto {
        for _ in 0..2_000 {
            if let Some(end) = self.seen.end() {
                return end;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("el turno no acaba: {:?}", self.seen.all());
    }
    pub fn completed(&self) {
        let end = self.wait();
        assert!(
            matches!(end, InferenceEventDto::Completed { .. }),
            "{end:?}"
        );
    }
    pub fn messages(&self, request: usize) -> Vec<Value> {
        self.engine.chat_requests()[request]["messages"]
            .as_array()
            .unwrap()
            .clone()
    }
}

fn read(path: &str) -> Reply {
    Reply::call("read_lines", json!({ "path": path }))
}

const ROOMY: u64 = 32_768;
const NOW: Duration = Duration::ZERO;

#[test]
fn pide_recibe_y_contesta_en_el_mismo_turno() {
    let run = start(
        vec![read("a.ts"), Reply::Say("Es eso.")],
        echo(3, NOW),
        ROOMY,
    );
    run.completed();
    assert_eq!(run.seen.text(), "Es eso.");

    // Lo que viaja: las herramientas siempre, y en la segunda petición lo que
    // pidió, con lo que pensó, y el resultado.
    let requests = run.engine.chat_requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(request["tools"].as_array().unwrap().len(), 1);
        assert_eq!(request["parallel_tool_calls"], false);
        assert_eq!(request["return_progress"], true);
        assert!(request.get("tool_choice").is_none());
        assert!(request.get("prompt_hints").is_none());
    }
    let messages = run.messages(1);
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[1]["reasoning_content"], "pienso");
    assert_eq!(
        messages[1]["tool_calls"][0]["function"]["name"],
        "read_lines"
    );
    assert_eq!(
        messages[1]["tool_calls"][0]["function"]["arguments"],
        "{\"path\":\"a.ts\"}"
    );
    assert_eq!(messages[2]["role"], "tool");
    assert_eq!(
        messages[2]["tool_call_id"],
        messages[1]["tool_calls"][0]["id"]
    );
    assert_eq!(messages[2]["content"], "a.ts:zzz");

    // Se ve al empezar y al acabar, y se guarda ya acabado.
    let shown = run.seen.steps();
    let states: Vec<StepStatus> = shown.iter().map(|step| step.status).collect();
    assert_eq!(states, [StepStatus::Running, StepStatus::Done]);
    assert_eq!(shown[1].target.as_deref(), Some("a.ts"));
    assert_eq!(*run.saved.lock().unwrap(), [shown[1].clone()]);
    // Nunca lo leído.
    let events = serde_json::to_string(&run.seen.all()).unwrap();
    assert!(!events.contains("zzz"));
}

/// Lo que carga va detrás de las instrucciones, que empiezan igual: así el motor
/// aprovecha lo leído, y el modelo lo sigue.
#[test]
fn lo_que_carga_se_anade_a_las_instrucciones() {
    let load = |name: &str| Reply::call("activate_skill", json!({ "name": name }));
    let replies = || vec![load("acta"), load("tarifas"), Reply::Say("ya")];
    let run = start_with(replies(), loader(), ROOMY, Some("Contesta corto."), None);
    run.completed();
    let system = |request: usize| run.messages(request)[0]["content"].clone();
    assert_eq!(system(0), "Contesta corto.");
    assert_eq!(system(1), "Contesta corto.\n\nSigue acta.");
    assert_eq!(
        system(2),
        "Contesta corto.\n\nSigue acta.\n\nSigue tarifas."
    );
    // Y que la ha cargado lo sabe: si no, la pediría otra vez.
    assert_eq!(run.messages(2)[3]["content"], "Cargada.");
    // Lo que pensaba era sin ella: con eso delante, sigue su plan y no la obedece.
    assert_eq!(run.messages(2)[2]["role"], "assistant");
    assert!(run.messages(2)[2].get("reasoning_content").is_none());

    // Sin instrucciones, son las primeras.
    let run = start(replies(), loader(), ROOMY);
    run.completed();
    let last = run.messages(2);
    assert_eq!(last[0]["role"], "system");
    assert_eq!(last[0]["content"], "Sigue acta.\n\nSigue tarifas.");
    assert_eq!(last[1]["content"], "¿por qué?");
}

fn which() -> AskFirst {
    AskFirst {
        question: "¿Cuál toca?",
        options: vec!["acta".to_string(), "abono".to_string()],
        none: "ninguna",
        tool: "activate_skill",
        argument: "name",
    }
}

#[test]
fn se_le_pregunta_antes_cual_toca_y_empieza_con_ella_ya_cargada() {
    let run = start_with(
        vec![Reply::Say(r#"{"elegida":"acta"}"#), Reply::Say("El acta.")],
        loader(),
        ROOMY,
        Some("Contesta corto."),
        Some(which()),
    );
    run.completed();
    let requests = run.engine.chat_requests();
    assert_eq!(requests.len(), 2);
    // Con las mismas herramientas, que no puede usar, y la lista cerrada.
    assert_eq!(requests[0]["tools"], requests[1]["tools"]);
    assert!(without_tools(&requests[0]));
    assert_eq!(requests[0]["max_tokens"], MAX_FIRST_TOKENS);
    let schema = &requests[0]["response_format"]["json_schema"]["schema"];
    assert_eq!(
        schema["properties"]["elegida"]["enum"],
        json!(["acta", "abono", "ninguna"])
    );
    assert_eq!(run.messages(0).last().unwrap()["content"], "¿Cuál toca?");
    // Después no queda rastro de la pregunta, y lo que contestó no se enseña.
    assert!(!requests[1].to_string().contains("¿Cuál toca?"));
    assert!(requests[1].get("response_format").is_none());
    assert_eq!(
        run.messages(1)[0]["content"],
        "Contesta corto.\n\nSigue acta."
    );
    assert_eq!(run.seen.text(), "El acta.");
    let saved = run.saved.lock().unwrap();
    assert_eq!((saved.len(), saved[0].status), (1, StepStatus::Done));
}

#[test]
fn si_no_toca_ninguna_o_contesta_otra_cosa_sigue_como_si_nada() {
    for answer in [
        r#"{"elegida":"ninguna"}"#,
        r#"{"elegida":"otra"}"#,
        "no sé",
        "",
    ] {
        let run = start_with(
            vec![Reply::Say(answer), Reply::Say("Es eso.")],
            loader(),
            ROOMY,
            None,
            Some(which()),
        );
        run.completed();
        assert_eq!(run.seen.text(), "Es eso.", "{answer:?}");
        assert!(run.saved.lock().unwrap().is_empty(), "{answer:?}");
        assert_eq!(run.messages(1).len(), 1, "{answer:?}");
    }
}

#[test]
fn las_cifras_suman_todas_las_peticiones() {
    let run = start(
        vec![read("a"), read("b"), Reply::Say("ya")],
        echo(1, NOW),
        ROOMY,
    );
    run.completed();
    let metrics: Vec<_> = run
        .seen
        .all()
        .into_iter()
        .filter_map(|event| match event {
            InferenceEventDto::Metrics { usage, timings, .. } => Some((usage, timings)),
            _ => None,
        })
        .collect();
    assert_eq!(metrics.len(), 1);
    let (usage, timings) = metrics[0].clone();
    let (usage, timings) = (usage.unwrap(), timings.unwrap());
    // Tres peticiones de 20 tokens en 500 ms; ocupa lo de la última.
    assert_eq!((usage.completion_tokens, usage.total_tokens), (60, 120));
    assert_eq!(timings.predicted_ms, Some(1_500.0));
    assert_eq!(timings.predicted_per_second, Some(40.0));
    assert_eq!(run.seen.reason().as_deref(), Some("stop"));
}

#[test]
fn un_json_partido_en_cualquier_sitio_se_junta() {
    let split = Reply::Call {
        text: "Voy a mirarlo.",
        name: "read_lines",
        arguments: "{\"path\": \"src/ñandú.ts\"}".to_string(),
        piece: 1,
    };
    let run = start(vec![split, Reply::Say("Hecho.")], echo(1, NOW), ROOMY);
    run.completed();
    assert_eq!(run.seen.steps()[1].target.as_deref(), Some("src/ñandú.ts"));
    // Lo que dice antes de mirar, en su propio párrafo.
    assert_eq!(run.seen.text(), "Voy a mirarlo.\n\nHecho.");
}

#[test]
fn un_json_roto_y_una_herramienta_que_no_existe_vuelven_como_error() {
    let broken = Reply::Call {
        text: "",
        name: "read_lines",
        arguments: "{\"path\": ".to_string(),
        piece: 4,
    };
    let unknown = Reply::call("run_command", json!({ "cmd": "del" }));
    let run = start(
        vec![broken, unknown, read("a"), Reply::Say("Corregido.")],
        echo(1, NOW),
        ROOMY,
    );
    run.completed();
    let messages = run.messages(3);
    // Lo que vuelve al modelo siempre es un JSON que se puede leer.
    assert_eq!(messages[1]["tool_calls"][0]["function"]["arguments"], "{}");
    let results: Vec<&str> = messages
        .iter()
        .filter(|message| message["role"] == "tool")
        .map(|message| message["content"].as_str().unwrap())
        .collect();
    assert!(results[0].starts_with("Error: ") && results[0].contains("JSON"));
    assert!(results[1].contains("run_command") && results[1].contains("read_lines"));
    assert_eq!(results[2], "a:z");
    let errors: Vec<Option<String>> = run
        .saved
        .lock()
        .unwrap()
        .iter()
        .map(|step| step.error.clone())
        .collect();
    assert_eq!(
        errors,
        [
            Some("badArguments".to_string()),
            Some("unknownTool".to_string()),
            None
        ]
    );
}

#[test]
fn a_la_tercera_peticion_igual_se_para_y_contesta() {
    // El motor repite la última respuesta sin fin.
    let run = start(vec![read("a")], echo(1, NOW), ROOMY);
    run.completed();
    let requests = run.engine.chat_requests();
    assert_eq!(requests.len(), 4);
    assert!(without_tools(&requests[3]));
    assert_eq!(run.seen.reason().as_deref(), Some("toolRepeat"));
    let saved = run.saved.lock().unwrap();
    assert_eq!(saved.len(), 3);
    assert_eq!(saved[2].error.as_deref(), Some("repeated"));
}

/// Se le pide de una en una; si aun así manda diez, el tope vale también dentro
/// de la misma respuesta.
#[test]
fn el_tope_vale_dentro_de_una_misma_respuesta() {
    let ten = Reply::Repeat {
        name: "read_lines",
        arguments: json!({ "path": "a" }).to_string(),
        times: 10,
    };
    let run = start(vec![ten, Reply::Say("ya")], echo(1, NOW), ROOMY);
    run.completed();
    assert_eq!(run.saved.lock().unwrap().len(), 3);
    // Cada petición que vuelve al modelo lleva su respuesta.
    let sent = run.messages(1);
    let asked = sent
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .map(Vec::len)
        .sum::<usize>();
    let answered = sent
        .iter()
        .filter(|message| message["role"] == "tool")
        .count();
    assert_eq!((asked, answered), (3, 3));
}

#[test]
fn a_los_cinco_errores_seguidos_se_para() {
    let fails = |n: i64| Reply::call("read_lines", json!({ "path": "falla", "from": n }));
    let mut replies: Vec<Reply> = (0..3).map(fails).collect();
    // Uno que va bien vuelve a empezar la cuenta.
    replies.push(read("a"));
    replies.extend((10..30).map(fails));
    let run = start(replies, echo(1, NOW), ROOMY);
    run.completed();
    assert_eq!(run.saved.lock().unwrap().len(), 9);
    assert_eq!(run.seen.reason().as_deref(), Some("toolErrors"));
}

/// A quien le cabe más se le encargan cosas más grandes.
#[test]
fn los_pasos_dependen_de_lo_que_le_cabe() {
    let steps = [4_096, 32_768, 65_536, 131_072, 1_000_000].map(max_steps);
    assert_eq!(steps, [24, 24, 48, 64, 64]);
}

#[test]
fn como_mucho_veinticuatro_pasos() {
    let replies = (0..40).map(|n| read(&n.to_string())).collect();
    let run = start(replies, echo(1, NOW), ROOMY);
    run.completed();
    assert_eq!(run.saved.lock().unwrap().len() as i64, max_steps(ROOMY));
    assert_eq!(run.seen.reason().as_deref(), Some("toolLimit"));
    let last = run.messages(24).pop().unwrap();
    assert!(
        last["content"]
            .as_str()
            .unwrap()
            .contains("No puedes usar más")
    );
}

/// Con sitio para unos 6.100 tokens y resultados de 1.300.
#[test]
fn cuando_se_llena_lo_mas_antiguo_se_queda_en_una_linea() {
    let mut replies: Vec<Reply> = (0..8).map(|n| read(&format!("f{n}"))).collect();
    replies.push(Reply::Say("ya"));
    let run = start(replies, echo(4_000, NOW), 8_192);
    run.completed();
    for (at, request) in run.engine.chat_requests().iter().enumerate() {
        let size = request.to_string().chars().count() as u64 / 3;
        assert!(size <= context_window::fits(8_192), "petición {at}: {size}");
    }
    let last = run.messages(8);
    let first = last[2]["content"].as_str().unwrap();
    assert_eq!(
        first,
        "(leído f0. Ya no cabe: vuelve a pedirlo si hace falta)"
    );
    assert!(last.last().unwrap()["content"].as_str().unwrap().len() > 4_000);
    // Se ve, y se guarda en el mismo paso.
    let dropped: Vec<i64> = run
        .seen
        .steps()
        .iter()
        .filter(|step| step.dropped)
        .map(|step| step.position)
        .collect();
    assert_eq!(dropped[..2], [1, 2]);
    let saved = run.saved.lock().unwrap();
    assert!(saved.iter().any(|step| step.position == 1 && step.dropped));
}

#[test]
fn si_ni_el_ultimo_cabe_se_le_dice_cuanto_pedir() {
    let run = start(
        vec![read("enorme"), Reply::Say("ya")],
        echo(40_000, NOW),
        8_192,
    );
    run.completed();
    let result = run.messages(1).pop().unwrap();
    let text = result["content"].as_str().unwrap();
    assert!(text.starts_with("Error: el resultado no cabe"), "{text}");
    assert!(text.contains("Pide como mucho"), "{text}");
}

#[test]
fn detener_corta_un_paso_a_la_mitad() {
    let run = start(vec![read("lento")], echo(1, Duration::from_secs(20)), ROOMY);
    while run.seen.steps().is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let since = Instant::now();
    run.manager.cancel(&run.request_id).unwrap();
    let end = run.wait();
    assert!(
        matches!(end, InferenceEventDto::Cancelled { .. }),
        "{end:?}"
    );
    while run.saved.lock().unwrap().is_empty() {
        assert!(since.elapsed() < Duration::from_secs(2), "sigue trabajando");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(run.saved.lock().unwrap()[0].status, StepStatus::Cancelled);
    // No se le ha vuelto a preguntar nada.
    assert_eq!(run.engine.chat_requests().len(), 1);
}

#[test]
fn los_trozos_se_juntan_por_su_indice() {
    let piece =
        |index, id: Option<&str>, name: Option<&str>, arguments: Option<&str>| ToolCallPiece {
            index,
            id: id.map(str::to_string),
            name: name.map(str::to_string),
            arguments: arguments.map(str::to_string),
        };
    let mut calls = Vec::new();
    for part in [
        piece(0, Some("a"), Some("uno"), None),
        piece(1, Some("b"), Some("dos"), Some("{\"x\"")),
        piece(0, None, None, Some("{}")),
        piece(1, None, None, Some(":1}")),
        // Un índice que no viene a cuento no cuenta.
        piece(9_000_000, None, Some("mal"), None),
    ] {
        join(&mut calls, part);
    }
    let found: Vec<(&str, &str)> = calls
        .iter()
        .map(|call| (call.name.as_str(), call.arguments.as_str()))
        .collect();
    assert_eq!(found, [("uno", "{}"), ("dos", "{\"x\":1}")]);
}

/// Una herramienta de mentira que propone un cambio.
fn proposer() -> Tool {
    Tool {
        name: "propose_file".into(),
        writes: Some("text"),
        run: Box::new(|args, _| ToolOutcome {
            text: "Propuesto.".to_string(),
            brief: "propuesto un archivo".to_string(),
            end: StepEnd::default(),
            changes: vec![StoredChange {
                position: 1,
                path: args["path"].as_str().unwrap_or_default().to_string(),
                state: ChangeState::Proposed,
                creates: true,
                added: 1,
                removed: 0,
                hunks: json!([]),
                result: String::new(),
                moved: false,
                base: None,
                edits: json!([]),
                new_folders: 0,
            }],
            adds: None,
            reads: None,
        }),
        ..echo(1, NOW)
    }
}

fn writing(content: &str, cut: bool) -> Reply {
    Reply::Write {
        name: "propose_file",
        arguments: json!({ "path": "src/ñ.js", "text": content }).to_string(),
        pieces: 6,
        pause: if cut { NOW } else { Duration::from_millis(130) },
        cut,
    }
}

#[test]
fn mientras_escribe_se_ve_en_que_archivo_y_por_donde_va() {
    let content: String = (1..=30).map(|n| format!("línea \"{n}\"\n")).collect();
    let run = start(
        vec![writing(&content, false), Reply::Say("Hecho.")],
        proposer(),
        ROOMY,
    );
    run.completed();
    let seen: Vec<(Option<String>, u64, String)> = run
        .seen
        .all()
        .into_iter()
        .filter_map(|event| match event {
            InferenceEventDto::Writing {
                target,
                lines,
                tail,
                tool,
                ..
            } => {
                assert_eq!(tool, "propose_file");
                Some((target, lines, tail))
            }
            _ => None,
        })
        .collect();
    // Cada cuarto de segundo, no con cada trozo.
    assert!((2..=4).contains(&seen.len()), "{seen:?}");
    let (target, lines, tail) = seen.last().unwrap();
    assert_eq!(target.as_deref(), Some("src/ñ.js"));
    assert!(*lines > seen[0].1 && *lines <= 31, "{seen:?}");
    assert!(tail.lines().count() <= TAIL_LINES && tail.contains("línea \""));

    // Y lo que propone llega entero, detrás de su paso.
    let events = run.seen.all();
    let at = |wanted: fn(&InferenceEventDto) -> bool| events.iter().position(wanted).unwrap();
    let change = at(|event| matches!(event, InferenceEventDto::Change { .. }));
    let done = at(
        |event| matches!(event, InferenceEventDto::Step { step, .. } if step.status == StepStatus::Done),
    );
    assert!(change > done);
}

#[test]
fn si_lo_que_escribe_no_le_cabe_se_le_dice_y_a_la_segunda_se_para() {
    let long = "x".repeat(400);
    let run = start(
        vec![
            writing(&long, true),
            writing("corto", false),
            Reply::Say("ya"),
        ],
        proposer(),
        ROOMY,
    );
    run.completed();
    assert_eq!(run.seen.reason().as_deref(), Some("stop"));
    let told = run.messages(1).pop().unwrap()["content"].to_string();
    assert!(told.contains("no te cabe") && told.contains("por partes"));
    let first = run.saved.lock().unwrap()[0].clone();
    assert_eq!(first.error.as_deref(), Some("cutShort"));
    assert_eq!(first.target.as_deref(), Some("src/ñ.js"));
    // Lo que no llegó a escribir no vuelve: ocuparía lo que le falta.
    assert_eq!(
        run.messages(1)[1]["tool_calls"][0]["function"]["arguments"],
        "{}"
    );

    let run = start(vec![writing(&long, true)], proposer(), ROOMY);
    run.completed();
    assert_eq!(run.saved.lock().unwrap().len(), 2);
    assert!(without_tools(&run.engine.chat_requests()[2]));
}

/// Ninguna petición pasa de lo que cabe.
fn all_fit(run: &Run, context: u64) {
    for (at, request) in run.engine.chat_requests().iter().enumerate() {
        let size = request.to_string().chars().count() as u64 / 3;
        assert!(
            size <= context_window::fits(context),
            "petición {at}: {size}"
        );
    }
}

fn ponder(letters: usize, path: &str) -> Reply {
    Reply::Think {
        letters,
        call: Some(("read_lines", json!({ "path": path }).to_string())),
    }
}

/// Con «Piensa: a fondo», lo que piensa en cada paso ocupa más que lo que lee, y se acumulaba
/// hasta que la petición ya no cabía (2026-12-25).
#[test]
fn lo_que_iba_pensando_se_quita_antes_que_lo_leido() {
    let mut replies: Vec<Reply> = (0..8).map(|n| ponder(5_000, &format!("f{n}"))).collect();
    replies.push(Reply::Say("ya"));
    let run = start(replies, echo(300, NOW), 8_192);
    run.completed();
    assert_eq!(run.seen.text(), "ya");
    all_fit(&run, 8_192);
    // Lo leído sigue delante, y lo último que ha pensado también.
    assert!(run.seen.steps().iter().all(|step| !step.dropped));
    let last = run.messages(8);
    let thoughts = |messages: &[Value]| {
        let has = |message: &&Value| message["reasoning_content"].is_string();
        messages.iter().filter(has).count()
    };
    assert!(thoughts(&last) < 4 && last[last.len() - 2]["reasoning_content"].is_string());
    assert_eq!(thoughts(&run.messages(2)), 2, "si cabe, no se quita nada");
}

/// Una aplicación, como la de Internet: lo que ha leído no lo puede volver a abrir.
fn internet() -> Tool {
    Tool {
        source: APP,
        ..echo(5_000, NOW)
    }
}

#[test]
fn antes_de_soltar_lo_de_una_aplicacion_toma_notas() {
    let run = start(
        vec![
            read("a"),
            read("b"),
            read("c"),
            read("d"),
            Reply::Say("Apuntes: a dice 1, b dice 2 y c dice 3."),
            Reply::Say("Todo claro."),
        ],
        internet(),
        8_192,
    );
    run.completed();
    // Los apuntes no son para el usuario.
    assert_eq!(run.seen.text(), "Todo claro.");
    let requests = run.engine.chat_requests();
    assert_eq!(requests.len(), 6);
    // Se los pide con lo que ya había leído, sin lo último, y sin pensar.
    let asked = &requests[4];
    assert!(without_tools(asked));
    assert_eq!(asked["reasoning_effort"], "none");
    assert_eq!(asked["tools"], requests[3]["tools"]);
    let messages = run.messages(4);
    assert_eq!(messages.len(), 1 + 3 * 2 + 1);
    assert!(
        messages.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("Escribe ahora los apuntes")
    );
    // Y sigue con ellos y con lo más reciente que cabe, entero.
    let messages = run.messages(5);
    let roles: Vec<&str> = messages
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    let step = ["assistant", "tool"];
    assert_eq!(roles[..3], ["user", "assistant", "user"]);
    assert_eq!(roles[3..], [step, step].concat());
    assert_eq!(
        messages[1]["content"],
        "Apuntes: a dice 1, b dice 2 y c dice 3."
    );
    assert!(messages[4]["content"].as_str().unwrap().starts_with("c:"));
    assert!(messages[6]["content"].as_str().unwrap().starts_with("d:"));
    // El usuario ve que ya no los tiene delante, y queda guardado.
    let dropped = |steps: &[Step]| -> Vec<i64> {
        let gone = steps.iter().filter(|step| step.dropped);
        gone.map(|step| step.position).collect()
    };
    assert_eq!(dropped(&run.seen.steps()), [1, 2]);
    assert_eq!(dropped(&run.saved.lock().unwrap()), [1, 2]);
    let told = run.seen.all().iter().any(|event| {
        matches!(event, InferenceEventDto::Working { working: Some(working), .. }
            if working.stage == Stage::Summarizing)
    });
    assert!(told, "se dice qué está haciendo");
}

/// Si no le salen, se quitan los más antiguos, como con los archivos.
#[test]
fn sin_notas_se_queda_en_una_linea_como_lo_demas() {
    let run = start(
        vec![
            read("a"),
            read("b"),
            read("c"),
            read("d"),
            Reply::Say(" "),
            Reply::Say("ya"),
        ],
        internet(),
        8_192,
    );
    run.completed();
    all_fit(&run, 8_192);
    let messages = run.messages(5);
    assert!(
        messages[2]["content"]
            .as_str()
            .unwrap()
            .starts_with("(leído a. Ya no cabe")
    );
    assert_eq!(run.seen.text(), "ya");
}

/// Con más archivos de los que le caben (2026-12-25): sin apuntes contestaba solo sobre los
/// últimos. Los de después se añaden a los de antes, y se le dice cuáles ha leído ya.
#[test]
fn con_muchos_archivos_apunta_lo_que_va_leyendo() {
    let mut replies: Vec<Reply> = ["a", "b", "c", "d"].map(read).into();
    replies.push(Reply::Say("Apuntes uno."));
    replies.extend(["e", "f"].map(read));
    replies.push(Reply::Say("Apuntes dos."));
    replies.push(Reply::Say("ya"));
    let run = start(replies, echo(5_000, NOW), 8_192);
    run.completed();
    all_fit(&run, 8_192);
    assert_eq!(run.seen.text(), "ya");
    // La segunda vez tiene delante los primeros apuntes.
    let asked: Vec<Vec<Value>> = (0..run.engine.chat_requests().len())
        .map(|at| run.messages(at))
        .filter(|messages| {
            let last = messages.last().unwrap()["content"].as_str().unwrap();
            last.contains("Escribe ahora los apuntes")
        })
        .collect();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1][1]["content"], "Apuntes uno.");
    // Y se le dice que esos se quedan, pero la primera vez no, que no los hay.
    let ask = |messages: &[Value]| messages.last().unwrap()["content"].to_string();
    let kept = "Los apuntes que ya tenías se quedan";
    assert!(!ask(&asked[0]).contains(kept) && ask(&asked[1]).contains(kept));
    // Al contestar están los dos, juntos.
    let last = run.messages(run.engine.chat_requests().len() - 1);
    assert_eq!(last[1]["content"], "Apuntes uno.\n\nApuntes dos.");
    let all = Value::from(last.clone()).to_string();
    assert_eq!(all.matches("Apuntes uno.").count(), 1);
    assert!(!all.contains("Ya no cabe"));
    let reminder = last[2]["content"].as_str().unwrap();
    assert!(
        reminder.contains("Ya has leído a, b, c, d: vuelve a leerlos solo si"),
        "{reminder}"
    );
    assert!(reminder.ends_with("Sigue con lo que te pidió el usuario."));
    // Lo más reciente, entero.
    assert!(
        last[last.len() - 1]["content"]
            .as_str()
            .unwrap()
            .starts_with("f:")
    );
}

/// Lo que va encontrando lo dice al pensar: se queda con los apuntes, aunque lo leído se vaya.
#[test]
fn lo_que_penso_de_lo_que_se_va_queda_con_los_apuntes() {
    let think = |thought: &str, path: &str| Reply::Said {
        thought: thought.into(),
        call: ("read_lines", json!({ "path": path }).to_string()),
    };
    let run = start(
        vec![
            think("Empiezo.", "a"),
            think("La frase que sobra en a dice 5829.", "b"),
            think("La frase que sobra en b dice 2234.", "c"),
            think("En c no sobra nada, voy al último.", "d"),
            Reply::Say("Apuntes."),
            Reply::Say("ya"),
        ],
        echo(5_000, NOW),
        8_192,
    );
    run.completed();
    all_fit(&run, 8_192);
    // Al pedirle los apuntes tiene delante lo que fue pensando.
    let asked = Value::from(run.messages(4)).to_string();
    assert!(asked.contains("en a dice 5829.") && asked.contains("en b dice 2234."));
    let last = run.messages(5);
    assert_eq!(
        last[1]["content"],
        "Apuntes.\n\nLa frase que sobra en a dice 5829."
    );
    // Lo de un paso que sigue delante, en su sitio.
    let still = last[3]["reasoning_content"].as_str().unwrap();
    assert_eq!(still, "La frase que sobra en b dice 2234.");
}

#[test]
fn de_lo_que_ya_no_tiene_delante_se_recuerda_que_leyo_y_que_cambio() {
    let step = |tool: &str, path: &str, lines: (i64, i64, i64), error: Option<&str>| Step {
        position: 1,
        source: "project".into(),
        tool: tool.into(),
        target: Some(path.into()),
        query: None,
        status: StepStatus::Done,
        error: error.map(str::to_string),
        first_line: Some(lines.0),
        last_line: Some(lines.1),
        total: Some(lines.2),
        cut: false,
        elapsed_ms: None,
        dropped: false,
        arguments: None,
        decision: None,
        reads: None,
    };
    let mut past = Past::default();
    past.add(&step("read_lines", "a.ts", (1, 90, 90), None));
    past.add(&step("read_lines", "b.ts", (1, 400, 900), None));
    // Dos veces lo mismo, una; y lo que no se pudo leer, no cuenta.
    past.add(&step("read_lines", "a.ts", (1, 90, 90), None));
    past.add(&step("read_lines", "c.ts", (0, 0, 0), Some("notFound")));
    past.add(&step("propose_change", "a.ts", (3, 9, 90), None));
    assert_eq!(past.read, ["a.ts", "b.ts (líneas 1 a 400 de 900)"]);
    assert_eq!(past.proposed, ["a.ts"]);
    let told = past.told();
    assert!(told.contains("Ya has leído a.ts, b.ts (líneas 1 a 400 de 900): vuelve"));
    assert!(told.contains("Ya has propuesto cambios en a.ts: están hechos"));
    // Sin nada que recordar, no se le dice.
    assert!(!Past::default().told().contains("Ya has"));
    for n in 0..100 {
        past.add(&step("read_lines", &format!("f{n}"), (1, 9, 9), None));
    }
    let told = past.told();
    assert!(told.contains("f99") && told.contains("f60") && !told.contains("f59,"));
}

/// Los apuntes dicen qué cambios lleva propuestos: ya no los tiene delante.
#[test]
fn con_los_apuntes_se_le_recuerda_lo_que_ha_cambiado() {
    let propose = Reply::call("propose_file", json!({ "path": "nuevo.ts", "text": "x" }));
    let run = start_all(
        vec![
            propose,
            read("a"),
            read("b"),
            read("c"),
            read("d"),
            Reply::Say("Apuntes."),
            Reply::Say("ya"),
        ],
        vec![proposer(), internet()],
        8_192,
        None,
        None,
        None,
        Ending::default(),
    );
    run.completed();
    let reminder = run.messages(6)[2]["content"].to_string();
    assert!(reminder.contains("cambios en nuevo.ts"), "{reminder}");
}

fn recall(saved: &Arc<Mutex<Vec<(String, String)>>>, ids: &[&str]) -> Recall {
    let saved = Arc::clone(saved);
    Recall {
        ids: ids.iter().map(|id| Some((*id).to_string())).collect(),
        save: Arc::new(move |upto, text| {
            let pair = (upto.to_string(), text.to_string());
            saved.lock().unwrap().push(pair);
            Some(crate::storage::StoredSummary {
                message_id: upto.to_string(),
                content: text.to_string(),
                model_id: None,
                created_at_ms: 1,
            })
        }),
    }
}

/// Lo leído en esta pregunta no cabe junto a lo de las anteriores: se resumen.
#[test]
fn si_hace_falta_se_resumen_los_turnos_anteriores() {
    let saved = Arc::default();
    let turn = ToolTurn {
        tools: vec![echo(12_000, NOW)],
        context: 8_192,
        counter: None,
        given: Vec::new(),
        ask_first: None,
        first: None,
        record: Arc::new(|_| {}),
        ending: Ending::default(),
        recall: Some(recall(&saved, &["p1", "r1", "p2"])),
    };
    let messages = vec![
        (ChatRole::User, "u".repeat(6_000)),
        (ChatRole::Assistant, "a".repeat(3_000)),
        (ChatRole::User, "¿y ahora?".to_string()),
    ];
    let replies = vec![
        read("a"),
        Reply::Say("Hablamos de U."),
        Reply::Say("Hecho."),
    ];
    let run = start_turn(replies, turn, messages, None);
    run.completed();
    assert_eq!(run.seen.text(), "Hecho.");
    let expected = [("r1".to_string(), "Hablamos de U.".to_string())];
    assert_eq!(saved.lock().unwrap()[..], expected);
    let messages = run.messages(2);
    assert_eq!(messages.len(), 3);
    let question = messages[0]["content"].as_str().unwrap();
    assert!(question.contains("Hablamos de U.") && question.ends_with("¿y ahora?"));
    // Lo que ha leído sigue entero.
    assert!(messages[2]["content"].as_str().unwrap().len() > 12_000);
    let summaries = run.seen.all().iter().filter(|event| {
        matches!(event, InferenceEventDto::Summary { summary, .. } if summary.message_id == "r1")
    }).count();
    assert_eq!(summaries, 1);
}

#[test]
fn si_se_queda_sin_sitio_pensando_se_le_hace_y_lo_intenta_otra_vez() {
    let cut = || Reply::Think {
        letters: 900,
        call: None,
    };
    let run = start(
        vec![
            read("a"),
            read("b"),
            cut(),
            Reply::Say("Apuntes."),
            Reply::Say("Ahora sí."),
        ],
        echo(5_000, NOW),
        8_192,
    );
    run.completed();
    assert_eq!(run.seen.text(), "Ahora sí.");
    assert_eq!(run.seen.reason().as_deref(), Some("stop"));
    // Una vez: si vuelve a pasar, se acaba y se dice.
    let run = start(
        vec![read("a"), read("b"), cut(), Reply::Say("Apuntes."), cut()],
        echo(5_000, NOW),
        8_192,
    );
    run.completed();
    assert_eq!(run.engine.chat_requests().len(), 5);
    assert_eq!(run.seen.reason().as_deref(), Some("length"));
    // Y si no hay nada que quitar, ni lo intenta.
    let run = start(vec![cut()], echo(1, NOW), ROOMY);
    run.completed();
    assert_eq!(run.engine.chat_requests().len(), 1);
}

/// Lo que escribe para proponer también ocupa: al hacer sitio, se quita.
#[test]
fn al_hacer_sitio_se_quita_tambien_lo_que_escribio() {
    let file = |n: usize| {
        Reply::call(
            "propose_file",
            json!({ "path": format!("f{n}"), "text": format!("{n}").repeat(6_000) }),
        )
    };
    let mut replies: Vec<Reply> = (1..=5).map(file).collect();
    replies.push(Reply::Say("ya"));
    let run = start(replies, proposer(), 8_192);
    run.completed();
    for (at, request) in run.engine.chat_requests().iter().enumerate() {
        let size = request.to_string().chars().count() as u64 / 3;
        assert!(size <= context_window::fits(8_192), "petición {at}: {size}");
    }
    let first = run.messages(5)[1]["tool_calls"][0]["function"]["arguments"].clone();
    let first: Value = serde_json::from_str(first.as_str().unwrap()).unwrap();
    assert_eq!(first["path"], "f1");
    assert!(first["text"].as_str().unwrap().contains("ya propuesto"));
}

/// Una orden puede llevar dentro un programa entero (T10, fase 1). Y no está en ningún
/// archivo.
#[test]
fn de_una_orden_larga_no_se_le_habla_como_de_un_archivo() {
    let runner = || Tool {
        source: "run",
        name: "run_command".into(),
        ..echo(1, NOW)
    };
    let order = |command: String, cut| Reply::Write {
        name: "run_command",
        arguments: json!({ "command": command }).to_string(),
        pieces: 4,
        pause: NOW,
        cut,
    };
    let run = start(
        vec![order("x".repeat(400), true), Reply::Say("ya")],
        runner(),
        ROOMY,
    );
    run.completed();
    let told = run.messages(1).pop().unwrap()["content"].to_string();
    assert!(told.contains("Pide algo más corto"), "{told}");

    let mut replies: Vec<Reply> = (1..=5)
        .map(|n| order(format!("{n}").repeat(6_000), false))
        .collect();
    replies.push(Reply::Say("ya"));
    let run = start(replies, runner(), 8_192);
    run.completed();
    let first = run.messages(5)[1]["tool_calls"][0]["function"]["arguments"].to_string();
    assert!(
        first.contains("un texto largo") && !first.contains("read_lines"),
        "{first}"
    );
}

/// Quería acabar con algo sin hacer (T10, fase 1).
#[test]
fn si_le_queda_algo_se_le_recuerda_una_vez_y_sigue_la_misma_respuesta() {
    let ended = Arc::new(AtomicBool::new(false));
    let ending = Ending {
        remind: Some(Arc::new(|| Some("Pruébalo."))),
        after: Some({
            let ended = Arc::clone(&ended);
            Arc::new(move || {
                assert!(!ended.swap(true, Ordering::Relaxed), "dos veces");
                Vec::new()
            })
        }),
    };
    let replies = vec![Reply::Say("Hecho."), read("a"), Reply::Say("Va bien.")];
    let tools = vec![echo(1, NOW)];
    let run = start_all(replies, tools, ROOMY, None, None, None, ending);
    run.completed();
    let asked = run.messages(1);
    let [.., said, reminder] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(
        (said["role"].as_str(), said["content"].as_str()),
        (Some("assistant"), Some("Hecho."))
    );
    assert_eq!(
        (reminder["role"].as_str(), reminder["content"].as_str()),
        (Some("user"), Some("Pruébalo."))
    );
    assert_eq!(run.seen.text(), "Hecho.\n\nVa bien.");
    // La segunda vez que quiere acabar, acaba.
    assert_eq!(run.engine.chat_requests().len(), 3);
    assert!(ended.load(Ordering::Relaxed));
}

#[test]
fn de_un_json_a_medias_se_lee_lo_que_hay() {
    let whole =
        json!({ "path": "a\\b \"ñ\".js", "from": 3, "content": "uno\n\t«dos» 🍅" }).to_string();
    // Entero, y cortado por cualquier sitio: nunca falla ni inventa.
    assert_eq!(so_far(&whole, "path").as_deref(), Some("a\\b \"ñ\".js"));
    assert_eq!(
        so_far(&whole, "content").as_deref(),
        Some("uno\n\t«dos» 🍅")
    );
    assert_eq!(so_far(&whole, "otra"), None);
    for at in (0..whole.len()).filter(|at| whole.is_char_boundary(*at)) {
        for (field, value) in [("path", "a\\b \"ñ\".js"), ("content", "uno\n\t«dos» 🍅")] {
            let read = so_far(&whole[..at], field).unwrap_or_default();
            assert!(value.starts_with(&read), "{at}: {read:?}");
        }
    }
    // Las letras escritas como `\u00f1`, también partidas.
    let escaped = r#"{"content":"a\u00f1o \ud83c\udf45 fin"#;
    assert_eq!(so_far(escaped, "content").as_deref(), Some("año 🍅 fin"));
    for at in 12..escaped.len() {
        let read = so_far(&escaped[..at], "content").unwrap_or_default();
        assert!("año 🍅 fin".starts_with(&read), "{at}: {read:?}");
    }
    // Un valor que se llama como un campo no es ese campo.
    let trick = r#"{"path":"content","old_text":"path","content":"si"}"#;
    assert_eq!(so_far(trick, "content").as_deref(), Some("si"));
}

// ---------------------------------------------------------------------------
// Aplicaciones: el permiso (T9, fase 2c)
// ---------------------------------------------------------------------------

use crate::apps::permit::{Desk, Reply as Answered, Subject};
use crate::apps::turn::PermissionDto;
use crate::engines::tool_loop::Question;

/// Una aplicación de mentira: pregunta siempre, y apunta cada vez que se usa.
fn asking_tool(desk: &Arc<Desk>, used: &Arc<Mutex<Vec<Value>>>) -> Tool {
    let (desk, used) = (Arc::clone(desk), Arc::clone(used));
    Tool {
        source: "app",
        name: "notas_escribir".into(),
        label: Some("notas/escribir".to_string()),
        definition: json!({ "type": "function", "function": { "name": "notas_escribir" } }),
        asks: Some(Box::new(move |args| {
            if args["path"] == "ya" {
                return Leave::Given;
            }
            let subject = Subject {
                place: crate::storage::Place::Conversation("c".to_string()),
                kind: "appTool",
                tool: "notas/escribir".to_string(),
                fingerprint: "1".to_string(),
            };
            let ticket = desk.ask(subject, true);
            Leave::Ask(Box::new(Question {
                shown: PermissionDto {
                    id: ticket.id.clone(),
                    kind: "app",
                    app: "notas".to_string(),
                    name: "Notas".to_string(),
                    tool: "escribir".to_string(),
                    arguments: args.clone(),
                    can_last: true,
                    caged: true,
                    can_send: false,
                    folders: Vec::new(),
                    has_read: false,
                },
                ticket,
            }))
        })),
        run: Box::new(move |args, _| {
            used.lock().unwrap().push(args.clone());
            ToolOutcome {
                text: "Resultado de «notas»: hecho.".to_string(),
                brief: "usada".to_string(),
                end: StepEnd::default(),
                changes: Vec::new(),
                adds: None,
                reads: Some("hecho".to_string()),
            }
        }),
        ..echo(1, NOW)
    }
}

fn ask_for(path: &str) -> Reply {
    Reply::call(
        "notas_escribir",
        json!({ "path": path, "text": "Llamar al fontanero" }),
    )
}

impl Run {
    /// Espera a que se pregunte por enésima vez, y da lo que se enseña.
    fn asked(&self, times: usize) -> PermissionDto {
        for _ in 0..1_000 {
            let mut found = self.seen.all().into_iter().filter_map(|event| match event {
                InferenceEventDto::Permission { permission, .. } => Some(permission),
                _ => None,
            });
            if let Some(permission) = found.nth(times - 1) {
                return permission;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no ha preguntado {times} veces");
    }
}

#[test]
fn no_se_usa_hasta_que_el_usuario_contesta_y_no_caduca() {
    let (desk, used) = (Arc::<Desk>::default(), Arc::<Mutex<Vec<Value>>>::default());
    let run = start(
        vec![ask_for("lunes.md"), Reply::Say("Apuntado.")],
        asking_tool(&desk, &used),
        32_768,
    );
    let shown = run.asked(1);
    assert_eq!(
        shown.arguments,
        json!({ "path": "lunes.md", "text": "Llamar al fontanero" })
    );
    std::thread::sleep(Duration::from_millis(400));
    assert!(used.lock().unwrap().is_empty(), "aún no ha contestado");
    assert_eq!(run.seen.steps().last().unwrap().status, StepStatus::Waiting);
    assert!(
        run.saved.lock().unwrap().is_empty(),
        "esperando no se guarda"
    );

    desk.answer(&shown.id, Answered::Once).unwrap();
    assert!(matches!(run.wait(), InferenceEventDto::Completed { .. }));
    assert_eq!(used.lock().unwrap().len(), 1);
    let statuses: Vec<StepStatus> = run.seen.steps().iter().map(|step| step.status).collect();
    assert_eq!(
        statuses,
        [StepStatus::Waiting, StepStatus::Running, StepStatus::Done]
    );
    let shown = run.seen.steps().pop().unwrap();
    assert_eq!(shown.reads.as_deref(), Some("hecho"));
    let saved = run.saved.lock().unwrap().pop().unwrap();
    assert_eq!(
        (saved.tool.as_str(), saved.decision.as_deref()),
        ("notas/escribir", Some("once"))
    );
    assert_eq!(
        saved.arguments.as_deref(),
        Some(r#"{"path":"lunes.md","text":"Llamar al fontanero"}"#)
    );
    assert_eq!(saved.reads, None, "lo que contestó no se guarda");
}

#[test]
fn lo_ya_permitido_no_se_vuelve_a_preguntar() {
    let (desk, used) = (Arc::<Desk>::default(), Arc::<Mutex<Vec<Value>>>::default());
    let run = start(
        vec![ask_for("ya"), Reply::Say("Apuntado.")],
        asking_tool(&desk, &used),
        32_768,
    );
    assert!(matches!(run.wait(), InferenceEventDto::Completed { .. }));
    assert_eq!(used.lock().unwrap().len(), 1);
    let saved = run.saved.lock().unwrap();
    assert_eq!(saved[0].decision.as_deref(), Some("before"));
}

#[test]
fn un_no_no_se_hace_y_el_modelo_lee_que_no_se_ha_hecho() {
    let (desk, used) = (Arc::<Desk>::default(), Arc::<Mutex<Vec<Value>>>::default());
    let run = start(
        vec![ask_for("lunes.md"), Reply::Say("No se ha hecho.")],
        asking_tool(&desk, &used),
        32_768,
    );
    desk.answer(&run.asked(1).id, Answered::No).unwrap();
    assert!(matches!(run.wait(), InferenceEventDto::Completed { .. }));
    assert!(used.lock().unwrap().is_empty());
    assert_eq!(run.seen.reason().as_deref(), Some("stop"), "puede seguir");
    let saved = run.saved.lock().unwrap();
    assert_eq!(
        (
            saved[0].status,
            saved[0].error.as_deref(),
            saved[0].decision.as_deref()
        ),
        (StepStatus::Failed, Some("denied"), Some("no"))
    );
    let request = run.engine.chat_requests().pop().unwrap();
    let last = request["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(
        (last["role"].as_str(), last["content"].as_str()),
        (Some("tool"), Some(DENIED))
    );
}

#[test]
fn al_segundo_no_ya_no_se_le_deja_pedir_mas() {
    let (desk, used) = (Arc::<Desk>::default(), Arc::<Mutex<Vec<Value>>>::default());
    let run = start(
        vec![
            ask_for("uno.md"),
            ask_for("dos.md"),
            Reply::Say("No lo he hecho."),
        ],
        asking_tool(&desk, &used),
        32_768,
    );
    desk.answer(&run.asked(1).id, Answered::No).unwrap();
    desk.answer(&run.asked(2).id, Answered::No).unwrap();
    assert!(matches!(run.wait(), InferenceEventDto::Completed { .. }));
    assert_eq!(run.seen.reason().as_deref(), Some("toolDenied"));
    assert!(used.lock().unwrap().is_empty());
    let requests = run.engine.chat_requests();
    assert!(without_tools(requests.last().unwrap()));
    assert!(requests[requests.len() - 2].get("tool_choice").is_none());
}

#[test]
fn detener_mientras_espera_corta_y_no_se_usa() {
    let (desk, used) = (Arc::<Desk>::default(), Arc::<Mutex<Vec<Value>>>::default());
    let run = start(
        vec![ask_for("lunes.md"), Reply::Say("x")],
        asking_tool(&desk, &used),
        32_768,
    );
    let shown = run.asked(1);
    let since = Instant::now();
    run.manager.cancel(&run.request_id).unwrap();
    assert!(matches!(run.wait(), InferenceEventDto::Cancelled { .. }));
    while run.saved.lock().unwrap().is_empty() {
        assert!(since.elapsed() < Duration::from_secs(2), "sigue esperando");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(used.lock().unwrap().is_empty());
    assert_eq!(run.saved.lock().unwrap()[0].status, StepStatus::Cancelled);
    // Contestar tarde ya no hace nada.
    for _ in 0..200 {
        if desk.lasting(&shown.id).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(desk.answer(&shown.id, Answered::Once).is_none());
}

#[test]
fn la_elegida_por_el_usuario_va_sola_y_obligada_en_la_primera_peticion() {
    let (desk, used) = (Arc::<Desk>::default(), Arc::<Mutex<Vec<Value>>>::default());
    let run = start_all(
        vec![ask_for("ya"), Reply::Say("Hecho.")],
        vec![echo(1, NOW), asking_tool(&desk, &used)],
        32_768,
        None,
        None,
        Some(vec!["notas_escribir".to_string()]),
        Ending::default(),
    );
    assert!(matches!(run.wait(), InferenceEventDto::Completed { .. }));
    let requests = run.engine.chat_requests();
    let names = |request: &Value| -> Vec<String> {
        let tools = request["tools"].as_array().unwrap().iter();
        tools
            .map(|tool| tool["function"]["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(names(&requests[0]), ["notas_escribir"]);
    assert_eq!(requests[0]["tool_choice"], "required");
    assert_eq!(names(&requests[1]), ["read_lines", "notas_escribir"]);
    assert!(requests[1].get("tool_choice").is_none());
}

#[test]
fn lo_escrito_en_todos_los_pasos_es_un_solo_mensaje_y_no_pasa_de_lo_que_se_guarda() {
    let long: &'static str = Box::leak("a".repeat(200_000).into_boxed_str());
    let wordy = Reply::Call {
        text: long,
        name: "read_lines",
        arguments: json!({ "path": "a.ts" }).to_string(),
        piece: 1_000,
    };
    let run = start(vec![wordy, Reply::Say(long)], echo(1, NOW), 1_000_000);
    run.completed();
    assert_eq!(
        run.seen.text().chars().count(),
        crate::storage::MAX_CONTENT_CHARS
    );
    assert_eq!(run.seen.reason().as_deref(), Some("tooLong"));
    assert_eq!(
        run.saved.lock().unwrap().len(),
        1,
        "el paso de antes se guarda"
    );
}
