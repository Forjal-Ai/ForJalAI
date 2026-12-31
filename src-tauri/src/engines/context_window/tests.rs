use serde_json::json;

use super::*;
use crate::engines::http::test_server::{full_response, spawn_capturing_up_to};

/// llama.cpp cuenta la petición entera.
fn llama(port: u16) -> Counter {
    Counter {
        port,
        text_only: false,
    }
}

/// Strata y Basalt cuentan un texto: se les da todo lo que lee el modelo, y se suma lo que
/// pone la plantilla alrededor de cada mensaje.
#[tokio::test]
async fn a_un_motor_que_solo_cuenta_texto_se_le_da_seguido() {
    let (port, asked) = spawn_capturing_up_to(1, |_, _, _| {
        full_response("200 OK", "application/json", br#"{"input_tokens":100}"#)
    });
    let counter = Counter {
        port,
        text_only: true,
    };
    let body = json!({
        "model": "inkling",
        "messages": [
            { "role": "system", "content": "Sé breve." },
            { "role": "user", "content": "Mira a.ts" },
            {
                "role": "assistant",
                "content": "",
                "reasoning_content": "Voy a leerlo.",
                "tool_calls": [{ "id": "c1", "function": { "name": "read_lines" } }],
            },
            { "role": "tool", "tool_call_id": "c1", "content": "let a = 1;" },
        ],
        "tools": [{ "type": "function", "function": { "name": "read_lines" } }],
        "stream": true,
    });
    let tokens = counter.count(&LocalHttpClient::new(), &body).await.unwrap();
    assert_eq!(tokens, 100 + 4 * PER_MESSAGE);
    let (method, path, sent) = asked.lock().unwrap()[0].clone();
    assert_eq!((&method[..], &path[..]), ("POST", TEXT_COUNT_PATH));
    let sent: Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent["model"], "inkling");
    assert_eq!(sent["messages"].as_array().unwrap().len(), 1);
    let text = sent["messages"][0]["content"].as_str().unwrap();
    let mut from = 0;
    for part in [
        "Sé breve.",
        "Mira a.ts",
        "Voy a leerlo.",
        "\"c1\"",
        "let a = 1;",
        "\"type\"",
    ] {
        from += text[from..]
            .find(part)
            .unwrap_or_else(|| panic!("{part}: {text}"));
    }
}

fn message(role: ChatRole, chars: usize) -> ChatMessage {
    ChatMessage::new(role, "a".repeat(chars))
}

/// Instrucciones, turnos anteriores (`[pregunta, respuesta]`) y la pregunta
/// actual, en letras. Los identificadores son su posición.
fn conversation(
    system: Option<usize>,
    turns: &[[usize; 2]],
    question: usize,
) -> (ChatRequest, Vec<Option<String>>) {
    let messages: Vec<ChatMessage> = system
        .map(|chars| message(ChatRole::System, chars))
        .into_iter()
        .chain(turns.iter().flat_map(|[asked, answered]| {
            [
                message(ChatRole::User, *asked),
                message(ChatRole::Assistant, *answered),
            ]
        }))
        .chain([message(ChatRole::User, question)])
        .collect();
    let ids = (0..messages.len())
        .map(|index| Some(format!("m{index}")))
        .collect();
    let request = ChatRequest {
        model: "m".to_string(),
        messages,
        temperature: None,
        max_tokens: None,
        thinking: None,
    };
    (request, ids)
}

/// Un motor que cuenta un token por letra, y las veces que se le pregunta.
fn counting_engine() -> (
    u16,
    std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
) {
    spawn_capturing_up_to(64, |_, _, body| {
        let body: Value = serde_json::from_str(body).expect("JSON");
        let tokens: usize = body["messages"]
            .as_array()
            .expect("mensajes")
            .iter()
            .map(|message| message["content"].as_str().expect("texto").len())
            .sum();
        let answer = json!({ "input_tokens": tokens, "object": "response.input_tokens" });
        full_response("200 OK", "application/json", answer.to_string().as_bytes())
    })
}

fn roles(request: &ChatRequest) -> Vec<&'static str> {
    request
        .messages
        .iter()
        .map(|message| message.role.as_str())
        .collect()
}

#[tokio::test]
async fn lo_que_cabe_viaja_entero_y_se_dice_cuanto_ocupa() {
    let (port, asked) = counting_engine();
    // Contexto de 8000: caben 6000 y quedan 2000 para contestar.
    let (mut request, ids) = conversation(Some(100), &[[500, 2_400], [1_000, 1_990]], 10);
    let before = request.clone();
    let report = fit(&mut request, &ids, 8_000, Some(llama(port)))
        .await
        .expect("cabe");
    assert_eq!(request, before);
    assert_eq!(
        report,
        ContextReport {
            omitted: 0,
            first_read_id: None,
            input_tokens: 6_000,
            context_tokens: 8_000,
            exact: true,
        }
    );
    // Se pregunta una vez, por donde se cuenta, y con el cuerpo de la petición.
    let asked = asked.lock().expect("captura");
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (asked[0].0.as_str(), asked[0].1.as_str()),
        ("POST", COUNT_PATH)
    );
    let body: Value = serde_json::from_str(&asked[0].2).expect("JSON");
    assert_eq!(body, before.to_payload().expect("válida"));
}

