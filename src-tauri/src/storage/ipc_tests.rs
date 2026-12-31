//! Pruebas del puente IPC del almacenamiento (Fase 2.1E.3B.6.2).
//!
//! Todas usan bases de datos temporales aisladas; jamás la base real de la
//! aplicación. La capa `StorageState` se prueba directa (métodos puros, sin
//! tipos de Tauri); los comandos `#[tauri::command]` son envoltorios finos de
//! extracción de estado + `spawn_blocking` sobre estos mismos métodos.
//! Ejecutar con `--test-threads=1` (convención del proyecto).

use super::ipc::*;
use super::*;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

static DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Directorio temporal con limpieza robusta en Windows (mismo patrón que
/// `tests.rs`: los ficheros `-wal`/`-shm` pueden seguir retenidos al cerrar).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = loop {
            let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = std::env::temp_dir()
                .join("lawa-storage-ipc-tests")
                .join(format!(
                    "lawa-storage-ipc-{}-{}-{}",
                    tag,
                    std::process::id(),
                    n
                ));
            // `create_dir` falla si ya existe: Windows reutiliza los números de
            // proceso y una carpeta que dejó otra ejecución traería sus datos.
            let parent = candidate.parent().expect("tiene carpeta padre");
            std::fs::create_dir_all(parent).expect("crear la carpeta padre");
            if std::fs::create_dir(&candidate).is_ok() {
                break candidate;
            }
        };
        Self { path }
    }

    fn db_path(&self) -> PathBuf {
        self.path.join(DB_FILE_NAME)
    }

    fn open_state(&self) -> StorageState {
        StorageState::open(&self.db_path())
    }

    fn expect_available(state: &StorageState) {
        let status = state.status();
        assert!(
            status.available,
            "la base de pruebas debía estar operativa: {:?}",
            status.error
        );
        assert_eq!(status.schema_version, Some(CURRENT_SCHEMA_VERSION));
        assert!(status.error.is_none());
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..12 {
            if std::fs::remove_dir_all(&self.path).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

// ----------------------------------------------------------------------
// Constructores de conveniencia (lenguaje del DTO, no del dominio)
// ----------------------------------------------------------------------

fn conv(id: &str, title: &str, updated_at_ms: i64) -> NewConversationInputDto {
    NewConversationInputDto {
        id: id.to_string(),
        title: title.to_string(),
        system_prompt: None,
        profile_id: None,
        model_id: None,
        created_at_ms: updated_at_ms,
        updated_at_ms,
    }
}

fn user_msg(id: &str, content: &str, created_at_ms: i64) -> NewMessageInputDto {
    NewMessageInputDto {
        id: id.to_string(),
        role: MessageRole::User,
        content: content.to_string(),
        reasoning_content: None,
        status: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms,
        ..Default::default()
    }
}

fn assistant_msg(id: &str, content: &str, created_at_ms: i64) -> NewMessageInputDto {
    NewMessageInputDto {
        id: id.to_string(),
        role: MessageRole::Assistant,
        content: content.to_string(),
        reasoning_content: None,
        status: Some(MessageStatus::Streaming),
        request_id: None,
        profile_id: None,
        model_id: None,
        created_at_ms,
        ..Default::default()
    }
}

fn progreso_vacio() -> MessageProgressInputDto {
    MessageProgressInputDto {
        content: None,
        reasoning_content: None,
        status: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        usage: None,
        timings: None,
    }
}

fn cierre(status: MessageStatus, content: &str) -> MessageFinishInputDto {
    MessageFinishInputDto {
        status,
        content: content.to_string(),
        reasoning_content: None,
        request_id: None,
        profile_id: None,
        model_id: None,
        finish_reason: None,
        error: None,
        usage: None,
        timings: None,
    }
}

// ----------------------------------------------------------------------
// JSON: los contratos IPC viajan en camelCase, extremo a extremo
// ----------------------------------------------------------------------

/// Recorre un JSON y recoge cualquier clave con guion bajo (snake_case).
/// Espejo del guard de `engines/chat_ipc/tests.rs` (decisión 35): si algún
/// DTO futuro olvida el renombrado, esta prueba lo detecta.
fn collect_snake_case_keys(value: &Value, path: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key.contains('_') {
                    found.push(format!("{path}/{key}"));
                }
                let child_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}/{key}")
                };
                collect_snake_case_keys(child, &child_path, found);
            }
        }
        Value::Array(items) => {
            for (position, child) in items.iter().enumerate() {
                collect_snake_case_keys(child, &format!("{path}[{position}]"), found);
            }
        }
        _ => {}
    }
}

fn assert_camel_case_json(value: &Value) {
    let mut found = Vec::new();
    collect_snake_case_keys(value, "", &mut found);
    assert!(
        found.is_empty(),
        "claves snake_case en el JSON IPC: {found:?}"
    );
}

// ----------------------------------------------------------------------
// Ciclo de vida: apertura, estado, reapertura
// ----------------------------------------------------------------------

#[test]
fn apertura_isolemada_declara_estado_operativo_y_version() {
    let dir = TempDir::new("status");
    let state = dir.open_state();
    TempDir::expect_available(&state);
    // La base real quedó creada dentro del directorio temporal aislado.
    assert!(dir.db_path().exists());
    let status_json = serde_json::to_value(state.status()).unwrap();
    assert_eq!(status_json["available"], true);
    assert_eq!(status_json["schemaVersion"], CURRENT_SCHEMA_VERSION);
    assert_eq!(status_json["error"], Value::Null);
    assert_camel_case_json(&status_json);
}

