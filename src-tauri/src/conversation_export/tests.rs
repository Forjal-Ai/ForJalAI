//! Pruebas de «Guardar conversación…». Que el archivo no se rompe se comprueba
//! leyéndolo: cada mensaje tiene que seguir teniendo su título.

use super::*;
use crate::storage::{ConversationRecord, StoredError, StoredStep};

fn textos() -> ExportTextsDto {
    let t = |text: &str| text.to_string();
    ExportTextsDto {
        started: t("Empezada el"),
        saved: t("Guardada desde ForJalAI el"),
        instructions: t("Instrucciones"),
        you: t("Tú"),
        answer: t("Respuesta"),
        answer_from: t("Respuesta de"),
        stopped: t("A medias: se detuvo."),
        failed: t("A medias: falló."),
        writing: t("A medias: aún se estaba escribiendo."),
        cut: t("Cortada: no quedó sitio."),
        cut_long: t("Cortada: no se guarda más."),
        change_in: t("Cambio en"),
        change_proposed: t("sin decidir"),
        change_applied: t("aplicado"),
        change_rejected: t("no aplicado"),
        change_undone: t("deshecho"),
        skills: t("Habilidades cargadas:"),
        apps: t("Aplicaciones usadas:"),
        files: t("Archivos adjuntos:"),
        pictures: t("imágenes"),
    }
}

fn mensaje(role: MessageRole, content: &str) -> MessageRecord {
    MessageRecord {
        id: "m".to_string(),
        conversation_id: "c".to_string(),
        seq: 1,
        role,
        content: content.to_string(),
        reasoning_content: None,
        status: (role == MessageRole::Assistant).then_some(MessageStatus::Completed),
        request_id: None,
        profile_id: None,
        model_id: (role == MessageRole::Assistant).then(|| "Qwen3.8-27B-UD-Q4_K_M".to_string()),
        finish_reason: None,
        error: None,
        usage: None,
        timings: None,
        created_at_ms: 7,
        parent_id: None,
        unread_messages: None,
        thinking: None,
    }
}
fn pregunta(content: &str) -> MessageRecord {
    mensaje(MessageRole::User, content)
}
fn respuesta(content: &str) -> MessageRecord {
    mensaje(MessageRole::Assistant, content)
}
fn detenida(content: &str) -> MessageRecord {
    MessageRecord {
        status: Some(MessageStatus::Cancelled),
        ..respuesta(content)
    }
}