#[tokio::test]
async fn si_sobra_se_quitan_los_pares_mas_antiguos_hasta_dos_tercios() {
    let (port, asked) = counting_engine();
    let (mut request, ids) = conversation(Some(100), &[[100, 100]; 40], 10);
    // 8110 de 6000 que caben: sobran 2110, así que se quitan 4000.
    let report = fit(&mut request, &ids, 8_000, Some(llama(port)))
        .await
        .expect("se recorta");
    assert_eq!(report.omitted, 40);
    assert_eq!(report.first_read_id.as_deref(), Some("m41"));
    assert_eq!(report.input_tokens, 4_110);
    assert_eq!(request.messages.len(), 1 + 40 + 1);
    // Siguen las instrucciones, delante, y la pregunta, detrás.
    assert_eq!(request.messages[0].content.len(), 100);
    assert_eq!(roles(&request)[..3], ["system", "user", "assistant"]);
    assert_eq!(request.messages.last().expect("pregunta").content.len(), 10);
    // Buscar el corte no pregunta turno por turno.
    assert!(asked.lock().expect("captura").len() <= 8);
}

/// Lo que cuesta de verdad: si el principio cambia, el motor lo relee todo.
#[tokio::test]
async fn el_corte_no_se_mueve_con_cada_pregunta() {
    let (context, fits) = (8_192, 8_192 - 2_048);
    let mut starts = Vec::new();
    for turns in 1..=200usize {
        // 400 tokens por turno, a tres letras cada uno.
        let (mut request, ids) = conversation(None, &vec![[300, 900]; turns], 150);
        let report = fit(&mut request, &ids, context, None).await.expect("cabe");
        let left = report.input_tokens;
        assert!(left <= fits, "con {turns} turnos quedan {left}");
        // Ni se quita de más: tras recortar quedan unos dos tercios de lo que cabe.
        assert!(
            report.omitted == 0 || left > fits * 2 / 3 - 400,
            "{turns}: {left}"
        );
        starts.push(report.omitted);
    }
    assert!(starts.is_sorted(), "nunca se vuelve a leer lo ya quitado");
    let moves = starts.windows(2).filter(|pair| pair[0] != pair[1]).count();
    // Un corte cada 2048 tokens, unas cinco preguntas: (80050 − 6144) / 2048.
    assert_eq!(moves, 37);
}

#[tokio::test]
async fn un_archivo_grande_solo_se_quita_si_hace_falta() {
    // Ocho turnos cortos (375 tokens) y uno con un archivo (5500).
    let mut turns = vec![[525, 600]; 8];
    turns.push([15_000, 1_500]);
    let left = async |question: usize| {
        let (mut request, ids) = conversation(None, &turns, question);
        let report = fit(&mut request, &ids, 8_192, None).await.expect("cabe");
        (report.omitted, report.input_tokens)
    };
    // Sobran 2656: basta con los cortos, que son 3000.
    assert_eq!(left(900).await, (16, 5_800));
    // Con más preguntas detrás ya no hay más remedio.
    assert_eq!(left(2_700).await, (18, 900));
}

#[tokio::test]
async fn una_pregunta_que_no_cabe_sola_no_se_corta_ni_se_envia() {
    let (port, _) = counting_engine();
    let (mut request, ids) = conversation(Some(100), &[[100, 100]; 3], 7_500);
    let before = request.clone();
    let error = fit(&mut request, &ids, 8_000, Some(llama(port)))
        .await
        .expect_err("no deja sitio para contestar");
    assert_eq!(
        error,
        EngineError::QuestionTooLong {
            tokens: 7_600,
            limit: 8_000
        }
    );
    assert_eq!(error.code(), "questionTooLong");
    assert_eq!(request, before);
}

#[tokio::test]
async fn una_pregunta_grande_que_cabe_sola_se_queda_sin_historial() {
    let (port, _) = counting_engine();
    let (mut request, ids) = conversation(None, &[[100, 100]; 3], 7_000);
    let report = fit(&mut request, &ids, 8_000, Some(llama(port)))
        .await
        .expect("cabe con menos sitio para contestar");
    assert_eq!(report.omitted, 6);
    assert_eq!(report.first_read_id.as_deref(), Some("m6"));
    assert_eq!(request.messages.len(), 1);
}

