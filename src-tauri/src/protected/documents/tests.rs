//! Un turno con archivos adjuntos de punta a punta: el lector encerrado, la base, el gateway y las
//! herramientas de verdad, con un motor de pruebas que pide lo que se le dice.

use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::documents::client::tests::reader;
use crate::documents::read::tests::pdf;
use crate::documents::{Column, ColumnKind, Skipped, Table};
use crate::engines::chat::{ChatMessage, ChatRequest};
use crate::engines::chat_ipc::session_gateway::BeginTurnInput;
use crate::engines::chat_ipc::{
    ChatEventSink, Extra, InferenceEventDto, InferenceManager, SinkClosed,
};
use crate::engines::golden::assert_golden;
use crate::projects::disk::tests::TempDir;
use crate::storage::ipc::{FollowsDto, NewConversationInputDto, NewMessageInputDto};
use crate::storage::{ConversationWithMessages, MessageRole, MessageStatus};
use crate::turns::engine::{EngineScenario, ExperimentalEngine, Reply};

#[derive(Default)]
struct Seen(Mutex<Vec<InferenceEventDto>>);

impl ChatEventSink for Seen {
    fn emit(&self, event: &InferenceEventDto) -> Result<(), SinkClosed> {
        self.0.lock().unwrap().push(event.clone());
        Ok(())
    }
}

struct Bench {
    dir: TempDir,
    runtime: Arc<ProtectedWorkspace>,
    attachments: Arc<Attachments>,
    engine: ExperimentalEngine,
    tools: bool,
    sees: bool,
}

/// Una pregunta: su número, lo que dice, sus archivos y a qué sigue.
struct Question<'a> {
    id: &'a str,
    text: &'a str,
    files: &'a [String],
    /// Las de antes, con su respuesta, como las manda la interfaz.
    before: &'a [&'a str],
}