#[test]
fn reapertura_conserva_todo_lo_persistido() {
    let dir = TempDir::new("reopen");
    let state = dir.open_state();
    TempDir::expect_available(&state);
    state
        .conversation_create(conv("c1", "Reapertura", 1000))
        .unwrap();
    state
        .message_append("c1", user_msg("m1", "Primero", 2000))
        .unwrap();
    state
        .message_append("c1", assistant_msg("m2", "Segundo", 3000))
        .unwrap();
    drop(state);

    let reopened = dir.open_state();
    TempDir::expect_available(&reopened);
    let list = reopened.conversations_list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].message_count, 2);
    let full = reopened.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.conversation.title, "Reapertura");
    assert_eq!(full.messages.len(), 2);
    assert_eq!(full.messages[0].id, "m1");
    assert_eq!(full.messages[1].id, "m2");
}

#[test]
fn lista_vacia_es_lista_vacia_no_error() {
    let dir = TempDir::new("empty");
    let state = dir.open_state();
    assert!(state.conversations_list().unwrap().is_empty());
}

// ----------------------------------------------------------------------
// CRUD de conversaciones
// ----------------------------------------------------------------------

#[test]
fn crud_completo_de_conversaciones() {
    let dir = TempDir::new("crud");
    let state = dir.open_state();
    TempDir::expect_available(&state);

    let created = state
        .conversation_create(conv("c1", "Título inicial", 1000))
        .unwrap();
    assert_eq!(created.id, "c1");
    assert_eq!(created.title, "Título inicial");
    // Los `None` del DTO viajan y vuelven como `None` (nulls preservados).
    assert_eq!(created.system_prompt, None);
    assert_eq!(created.profile_id, None);
    assert_eq!(created.model_id, None);

    let created_b = state
        .conversation_create(conv("c2", "Segunda", 500))
        .unwrap();
    assert_eq!(created_b.id, "c2");

    // Orden del store: updated_at_ms descendente, id ascendente de desempate.
    let list = state.conversations_list().unwrap();
    assert_eq!(
        list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        vec!["c1", "c2"]
    );

    state.conversation_rename("c1", "Nuevo título").unwrap();
    let full = state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.conversation.title, "Nuevo título");
    // Renombrar no es actividad de chat: no reordena la lista.
    assert_eq!(full.conversation.updated_at_ms, 1000);

    assert!(state.conversation_delete("c1").unwrap());
    assert!(!state.conversation_delete("c1").unwrap());
    assert!(state.conversation_get("c1").unwrap().is_none());
    assert_eq!(state.conversations_list().unwrap().len(), 1);
}

#[test]
fn conversacion_inexistente_es_null_en_get() {
    let dir = TempDir::new("get-miss");
    let state = dir.open_state();
    assert!(state.conversation_get("no-existe").unwrap().is_none());
}

#[test]
fn renombrar_conversacion_inexistente_declara_not_found() {
    let dir = TempDir::new("rename-miss");
    let state = dir.open_state();
    let err = state.conversation_rename("fantasma", "Título").unwrap_err();
    assert_eq!(err.code, "conversationNotFound");
    assert!(err.message.contains("fantasma"));
}

#[test]
fn creacion_duplicada_es_conflicto_no_actualizacion() {
    let dir = TempDir::new("dup-create");
    let state = dir.open_state();
    state
        .conversation_create(conv("c1", "Primera", 1000))
        .unwrap();
    let err = state
        .conversation_create(conv("c1", "Segunda", 2000))
        .unwrap_err();
    assert_eq!(err.code, "conversationIdAlreadyExists");
    assert!(err.message.contains("c1"));
    // La primera quedó intacta.
    let full = state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.conversation.title, "Primera");
    assert_eq!(full.conversation.updated_at_ms, 1000);
}

#[test]
fn mensaje_duplicado_es_conflicto() {
    let dir = TempDir::new("dup-msg");
    let state = dir.open_state();
    state.conversation_create(conv("c1", "T", 1000)).unwrap();
    state
        .message_append("c1", user_msg("m1", "Hola", 2000))
        .unwrap();
    let err = state
        .message_append("c1", user_msg("m1", "Otra vez", 3000))
        .unwrap_err();
    assert_eq!(err.code, "messageIdAlreadyExists");
    // El contenido original intacto.
    let full = state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.messages.len(), 1);
    assert_eq!(full.messages[0].content, "Hola");
}

#[test]
fn append_en_conversacion_inexistente_declara_not_found() {
    let dir = TempDir::new("append-miss");
    let state = dir.open_state();
    let err = state
        .message_append("fantasma", user_msg("m1", "Hola", 1000))
        .unwrap_err();
    assert_eq!(err.code, "conversationNotFound");
    assert!(err.message.contains("fantasma"));
}

// ----------------------------------------------------------------------
// Orden de mensajes (seq, no reloj)
// ----------------------------------------------------------------------

