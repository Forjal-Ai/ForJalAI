use std::sync::Mutex;

use super::super::steps::tests::{Run, start_turn};
use super::super::steps::{Ending, ToolTurn};
use super::*;
use crate::turns::engine::{EngineScenario, ExperimentalEngine, Reply};

fn message(role: ChatRole, content: &str) -> ChatMessage {
    ChatMessage::new(role, content.to_string())
}

fn stored(message_id: &str, content: &str) -> StoredSummary {
    StoredSummary {
        message_id: message_id.to_string(),
        content: content.to_string(),
        model_id: None,
        created_at_ms: 1,
    }
}

#[test]
fn vale_el_ultimo_resumen_que_deja_algo_detras() {
    let ids: Vec<Option<String>> = [None, Some("a"), Some("b"), Some("c")]
        .map(|id| id.map(str::to_string))
        .to_vec();
    let memory = [
        stored("b", "hasta b"),
        stored("a", "hasta a"),
        stored("x", "otra versión"),
    ];
    assert_eq!(covering(&ids, &memory), Some((3, "hasta b")));
    assert_eq!(covering(&ids[..3], &memory), Some((2, "hasta a")));
    assert_eq!(covering(&ids, &[stored("c", "todo")]), None);
    assert_eq!(covering(&[], &memory), None);
}

#[test]
fn se_reparte_por_turnos_y_lo_enorme_se_acorta() {
    let turn = |letters: usize| {
        vec![
            message(ChatRole::User, &"u".repeat(letters)),
            message(ChatRole::Assistant, "r"),
        ]
    };
    let sizes = |turns: Vec<Vec<ChatMessage>>, room| -> Vec<usize> {
        let found = pieces(turns.concat(), room);
        assert!(found.iter().all(|piece| piece[0].role == ChatRole::User));
        found.iter().map(Vec::len).collect()
    };
    // Uno solo, si cabe todo.
    assert_eq!(sizes(vec![turn(300), turn(300)], 1_000), [4]);
    assert_eq!(sizes(vec![turn(300), turn(300), turn(300)], 210), [4, 2]);
    // Como mucho cuatro: los más recientes.
    assert_eq!(sizes(vec![turn(300); 9], 101), [2, 2, 2, 2]);
    let cut = pieces(turn(9_000), 100).remove(0);
    assert!(cut[0].content.chars().count() < 200 && cut[0].content.contains("\n(…)\n"));
    assert_eq!(cut[1].content, "r");
}

/// Un turno del Chat al que no le cabe todo: `left` es lo que se quita.
fn compacting(
    replies: Vec<Reply>,
    context: u64,
    left: Vec<ChatMessage>,
    before: Option<&str>,
) -> (Run, Arc<Mutex<Vec<StoredSummary>>>) {
    let saved: Arc<Mutex<Vec<StoredSummary>>> = Arc::default();
    let save = Arc::clone(&saved);
    let job = Job {
        scribe: Scribe {
            context,
            fields: Map::new(),
            save: Arc::new(move |upto, text| {
                save.lock().unwrap().push(stored(upto, text));
                Some(stored(upto, text))
            }),
        },
        left: Left {
            messages: left,
            upto: "r1".to_string(),
            before: before.map(str::to_string),
        },
    };
    let turn = ToolTurn {
        tools: Vec::new(),
        context,
        counter: None,
        given: Vec::new(),
        ask_first: None,
        first: None,
        record: Arc::new(|_| {}),
        ending: Ending::default(),
        recall: None,
    };
    let messages = vec![
        (ChatRole::System, "Sé breve.".to_string()),
        (ChatRole::User, "¿Y ahora?".to_string()),
    ];
    (start_turn(replies, turn, messages, Some(job)), saved)
}

