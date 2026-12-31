use super::*;
use crate::storage::types::{NewConversation, ProjectKind, ProjectRecord};

struct Base {
    dir: std::path::PathBuf,
    store: Option<ConversationStore>,
}

impl Base {
    /// Las conversaciones `c` y `d` y el proyecto `p`, que comparte nombre con `c`.
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("forjal-encendido-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = ConversationStore::open(&dir.join("conversations.sqlite3")).unwrap();
        for id in ["c", "d"] {
            store
                .create_conversation_in(
                    None,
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
        }
        store
            .project_opened(ProjectRecord {
                id: "c".to_string(),
                name: "p".to_string(),
                kind: ProjectKind::Folder,
                path: "C:\\p".to_string(),
                created_at_ms: 1,
                opened_at_ms: 1,
            })
            .unwrap();
        Self {
            dir,
            store: Some(store),
        }
    }

    fn store(&self) -> &ConversationStore {
        self.store.as_ref().unwrap()
    }

    fn on(&self, place: &Place) -> Vec<(String, String, String)> {
        self.store()
            .switches(place)
            .unwrap()
            .into_iter()
            .map(|switch| (switch.kind, switch.name, switch.fingerprint))
            .collect()
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        self.store = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn talk(id: &str) -> Place {
    Place::Conversation(id.to_string())
}

fn project() -> Place {
    Place::Project("c".to_string())
}

fn switch(kind: &str, name: &str, fingerprint: &str) -> Switch {
    Switch {
        kind: kind.to_string(),
        name: name.to_string(),
        fingerprint: fingerprint.to_string(),
    }
}

fn row(kind: &str, name: &str, fingerprint: &str) -> (String, String, String) {
    (kind.to_string(), name.to_string(), fingerprint.to_string())
}

#[test]
fn se_enciende_en_un_sitio_y_no_en_los_demas() {
    let base = Base::new("sitio");
    let store = base.store();
    store
        .switch_on(&talk("c"), &switch("skill", "acta", "1"))
        .unwrap();
    store
        .switch_on(&talk("c"), &switch("skill", "abono", "1"))
        .unwrap();
    // El proyecto tiene el mismo identificador, y no es el mismo sitio.
    assert!(base.on(&project()).is_empty() && base.on(&talk("d")).is_empty());
    assert_eq!(
        base.on(&talk("c")),
        [row("skill", "acta", "1"), row("skill", "abono", "1")]
    );
    store.switch_off(&talk("c"), "skill", "acta").unwrap();
    store.switch_off(&talk("c"), "skill", "no-estaba").unwrap();
    assert_eq!(base.on(&talk("c")), [row("skill", "abono", "1")]);
}

#[test]
fn dos_con_el_mismo_nombre_no_estan_a_la_vez() {
    let base = Base::new("nombre");
    let store = base.store();
    store
        .switch_on(&project(), &switch("skill", "acta", "1"))
        .unwrap();
    store
        .switch_on(&project(), &switch("projectSkill", "acta", "2"))
        .unwrap();
    assert_eq!(base.on(&project()), [row("projectSkill", "acta", "2")]);
}

#[test]
fn al_actualizarla_sigue_encendida_y_al_quitarla_no() {
    let base = Base::new("sigue");
    let store = base.store();
    for place in [talk("c"), talk("d"), project()] {
        store
            .switch_on(&place, &switch("skill", "acta", "1"))
            .unwrap();
    }
    assert_eq!(store.switched_places("skill", "acta").unwrap(), (2, 1));
    assert_eq!(
        store.switched_places("projectSkill", "acta").unwrap(),
        (0, 0)
    );
    store.switches_follow("skill", "acta", Some("2")).unwrap();
    assert_eq!(base.on(&talk("d")), [row("skill", "acta", "2")]);
    store.switches_follow("skill", "acta", None).unwrap();
    assert_eq!(store.switched_places("skill", "acta").unwrap(), (0, 0));
}

#[test]
fn se_va_con_su_conversacion_y_no_hay_encendido_sin_sitio() {
    let base = Base::new("borra");
    let store = base.store();
    store
        .switch_on(&talk("c"), &switch("skill", "acta", "1"))
        .unwrap();
    store.delete_conversation("c").unwrap();
    assert_eq!(store.switched_places("skill", "acta").unwrap(), (0, 0));
    assert!(
        store
            .switch_on(&talk("no-existe"), &switch("skill", "acta", "1"))
            .is_err()
    );
}

#[test]
fn al_quitar_una_aplicacion_se_va_ella_y_los_permisos_de_sus_herramientas() {
    let base = Base::new("olvidar");
    let store = base.store();
    for (place, kind, name) in [
        (talk("c"), "app", "notas"),
        (project(), "app", "notas"),
        (talk("d"), "appTool", "notas/leer"),
        (talk("d"), "appTool", "notas-2/leer"),
        (talk("d"), "app", "notas-2"),
        (talk("d"), "skill", "notas"),
    ] {
        store.switch_on(&place, &switch(kind, name, "1")).unwrap();
    }
    store.app_forget("notas").unwrap();
    assert!(base.on(&talk("c")).is_empty() && base.on(&project()).is_empty());
    assert_eq!(
        base.on(&talk("d")),
        [
            row("appTool", "notas-2/leer", "1"),
            row("app", "notas-2", "1"),
            row("skill", "notas", "1"),
        ]
    );
}

#[test]
fn una_habilidad_y_una_aplicacion_que_se_llaman_igual_no_se_apagan_entre_si() {
    let base = Base::new("clases");
    let store = base.store();
    let here = talk("c");
    for kind in ["skill", "app", "appTool"] {
        store.switch_on(&here, &switch(kind, "notas", "1")).unwrap();
    }
    let kinds = || -> Vec<String> { base.on(&here).into_iter().map(|(kind, ..)| kind).collect() };
    assert_eq!(kinds(), ["skill", "app", "appTool"]);
    store.switch_off(&here, "app", "notas").unwrap();
    assert_eq!(kinds(), ["skill", "appTool"]);
    // Las dos clases de habilidades sí: el modelo las llama igual.
    store
        .switch_on(&here, &switch("projectSkill", "notas", "1"))
        .unwrap();
    assert_eq!(kinds(), ["appTool", "projectSkill"]);
    store.switch_off(&here, "skill", "notas").unwrap();
    assert_eq!(kinds(), ["appTool"]);
}