#[test]
fn orden_de_mensajes_por_seq_aunque_los_timestamps_empaten() {
    let dir = TempDir::new("order");
    let state = dir.open_state();
    state
        .conversation_create(conv("c1", "Orden", 1000))
        .unwrap();
    // Los tres con el MISMO created_at_ms: el orden lo fija el seq asignado
    // por el store, no el reloj que aporta el frontend.
    for (id, content) in [("m1", "uno"), ("m2", "dos"), ("m3", "tres")] {
        state
            .message_append("c1", user_msg(id, content, 5000))
            .unwrap();
    }
    let full = state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(
        full.messages
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["m1", "m2", "m3"]
    );
    assert_eq!(
        full.messages.iter().map(|m| m.seq).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    // El turno toca la actividad de la conversación con su timestamp.
    assert_eq!(full.conversation.updated_at_ms, 5000);
}

#[test]
fn orden_se_mantiene_tras_reapertura_y_renombrado() {
    let dir = TempDir::new("order-reopen");
    let state = dir.open_state();
    state
        .conversation_create(conv("c1", "Orden", 1000))
        .unwrap();
    state
        .message_append("c1", user_msg("m1", "A", 2000))
        .unwrap();
    state.conversation_rename("c1", "Renombrada").unwrap();
    state
        .message_append("c1", assistant_msg("m2", "B", 3000))
        .unwrap();
    drop(state);

    let reopened = dir.open_state();
    let full = reopened.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.conversation.title, "Renombrada");
    assert_eq!(
        full.messages
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["m1", "m2"]
    );
    // El seq continúa tras el renombrado: la secuencia es persistente.
    assert_eq!(full.messages[1].seq, 2);
}

// ----------------------------------------------------------------------
// Unicode: español, ñ, emoji y puntos Unicode (no bytes)
// ----------------------------------------------------------------------

#[test]
fn unicode_emoji_y_espanol_sobreviven_ida_y_vuelta() {
    let dir = TempDir::new("unicode");
    let state = dir.open_state();
    let titulo = "Conversación «ñ» con emoji 🧩 y comillas «españolas»".to_string();
    let contenido = "¿Por qué? — Ñoño 🇪🇸 🚀 你好 ∧ ¬p → q".to_string();
    let razon = "Razonó en español: «primero ñ, luego emoji 🧠»".to_string();

    state
        .conversation_create(NewConversationInputDto {
            id: "c-ñ1".to_string(),
            title: titulo.clone(),
            system_prompt: Some("Sistema: sé claro 🙂".to_string()),
            profile_id: Some("perfil-ñ".to_string()),
            model_id: Some("Qwen3.8-Flash-Next UD-IQ2_XS 🧩".to_string()),
            created_at_ms: 1000,
            updated_at_ms: 1000,
        })
        .unwrap();
    state
        .message_append(
            "c-ñ1",
            NewMessageInputDto {
                id: "m-ñ1".to_string(),
                role: MessageRole::User,
                content: contenido.clone(),
                reasoning_content: None,
                status: None,
                request_id: Some("req-🔤".to_string()),
                profile_id: None,
                model_id: None,
                created_at_ms: 2000,
                ..Default::default()
            },
        )
        .unwrap();

    // La base solo puede estar abierta en exclusiva por un almacén: el estado
    // anterior tiene que soltarse antes de reabrir (2.1E.3B.6.4-D). La
    // garantía que esta prueba comprueba —que lo escrito sobrevive a una
    // reapertura— es exactamente la misma.
    drop(state);
    let reopened_state = dir.open_state();
    let full = reopened_state.conversation_get("c-ñ1").unwrap().unwrap();
    assert_eq!(full.conversation.title, titulo);
    assert_eq!(
        full.conversation.system_prompt.as_deref(),
        Some("Sistema: sé claro 🙂")
    );
    assert_eq!(
        full.messages[0].content, contenido,
        "el contenido Unicode debe volver idéntico"
    );
    assert_eq!(full.messages[0].request_id.as_deref(), Some("req-🔤"));

    // Progreso con razonamiento Unicode: m-ñ1 es de usuario, el progreso debe
    // rechazarse; el razonamiento Unicode se comprueba con un turno real del
    // asistente más abajo.
    let err = reopened_state
        .message_progress("m-ñ1", progreso_vacio())
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");

    reopened_state
        .message_append("c-ñ1", assistant_msg("m-ñ2", "Inicio", 3000))
        .unwrap();
    let finished = reopened_state
        .message_finish(
            "m-ñ2",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "Respuesta final con emoji 🎉".to_string(),
                reasoning_content: Some(razon),
                request_id: None,
                profile_id: None,
                model_id: Some("basalt/qwen-ñ".to_string()),
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: Some(StoredUsage {
                    prompt_tokens: 10,
                    completion_tokens: 20,
                    total_tokens: 30,
                }),
                timings: Some(StoredTimings {
                    prompt_ms: Some(12.5),
                    prompt_per_second: Some(800.0),
                    prompt_per_token_ms: Some(1.25),
                    predicted_ms: None,
                    predicted_per_second: None,
                    predicted_per_token_ms: None,
                }),
            },
        )
        .unwrap();
    assert_eq!(
        finished.reasoning_content.as_deref(),
        Some("Razonó en español: «primero ñ, luego emoji 🧠»")
    );
    assert_eq!(finished.timings.unwrap().predicted_ms, None);
}

// ----------------------------------------------------------------------
// Entrada inválida y límites declarados
// ----------------------------------------------------------------------

#[test]
fn ids_vacios_o_con_control_se_rechan_con_invalid_input() {
    let dir = TempDir::new("bad-id");
    let state = dir.open_state();
    let err = state.conversation_create(conv("", "T", 1000)).unwrap_err();
    assert_eq!(err.code, "invalidInput");
    let err = state
        .conversation_create(conv("c\n1", "T", 1000))
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");
    state.conversation_create(conv("c1", "T", 1000)).unwrap();
    let err = state
        .message_append("c1", user_msg("m\t1", "Hola", 2000))
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");
}