#[test]
fn resume_con_lo_que_ya_tenia_leido_y_lo_pone_en_su_lugar() {
    let left = vec![
        message(ChatRole::User, "Me llamo Ada."),
        message(ChatRole::Assistant, "Hola."),
    ];
    let replies = vec![Reply::Say(" Se llama Ada.\n"), Reply::Say("Sigo.")];
    let (run, saved) = compacting(replies, 8_192, left, None);
    run.completed();
    // La conversación tal como la leyó, y una pregunta más: así no la relee.
    let asked = run.messages(0);
    let said: Vec<&str> = asked
        .iter()
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    assert_eq!(said[..3], ["Sé breve.", "Me llamo Ada.", "Hola."]);
    assert!(said[3].contains("no añadas, supongas ni propongas nada") && said.len() == 4);
    let request = &run.engine.chat_requests()[0];
    assert_eq!(request["reasoning_effort"], "none");
    assert_eq!(request["max_tokens"], room_for(8_192) + THINKING_ROOM);
    // Y contesta con el resumen delante de la pregunta, no en las instrucciones.
    let answered = run.messages(1);
    assert_eq!(
        (answered.len(), &answered[0]["content"]),
        (2, &json!("Sé breve."))
    );
    let question = answered[1]["content"].as_str().unwrap();
    assert!(question.starts_with(START) && question.contains("\nSe llama Ada.\n"));
    assert!(question.ends_with("¿Y ahora?"));
    assert_eq!(saved.lock().unwrap()[..], [stored("r1", "Se llama Ada.")]);
}

#[test]
fn si_no_sale_sigue_con_lo_que_hubiera() {
    let left = || vec![message(ChatRole::User, "Me llamo Ada.")];
    for (before, expected) in [(Some("Antes: Ada."), true), (None, false)] {
        let replies = vec![Reply::Say("  "), Reply::Say("Sigo.")];
        let (run, saved) = compacting(replies, 8_192, left(), before);
        run.completed();
        let question = run.messages(1)[1]["content"].as_str().unwrap().to_string();
        assert_eq!(question.contains("Antes: Ada."), expected, "{question}");
        assert!(question.ends_with("¿Y ahora?") && saved.lock().unwrap().is_empty());
    }
}

/// Una conversación hecha con un modelo al que le cabía mucho más: por partes, y cada una
/// lleva el resumen de las de antes.
#[test]
fn lo_que_no_cabe_de_una_vez_se_resume_por_partes() {
    let turn = |name: &str| {
        let question = format!("{name} {}", "x".repeat(6_000));
        vec![
            message(ChatRole::User, &question),
            message(ChatRole::Assistant, "vale"),
        ]
    };
    let replies = vec![
        Reply::Say("Parte uno."),
        Reply::Say("Parte uno y dos."),
        Reply::Say("Sigo."),
    ];
    let (run, saved) = compacting(replies, 4_096, [turn("uno"), turn("dos")].concat(), None);
    run.completed();
    assert_eq!(run.engine.chat_requests().len(), 3);
    let second = run.messages(1)[1]["content"].as_str().unwrap().to_string();
    assert!(second.contains("\nParte uno.\n") && second.contains("dos x"));
    assert_eq!(
        saved.lock().unwrap()[..],
        [stored("r1", "Parte uno y dos.")]
    );
}

/// Medido: una de cada tres veces lo apunta al pensar y no escribe nada.
#[test]
fn si_no_escribe_vale_lo_que_ha_pensado() {
    let answer = |text: &str, thought: &str| {
        let mut answer = Aside::default();
        // Llega a trozos.
        for piece in text.split_inclusive(' ') {
            answer.add(Some(piece.into()), None);
        }
        for piece in thought.split_inclusive(' ') {
            answer.add(None, Some(piece.into()));
        }
        answer.notes()
    };
    let long = "En avila.md pone 5829. ".repeat(10);
    assert_eq!(answer(" Los apuntes. ", &long), Some("Los apuntes.".into()));
    assert_eq!(answer(" \n", &long), Some(long.trim().to_string()));
    // «Me falta leer los demás» no son unos apuntes.
    assert_eq!(answer("", "Me falta leer los demás."), None);
    assert_eq!(answer("", ""), None);
}

