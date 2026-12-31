use serde_json::json;

use super::*;
use crate::storage::types::{Follows, MessageRole, MessageStatus, NewConversation, NewMessage};

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn opened(tag: &str) -> (Folder, ConversationStore) {
    let dir = std::env::temp_dir().join(format!("forjal-adjuntos-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = ConversationStore::open(&dir.join("conversations.sqlite3")).unwrap();
    for id in ["c", "d"] {
        let conversation = NewConversation {
            id: id.to_string(),
            title: id.to_string(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        store.create_conversation(conversation).unwrap();
    }
    (Folder(dir), store)
}

fn file(id: &str) -> StoredAttachment {
    StoredAttachment {
        id: id.to_string(),
        kind: AttachmentKind::Document,
        name: format!("{id}.pdf"),
        format: "pdf".to_string(),
        bytes: 1_234,
        facts: json!({ "pages": 3 }),
    }
}

fn ask(
    store: &ConversationStore,
    conversation: &str,
    id: &str,
    follows: Follows,
    attachments: Vec<StoredAttachment>,
) -> Result<(), StorageError> {
    let message = NewMessage {
        id: id.to_string(),
        role: MessageRole::User,
        content: "¿Qué dice?".to_string(),
        created_at_ms: 1,
        follows,
        attachments,
        ..NewMessage::default()
    };
    store.append_message(conversation, message).map(|_| ())
}

#[test]
fn van_con_su_pregunta_y_se_ven_solo_en_su_version() {
    let (_folder, store) = opened("version");
    let two = vec![file("a"), file("b")];
    ask(&store, "c", "uno", Follows::Visible, two.clone()).unwrap();
    // Otra versión de la misma pregunta, con uno de los dos.
    ask(&store, "c", "otra", Follows::Nothing, vec![file("b")]).unwrap();
    let seen = || {
        store
            .get_conversation_with_messages("c")
            .unwrap()
            .unwrap()
            .attachments
    };
    assert_eq!(
        seen(),
        BTreeMap::from([("otra".to_string(), vec![file("b")])])
    );
    store.show_version("c", "uno").unwrap();
    assert_eq!(seen(), BTreeMap::from([("uno".to_string(), two)]));
    assert_eq!(store.attachments_of("c").unwrap().len(), 2);
    assert!(store.attachments_of("d").unwrap().is_empty());
}

#[test]
fn se_van_con_la_conversacion() {
    let (_folder, store) = opened("borrar");
    ask(&store, "c", "uno", Follows::Visible, vec![file("a")]).unwrap();
    ask(&store, "c", "otra", Follows::Nothing, vec![file("a")]).unwrap();
    ask(&store, "d", "dos", Follows::Visible, vec![file("z")]).unwrap();
    let pair = |conversation: &str, id: &str| (conversation.to_string(), id.to_string());
    let mut all = store.attachment_ids().unwrap();
    all.sort();
    // El mismo archivo en dos versiones es uno.
    assert_eq!(all, [pair("c", "a"), pair("d", "z")]);
    store.delete_conversation("c").unwrap();
    assert_eq!(store.attachment_ids().unwrap(), [pair("d", "z")]);
}

#[test]
fn o_se_guarda_todo_o_nada() {
    let (_folder, store) = opened("limites");
    let mut named = file("a");
    named.name = "x".repeat(MAX_NAME_CHARS + 1);
    let mut wordy = file("a");
    wordy.facts = json!("x".repeat(MAX_FACTS_CHARS));
    let crowd = vec![file("a"); MAX_ATTACHMENTS + 1];
    for attachments in [vec![file("b"), named], vec![wordy], crowd] {
        let saved = ask(&store, "c", "uno", Follows::Visible, attachments);
        assert!(
            matches!(saved, Err(StorageError::TooLarge { .. })),
            "{saved:?}"
        );
    }
    let seen = store.get_conversation_with_messages("c").unwrap().unwrap();
    assert!(seen.messages.is_empty() && seen.attachments.is_empty());
    // Una respuesta no lleva archivos.
    let answer = NewMessage {
        id: "r".to_string(),
        role: MessageRole::Assistant,
        status: Some(MessageStatus::Streaming),
        created_at_ms: 1,
        attachments: vec![file("a")],
        ..NewMessage::default()
    };
    let saved = store.append_message("c", answer);
    assert!(
        matches!(saved, Err(StorageError::InvalidInput(_))),
        "{saved:?}"
    );
}