#[test]
fn titulo_demasiado_largo_se_declara_no_se_trunca() {
    let dir = TempDir::new("too-long");
    let state = dir.open_state();
    let titulo_largo = "t".repeat(MAX_TITLE_CHARS + 1);
    let err = state
        .conversation_create(conv("c1", &titulo_largo, 1000))
        .unwrap_err();
    assert_eq!(err.code, "tooLarge");
    assert!(state.conversations_list().unwrap().is_empty());
    // En el límite exacto cabe (los límites son inclusivos, en puntos).
    let al_limite = "t".repeat(MAX_TITLE_CHARS);
    state
        .conversation_create(conv("c1", &al_limite, 1000))
        .unwrap();
}

#[test]
fn rol_y_estado_incompatibles_se_rechan_en_el_contrato() {
    let dir = TempDir::new("bad-role");
    let state = dir.open_state();
    state.conversation_create(conv("c1", "T", 1000)).unwrap();
    // Usuario con estado de inferencia: no cabe.
    let err = state
        .message_append(
            "c1",
            NewMessageInputDto {
                status: Some(MessageStatus::Streaming),
                ..user_msg("m1", "Hola", 2000)
            },
        )
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");
    // Asistente sin estado: tampoco.
    let err = state
        .message_append(
            "c1",
            NewMessageInputDto {
                status: None,
                ..assistant_msg("m2", "Hola", 2000)
            },
        )
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");
    // Asistente naciendo terminal: el turno cerrado no admitiría progreso.
    let err = state
        .message_append(
            "c1",
            NewMessageInputDto {
                status: Some(MessageStatus::Completed),
                ..assistant_msg("m3", "Hola", 2000)
            },
        )
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");
    // El progreso tampoco puede establecer un estado terminal.
    state
        .message_append("c1", assistant_msg("m4", "Parcial", 3000))
        .unwrap();
    let err = state
        .message_progress(
            "m4",
            MessageProgressInputDto {
                status: Some(MessageStatus::Cancelled),
                ..progreso_vacio()
            },
        )
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");
    // Y el cierre exige estado terminal.
    let err = state
        .message_finish("m4", cierre(MessageStatus::Streaming, "x"))
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");
}

#[test]
fn rol_desconocido_se_rechaza_en_la_deserializacion() {
    // El rol es enum del dominio: un valor fuera de contrato (p. ej. "system")
    // muere antes de tocar el store, como `ChatRole` en 3B.4.1.
    let json = serde_json::json!({
        "id": "m1", "role": "system", "content": "hola", "createdAtMs": 1000
    });
    assert!(serde_json::from_value::<NewMessageInputDto>(json).is_err());
}

// ----------------------------------------------------------------------
// Progreso parcial: contracto None conserva, Some sustituye
// ----------------------------------------------------------------------

#[test]
fn progreso_parcial_conserva_lo_no_enviado_y_sustituye_lo_enviado() {
    let dir = TempDir::new("progress");
    let state = dir.open_state();
    state.conversation_create(conv("c1", "T", 1000)).unwrap();
    state
        .message_append(
            "c1",
            NewMessageInputDto {
                reasoning_content: Some("Razonamiento inicial".to_string()),
                request_id: Some("req-1".to_string()),
                ..assistant_msg("m1", "Contenido inicial", 2000)
            },
        )
        .unwrap();

    // Lote vacío: todo queda como estaba.
    let after = state.message_progress("m1", progreso_vacio()).unwrap();
    assert_eq!(after.content, "Contenido inicial");
    assert_eq!(
        after.reasoning_content.as_deref(),
        Some("Razonamiento inicial")
    );
    assert_eq!(after.request_id.as_deref(), Some("req-1"));
    assert_eq!(after.status, Some(MessageStatus::Streaming));
    assert!(after.usage.is_none());

    // Lote con contenido y métricas: Some sustituye, lo no enviado se conserva.
    let after = state
        .message_progress(
            "m1",
            MessageProgressInputDto {
                content: Some("Contenido parcial 🧩".to_string()),
                reasoning_content: None,
                status: Some(MessageStatus::Cancelling),
                request_id: None,
                profile_id: Some("perfil-1".to_string()),
                model_id: None,
                usage: Some(StoredUsage {
                    prompt_tokens: 1,
                    completion_tokens: 2,
                    total_tokens: 3,
                }),
                timings: None,
            },
        )
        .unwrap();
    assert_eq!(after.content, "Contenido parcial 🧩");
    assert_eq!(
        after.reasoning_content.as_deref(),
        Some("Razonamiento inicial"),
        "None debe conservar el razonamiento almacenado"
    );
    assert_eq!(after.status, Some(MessageStatus::Cancelling));
    assert_eq!(after.request_id.as_deref(), Some("req-1"));
    assert_eq!(after.profile_id.as_deref(), Some("perfil-1"));
    assert_eq!(after.usage.unwrap().total_tokens, 3);
}

#[test]
fn mensaje_de_usuario_no_admite_progreso_ni_cierre() {
    let dir = TempDir::new("progress-user");
    let state = dir.open_state();
    state.conversation_create(conv("c1", "T", 1000)).unwrap();
    state
        .message_append("c1", user_msg("m1", "Hola", 2000))
        .unwrap();
    let err = state.message_progress("m1", progreso_vacio()).unwrap_err();
    assert_eq!(err.code, "invalidInput");
    let err = state
        .message_finish("m1", cierre(MessageStatus::Completed, "Hola"))
        .unwrap_err();
    assert_eq!(err.code, "invalidInput");
}