#[test]
fn los_apuntes_no_crecen_sin_fin() {
    assert_eq!(last_of("pocos", 8_192), "pocos");
    let max = room_for(8_192) as usize * 3 / 2 * CHARS_PER_TOKEN;
    let long = format!("viejo{}nuevo", "ñ".repeat(max));
    let kept = last_of(&long, 8_192);
    assert_eq!(kept.chars().count(), max + "(…)\n".chars().count());
    assert!(kept.starts_with("(…)\nñ") && kept.ends_with("nuevo"));
}

/// Medido: si se le nombra algo que no hay (código, decisiones, pendientes), se lo inventa.
#[test]
fn solo_se_le_nombra_lo_que_hay() {
    let asked = |said: &[&str]| {
        let messages: Vec<ChatMessage> = said
            .iter()
            .map(|text| message(ChatRole::User, text))
            .collect();
        asks_for_summary(&messages).content
    };
    let plain = asked(&["Tengo una lista de encargos."]);
    for absent in ["código", "archivo", "pendiente", "resumen de antes"] {
        assert!(!plain.contains(absent), "{absent}");
    }
    let with_code = asked(&["Mira:\n```ts\nlet a = 1;\n```"]);
    assert!(with_code.contains("Del código, di en qué archivo está"));
    let mut again = message(ChatRole::User, "Sigo.");
    put_in_front(&mut again, "Se llama Ada.");
    let again = asked(&[&again.content]);
    assert!(again.contains("conserva todo lo que dice") && !again.contains("Del código"));
    // Las instrucciones no cuentan: pueden hablar de código sin que lo haya.
    let system = message(ChatRole::System, "Usa ``` para el código.");
    let ask = asks_for_summary(&[system]).content;
    assert!(!ask.contains("Del código"));
}

fn scribe(context: u64, saved: &Arc<Mutex<Vec<StoredSummary>>>) -> Scribe {
    let saved = Arc::clone(saved);
    Scribe {
        context,
        fields: Map::new(),
        save: Arc::new(move |upto, text| {
            saved.lock().unwrap().push(stored(upto, text));
            Some(stored(upto, text))
        }),
    }
}