#[tokio::test]
async fn sin_motor_que_cuente_se_estima_y_se_dice() {
    let (mut request, ids) = conversation(None, &[[300, 300]; 40], 30);
    let report = fit(&mut request, &ids, 4_000, None)
        .await
        .expect("estimado");
    assert!(!report.exact);
    // 8010 tokens a tres letras cada uno. Caben 3000: sobran 5010 y se quitan 6000.
    assert_eq!(report.omitted, 60);
    assert_eq!(report.input_tokens, 2_010);

    // Con una estimación no se niega nada: que lo diga el motor.
    let (mut request, ids) = conversation(None, &[], 30_000);
    let report = fit(&mut request, &ids, 4_000, None)
        .await
        .expect("se envía");
    assert_eq!((report.omitted, report.input_tokens), (0, 10_000));
}

#[tokio::test]
async fn si_el_motor_no_sabe_contar_se_estima() {
    let (port, asked) = spawn_capturing_up_to(8, |_, _, _| {
        full_response("404 Not Found", "application/json", b"{}")
    });
    let (mut request, ids) = conversation(None, &[[300, 300]; 40], 30);
    let report = fit(&mut request, &ids, 4_000, Some(llama(port)))
        .await
        .expect("estimado");
    assert!(!report.exact);
    assert_eq!(report.omitted, 60);
    assert_eq!(asked.lock().expect("captura").len(), 1, "no se insiste");
}

#[tokio::test]
async fn sin_identificadores_solo_se_dice_cuantos_faltan() {
    let (mut request, _) = conversation(None, &[[300, 300]; 40], 30);
    let report = fit(&mut request, &[], 4_000, None).await.expect("estimado");
    assert_eq!((report.omitted, report.first_read_id), (60, None));
}

fn summary(message_id: &str, letters: usize) -> StoredSummary {
    StoredSummary {
        message_id: message_id.to_string(),
        content: "s".repeat(letters),
        model_id: None,
        created_at_ms: 1,
    }
}

/// Lo que ya está resumido no viaja: va su resumen, delante de lo primero que sí (T10, 2).
#[tokio::test]
async fn lo_resumido_viaja_como_resumen() {
    let (port, _) = counting_engine();
    let (mut request, ids) = conversation(Some(100), &[[500, 500], [600, 600]], 10);
    let memory = [summary("m2", 50), summary("otra", 9)];
    let room = Room::default();
    let (report, left) = fit_in(&mut request, &ids, 8_000, Some(llama(port)), &room, &memory)
        .await
        .expect("cabe");
    assert_eq!(
        (report.omitted, report.first_read_id.as_deref()),
        (2, Some("m3"))
    );
    assert_eq!(left, None, "ya estaba resumido");
    assert_eq!(roles(&request), ["system", "user", "assistant", "user"]);
    let first = &request.messages[1].content;
    assert!(first.contains(&"s".repeat(50)) && first.ends_with(&"a".repeat(600)));
    assert_eq!(
        request.messages[0].content.len(),
        100,
        "las instrucciones no cambian"
    );
}

/// Si ni así cabe, lo que se quita lleva dentro el resumen de antes, y se deja sitio para el
/// nuevo.
#[tokio::test]
async fn lo_que_se_quita_se_devuelve_para_resumirlo() {
    let (port, _) = counting_engine();
    // Caben 6000. Sobran 1310 con el resumen de antes, y hacen falta 600 para el nuevo.
    let turns = [[500, 500], [1_000, 1_000], [1_000, 1_000], [1_500, 1_500]];
    let room = Room {
        summary: 600,
        ..Room::default()
    };
    let (mut request, ids) = conversation(None, &turns, 10);
    let memory = [summary("m1", 40)];
    let (report, left) = fit_in(&mut request, &ids, 8_000, Some(llama(port)), &room, &memory)
        .await
        .expect("cabe");
    let left = left.expect("hay que resumir");
    assert_eq!((left.upto.as_str(), left.messages.len()), ("m3", 2));
    assert_eq!(left.before.as_deref(), Some("s".repeat(40).as_str()));
    assert!(left.messages[0].content.contains(&"s".repeat(40)));
    // El resumen de antes ya no va delante de lo que queda: lo sustituye el nuevo.
    assert!(!request.messages[0].content.contains('s'));
    assert_eq!(
        (report.omitted, report.first_read_id.as_deref()),
        (4, Some("m4"))
    );
    assert!(report.input_tokens + room.summary <= 6_000);

    // Sin identificador no se sabe hasta dónde llega: se quita, y no se resume.
    let (mut request, _) = conversation(None, &turns, 10);
    let unknown = vec![None; request.messages.len()];
    let (report, left) = fit_in(
        &mut request,
        &unknown,
        8_000,
        Some(llama(port)),
        &room,
        &memory,
    )
    .await
    .expect("cabe");
    assert!(report.omitted > 0 && left.is_none());
}