#[test]
fn progreso_y_cierre_sobre_mensaje_inexistente_declaran_not_found() {
    let dir = TempDir::new("progress-miss");
    let state = dir.open_state();
    let err = state
        .message_progress("fantasma", progreso_vacio())
        .unwrap_err();
    assert_eq!(err.code, "messageNotFound");
    let err = state
        .message_finish("fantasma", cierre(MessageStatus::Failed, "x"))
        .unwrap_err();
    assert_eq!(err.code, "messageNotFound");
}

// ----------------------------------------------------------------------
// Estados terminales: cierre, reafirmación, conflictos
// ----------------------------------------------------------------------

#[test]
fn cierre_terminal_conserva_el_resto_y_reafirmacion_es_no_op() {
    let dir = TempDir::new("finish");
    let state = dir.open_state();
    state.conversation_create(conv("c1", "T", 1000)).unwrap();
    state
        .message_append(
            "c1",
            NewMessageInputDto {
                reasoning_content: Some("Razonamiento previo".to_string()),
                ..assistant_msg("m1", "Parcial", 2000)
            },
        )
        .unwrap();
    let finished = state
        .message_finish(
            "m1",
            MessageFinishInputDto {
                status: MessageStatus::Completed,
                content: "Final".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: None,
                timings: None,
            },
        )
        .unwrap();
    assert_eq!(finished.status, Some(MessageStatus::Completed));
    assert_eq!(finished.content, "Final");
    assert_eq!(
        finished.reasoning_content.as_deref(),
        Some("Razonamiento previo"),
        "None en finish debe conservar el razonamiento ya guardado"
    );
    assert_eq!(finished.finish_reason.as_deref(), Some("stop"));

    // Reafirmación idéntica (mismo estado, mismo error ausente): no-op tolerado.
    let again = state
        .message_finish("m1", cierre(MessageStatus::Completed, "Ignorado"))
        .unwrap();
    assert_eq!(again.status, Some(MessageStatus::Completed));
    assert_eq!(
        again.content, "Final",
        "la reafirmación no reescribe el texto"
    );
}

#[test]
fn terminal_distinto_es_conflicto_y_el_estado_queda_intacto() {
    let dir = TempDir::new("terminal-conflict");
    let state = dir.open_state();
    state.conversation_create(conv("c1", "T", 1000)).unwrap();
    state
        .message_append("c1", assistant_msg("m1", "Parcial", 2000))
        .unwrap();
    state
        .message_finish("m1", cierre(MessageStatus::Cancelled, "Cancelado"))
        .unwrap();

    let err = state
        .message_finish("m1", cierre(MessageStatus::Completed, "Final"))
        .unwrap_err();
    assert_eq!(err.code, "terminalConflict");
    assert!(err.message.contains("cancelled"));
    assert!(err.message.contains("completed"));

    // Un progreso tardero sobre turno cerrado tampoco pasa.
    let err = state
        .message_progress(
            "m1",
            MessageProgressInputDto {
                content: Some("Escritura tardía".to_string()),
                ..progreso_vacio()
            },
        )
        .unwrap_err();
    assert_eq!(err.code, "terminalConflict");

    // El resultado persistido sigue intacto.
    let full = state.conversation_get("c1").unwrap().unwrap();
    assert_eq!(full.messages[0].status, Some(MessageStatus::Cancelled));
    assert_eq!(full.messages[0].content, "Cancelado");
}

#[test]
fn error_terminal_viaja_junto_al_cierre() {
    let dir = TempDir::new("finish-error");
    let state = dir.open_state();
    state.conversation_create(conv("c1", "T", 1000)).unwrap();
    state
        .message_append("c1", assistant_msg("m1", "Parcial", 2000))
        .unwrap();
    let stored_error = StoredError {
        code: "engineDisconnected".to_string(),
        message: "El motor cerró la conexión a mitad del turno".to_string(),
    };
    let finished = state
        .message_finish(
            "m1",
            MessageFinishInputDto {
                status: MessageStatus::Disconnected,
                content: "Parcial conservado".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: Some(stored_error.clone()),
                usage: None,
                timings: None,
            },
        )
        .unwrap();
    assert_eq!(finished.error.as_ref(), Some(&stored_error));
    // Reafirmación con el MISMO error: no-op. Con error distinto: conflicto.
    state
        .message_finish(
            "m1",
            MessageFinishInputDto {
                status: MessageStatus::Disconnected,
                content: "Parcial conservado".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: Some(stored_error),
                usage: None,
                timings: None,
            },
        )
        .unwrap();
    let err = state
        .message_finish(
            "m1",
            MessageFinishInputDto {
                status: MessageStatus::Disconnected,
                content: "Parcial conservado".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: Some(StoredError {
                    code: "other".to_string(),
                    message: "otro".to_string(),
                }),
                usage: None,
                timings: None,
            },
        )
        .unwrap_err();
    assert_eq!(err.code, "terminalConflict");
}

// ----------------------------------------------------------------------
// Bases ilegibles: se declaran, el archivo jamás se toca
// ----------------------------------------------------------------------

/// Escribe un archivo de basura donde debía ir la base: no es SQLite.
fn escribir_archivo_basura(ruta: &std::path::Path) -> Vec<u8> {
    let basura = b"Esto no es una base de datos SQLite. \
        Solo bytes que nadie interpreto. 1234567890"
        .to_vec();
    std::fs::write(ruta, &basura).unwrap();
    basura
}

