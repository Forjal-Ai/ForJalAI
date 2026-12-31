use super::*;
use crate::storage::types::{MessageRole, MessageStatus, NewConversation, NewMessage};

struct Base {
    dir: std::path::PathBuf,
    store: Option<ConversationStore>,
}

impl Base {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("forjal-base-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = ConversationStore::open(&dir.join("conversations.sqlite3")).unwrap();
        Self {
            dir,
            store: Some(store),
        }
    }

    fn store(&self) -> &ConversationStore {
        self.store.as_ref().unwrap()
    }

    fn conversation(&self, project: Option<&str>, id: &str) {
        self.store()
            .create_conversation_in(
                project,
                NewConversation {
                    id: id.to_string(),
                    title: id.to_string(),
                    system_prompt: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: 1,
                    updated_at_ms: 1,
                },
            )
            .unwrap();
        for (role, status) in [
            (MessageRole::User, None),
            (MessageRole::Assistant, Some(MessageStatus::Submitting)),
        ] {
            self.store()
                .append_message(
                    id,
                    NewMessage {
                        id: format!("{id}-{}", role.as_str()),
                        role,
                        content: "x".to_string(),
                        status,
                        created_at_ms: 1,
                        ..NewMessage::default()
                    },
                )
                .unwrap();
        }
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        self.store = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn project(id: &str, path: &str, at: i64) -> ProjectRecord {
    ProjectRecord {
        id: id.to_string(),
        name: id.to_string(),
        kind: ProjectKind::Folder,
        path: path.to_string(),
        created_at_ms: at,
        opened_at_ms: at,
    }
}

fn step(position: i64) -> StoredStep {
    StoredStep {
        position,
        source: "project".to_string(),
        tool: "read_lines".to_string(),
        target: Some("src/a.ts".to_string()),
        status: "done".to_string(),
        first_line: Some(1),
        last_line: Some(80),
        total: Some(200),
        cut: true,
        elapsed_ms: Some(12),
        ..StoredStep::default()
    }
}

#[test]
fn la_misma_carpeta_es_el_mismo_proyecto() {
    let base = Base::new("misma");
    let store = base.store();
    store.project_opened(project("a", "C:\\Web", 1)).unwrap();
    store.project_opened(project("b", "C:\\Otra", 2)).unwrap();
    let again = store.project_opened(project("c", "c:\\web", 3)).unwrap();
    assert_eq!(
        (again.id.as_str(), again.created_at_ms, again.opened_at_ms),
        ("a", 1, 3)
    );
    let ids: Vec<String> = store
        .projects()
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, ["a", "b"]);
}

#[test]
fn las_conversaciones_de_un_proyecto_no_salen_en_el_chat_ni_en_otro() {
    let base = Base::new("aparte");
    let store = base.store();
    store.project_opened(project("a", "C:\\a", 1)).unwrap();
    store.project_opened(project("b", "C:\\b", 1)).unwrap();
    base.conversation(None, "chat");
    base.conversation(Some("a"), "de-a");
    let ids = |project: Option<&str>| -> Vec<String> {
        let list = store.list_conversations_of(project).unwrap();
        list.into_iter().map(|c| c.id).collect()
    };
    assert_eq!(store.list_conversations().unwrap().len(), 1);
    assert_eq!(ids(None), ["chat"]);
    assert_eq!(ids(Some("a")), ["de-a"]);
    assert!(ids(Some("b")).is_empty());
    assert_eq!(store.project_of("de-a").unwrap().as_deref(), Some("a"));
    assert_eq!(store.project_of("chat").unwrap(), None);
    assert_eq!(store.project_of("no-existe").unwrap(), None);
}

#[test]
fn no_hay_conversaciones_de_un_proyecto_que_no_existe() {
    let base = Base::new("huerfana");
    let made = base.store().create_conversation_in(
        Some("no-existe"),
        NewConversation {
            id: "x".to_string(),
            title: String::new(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        },
    );
    assert!(made.is_err());
}

#[test]
fn los_pasos_se_guardan_con_su_respuesta_y_se_borran_con_ella() {
    let base = Base::new("pasos");
    let store = base.store();
    store.project_opened(project("a", "C:\\a", 1)).unwrap();
    base.conversation(Some("a"), "c");
    store.save_step("c-assistant", &step(2)).unwrap();
    store.save_step("c-assistant", &step(1)).unwrap();
    // Su resultado deja de caber: es el mismo paso.
    let dropped = StoredStep {
        dropped: true,
        ..step(1)
    };
    store.save_step("c-assistant", &dropped).unwrap();
    let seen = store.get_conversation_with_messages("c").unwrap().unwrap();
    assert_eq!(seen.steps["c-assistant"], [dropped, step(2)]);
    let json = serde_json::to_value(&seen).unwrap();
    assert_eq!(json["steps"]["c-assistant"][0]["firstLine"], 1);

    store.delete_conversation("c").unwrap();
    let left: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM message_steps", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn un_paso_solo_es_de_una_respuesta_y_tiene_medida() {
    let base = Base::new("pasos-malos");
    let store = base.store();
    base.conversation(None, "c");
    for message in ["c-user", "no-existe"] {
        assert!(matches!(
            store.save_step(message, &step(1)),
            Err(StorageError::MessageNotFound(_))
        ));
    }
    assert!(store.save_step("c-assistant", &step(0)).is_err());
    let long = StoredStep {
        target: Some("x".repeat(5_000)),
        ..step(1)
    };
    assert!(store.save_step("c-assistant", &long).is_err());
}

/// De una aplicación se guarda entero lo que se le envió, y lo que decidió el usuario
/// (T9, fase 2d). Lo que contestó, no.
#[test]
fn de_una_aplicacion_se_guarda_lo_que_se_envio_y_lo_que_se_decidio() {
    let base = Base::new("aplicacion");
    let store = base.store();
    base.conversation(None, "c");
    let long = format!("{{\"texto\":\"{}\"}}", "ñ".repeat(200_000));
    let sent = StoredStep {
        source: "app".to_string(),
        tool: "notas/escribir".to_string(),
        arguments: Some(long),
        decision: Some("once".to_string()),
        ..step(1)
    };
    store.save_step("c-assistant", &sent).unwrap();
    store.save_step("c-assistant", &step(2)).unwrap();
    // Que deje de caber lo que contestó no cambia lo que se envió.
    let dropped = StoredStep {
        dropped: true,
        arguments: None,
        decision: None,
        ..sent.clone()
    };
    store.save_step("c-assistant", &dropped).unwrap();
    let seen = store.get_conversation_with_messages("c").unwrap().unwrap();
    let expected = StoredStep {
        dropped: true,
        ..sent.clone()
    };
    assert_eq!(seen.steps["c-assistant"], [expected, step(2)]);
    let json = serde_json::to_value(&seen).unwrap();
    assert_eq!(json["steps"]["c-assistant"][0]["decision"], "once");
    // De los de ForJalAI no viaja nada nuevo.
    let other = json["steps"]["c-assistant"][1].as_object().unwrap();
    assert!(!other.contains_key("arguments") && !other.contains_key("decision"));

    let endless = StoredStep {
        arguments: Some("x".repeat(MAX_ARGUMENTS_CHARS + 1)),
        ..sent
    };
    assert!(store.save_step("c-assistant", &endless).is_err());
}

/// En el Chat no hay pasos: lo que viaja a la interfaz es lo de siempre.
#[test]
fn sin_pasos_no_cambia_lo_que_viaja() {
    let base = Base::new("sin-pasos");
    base.conversation(None, "c");
    let seen = base.store().get_conversation_with_messages("c").unwrap();
    let json = serde_json::to_value(seen.unwrap()).unwrap();
    assert!(json.get("steps").is_none());
}

/// Con varios pasos se lee varias veces: esa cifra no se compara con las del
/// Chat. La de escritura sí cuenta.
#[test]
fn en_rendimiento_una_respuesta_con_pasos_no_cuenta_lo_que_tardo_en_leer() {
    let base = Base::new("rendimiento");
    let store = base.store();
    store.project_opened(project("a", "C:\\a", 1)).unwrap();
    base.conversation(None, "chat");
    base.conversation(Some("a"), "web");
    store.save_step("web-assistant", &step(1)).unwrap();
    for id in ["chat-assistant", "web-assistant"] {
        store
            .finish_message(
                id,
                crate::storage::types::MessageFinish {
                    status: MessageStatus::Completed,
                    content: "x".to_string(),
                    reasoning_content: None,
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    finish_reason: None,
                    error: None,
                    usage: None,
                    timings: Some(crate::storage::types::StoredTimings {
                        prompt_ms: Some(900.0),
                        prompt_per_second: None,
                        prompt_per_token_ms: None,
                        predicted_ms: Some(500.0),
                        predicted_per_second: Some(40.0),
                        predicted_per_token_ms: None,
                    }),
                },
            )
            .unwrap();
    }
    let rows = store.list_answer_metrics().unwrap();
    let of = |id: &str| rows.iter().find(|row| row.conversation_id == id).unwrap();
    assert_eq!(of("chat").prompt_ms, Some(900.0));
    assert_eq!(of("web").prompt_ms, None);
    assert_eq!(of("web").tokens_per_second, Some(40.0));
}

/// Quitarlo de la lista no borra nada, y al abrir otra vez su carpeta vuelve con sus
/// conversaciones (T9, fase 1c).
#[test]
fn quitar_un_proyecto_de_la_lista_guarda_sus_conversaciones() {
    let base = Base::new("quitar");
    let store = base.store();
    store.project_opened(project("p", "C:\\web", 1)).unwrap();
    store.project_opened(project("q", "C:\\otra", 2)).unwrap();
    base.conversation(Some("p"), "una");
    base.conversation(Some("p"), "dos");
    assert_eq!(store.project_unlist("p").unwrap(), 2);
    let ids = || -> Vec<String> {
        let all = store.projects().unwrap();
        all.into_iter().map(|project| project.id).collect()
    };
    assert_eq!(ids(), ["q"]);
    assert_eq!(store.list_conversations_of(Some("p")).unwrap().len(), 2);
    let back = store
        .project_opened(project("nuevo", "c:\\WEB", 3))
        .unwrap();
    assert_eq!(back.id, "p");
    assert_eq!(ids(), ["p", "q"]);
}