/// Una conversación con sus instrucciones y esos turnos, de tantas letras.
fn conversation(turns: &[usize]) -> (ChatRequest, Vec<Option<String>>) {
    let mut messages = vec![message(ChatRole::System, "Sé breve.")];
    let mut ids = vec![None];
    for (at, letters) in turns.iter().enumerate() {
        messages.push(message(ChatRole::User, &format!("pregunta {at}")));
        messages.push(message(ChatRole::Assistant, &"r".repeat(*letters)));
        ids.extend([Some(format!("p{at}")), Some(format!("r{at}"))]);
    }
    let request = ChatRequest {
        model: "m".to_string(),
        messages,
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    (request, ids)
}

/// Con el botón se resume todo menos lo último, para que siga teniéndolo delante.
#[test]
fn el_resumen_se_pide_en_el_idioma_de_la_conversacion() {
    let ask = |question: &str| {
        let messages = [
            message(ChatRole::System, "Lees archivos."),
            message(ChatRole::User, question),
            message(ChatRole::Assistant, "Lo miro."),
        ];
        asks_for_summary(&messages).content
    };
    assert!(ask("Who pays for the electricity?").ends_with(ASK_END_ENGLISH));
    assert!(ask("¿Quién paga la luz?").ends_with(ASK_END));
}

#[test]
fn a_peticion_se_resume_todo_menos_lo_ultimo() {
    let of = |turns: &[usize], memory: &[StoredSummary]| {
        let (mut request, ids) = conversation(turns);
        let job = Job::of_everything(scribe(8_192, &Arc::default()), &mut request, &ids, memory);
        assert_eq!(request.messages.len(), 1, "solo las instrucciones");
        job.map(|job| (job.left.upto, job.left.messages.len(), job.left.before))
    };
    let job = |upto: &str, messages, before: Option<&str>| {
        Some((upto.to_string(), messages, before.map(str::to_string)))
    };
    assert_eq!(of(&[9, 9, 9], &[]), job("r1", 4, None));
    // Una respuesta enorme también, que es lo que ocupa. Y si solo hay una, esa.
    assert_eq!(of(&[9, 30_000], &[]), job("r1", 4, None));
    assert_eq!(of(&[9], &[]), job("r0", 2, None));
    // Sobre el resumen que hubiera, y si no hay nada nuevo, nada.
    let known = [stored("r0", "antes")];
    assert_eq!(of(&[9, 9, 9], &known), job("r1", 2, Some("antes")));
    assert_eq!(of(&[9, 9], &known), None);
    assert_eq!(of(&[], &[]), None);
}

/// Lo que sale de pulsar el botón, si se ha dicho que está resumiendo y lo que se le pide al motor.
async fn press_the_button(
    reply: &'static str,
    stopped: bool,
    fields: Value,
) -> (Result<StoredSummary, ChatIpcError>, Vec<bool>, Vec<Value>) {
    let engine = ExperimentalEngine::spawn(EngineScenario::Script(vec![Reply::Say(reply)]));
    let manager = Arc::new(InferenceManager::new());
    let (mut request, ids) = conversation(&[9, 9]);
    let mut scribe = scribe(8_192, &Arc::default());
    scribe.fields = fields.as_object().unwrap().clone();
    let job = Job::of_everything(scribe, &mut request, &ids, &[]).unwrap();
    let target = ResolvedTarget {
        profile_id: "p".to_string(),
        port: engine.port(),
        generation: 1,
    };
    let seen = Arc::new(Heard::default());
    let cancel = Arc::new(AtomicBool::new(stopped));
    let sink = Arc::clone(&seen) as Arc<dyn ChatEventSink>;
    let done = manager.compact(&target, &request, job, sink, &cancel).await;
    // Al acabar, bien o mal, se puede volver a preguntar.
    assert!(manager.reserve_admission(1, false).is_ok());
    let heard = seen.0.lock().unwrap().clone();
    (done, heard, engine.chat_requests())
}

#[tokio::test]
async fn el_boton_contesta_con_el_resumen_y_nadie_pregunta_mientras() {
    let (done, heard, _) = press_the_button("Resumen.", false, json!({})).await;
    assert_eq!(done.unwrap(), stored("r0", "Resumen."));
    assert_eq!(heard.first(), Some(&true), "dice que está resumiendo");
    assert_eq!(heard.last(), Some(&false));
    let (done, ..) = press_the_button(" ", false, json!({})).await;
    assert_eq!(done.unwrap_err().code, "compactFailed");
    let (done, _, requests) = press_the_button("Resumen.", true, json!({})).await;
    assert_eq!(
        (done.unwrap_err().code.as_str(), requests.len()),
        ("cancelled", 0)
    );
}

/// Van delante para no releer la conversación, pero al resumir no se usan. Y el motor no añade nada
/// por su cuenta: llama.cpp 1.3.0 le diría en inglés que conteste al usuario.
#[tokio::test]
async fn con_herramientas_se_resume_sin_usarlas() {
    let tools = json!({ "tools": [{ "type": "function" }] });
    let (done, _, requests) = press_the_button("Resumen.", false, tools.clone()).await;
    assert_eq!(done.unwrap(), stored("r0", "Resumen."));
    assert_eq!(requests[0]["tools"], tools["tools"]);
    assert_eq!(requests[0]["tool_choice"], "none");
    assert_eq!(requests[0]["prompt_hints"], false);
    let (_, _, requests) = press_the_button("Resumen.", false, json!({})).await;
    for absent in ["tools", "tool_choice", "prompt_hints"] {
        assert!(requests[0].get(absent).is_none(), "{absent}");
    }
}

/// Si se está resumiendo, según se va contando.
#[derive(Default)]
struct Heard(Mutex<Vec<bool>>);

impl ChatEventSink for Heard {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), super::super::SinkClosed> {
        if let InferenceEventDto::Working { working, .. } = event {
            self.0.lock().unwrap().push(working.is_some());
        }
        Ok(())
    }
}