#[test]
fn archivo_corrupto_se_declara_y_queda_intacto() {
    let dir = TempDir::new("corrupted");
    let esperado = escribir_archivo_basura(&dir.db_path());

    let state = dir.open_state();
    let status = state.status();
    assert!(!status.available);
    assert_eq!(status.schema_version, None);
    let error = status.error.expect("el fallo de apertura debe declararse");
    assert_eq!(error.code, "corrupted");

    // El archivo está byte a byte como estaba: ni borrado, ni regenerado.
    assert_eq!(std::fs::read(&dir.db_path()).unwrap(), esperado);
    assert!(!dir.path.join(format!("{DB_FILE_NAME}-wal")).exists());

    // Todo método responde con el fallo declarado, sin tocar el archivo.
    let metodos: [(&str, Result<Value, StorageCommandError>); 4] = [
        (
            "list",
            state
                .conversations_list()
                .map(|v| serde_json::to_value(v).unwrap()),
        ),
        (
            "get",
            state
                .conversation_get("c1")
                .map(|v| serde_json::to_value(v).unwrap()),
        ),
        (
            "create",
            state
                .conversation_create(conv("c1", "T", 1000))
                .map(|v| serde_json::to_value(v).unwrap()),
        ),
        (
            "append",
            state
                .message_append("c1", user_msg("m1", "H", 1000))
                .map(|v| serde_json::to_value(v).unwrap()),
        ),
    ];
    for (nombre, resultado) in metodos {
        let err = resultado.expect_err("con base corrupta todo método debe fallar: {nombre}");
        assert_eq!(err.code, "corrupted", "método {nombre}");
    }
    assert_eq!(std::fs::read(&dir.db_path()).unwrap(), esperado);
}

#[test]
fn version_de_esquema_futura_se_declara_y_la_base_queda_intacta() {
    let dir = TempDir::new("future-schema");
    // Creamos una base válida pero de una versión que esta app no conoce.
    let version_futura = CURRENT_SCHEMA_VERSION + 7;
    {
        let conn = rusqlite::Connection::open(dir.db_path()).unwrap();
        conn.pragma_update(None, "user_version", version_futura)
            .unwrap();
        drop(conn);
    }
    let esperado = std::fs::read(&dir.db_path()).unwrap();

    let state = dir.open_state();
    let status = state.status();
    assert!(!status.available);
    let error = status.error.expect("el esquema futuro debe declararse");
    assert_eq!(error.code, "incompatibleSchema");
    assert!(
        error.message.contains(&version_futura.to_string()),
        "el mensaje debe informar la versión encontrada: {}",
        error.message
    );

    // Ni WAL, ni migración, ni un solo byte movido.
    assert_eq!(std::fs::read(&dir.db_path()).unwrap(), esperado);
    assert!(!dir.path.join(format!("{DB_FILE_NAME}-wal")).exists());
    let err = state.conversations_list().unwrap_err();
    assert_eq!(err.code, "incompatibleSchema");
    assert_eq!(std::fs::read(&dir.db_path()).unwrap(), esperado);
}

#[test]
fn mensajes_de_error_no_revelan_rutas_del_sistema() {
    let dir = TempDir::new("no-paths");
    let rutas = [
        dir.path.to_string_lossy().into_owned(),
        dir.db_path().to_string_lossy().into_owned(),
        std::env::temp_dir().to_string_lossy().into_owned(),
    ];
    let state = dir.open_state();

    let fallos = [
        state.conversation_rename("fantasma", "T").map(|_| ()),
        state.conversation_create(conv("", "T", 1000)).map(|_| ()),
        state
            .message_append("fantasma", user_msg("m1", "H", 1000))
            .map(|_| ()),
        state
            .message_progress("fantasma", progreso_vacio())
            .map(|_| ()),
        state
            .message_finish("fantasma", cierre(MessageStatus::Failed, "x"))
            .map(|_| ()),
        state
            .conversation_create(conv("c1", &"t".repeat(MAX_TITLE_CHARS + 1), 1000))
            .map(|_| ()),
    ];
    for (indice, fallo) in fallos.into_iter().enumerate() {
        let err = fallo.expect_err("el fallo {indice} debía declararse");
        for ruta in &rutas {
            assert!(
                !err.message.contains(ruta.as_str()),
                "el mensaje del fallo {indice} ({}) revela una ruta",
                err.message
            );
        }
    }
    // Ni siquiera el estado de una apertura corrupta expone rutas.
    let estado_corrupto = TempDir::new("no-paths-corrupt");
    escribir_archivo_basura(&estado_corrupto.db_path());
    let status = estado_corrupto.open_state().status();
    let error = status.error.unwrap();
    for ruta in &rutas {
        assert!(
            !error.message.contains(ruta.as_str()),
            "el estado de corrupción revela una ruta: {}",
            error.message
        );
    }
}

// ----------------------------------------------------------------------
// Exclusividad entre procesos vista desde el estado IPC (2.1E.3B.6.4-D)
// ----------------------------------------------------------------------

#[cfg(windows)]
use super::lock_xproc::Auxiliar;
#[cfg(windows)]
use super::lock_xproc::MODO_TIENDA;