fn conversacion(title: &str, messages: Vec<MessageRecord>) -> ConversationWithMessages {
    ConversationWithMessages {
        attachments: Default::default(),
        conversation: ConversationRecord {
            id: "c".to_string(),
            title: title.to_string(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        },
        messages,
        steps: Default::default(),
        changes: Default::default(),
        summaries: Vec::new(),
        versions: Default::default(),
        hidden_messages: 0,
    }
}

fn archivo(conversation: &ConversationWithMessages) -> String {
    compose(
        conversation,
        &[],
        "AHORA",
        &|ms| format!("hora {ms}"),
        &textos(),
    )
}

/// Los títulos de primer y segundo nivel que se leen fuera de todo bloque.
fn titulos(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let (mut depth, mut inside) = (0, false);
    for event in Parser::new(text) {
        match event {
            Event::Start(tag) => {
                inside = depth == 0 && matches!(tag, Tag::Heading { .. });
                if inside {
                    found.push(String::new());
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            Event::Text(text) if inside => found.last_mut().unwrap().push_str(&text),
            _ => {}
        }
    }
    found
}

#[test]
fn lleva_titulo_fechas_instrucciones_modelo_adjuntos_y_nada_del_razonamiento() {
    let mut charla = conversacion(
        "Un plan",
        vec![
            pregunta("Mira esto\n\nArchivo adjunto: main.rs\n```rust\nfn main() {}\n```"),
            MessageRecord {
                reasoning_content: Some("SECRETO".to_string()),
                ..respuesta("Hecho.\n")
            },
            pregunta("¿Y ahora?"),
            detenida("Pues"),
        ],
    );
    charla.conversation.system_prompt = Some("Sé breve.".to_string());
    let text = archivo(&charla);
    assert_eq!(
        text,
        "# Un plan\n\n\
         Empezada el hora 1 · Guardada desde ForJalAI el AHORA\n\n\
         ## Instrucciones\n\nSé breve.\n\n\
         ## Tú · hora 7\n\n\
         Mira esto\n\nArchivo adjunto: main.rs\n```rust\nfn main() {}\n```\n\n\
         ## Respuesta de Qwen3.8-27B-UD-Q4_K_M · hora 7\n\nHecho.\n\n\
         ## Tú · hora 7\n\n¿Y ahora?\n\n\
         ## Respuesta de Qwen3.8-27B-UD-Q4_K_M · hora 7\n\n\
         > A medias: se detuvo.\n\nPues\n"
    );
}

#[test]
fn cada_respuesta_que_no_llego_al_final_lleva_su_marca() {
    let con = |status, reason: Option<&str>, content: &str| MessageRecord {
        status: Some(status),
        finish_reason: reason.map(str::to_string),
        error: Some(StoredError {
            code: "x".to_string(),
            message: "detalle técnico".to_string(),
        }),
        ..respuesta(content)
    };
    let t = textos();
    use MessageStatus::*;
    for (message, esperada) in [
        (con(Completed, Some("stop"), "a"), None),
        (con(Completed, None, "a"), None),
        (con(Completed, Some("length"), "a"), Some(&t.cut)),
        (con(Completed, Some("tooLong"), "a"), Some(&t.cut_long)),
        (con(Cancelled, None, "a"), Some(&t.stopped)),
        (con(Failed, None, "a"), Some(&t.failed)),
        (con(Disconnected, None, "a"), Some(&t.failed)),
        (con(Submitting, None, "a"), Some(&t.writing)),
        (con(Streaming, None, "a"), Some(&t.writing)),
        (con(Cancelling, None, "a"), Some(&t.writing)),
        (con(Failed, None, "  "), Some(&t.failed)),
    ] {
        let caso = format!("{:?} {:?}", message.status, message.finish_reason);
        let text = archivo(&conversacion("T", vec![pregunta("p"), message]));
        assert_eq!(
            esperada.map(|mark| text.contains(&format!("\n\n> {mark}\n"))),
            esperada.map(|_| true),
            "{caso}"
        );
        assert_eq!(
            text.matches("\n> ").count(),
            usize::from(esperada.is_some()),
            "{caso}"
        );
        assert!(!text.contains("detalle técnico"), "{caso}");
    }
}

#[test]
fn sin_modelo_conocido_no_se_inventa() {
    let message = MessageRecord {
        model_id: None,
        ..respuesta("a")
    };
    let text = archivo(&conversacion("T", vec![message]));
    assert_eq!(titulos(&text), ["T", "Respuesta · hora 7"]);
}

/// Lo que puede dejar algo abierto, o parecerlo.
const RAROS: &[&str] = &[
    "```js\nlet a = 1;",
    "```js\nlet a = 1;\n```",
    "~~~~\ntexto\n~~~",
    "````md\n```js\nlet a;\n```",
    "Texto\n   ```\n   sangrada",
    "1. Paso:\n   ```bash\n   npm i\n   ```\n2. Otro:\n   ```bash\n   npm run",
    "1. Paso:\n   ```bash\n   npm i\n```\nY sigue",
    "10. Paso:\n\n    ```bash\n    npm i",
    "- ```js\n  let a",
    "> ```js\n> let a",
    "> ```js\n> let a\n```\nfuera",
    "    ```\n    esto es código por la sangría",
    "`` ``` ``",
    "``` esto no abre ``` nada",
    "<!-- comentario a medi",
    "<script>\nlet a = 1;",
    "<pre>\n\ntexto",
    "<style>\n.a {}",
    "<textarea>\n\nhola",
    "<?php echo 1",
    "<!DOCTYPE html",
    "<![CDATA[ x",
    "<div>\n\ntexto",
    "```\n<!-- a",
    "<!-- a\n```\nb",
    "# Título propio\n\n---",
    "Título\n===",
    "| a | b |\n|---|---|\n| 1",
    "[ref]: <http",
    "\\",
    "$$\nx^2",
    "",
    "```",
    "~~~",
    "```\n\n\n",
    "- a\n  - b\n    ```\n    c\n  ```\n  d",
];

#[test]
fn ningun_mensaje_se_traga_lo_que_viene_detras() {
    for raro in RAROS {
        for hacer in [detenida as fn(&str) -> MessageRecord, respuesta, pregunta] {
            let text = archivo(&conversacion(
                "T",
                vec![
                    pregunta("antes"),
                    hacer(raro),
                    pregunta("detrás"),
                    respuesta("fin"),
                ],
            ));
            let titulos = titulos(&text);
            let mios: Vec<&str> = titulos
                .iter()
                .map(String::as_str)
                .filter(|title| title.ends_with("· hora 7"))
                .collect();
            assert_eq!(mios.len(), 4, "se ha tragado títulos: {raro:?}\n{text}");
            assert_eq!(mios[2], "Tú · hora 7", "{raro:?}");
        }
    }
}

#[test]
fn lo_que_ya_esta_cerrado_no_se_toca_y_lo_abierto_solo_se_cierra() {
    for bien in [
        "```js\nlet a = 1;\n```",
        "1. Paso:\n   ```bash\n   npm i\n   ```",
        "Usa `a` y *b*.",
        // Dentro de una lista: se cierra sola cuando la lista acaba.
        "1. Paso:\n   ```bash\n   npm i",
        "10. Paso:\n\n    ```bash\n    npm i",
        "<div>\n\ntexto",
    ] {
        assert_eq!(closed(bien), bien);
    }
    for (abierto, cierre) in [
        ("```js\nlet a = 1;", "```"),
        ("````md\n```js\nlet a;\n```", "````"),
        ("~~~\na", "~~~"),
        ("Texto\n\n  ```js\n  let a", "  ```"),
        ("<!-- a", "-->"),
        ("<script>\nlet a;", "</script>"),
        ("<?php echo 1", "?>"),
    ] {
        assert_eq!(closed(abierto), format!("{abierto}\n{cierre}"));
    }
}

#[test]
fn el_titulo_se_lee_igual_que_se_escribio() {
    for (titulo, linea) in [
        ("¿Qué es main.rs?", "# ¿Qué es main.rs?"),
        ("Usa snake_case y Q4_K_M", "# Usa snake_case y Q4_K_M"),
        ("Dos\nlíneas  seguidas", "# Dos líneas seguidas"),
        ("*negrita* y `código`", "# \\*negrita\\* y \\`código\\`"),
        ("<b>a</b> &amp; b", "# \\<b\\>a\\<\\/b\\> \\&amp\\; b"),
        ("C #", "# C \\#"),
    ] {
        let text = archivo(&conversacion(titulo, vec![]));
        assert_eq!(text.lines().next(), Some(linea));
        let seguido = titulo.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(titulos(&text), [seguido], "{titulo:?}");
    }
}

#[test]
fn el_nombre_propuesto_vale_en_windows() {
    for (titulo, nombre) in [
        ("Un plan", "Un plan.md"),
        ("¿Qué es A/B: \"x\" <y>|z*?", "Qué es A B x y z.md"),
        ("ruta\\de\\algo\n", "ruta de algo.md"),
        ("Acabado en punto...", "Acabado en punto.md"),
        (".env", "env.md"),
        ("CON", "_CON.md"),
        ("nul.txt", "_nul.txt.md"),
        ("com1", "_com1.md"),
        ("LPT²", "_LPT².md"),
        ("Consola", "Consola.md"),
        ("???", "Conversación.md"),
        ("  . . ", "Conversación.md"),
        ("foto\u{202E}gpj.exe", "foto gpj.exe.md"),
        ("👍 bien", "👍 bien.md"),
    ] {
        assert_eq!(file_name(titulo, "Conversación"), nombre, "{titulo:?}");
    }
    let largo = file_name(&"ñ".repeat(500), "x");
    assert_eq!(largo.chars().count(), MAX_NAME_CHARS + 3);
}

/// Los nombres propuestos se crean de verdad en disco.
#[test]
fn se_escribe_en_disco_y_un_fallo_se_dice() {
    let dir = std::env::temp_dir().join(format!("lawa-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for titulo in ["¿A/B: \"x\"?", "CON", "nul.txt", "👍", &"ñ".repeat(500)] {
        let path = dir.join(file_name(titulo, "x"));
        write(&path, &suelto("hola ñ"), &|_| None).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "hola ñ",
            "{titulo}"
        );
        assert!(path.metadata().unwrap().is_file(), "{titulo}");
    }
    // Una carpeta no es un archivo.
    let error = write(&dir, &suelto("x"), &|_| None).unwrap_err();
    assert_eq!(error.code, "conversation.export.write");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn lee_la_conversacion_de_la_base_y_si_no_puede_lo_dice() {
    let dir = std::env::temp_dir().join(format!("lawa-export-db-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let storage = StorageState::open(&dir.join("c.sqlite3"));
    let request = |id: &str| ExportRequestDto {
        conversation_id: id.to_string(),
        dialog_title: String::new(),
        file_type: String::new(),
        untitled: "Conversación".to_string(),
        texts: textos(),
    };
    storage
        .conversation_create(
            serde_json::from_value(serde_json::json!({
                "id": "c1", "title": "¿Vale?", "systemPrompt": "Sé breve.",
                "createdAtMs": 0, "updatedAtMs": 0
            }))
            .unwrap(),
        )
        .unwrap();
    let file = prepare(&storage, &request("c1"), &|_| true).unwrap();
    assert_eq!(file.name, "Vale.md");
    assert!(file.text.starts_with("# ¿Vale?\n\nEmpezada el 1"));
    assert!(file.text.contains("\n## Instrucciones\n\nSé breve.\n"));

    let error = prepare(&storage, &request("otra"), &|_| true).unwrap_err();
    assert_eq!(error.code, "conversation.export.storage");
    assert_eq!(
        serde_json::to_value(&error).unwrap()["params"]["code"],
        "conversationNotFound"
    );
    drop(storage);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dice_que_habilidades_se_cargaron_para_contestar() {
    let step = |position, tool: &str, target: &str, status: &str| StoredStep {
        position,
        source: "skill".to_string(),
        tool: tool.to_string(),
        target: Some(target.to_string()),
        status: status.to_string(),
        total: Some(60),
        ..StoredStep::default()
    };
    let mut entera = conversacion(
        "Actas",
        vec![pregunta("Hazla"), respuesta("Aquí va el acta.")],
    );
    entera.messages[1].id = "r".to_string();
    entera.steps.insert(
        "r".to_string(),
        vec![
            step(1, "use_skill", "acta-reunion", "done"),
            step(2, "activate_skill", "tarifas", "done"),
            step(3, "activate_skill", "no-cabia", "failed"),
            step(4, "read_skill_file", "references/a.md", "done"),
            // Pedir una que ya tenía no es cargarla.
            StoredStep {
                total: None,
                ..step(5, "activate_skill", "ya-la-tenia", "done")
            },
        ],
    );
    let text = compose(&entera, &[], "hoy", &|_| "ayer".to_string(), &textos());
    assert!(
        text.contains("ayer\n\nHabilidades cargadas: acta-reunion, tarifas\n\nAquí va el acta."),
        "{text}"
    );
    assert_eq!(text.matches("Habilidades cargadas").count(), 1);
}

/// Cuáles se usaron, y ni un dato de los que se enviaron (T9, fase 2d).
/// De un PDF o un Excel no se guarda el archivo, ni ahí se copia lo que decía (T13).
#[test]
fn dice_que_archivos_llevaba_cada_pregunta() {
    let file = |name: &str| crate::storage::StoredAttachment {
        id: "a".to_string(),
        kind: crate::storage::AttachmentKind::Document,
        name: name.to_string(),
        format: "pdf".to_string(),
        bytes: 1,
        facts: serde_json::Value::Null,
    };
    let mut conversation = conversacion("x", vec![pregunta("¿Qué dice?")]);
    let id = conversation.messages[0].id.clone();
    let files = vec![file("contrato.pdf"), file("<b>ventas</b>.xlsx")];
    conversation.attachments.insert(id, files);
    let text = archivo(&conversation);
    let wanted = "Archivos adjuntos: contrato.pdf, \\<b\\>ventas\\<\\/b\\>\\.xlsx\n\n¿Qué dice?";
    assert!(text.contains(wanted), "{text}");
}

/// Un documento sin imágenes.
fn suelto(text: &str) -> ExportFile {
    ExportFile {
        name: "x.md".to_string(),
        text: text.to_string(),
        pictures: Vec::new(),
        folder: "imágenes".to_string(),
    }
}

#[test]
fn las_imagenes_van_en_una_carpeta_al_lado_y_se_ven_en_su_sitio() {
    let image = |id: &str, name: &str, format: &str| crate::storage::StoredAttachment {
        id: id.to_string(),
        kind: AttachmentKind::Image,
        name: name.to_string(),
        format: format.to_string(),
        bytes: 1,
        facts: serde_json::Value::Null,
    };
    let mut entera = conversacion("Obra", vec![pregunta("¿Qué ves?"), pregunta("¿Y aquí?")]);
    entera.messages[1].id = "dos".to_string();
    let first = vec![
        image("a", "plano [1].png", "png"),
        image("b", "foto.jpg", "jpeg"),
        image("perdida", "otra.png", "png"),
    ];
    entera.attachments.insert("m".to_string(), first);
    // La misma, otra vez: no se copia dos veces.
    entera
        .attachments
        .insert("dos".to_string(), vec![image("a", "plano [1].png", "png")]);
    let pictures = pictures_of(&entera, &|id| id != "perdida");
    assert_eq!(
        pictures,
        [("a".into(), "1.png".into()), ("b".into(), "2.jpg".into())]
    );
    let file = ExportFile {
        text: compose(
            &entera,
            &pictures,
            "hoy",
            &|_| "ayer".to_string(),
            &textos(),
        ),
        pictures,
        ..suelto("")
    };

    let dir = std::env::temp_dir().join(format!("forjal-imagenes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let read = |id: &str| Some(id.as_bytes().to_vec());
    let path = dir.join("Obra nueva.md");
    for folder in ["Obra nueva - imágenes", "Obra nueva - imágenes (2)"] {
        write(&path, &file, &read).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // El enlace se entiende aunque la carpeta lleve espacios.
        let links: Vec<String> = Parser::new(&text)
            .filter_map(|event| match event {
                Event::Start(Tag::Image { dest_url, .. }) => Some(dest_url.to_string()),
                _ => None,
            })
            .collect();
        let wanted = ["1.png", "2.jpg", "1.png"].map(|name| format!("{folder}/{name}"));
        assert_eq!(links, wanted);
        assert!(text.contains("Archivos adjuntos: otra.png"), "{text}");
        assert_eq!(std::fs::read(dir.join(folder).join("2.jpg")).unwrap(), b"b");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dice_que_aplicaciones_se_usaron_sin_sus_datos() {
    let step = |position, tool: &str, decision: Option<&str>, error: Option<&str>| StoredStep {
        position,
        source: "app".to_string(),
        tool: tool.to_string(),
        query: Some("mi secreto".to_string()),
        status: if error.is_some() { "failed" } else { "done" }.to_string(),
        error: error.map(str::to_string),
        arguments: Some("{\"texto\":\"mi secreto\"}".to_string()),
        decision: decision.map(str::to_string),
        ..StoredStep::default()
    };
    let mut entera = conversacion("Notas", vec![pregunta("Apunta"), respuesta("Apuntado.")]);
    entera.messages[1].id = "r".to_string();
    entera.steps.insert(
        "r".to_string(),
        vec![
            step(1, "notas/escribir", Some("once"), None),
            step(2, "notas/leer", Some("conversation"), None),
            step(3, "notas/escribir", Some("before"), None),
            // Falló a mitad: pudo hacer algo.
            step(4, "internet/search", Some("once"), Some("appSilent")),
            // A estas no se llegó.
            step(5, "correo/enviar", Some("no"), Some("denied")),
            step(6, "agenda/ver", Some("once"), Some("appNotStarted")),
            step(7, "otra/ver", None, Some("badArguments")),
        ],
    );
    let text = compose(&entera, &[], "hoy", &|_| "ayer".to_string(), &textos());
    assert!(
        text.contains(
            "ayer\n\nAplicaciones usadas: notas (escribir, leer), internet (search)\n\nApuntado."
        ),
        "{text}"
    );
    assert!(
        !text.contains("secreto") && !text.contains("correo"),
        "{text}"
    );
}

/// Los cambios van con su respuesta, y un ``` dentro de uno no se come lo que sigue.
#[test]
fn los_cambios_de_un_proyecto_van_detras_de_su_respuesta() {
    let change = |path: &str, state, line: &str| StoredChange {
        position: 1,
        path: path.to_string(),
        state,
        creates: false,
        added: 1,
        removed: 1,
        hunks: serde_json::json!([{ "oldStart": 3, "newStart": 4, "lines": [" a", "-b", line] }]),
        result: String::new(),
        moved: false,
        base: None,
        edits: serde_json::Value::Null,
        new_folders: 0,
    };
    let mut conversation = conversacion(
        "Con cambios",
        vec![pregunta("Arréglalo"), respuesta("Te propongo dos cosas.")],
    );
    conversation.messages[1].id = "r".to_string();
    conversation.changes.insert(
        "r".to_string(),
        vec![
            change("src/a.js", ChangeState::Applied, "+c"),
            change("leeme_uno.md", ChangeState::Rejected, "+````js"),
        ],
    );
    conversation.messages.push(pregunta("Gracias"));
    let text = compose(
        &conversation,
        &[],
        "hoy",
        &|_| "ayer".to_string(),
        &textos(),
    );
    assert!(
        text.contains(
            "Te propongo dos cosas.\n\n**Cambio en src/a.js** · aplicado\n\n```diff\n\
             @@ -3 +4 @@\n a\n-b\n+c\n```"
        ),
        "{text}"
    );
    assert!(text.contains("· no aplicado\n\n`````diff\n"), "{text}");
    // La pregunta siguiente sigue teniendo su título.
    let titles = Parser::new(&text)
        .filter(|event| {
            matches!(
                event,
                Event::Start(Tag::Heading {
                    level: HeadingLevel::H2,
                    ..
                })
            )
        })
        .count();
    assert_eq!(titles, 3);
}
