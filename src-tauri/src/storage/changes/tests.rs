use serde_json::json;

use super::*;
use crate::storage::types::{
    MessageRole, MessageStatus, NewConversation, NewMessage, ProjectKind, ProjectRecord,
};

struct Base {
    dir: std::path::PathBuf,
    store: Option<ConversationStore>,
}

impl Base {
    /// Una conversación de un proyecto (`c`) y otra del Chat (`d`), con su pregunta
    /// (`-user`) y su respuesta (`-assistant`).
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("forjal-cambios-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = ConversationStore::open(&dir.join("conversations.sqlite3")).unwrap();
        store
            .project_opened(ProjectRecord {
                id: "p".to_string(),
                name: "p".to_string(),
                kind: ProjectKind::Folder,
                path: "C:\\p".to_string(),
                created_at_ms: 1,
                opened_at_ms: 1,
            })
            .unwrap();
        for (id, project) in [("c", Some("p")), ("d", None)] {
            store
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
                store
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
        Self {
            dir,
            store: Some(store),
        }
    }

    fn store(&self) -> &ConversationStore {
        self.store.as_ref().unwrap()
    }

    fn changes(&self, conversation: &str) -> BTreeMap<String, Vec<StoredChange>> {
        self.store()
            .get_conversation_with_messages(conversation)
            .unwrap()
            .unwrap()
            .changes
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        self.store = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn change(position: i64) -> StoredChange {
    StoredChange {
        position,
        path: "src/ñ.js".to_string(),
        state: ChangeState::Proposed,
        creates: false,
        added: 2,
        removed: 1,
        hunks: json!([{ "oldStart": 1, "newStart": 1, "lines": ["-a", "+b", "+\"c\""] }]),
        result: "r".repeat(64),
        moved: false,
        base: Some("b".repeat(64)),
        edits: json!([{ "old": "a", "new": "b\n\"c\"" }]),
        new_folders: 0,
    }
}

#[test]
fn se_guarda_se_pone_al_dia_y_se_lee_con_su_respuesta() {
    let base = Base::new("guarda");
    let store = base.store();
    store.save_change("c-assistant", &change(2)).unwrap();
    store.save_change("c-assistant", &change(1)).unwrap();
    assert_eq!(
        base.changes("c"),
        BTreeMap::from([("c-assistant".to_string(), vec![change(1), change(2)])])
    );
    let applied = StoredChange {
        state: ChangeState::Applied,
        moved: true,
        new_folders: 2,
        ..change(1)
    };
    store.save_change("c-assistant", &applied).unwrap();
    assert_eq!(
        store.change("c-assistant", 1).unwrap(),
        Some(("p".to_string(), applied))
    );
    assert_eq!(store.change("c-assistant", 9).unwrap(), None);
}

#[test]
fn un_archivo_nuevo_no_tiene_lo_de_antes() {
    let base = Base::new("nuevo");
    let new = StoredChange {
        creates: true,
        base: None,
        ..change(1)
    };
    base.store().save_change("c-assistant", &new).unwrap();
    assert_eq!(base.changes("c")["c-assistant"], [new]);
}

#[test]
fn uno_que_ya_no_cambia_nada_se_quita_si_nadie_lo_aplico() {
    let base = Base::new("vacio");
    let store = base.store();
    let empty = |state| StoredChange {
        state,
        hunks: json!([]),
        ..change(1)
    };
    store.save_change("c-assistant", &change(1)).unwrap();
    store
        .save_change("c-assistant", &empty(ChangeState::Proposed))
        .unwrap();
    assert!(base.changes("c").is_empty());
    store
        .save_change("c-assistant", &empty(ChangeState::Applied))
        .unwrap();
    assert_eq!(base.changes("c")["c-assistant"].len(), 1);
}

#[test]
fn solo_de_una_respuesta_de_un_proyecto() {
    let base = Base::new("solo");
    let store = base.store();
    for message in ["c-user", "no-existe"] {
        assert!(matches!(
            store.save_change(message, &change(1)),
            Err(StorageError::MessageNotFound(_))
        ));
    }
    // En una conversación del Chat no hay dónde aplicarlo.
    store.save_change("d-assistant", &change(1)).unwrap();
    assert_eq!(store.change("d-assistant", 1).unwrap(), None);
    for wrong in [0, MAX_CHANGES + 1] {
        assert!(store.save_change("c-assistant", &change(wrong)).is_err());
    }
}

#[test]
fn se_va_con_su_conversacion() {
    let base = Base::new("borra");
    base.store().save_change("c-assistant", &change(1)).unwrap();
    base.store().delete_conversation("c").unwrap();
    let left: i64 = base
        .store()
        .conn()
        .query_row("SELECT COUNT(*) FROM message_changes", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0);
}