/// Nombres de los archivos del directorio, ordenados y estables.
fn archivos(dir: &TempDir) -> Vec<String> {
    let mut nombres: Vec<String> = std::fs::read_dir(&dir.path)
        .expect("no se pudo listar el directorio de pruebas")
        .map(|entrada| {
            entrada
                .expect("entrada ilegible")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    nombres.sort();
    nombres
}

#[test]
#[cfg(windows)]
fn otra_instancia_abierta_se_declara_ocupada_y_sigue_todo_bloqueado() {
    let dir = TempDir::new("ocupada");
    // Segunda instancia REAL (otro proceso, mismo código de tienda).
    let mut auxiliar = Auxiliar::lanzar(MODO_TIENDA, &dir.db_path());
    let bytes_antes = std::fs::read(dir.db_path()).expect("la otra instancia debía crear la base");
    let archivos_antes = archivos(&dir);

    let state = dir.open_state();
    let status = state.status();
    // Declarado, no simulado: la persistencia NO está disponible, y no se
    // inventa una versión de esquema ni una base de respaldo.
    assert!(
        !status.available,
        "no puede afirmarse disponibilidad sin exclusividad"
    );
    assert_eq!(status.schema_version, None);
    let error = status.error.expect("la ocupación debe declararse");
    assert_eq!(error.code, "storageOccupied");
    assert!(!error.message.is_empty());

    // El error viaja tipado como `{code, message}` (decisiones 35/37), sin
    // claves snake_case ni rutas.
    let json = serde_json::to_value(&error).unwrap();
    assert_eq!(json["code"], "storageOccupied");
    assert!(json["message"].is_string());
    assert_eq!(json.as_object().unwrap().len(), 2);
    assert!(
        !json
            .to_string()
            .contains(&dir.path.to_string_lossy().into_owned()),
        "el error no puede exponer rutas: {json}"
    );

    // Y todo método responde con EL MISMO fallo declarado: ninguna operación
    // se cuela «porque SQLite podría leer en compartido».
    let metodos: [(&str, Result<Value, StorageCommandError>); 4] = [
        (
            "list",
            state
                .conversations_list()
                .map(|v| serde_json::to_value(v).unwrap()),
        ),
        (
            "get",
            state
                .conversation_get("c1")
                .map(|v| serde_json::to_value(v).unwrap()),
        ),
        (
            "create",
            state
                .conversation_create(conv("c1", "T", 1000))
                .map(|v| serde_json::to_value(v).unwrap()),
        ),
        (
            "append",
            state
                .message_append("c1", user_msg("m1", "H", 1000))
                .map(|v| serde_json::to_value(v).unwrap()),
        ),
    ];
    for (nombre, resultado) in metodos {
        let err = resultado.expect_err("con la base ocupada todo método debe fallar: {nombre}");
        assert_eq!(err.code, "storageOccupied", "método {nombre}");
    }

    // Intacta: ni un byte de la base de la otra instancia, ni archivos nuevos.
    assert_eq!(std::fs::read(dir.db_path()).unwrap(), bytes_antes);
    assert_eq!(archivos_antes, archivos(&dir));

    // Al morir la otra instancia, la siguiente apertura recupera la
    // disponibilidad: el sistema operativo liberó la exclusividad con el
    // proceso, así que el usuario solo tiene que reiniciar la aplicación.
    auxiliar
        .matar()
        .expect("no se pudo terminar al auxiliar de pruebas");
    drop(auxiliar);
    let recuperado = dir.open_state();
    TempDir::expect_available(&recuperado);
    let leida = recuperado
        .conversation_get("conv-auxiliar")
        .unwrap()
        .expect("lo que la otra instancia confirmó debe ser legible tras su muerte");
    assert_eq!(leida.conversation.title, "Escrita por la otra instancia");
}

#[test]
fn una_exclusividad_no_conseguible_se_declara_aparte_y_no_crea_la_base() {
    let dir = TempDir::new("bloqueo-imposible-ipc");
    // Sin poder garantizar la exclusividad, el estado tiene que declararse con
    // su propio código: distinto de «ocupado» y distinto de «base no abrible».
    let base = dir.db_path();
    std::fs::create_dir_all(format!("{}.lock", base.display())).unwrap();

    let state = dir.open_state();
    let status = state.status();
    assert!(!status.available);
    assert_eq!(status.schema_version, None);
    let error = status.error.expect("la imposibilidad debe declararse");
    assert_eq!(error.code, "storageLockUnavailable");

    // No se creó la base «por seguir funcionando».
    assert!(!base.exists(), "{:?}", archivos(&dir));
    let err = state.conversations_list().unwrap_err();
    assert_eq!(err.code, "storageLockUnavailable");
    assert!(!base.exists());
}

#[test]
fn salidas_json_completas_viajan_en_camel_case() {
    let dir = TempDir::new("json-out");
    let state = dir.open_state();
    state
        .conversation_create(NewConversationInputDto {
            id: "c1".to_string(),
            title: "Conversación".to_string(),
            system_prompt: Some("prompt".to_string()),
            profile_id: Some("p1".to_string()),
            model_id: Some("m-model".to_string()),
            created_at_ms: 1000,
            updated_at_ms: 1000,
        })
        .unwrap();
    state
        .message_append("c1", user_msg("m1", "Hola", 2000))
        .unwrap();
    state
        .message_append(
            "c1",
            NewMessageInputDto {
                reasoning_content: Some("piensa".to_string()),
                request_id: Some("req-1".to_string()),
                profile_id: Some("p1".to_string()),
                model_id: Some("m-model".to_string()),
                ..assistant_msg("m2", "Parcial", 3000)
            },
        )
        .unwrap();
    let finished = state
        .message_finish(
            "m2",
            MessageFinishInputDto {
                status: MessageStatus::Failed,
                content: "Parcial".to_string(),
                reasoning_content: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                finish_reason: None,
                error: Some(StoredError {
                    code: "engineDisconnected".to_string(),
                    message: "se cayó".to_string(),
                }),
                usage: Some(StoredUsage {
                    prompt_tokens: 4,
                    completion_tokens: 8,
                    total_tokens: 12,
                }),
                timings: Some(StoredTimings {
                    prompt_ms: Some(5.5),
                    prompt_per_second: Some(727.27),
                    prompt_per_token_ms: Some(1.375),
                    predicted_ms: Some(9.9),
                    predicted_per_second: Some(808.08),
                    predicted_per_token_ms: Some(1.23),
                }),
            },
        )
        .unwrap();

    // Resumen de listado.
    let resumen = state.conversations_list().unwrap().pop().unwrap();
    let json = serde_json::to_value(&resumen).unwrap();
    assert_eq!(json["messageCount"], 2);
    assert_eq!(json["createdAtMs"], 1000);
    assert_camel_case_json(&json);

    // Conversación completa con mensajes (incluye usage/timings/error/None).
    let full = state.conversation_get("c1").unwrap().unwrap();
    let json = serde_json::to_value(&full).unwrap();
    assert_eq!(json["systemPrompt"], "prompt");
    assert_eq!(json["profileId"], "p1");
    assert_eq!(json["modelId"], "m-model");
    assert_eq!(json["messages"][0]["status"], Value::Null);
    assert_eq!(json["messages"][0]["role"], "user");
    assert_eq!(json["messages"][1]["role"], "assistant");
    assert_eq!(json["messages"][1]["status"], "failed");
    assert_eq!(json["messages"][1]["seq"], 2);
    assert_eq!(json["messages"][1]["error"]["code"], "engineDisconnected");
    assert_eq!(json["messages"][1]["usage"]["totalTokens"], 12);
    assert_eq!(json["messages"][1]["timings"]["promptMs"], 5.5);
    assert_camel_case_json(&json);

    // El registro devuelto por cada comando de escritura también.
    assert_camel_case_json(&serde_json::to_value(&finished).unwrap());
    let json =
        serde_json::to_value(state.conversation_create(conv("c2", "Otra", 4000)).unwrap()).unwrap();
    assert_eq!(json["createdAtMs"], 4000);
    assert_camel_case_json(&json);

    // El error del comando: forma {code, message} y camelCase.
    let err = state.conversation_rename("fantasma", "T").unwrap_err();
    let json = serde_json::to_value(&err).unwrap();
    assert_eq!(json["code"], "conversationNotFound");
    assert!(json["message"].as_str().unwrap().contains("fantasma"));
    assert_camel_case_json(&json);
}

#[test]
fn entradas_json_del_frontend_se_leen_en_camel_case() {
    // Contrato real que mandará 2.1E.3B.6.3: camelCase en todas las claves,
    // incluidos los tipos hoja anidados (usage/timings/error).
    let json = serde_json::json!({
        "status": "cancelled",
        "content": "texto final",
        "reasoningContent": "razón",
        "requestId": "req-9",
        "profileId": "p1",
        "modelId": "modelo-x",
        "finishReason": "stop",
        "error": { "code": "engineDisconnected", "message": "se cayó" },
        "usage": { "promptTokens": 3, "completionTokens": 6, "totalTokens": 9 },
        "timings": {
            "promptMs": 1.5, "promptPerSecond": 666.0, "promptPerTokenMs": 0.5,
            "predictedMs": null, "predictedPerSecond": null, "predictedPerTokenMs": null
        }
    });
    let dto: MessageFinishInputDto = serde_json::from_value(json).unwrap();
    assert_eq!(dto.status, MessageStatus::Cancelled);
    assert_eq!(dto.reasoning_content.as_deref(), Some("razón"));
    assert_eq!(dto.error.as_ref().unwrap().code, "engineDisconnected");
    assert_eq!(dto.usage.unwrap().prompt_tokens, 3);
    assert_eq!(dto.timings.unwrap().prompt_ms, Some(1.5));
    assert_eq!(dto.timings.unwrap().predicted_ms, None);

    // Los campos opcionales pueden omitirse por completo.
    let minimo: NewConversationInputDto = serde_json::from_value(serde_json::json!({
        "id": "c1", "title": "T", "createdAtMs": 1, "updatedAtMs": 2
    }))
    .unwrap();
    assert_eq!(minimo.system_prompt, None);
    let msg: NewMessageInputDto = serde_json::from_value(serde_json::json!({
        "id": "m1", "role": "user", "content": "hola", "createdAtMs": 3
    }))
    .unwrap();
    assert_eq!(msg.role, MessageRole::User);
    assert_eq!(msg.status, None);
    assert_eq!(msg.follows, None);
    // Dónde va lo dice la interfaz; lo que se envió al modelo, solo Rust.
    for (after, esperado) in [
        (serde_json::json!(null), None),
        (serde_json::json!("m0"), Some("m0".to_string())),
    ] {
        let msg: NewMessageInputDto = serde_json::from_value(serde_json::json!({
            "id": "m1", "role": "assistant", "content": "", "createdAtMs": 3,
            "follows": { "after": after }, "unreadMessages": 9, "thinking": "off"
        }))
        .unwrap();
        assert_eq!(msg.follows, Some(FollowsDto { after: esperado }));
        assert_eq!((msg.unread_messages, msg.thinking), (None, None));
    }
    let progreso: MessageProgressInputDto = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(progreso.content, None);
    assert_eq!(progreso.usage, None);
}