impl Bench {
    fn new(tag: &str, replies: Vec<Reply>) -> Self {
        let dir = TempDir::new(tag);
        let db = dir.0.join("conversations.sqlite3");
        let storage = Arc::new(StorageState::open(&db));
        let runtime = Arc::new(ProtectedWorkspace::new(
            true,
            Arc::new(InferenceManager::new()),
            storage,
            db,
        ));
        let conversation = NewConversationInputDto {
            id: "c".to_string(),
            title: "x".to_string(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        let session = runtime.session().unwrap();
        runtime
            .guarded()
            .conversation_create(&session, conversation)
            .unwrap();
        let attachments = Arc::new(Attachments::new(reader(), &dir.0));
        Self {
            dir,
            runtime,
            attachments,
            engine: ExperimentalEngine::spawn(EngineScenario::Script(replies)),
            tools: true,
            sees: false,
        }
    }

    fn attach(&self, name: &str, bytes: &[u8]) -> StoredAttachment {
        self.attachments.read("t", name, bytes, None).unwrap()
    }

    fn picture(&self, name: &str) -> StoredAttachment {
        let bytes = picture::tests::png(640, 480);
        self.attachments.keep_picture(name, &bytes).unwrap()
    }

    fn model(&self) -> EngineModel {
        let sees = self
            .sees
            .then(|| ["text", "image"].map(str::to_string).to_vec());
        EngineModel {
            id: "m".to_string(),
            created: None,
            owned_by: None,
            status: Some("loaded".to_string()),
            asleep: None,
            context_tokens: Some(8_192),
            input_modalities: sees,
            output_modalities: None,
            thinking: Vec::new(),
            tools: Some(self.tools),
        }
    }

    fn input(&self, question: &Question<'_>) -> ProtectedTurnBeginInput {
        let message =
            |id: &str, role: &str, text: &str| json!({ "id": id, "role": role, "content": text });
        let mut messages: Vec<Value> = Vec::new();
        for id in question.before {
            messages.push(message(id, "user", "antes"));
            messages.push(message(&format!("{id}-r"), "assistant", "vale"));
        }
        messages.push(message(question.id, "user", question.text));
        let own = |id: &str, role: &str| json!({ "id": id, "role": role, "content": question.text, "createdAtMs": 1 });
        let mut input: ProtectedTurnBeginInput = serde_json::from_value(json!({
            "conversationId": "c",
            "userMessage": own(question.id, "user"),
            "assistantMessage": own(&format!("{}-r", question.id), "assistant"),
            "messages": messages,
            "attachments": question.files,
        }))
        .unwrap();
        input.assistant_message.status = Some(MessageStatus::Submitting);
        input.user_message.follows = question.before.last().map(|id| FollowsDto {
            after: Some(format!("{id}-r")),
        });
        input
    }

    /// Prepara el turno como lo hace el comando, y devuelve lo que se le mandaría al modelo.
    fn prepare(
        &self,
        question: &Question<'_>,
    ) -> Result<(ProtectedTurnBeginInput, ChatSendInput, Option<ProjectTurn>), ChatIpcError> {
        self.prepare_in(question, None)
    }

    /// Lo mismo, con lo que añade Programar.
    fn prepare_in(
        &self,
        question: &Question<'_>,
        project: Option<ProjectTurn>,
    ) -> Result<(ProtectedTurnBeginInput, ChatSendInput, Option<ProjectTurn>), ChatIpcError> {
        let mut input = self.input(question);
        let mut send: ChatSendInput = serde_json::from_value(json!({ "profileId": "p" })).unwrap();
        send.messages = input.messages.clone();
        let target = ResolvedTarget {
            port: self.engine.port(),
            generation: 1,
            profile_id: "p".to_string(),
        };
        let session = self.runtime.session().unwrap();
        let models = [self.model()];
        let turn = tauri::async_runtime::block_on(with_documents(
            &self.runtime,
            &session,
            &self.attachments,
            &target,
            &models,
            &mut input,
            &mut send,
            project,
        ))?;
        Ok((input, send, turn))
    }

    /// Pregunta y espera a que acabe.
    fn ask(&self, question: &Question<'_>) -> Vec<InferenceEventDto> {
        let (input, send, turn) = self.prepare(question).unwrap();
        let session = self.runtime.session().unwrap();
        let seen = Arc::new(Seen::default());
        let messages = send
            .messages
            .unwrap()
            .into_iter()
            .map(|message| ChatMessage {
                attached: message.attached,
                pictures: message.pictures,
                ..ChatMessage::new(message.role, message.content)
            });
        let request = ChatRequest {
            model: "m".to_string(),
            messages: messages.collect(),
            temperature: None,
            max_tokens: None,
            thinking: None,
        };
        let gateway = self.runtime.gateway();
        let extra = Extra {
            tools: turn.map(|turn| turn.tools),
            ..Extra::default()
        };
        let turn = BeginTurnInput {
            conversation_id: "c",
            user_message: input.user_message,
            assistant_message: input.assistant_message,
            port: self.engine.port(),
            generation: 1,
            profile_id: "p",
            request,
            stream: true,
            sink: Arc::clone(&seen) as Arc<dyn ChatEventSink>,
        };
        gateway.begin_turn_with(&session, turn, extra).unwrap();
        self.attachments.sent(&input.attachments);
        for _ in 0..4_000 {
            let events = seen.0.lock().unwrap().clone();
            if matches!(events.last(), Some(InferenceEventDto::Completed { .. })) {
                return events;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no acaba: {:?}", seen.0.lock().unwrap());
    }

    fn conversation(&self) -> ConversationWithMessages {
        let storage = self.runtime.storage();
        storage.conversation_get("c").unwrap().unwrap()
    }

    /// Los archivos que hay guardados, sin su carpeta.
    fn kept(&self) -> usize {
        let folders = std::fs::read_dir(self.dir.0.join("attachments"));
        let folders = folders.into_iter().flatten().flatten();
        folders
            .map(|folder| std::fs::read_dir(folder.path()).unwrap().count())
            .sum()
    }
}

fn contract() -> Vec<u8> {
    pdf(&[
        &[("Contrato de alquiler de una nave", 60.0, 700.0, 12.0)],
        &[("La fianza es de dos meses", 60.0, 700.0, 12.0)],
    ])
}

const SALES: &[u8] = b"Zona;Importe\nNorte;10,10\nSur;20,20\nNorte;0,30\n";

fn first<'a>(files: &'a [String]) -> Question<'a> {
    Question {
        id: "uno",
        text: "Que dice?",
        files,
        before: &[],
    }
}

/// Lo que recibe la interfaz de un adjunto (`src/lib/attachments.ts`).
#[test]
fn el_contrato_con_la_interfaz() {
    let pdf = Document {
        name: "papeles/contrato.pdf".to_string(),
        parts: vec!["Uno".to_string(), "La fianza".to_string()],
        scanned: 1,
        unread: 1,
        cut: true,
        ..Document::new(Format::Pdf, Unit::Page)
    };
    let column = |title: &str, kind| Column {
        title: title.to_string(),
        kind,
    };
    let sheet = Document {
        name: "ventas.xlsx".to_string(),
        tables: vec![Table {
            name: "Enero".to_string(),
            title: "Ventas de 2026".to_string(),
            columns: vec![
                column("Vendedor", ColumnKind::Text),
                column("Importe", ColumnKind::Decimal),
            ],
            rows: vec![
                vec![Cell::Text("Marta".to_string()), Cell::Number(10.5)],
                vec![Cell::Empty, Cell::Number(1_000.0)],
            ],
            numbers: vec![2, 3],
            totals: Vec::new(),
        }],
        ..Document::new(Format::Sheet, Unit::Part)
    };
    let notes = Document {
        name: "notas.txt".to_string(),
        parts: vec!["a".to_string(), "b".to_string()],
        lines: vec![1, 41],
        ..Document::new(Format::Text, Unit::Part)
    };
    let shown: Vec<ReadDocumentDto> = [&pdf, &sheet, &notes].into_iter().map(shown).collect();
    let reading = Reading {
        documents: vec![pdf, sheet, notes],
        skipped: vec![Skipped {
            name: "foto.png".to_string(),
            why: Problem::Unknown,
        }],
    };
    let attachment = StoredAttachment {
        id: "18f-0".to_string(),
        kind: AttachmentKind::Document,
        name: "papeles.zip".to_string(),
        format: "zip".to_string(),
        bytes: 1_234,
        facts: facts_of(&reading),
    };
    assert_golden(
        "attachments",
        &json!({
            "attachment": attachment,
            "progress": AttachmentProgressDto { done: 3, total: 112 },
            "shown": shown,
            "problem": told(Problem::Password, "nomina.pdf"),
        }),
    );
}

#[test]
fn el_modelo_lee_el_archivo_y_la_base_guarda_solo_su_ficha() {
    let call = Reply::call("leer_paginas", json!({ "desde": 2 }));
    let bench = Bench::new("adjunto", vec![call, Reply::Say("Dos meses (pág. 2).")]);
    let file = bench.attach(r"C:\Users\yo\contrato.pdf", &contract());
    // El nombre, sin decir en qué carpeta estaba.
    assert_eq!(
        (file.name.as_str(), file.format.as_str()),
        ("contrato.pdf", "pdf")
    );
    assert_eq!(file.facts["documents"][0]["parts"], 2);
    let ids = [file.id.clone()];
    bench.ask(&first(&ids));
    let sent = bench.engine.chat_requests();
    let question = sent[0]["messages"][1]["content"].as_str().unwrap();
    assert!(
        question.starts_with("Archivo adjunto: contrato.pdf (2 páginas)."),
        "{question}"
    );
    assert!(
        question.ends_with("La fianza es de dos meses\n\nQue dice?"),
        "{question}"
    );
    // Lo que leyó con la herramienta.
    let read = sent[1]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .to_string();
    assert!(
        read.contains("[pág. 2]") && read.contains("La fianza"),
        "{read}"
    );
    let seen = bench.conversation();
    assert_eq!(seen.attachments["uno"], [file]);
    assert_eq!(seen.messages[0].content, "Que dice?");
    let step = &seen.steps["uno-r"][0];
    assert_eq!(
        (step.source.as_str(), step.tool.as_str()),
        ("document", "leer_paginas")
    );
    assert_eq!(
        (step.first_line, step.last_line, step.total),
        (Some(2), Some(2), Some(2))
    );
    let base = serde_json::to_string(&seen).unwrap();
    assert!(!base.contains("fianza"), "{base}");
}

#[test]
fn en_la_pregunta_siguiente_sigue_ahi_y_se_le_dice_lo_que_ya_leyo() {
    let call = Reply::call("leer_paginas", json!({ "desde": 2 }));
    let bench = Bench::new("seguir", vec![call, Reply::Say("Dos."), Reply::Say("Eso.")]);
    let ids = [bench.attach("contrato.pdf", &contract()).id];
    bench.ask(&first(&ids));
    let next = Question {
        id: "dos",
        text: "Seguro?",
        files: &[],
        before: &["uno"],
    };
    let (_, send, turn) = bench.prepare(&next).unwrap();
    let messages = send.messages.unwrap();
    // El principio es el mismo que la otra vez: el motor no lo relee.
    let before = bench.engine.chat_requests()[0]["messages"].clone();
    assert_eq!(before[0]["content"], json!(messages[0].content));
    let own = ChatMessage {
        attached: messages[1].attached.clone(),
        ..ChatMessage::new(ChatRole::User, "Que dice?")
    };
    assert_eq!(before[1]["content"], json!(own.text()));
    let last = messages.last().unwrap();
    assert!(
        last.attached
            .contains("ya has leído estas páginas: contrato.pdf, la 2.")
    );
    assert_eq!(turn.unwrap().tools.tools.len(), 2);
}

#[test]
fn las_cuentas_salen_de_la_tabla() {
    let sql = "SELECT SUM(Importe) AS total FROM ventas WHERE Zona = 'Norte'";
    let call = Reply::call("consultar_tabla", json!({ "sql": sql }));
    let bench = Bench::new("cuentas", vec![call, Reply::Say("10,40")]);
    let file = bench.attach("ventas.csv", SALES);
    assert_eq!(file.facts["documents"][0]["tables"][0]["rows"], 3);
    bench.ask(&first(&[file.id]));
    let sent = bench.engine.chat_requests();
    let read = sent[1]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .to_string();
    assert!(read.contains(r"| total |\n| 10.4 |"), "{read}");
    let step = &bench.conversation().steps["uno-r"][0];
    assert_eq!(
        (step.query.as_deref(), step.error.as_deref()),
        (Some(sql), None)
    );
}

#[test]
fn sin_archivos_no_cambia_nada() {
    let bench = Bench::new("nada", vec![Reply::Say("Hola.")]);
    let question = first(&[]);
    let (input, send, turn) = bench.prepare(&question).unwrap();
    assert!(turn.is_none() && input.user_message.attachments.is_empty());
    assert_eq!(send.messages, bench.input(&question).messages);
}

#[test]
fn sin_herramientas_lo_lee_pero_no_puede_buscar() {
    let mut bench = Bench::new("sin-herramientas", vec![Reply::Say("Vale.")]);
    bench.tools = false;
    let ids = [bench.attach("contrato.pdf", &contract()).id];
    let (_, send, turn) = bench.prepare(&first(&ids)).unwrap();
    assert!(turn.is_none());
    assert!(send.messages.unwrap()[1].attached.contains("La fianza"));
}

#[test]
fn en_un_proyecto_se_suman_a_sus_herramientas() {
    let bench = Bench::new("en-proyecto", vec![]);
    let ids = [bench.attach("contrato.pdf", &contract()).id];
    let (_, _, turn) = bench.prepare(&first(&ids)).unwrap();
    let mut project = turn.unwrap();
    // Las del proyecto, que ya leen lo que haya en él.
    let root = crate::projects::disk::Root::own(&bench.dir.0).unwrap();
    let open = Arc::new(crate::projects::Project::new(
        crate::projects::Source::Folder(root),
    ));
    let draft = Arc::new(crate::projects::draft::Draft::new(open));
    let limits = crate::projects::tools::Limits::for_context(8_192);
    project.tools.tools = crate::projects::tools::tools(&draft, limits, Arc::new(|_| None), None);
    project.room.spare = u64::MAX;
    let (_, send, turn) = bench.prepare_in(&first(&ids), Some(project)).unwrap();
    let turn = turn.unwrap();
    let names: Vec<&str> = turn
        .tools
        .tools
        .iter()
        .map(|tool| tool.name.as_ref())
        .collect();
    let own = [
        "list_files",
        "search_text",
        "read_lines",
        "propose_change",
        "propose_file",
    ];
    assert_eq!(names, [&own[..], &["buscar", "leer_paginas"]].concat());
    assert_eq!(turn.room.spare, u64::MAX);
    assert_eq!(turn.room.fields, tool_fields(&turn.tools.tools));
    let question = send.messages.unwrap().pop().unwrap();
    assert!(
        question.attached.contains("La fianza es de dos meses"),
        "{}",
        question.attached
    );
}

#[test]
fn preguntar_otra_vez_lleva_los_mismos_archivos_y_borrar_se_los_lleva() {
    let bench = Bench::new("versiones", vec![Reply::Say("Uno."), Reply::Say("Dos.")]);
    let ids = [bench.attach("ventas.csv", SALES).id];
    bench.ask(&first(&ids));
    // Ya no está en la bandeja: sale de la conversación.
    assert!(bench.attachments.tray().ready.is_empty());
    // Al resumirla, el modelo también tiene delante lo que decía el archivo.
    let messages = bench.input(&first(&[])).messages.unwrap();
    let (model, attachments) = (bench.model(), &bench.attachments);
    let all = with_files(&bench.runtime, attachments, "c", messages, Some(&model));
    let all = tauri::async_runtime::block_on(all).unwrap();
    assert!(
        all[0].attached.contains("Tabla ventas (3 filas)"),
        "{all:?}"
    );
    let again = Question {
        id: "otra",
        ..first(&ids)
    };
    bench.ask(&again);
    assert_eq!(bench.conversation().attachments["uno"].len(), 1);
    assert_eq!(bench.kept(), 1);
    bench.attachments.sweep(bench.runtime.storage());
    assert_eq!(bench.kept(), 1);
    bench.attachments.forget("c");
    assert_eq!(bench.kept(), 0);
    // Se perdió el archivo de lo leído: la conversación sigue, y al modelo se le dice.
    let next = Question {
        id: "tres",
        files: &[],
        before: &["otra"],
        ..first(&[])
    };
    let (_, send, _) = bench.prepare(&next).unwrap();
    assert!(
        send.messages.unwrap()[1]
            .attached
            .contains("Ya no se puede leer.")
    );
}

#[test]
fn uno_que_no_esta_se_dice_y_no_se_guarda_nada() {
    let bench = Bench::new("perdido", vec![]);
    let own = bench.attach("ventas.csv", SALES);
    for ids in [
        vec!["no-existe".to_string()],
        vec![own.id.clone(), "../a".to_string()],
    ] {
        let error = bench.prepare(&first(&ids)).err().unwrap();
        assert_eq!(error.code, "attachmentGone");
    }
    let crowd = vec![own.id.clone(); MAX_ATTACHMENTS + 1];
    let error = bench.prepare(&first(&crowd)).err().unwrap();
    assert_eq!(error.code, "tooManyAttachments");
    assert!(bench.conversation().messages.is_empty());
    // Sigue listo para enviarse.
    assert!(bench.prepare(&first(&[own.id])).is_ok());
}

#[test]
fn cada_problema_tiene_su_texto_y_el_nombre_del_archivo() {
    let bench = Bench::new("problemas", vec![]);
    let wrong = bench
        .attachments
        .read("t", "foto\u{202e}gpj.exe", b"\x89PNG\0\x01", None)
        .unwrap_err();
    assert_eq!(wrong, told(Problem::Unknown, "fotogpj.exe"));
    let json = serde_json::to_value(&wrong).unwrap();
    assert!(crate::ui_text::unregistered(&json).is_empty());
    assert_eq!(bench.kept(), 0);
    assert!(bench.attachments.tray().reading.is_empty());
}

#[test]
fn una_imagen_llega_entera_al_modelo_que_ve_y_la_base_guarda_su_ficha() {
    let replies = vec![Reply::Say("Una factura."), Reply::Say("De 212,90.")];
    let mut bench = Bench::new("imagen", replies);
    bench.sees = true;
    let (one, two) = (
        bench.picture(r"C:\fotos\factura.png"),
        bench.picture("recibo.png"),
    );
    assert_eq!(
        (one.kind, one.format.as_str()),
        (AttachmentKind::Image, "png")
    );
    assert_eq!(
        (one.name.as_str(), &one.facts),
        ("factura.png", &json!({ "width": 640, "height": 480 }))
    );
    let ids = [one.id.clone()];
    bench.ask(&first(&ids));
    let sent = &bench.engine.chat_requests()[0]["messages"];
    // Sin instrucciones de más: el motor no tiene que releer nada de lo de antes.
    let content = sent[0]["content"].as_array().expect("una lista");
    let url = content[0]["image_url"]["url"].as_str().unwrap();
    assert!(
        url.starts_with("data:image/png;base64,iVBORw0KGgo"),
        "{url}"
    );
    assert_eq!(content[1]["text"], format!("({PICTURES})\n\nQue dice?"));
    assert_eq!(content.len(), 2);
    let seen = bench.conversation();
    assert_eq!(
        (&seen.attachments["uno"][..], &seen.messages[0].content[..]),
        (&[one][..], "Que dice?")
    );
    assert!(!serde_json::to_string(&seen).unwrap().contains("base64"));

    // En la siguiente vuelve a ir, igual que la primera vez; y si hay varias, se nombran.
    let next = Question {
        id: "dos",
        text: "Y esta?",
        files: std::slice::from_ref(&two.id),
        before: &["uno"],
    };
    bench.ask(&next);
    let again = &bench.engine.chat_requests()[1]["messages"];
    assert_eq!(again[0]["content"][0], content[0]);
    assert_eq!(again[2]["content"][1]["text"], "Y esta?");
    let ids = [seen.attachments["uno"][0].id.clone(), two.id];
    let (_, send, _) = bench
        .prepare(&Question {
            id: "tres",
            ..first(&ids)
        })
        .unwrap();
    let question = send.messages.unwrap().pop().unwrap();
    assert_eq!(question.pictures.len(), 2);
    let wanted = format!("({PICTURES})\n\nImágenes adjuntas, por orden: factura.png, recibo.png.");
    assert_eq!(question.attached, wanted);
}

#[test]
fn a_un_modelo_que_no_ve_se_le_dice_que_habia_una_imagen() {
    let mut bench = Bench::new("no-ve", vec![Reply::Say("Una factura.")]);
    let ids = [
        bench.picture("factura.png").id,
        bench.attach("ventas.csv", SALES).id,
    ];
    let question = |bench: &Bench| {
        let (_, send, _) = bench.prepare(&first(&ids)).unwrap();
        send.messages.unwrap().pop().unwrap()
    };
    let told = question(&bench);
    assert!(told.pictures.is_empty());
    let start = format!("[Imagen: factura.png. {UNSEEN}]\n\nArchivo adjunto: ventas.csv.");
    assert!(told.attached.starts_with(&start), "{}", told.attached);
    // Y a uno que ve, en la pregunta siguiente, si el archivo se ha perdido.
    bench.sees = true;
    assert_eq!(question(&bench).pictures.len(), 1);
    bench.tools = false;
    bench.ask(&first(&ids[..1]));
    bench.attachments.shelf.forget("c");
    let next = Question {
        id: "dos",
        text: "Cuanto suma?",
        files: &[],
        before: &["uno"],
    };
    let (_, send, _) = bench.prepare(&next).unwrap();
    let told = send.messages.unwrap().remove(0);
    assert!(told.pictures.is_empty());
    assert_eq!(told.attached, format!("[Imagen: factura.png. {UNSEEN}]"));
}

#[test]
fn si_no_caben_todas_las_imagenes_van_las_ultimas() {
    let mut bench = Bench::new("muchas", vec![]);
    bench.sees = true;
    let heavy = |fill: u8| {
        let mut bytes = picture::tests::png(1_920, 1_080);
        bytes.resize(MAX_PICTURES_BYTES / 2 - 100, fill);
        bytes
    };
    let ids: Vec<String> = [1, 2, 3]
        .map(|n| {
            bench
                .attachments
                .keep_picture(&format!("{n}.png"), &heavy(n))
                .unwrap()
                .id
        })
        .to_vec();
    let mut messages: Vec<ChatMessageInputDto> = ["a", "b", "c"]
        .map(|id| {
            let message = json!({ "id": id, "role": "user", "content": id });
            serde_json::from_value(message).unwrap()
        })
        .to_vec();
    let ready = bench.attachments.tray().ready.clone();
    let by_message = ["a", "b", "c"].iter().zip(&ids);
    let by_message = by_message.map(|(at, id)| (at.to_string(), vec![ready[id].clone()]));
    let able = Able::of(Some(&bench.model()));
    show(
        &bench.attachments,
        "c",
        &by_message.collect(),
        &mut messages,
        able,
    );
    let shown: Vec<usize> = messages
        .iter()
        .map(|message| message.pictures.len())
        .collect();
    assert_eq!(shown, [0, 1, 1]);
    assert_eq!(messages[0].attached, format!("[Imagen: 1.png. {UNSEEN}]"));
    assert_eq!(messages[1].attached, format!("({PICTURES})"));
    assert!(messages[2].attached.is_empty());
}

#[test]
fn lo_que_no_es_una_imagen_no_se_guarda_como_tal() {
    let bench = Bench::new("no-imagen", vec![]);
    for bytes in [&b"MZ\x90\0"[..], b"", b"<svg/>", b"\x89PNG\r\n\x1a\n"] {
        let wrong = bench.attachments.keep_picture("foto.png", bytes);
        assert_eq!(wrong, Err(told(Problem::Damaged, "foto.png")));
    }
    assert_eq!(bench.kept(), 0);
    // Al quitarla antes de enviar, se borra.
    let own = bench.picture("foto.png");
    assert_eq!(bench.kept(), 1);
    bench.attachments.shelf.drop_pending(&own.id);
    assert_eq!(bench.kept(), 0);
}

#[test]
fn un_nombre_no_engana() {
    for (given, wanted) in [
        ("factura.pdf", "factura.pdf"),
        (r"C:\Users\yo\nómina de marzo.xlsx", "nómina de marzo.xlsx"),
        ("a/b/../c.txt", "c.txt"),
        // Con una marca que da la vuelta a lo que sigue, «gpj.exe» se lee «exe.jpg».
        ("foto\u{202E}gpj.exe", "fotogpj.exe"),
        ("dos\nlíneas\t.txt", "doslíneas.txt"),
        ("  ", "archivo"),
        ("", "archivo"),
    ] {
        assert_eq!(super::clean_name(given), wanted, "{given:?}");
    }
    assert_eq!(super::clean_name(&"x".repeat(500)).len(), 200);
}

#[test]
fn lo_leido_se_puede_ver() {
    let bench = Bench::new("ver", vec![]);
    let file = bench.attach("ventas.csv", SALES);
    let reading = bench.attachments.reading("", &file.id).unwrap();
    let seen = shown(&reading.documents[0]);
    assert_eq!(
        (seen.parts.len(), seen.tables.len(), seen.cut),
        (0, 1, false)
    );
    let table = &seen.tables[0];
    assert_eq!(
        (table.columns.join(","), table.total),
        ("Zona,Importe".to_string(), 3)
    );
    assert_eq!(
        table.rows[0],
        [Cell::Text("Norte".to_string()), Cell::Number(10.1)]
    );
    let mut long = Document::new(Format::Text, Unit::Part);
    long.parts = vec![
        "x".repeat(MAX_SHOWN_BYTES - 1),
        "y".to_string(),
        "z".to_string(),
    ];
    let seen = shown(&long);
    assert_eq!((seen.parts.len(), seen.cut), (2, true));
}
