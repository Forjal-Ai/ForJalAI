//! Auxiliar de pruebas de T0.I5 entre procesos (persistencia y recuperación
//! entre ejecuciones independientes).
//!
//! El ejecutable auxiliar es el propio binario de pruebas re-ejecutándose en
//! modo ignorado (mismo mecanismo que `storage::lock_xproc`): inocuo,
//! aislado y sin dependencias. Nunca se lanza un motor ni se usa la base real
//! de la aplicación: solo rutas que la prueba que lanzó creó en su directorio
//! temporal.
//!
//! Hace falta un PROCESO de verdad por dos motivos (los mismos que en
//! `storage::lock_xproc`):
//!
//! 1. El escenario que importa es una ejecución que ABRE la base, escribe y
//!    muere (o muere de forma inesperada), y una ejecución SIGUIENTE que abre
//!    la misma base y la encuentra tal cual: dos instancias separadas de la
//!    aplicación. Un segundo objeto en este mismo proceso sería otro caso
//!    (aunque la re-apertura con bloqueo real lo cubre, la prueba de T0.I5
//!    exige procesos propios).
//! 2. La terminación inesperada del proceso dueño no es observable desde
//!    dentro: solo un proceso lanzado por la prueba puede morir de forma
//!    abrupta aquí.
//!
//! Modos del auxiliar:
//!
//! - `zsemilla`: siembra varias conversaciones TERMINALES (historial completo
//!   de una ejecución anterior que cerró bien) y termina: la ejecución
//!   siguiente debe encontrarlas íntegras (persistencia entre ejecuciones).
//! - `zinterrumpido`: siembra un turno NO terminal (lo que deja una ejecución
//!   interrumpida a mitad de un turno) y SE QUEDA VIVO con la exclusividad:
//!   la prueba lo termina de forma abrupta y la ejecución siguiente debe
//!   reconciliarlo automáticamente (recuperación tras terminación
//!   inesperada).
//! - `zverificar`: abre la base que la ejecución anterior dejó mutada
//!   (renombrado y borrado) y VERIFICA en este proceso independiente el
//!   estado resultante: renombrado persistente, eliminación persistente y
//!   conservación exacta de las conversaciones no modificadas. Publica su
//!   veredicto («ok» o «error:<detalle>») y termina.

use std::path::Path;
use std::time::Duration;

use crate::storage::ConversationStore;
use crate::storage::lock_xproc::Auxiliar;
use crate::storage::types::{
    MessageFinish, MessageProgress, MessageRole, MessageStatus, NewConversation, NewMessage,
    StoredTimings, StoredUsage,
};

/// Ruta completa del test auxiliar tal como la ve libtest.
const AUXILIAR: &str = "experimental::xproc::auxiliar";

/// Modos del auxiliar (prefijo `z` para que nunca coincidan con un nombre de
/// test al filtrar con `--exact`).
/// Siembra conversaciones terminales y termina (publica «ok»).
pub(crate) const MODO_SEMILLA: &str = "zsemilla";
/// Siembra un turno no terminal y se queda vivo con la exclusividad hasta
/// que lo terminen.
pub(crate) const MODO_INTERRUMPIDO: &str = "zinterrumpido";
/// Verifica en un proceso independiente el estado de la base tras las
/// mutaciones de la ejecución anterior (publica «ok» o «error:<detalle>»).
pub(crate) const MODO_VERIFICAR: &str = "zverificar";

/// Tope duro de vida del auxiliar en modo `zinterrumpido`: ni un bug del
/// propio auxiliar ni un supervisor muerto pueden dejar un proceso sosteniendo
/// la exclusividad más allá de este plazo (mismo contrato que
/// `storage::lock_xproc`).
const VIDA_AUXILIAR: Duration = Duration::from_secs(25);

// ---------------------------------------------------------------------------
// La siembra (datos verdaderos, deterministas y verificables)
// ---------------------------------------------------------------------------

/// Conversación con historial TERMINAL completo (lo que deja una ejecución
/// anterior que cerró bien sus turnos) — la primera de las varias sembradas.
pub(crate) const SEMILLA_CONVERSACION: &str = "conv-semilla";
/// Título sembrado de [`SEMILLA_CONVERSACION`].
pub(crate) const SEMILLA_TITULO: &str = "Conversación sembrada";
/// Contenido del mensaje de usuario sembrado.
pub(crate) const SEMILLA_USUARIO_CONTENIDO: &str = "mensaje sembrado";
/// Contenido del asistente terminal sembrado.
pub(crate) const SEMILLA_ASISTENTE_CONTENIDO: &str = "respuesta completa de la ejecución anterior";
/// Razonamiento del asistente terminal sembrado.
pub(crate) const SEMILLA_ASISTENTE_RAZONAMIENTO: &str = "razonamiento completo";
/// `requestId` del asistente terminal sembrado.
pub(crate) const SEMILLA_ASISTENTE_REQUEST_ID: &str = "req-semilla-completada";
/// Modelo del asistente terminal sembrado.
pub(crate) const SEMILLA_ASISTENTE_MODELO: &str = "modelo-semilla";
/// Fechas sembradas (enteros fijos: las pruebas verifican conservación
/// exacta, no cercanía al reloj).
pub(crate) const SEMILLA_FECHA_MS: i64 = 1_700_000_001_000;

/// Datos deterministas de UNA conversación sembrada con historial terminal
/// completo (usuario + asistente `completed` con métricas): los comparten la
/// siembra (proceso auxiliar), la ejecución que verifica y muta y la
/// verificación entre procesos.
pub(crate) struct SemillaTerminal {
    pub id: &'static str,
    pub titulo: &'static str,
    pub fecha_ms: i64,
    pub usuario_contenido: &'static str,
    pub asistente_contenido: &'static str,
    pub asistente_razonamiento: &'static str,
    pub asistente_request_id: &'static str,
    pub asistente_modelo: &'static str,
    pub usage: StoredUsage,
    pub timings: Option<StoredTimings>,
}

/// Primera conversación sembrada: historial completo con métricas Y tiempos
/// (la que la prueba verifica en detalle y la verificación entre procesos
/// conserva como conversación NO modificada).
pub(crate) const SEMILLA_TERMINAL_1: SemillaTerminal = SemillaTerminal {
    id: SEMILLA_CONVERSACION,
    titulo: SEMILLA_TITULO,
    fecha_ms: SEMILLA_FECHA_MS,
    usuario_contenido: SEMILLA_USUARIO_CONTENIDO,
    asistente_contenido: SEMILLA_ASISTENTE_CONTENIDO,
    asistente_razonamiento: SEMILLA_ASISTENTE_RAZONAMIENTO,
    asistente_request_id: SEMILLA_ASISTENTE_REQUEST_ID,
    asistente_modelo: SEMILLA_ASISTENTE_MODELO,
    usage: StoredUsage {
        prompt_tokens: 10,
        completion_tokens: 20,
        total_tokens: 30,
    },
    timings: Some(StoredTimings {
        prompt_ms: Some(5.0),
        prompt_per_second: Some(200.0),
        prompt_per_token_ms: Some(0.005),
        predicted_ms: Some(40.0),
        predicted_per_second: Some(850.0),
        predicted_per_token_ms: Some(0.0012),
    }),
};

/// Segunda conversación sembrada: la que la ejecución siguiente RENOMBRA
/// (mutación protegida por la autoridad interna); su título nuevo es
/// [`RENOMBRO_TITULO`] y lo verifica el proceso auxiliar de comprobación.
pub(crate) const SEMILLA_TERMINAL_2: SemillaTerminal = SemillaTerminal {
    id: "conv-semilla-2",
    titulo: "Segunda conversación sembrada",
    fecha_ms: SEMILLA_FECHA_MS + 1000,
    usuario_contenido: "segundo mensaje sembrado",
    asistente_contenido: "segunda respuesta completa",
    asistente_razonamiento: "segundo razonamiento completo",
    asistente_request_id: "req-semilla-2",
    asistente_modelo: "modelo-semilla-2",
    usage: StoredUsage {
        prompt_tokens: 5,
        completion_tokens: 6,
        total_tokens: 11,
    },
    timings: None,
};

/// Tercera conversación sembrada: la que la ejecución siguiente ELIMINA
/// (borrado persistente con sus mensajes: la FK los elimina en cascada).
pub(crate) const SEMILLA_TERMINAL_3: SemillaTerminal = SemillaTerminal {
    id: "conv-semilla-3",
    titulo: "Tercera conversación sembrada",
    fecha_ms: SEMILLA_FECHA_MS + 2000,
    usuario_contenido: "tercer mensaje sembrado",
    asistente_contenido: "tercera respuesta completa",
    asistente_razonamiento: "tercer razonamiento completo",
    asistente_request_id: "req-semilla-3",
    asistente_modelo: "modelo-semilla-3",
    usage: StoredUsage {
        prompt_tokens: 3,
        completion_tokens: 4,
        total_tokens: 7,
    },
    timings: None,
};

/// Título del renombrado persistente que la ejecución siguiente aplica a la
/// segunda conversación: lo espera el proceso auxiliar de verificación.
pub(crate) const RENOMBRO_TITULO: &str = "Renombrada por una ejecución independiente";

/// Conversación con un turno NO terminal (lo que deja una ejecución
/// interrumpida a mitad de un turno).
pub(crate) const INTERRUMPIDA_CONVERSACION: &str = "conv-interrumpida";
/// Contenido parcial del asistente NO terminal sembrado.
pub(crate) const INTERRUMPIDO_CONTENIDO: &str = "parcial persistido por el persister";
/// Razonamiento parcial del asistente NO terminal sembrado.
pub(crate) const INTERRUMPIDO_RAZONAMIENTO: &str = "razonamiento también persistido";
/// `requestId` sembrado (lo enlaza el persister desde el evento `started`).
pub(crate) const INTERRUMPIDO_REQUEST_ID: &str = "req-semilla-interrumpida";
/// Perfil sembrado del turno interrumpido.
pub(crate) const INTERRUMPIDO_PERFIL: &str = "experimental-test-engine";
/// Modelo sembrado del turno interrumpido.
pub(crate) const INTERRUMPIDO_MODELO: &str = "modelo-semilla";
/// Métricas sembradas del turno interrumpido (un turno interrumpido puede
/// llevar métricas parciales si el motor las informó: la recuperación debe
/// conservarlas).
pub(crate) const INTERRUMPIDO_USAGE: StoredUsage = StoredUsage {
    prompt_tokens: 7,
    completion_tokens: 11,
    total_tokens: 18,
};

/// Test auxiliar: siembra o verifica la base indicada según el modo y
/// publica su veredicto. Sin él no podrían existir las pruebas de T0.I5
/// entre procesos.
#[test]
#[ignore = "auxiliar de las pruebas de persistencia y recuperación de T0.I5"]
fn auxiliar() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(posicion) = args
        .iter()
        .position(|arg| arg == MODO_SEMILLA || arg == MODO_INTERRUMPIDO || arg == MODO_VERIFICAR)
    else {
        std::process::exit(2);
    };
    let Some(vista) = args.get(posicion + 1..posicion + 3) else {
        std::process::exit(2);
    };
    let (db, marca) = (Path::new(&vista[0]), Path::new(&vista[1]));
    match ConversationStore::open(db) {
        Ok(store) => match args[posicion].as_str() {
            MODO_SEMILLA => {
                seed_terminales(&store);
                if std::fs::write(marca, "ok").is_err() {
                    std::process::exit(3);
                }
                // El proceso termina: la exclusividad la libera el sistema
                // operativo (la ejecución siguiente abre la misma base).
            }
            MODO_INTERRUMPIDO => {
                seed_interrumpido(&store);
                if std::fs::write(marca, "ok").is_err() {
                    std::process::exit(3);
                }
                // Se queda VIVO con la exclusividad hasta que la prueba lo
                // termine (terminación inesperada del proceso dueño).
                std::hint::black_box(&store);
                std::thread::sleep(VIDA_AUXILIAR);
                std::process::exit(0);
            }
            _ => {
                // MODO_VERIFICAR: comprueba en ESTE proceso independiente el
                // estado de la base tras las mutaciones de la ejecución
                // anterior y publica su veredicto («ok» o «error:<detalle>»).
                let veredicto = verificar_mutaciones(&store);
                if std::fs::write(marca, veredicto).is_err() {
                    std::process::exit(3);
                }
                std::process::exit(0);
            }
        },
        Err(error) => {
            let _ = std::fs::write(marca, format!("error:{}", error.code()));
            std::process::exit(0);
        }
    }
}

/// Siembra VARIAS conversaciones con historial terminal completo (lo que
/// deja una ejecución anterior que cerró bien sus turnos): la ejecución
/// siguiente debe encontrarlas íntegras (persistencia entre ejecuciones —
/// varias conversaciones, no una—) y la verificación entre procesos compara
/// su conservación exacta.
fn seed_terminales(store: &ConversationStore) {
    semilla_terminales(store, &SEMILLA_TERMINAL_1);
    semilla_terminales(store, &SEMILLA_TERMINAL_2);
    semilla_terminales(store, &SEMILLA_TERMINAL_3);
}

/// Siembra UNA conversación con historial terminal completo (usuario +
/// asistente `completed` con métricas y, si se declaran, tiempos): datos
/// verdaderos, deterministas y verificables.
fn semilla_terminales(store: &ConversationStore, semilla: &SemillaTerminal) {
    store
        .create_conversation(NewConversation {
            id: semilla.id.to_string(),
            title: semilla.titulo.to_string(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: semilla.fecha_ms,
            updated_at_ms: semilla.fecha_ms,
        })
        .expect("la siembra crea su conversación");
    store
        .append_message(
            semilla.id,
            NewMessage {
                id: format!("{}-user", semilla.id),
                role: MessageRole::User,
                content: semilla.usuario_contenido.to_string(),
                reasoning_content: None,
                status: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                created_at_ms: semilla.fecha_ms,
                ..Default::default()
            },
        )
        .expect("la siembra appendea su mensaje de usuario");
    store
        .append_message(
            semilla.id,
            NewMessage {
                id: format!("{}-assistant", semilla.id),
                role: MessageRole::Assistant,
                content: semilla.asistente_contenido.to_string(),
                reasoning_content: Some(semilla.asistente_razonamiento.to_string()),
                status: Some(MessageStatus::Streaming),
                request_id: Some(semilla.asistente_request_id.to_string()),
                profile_id: Some("experimental-test-engine".to_string()),
                model_id: Some(semilla.asistente_modelo.to_string()),
                created_at_ms: semilla.fecha_ms + 1,
                ..Default::default()
            },
        )
        .expect("la siembra appendea su mensaje asistente");
    store
        .finish_message(
            &format!("{}-assistant", semilla.id),
            MessageFinish {
                status: MessageStatus::Completed,
                content: semilla.asistente_contenido.to_string(),
                reasoning_content: Some(semilla.asistente_razonamiento.to_string()),
                request_id: Some(semilla.asistente_request_id.to_string()),
                profile_id: Some("experimental-test-engine".to_string()),
                model_id: Some(semilla.asistente_modelo.to_string()),
                finish_reason: Some("stop".to_string()),
                error: None,
                usage: Some(semilla.usage),
                timings: semilla.timings,
            },
        )
        .expect("la siembra cierra su turno como completed");
}

/// Verificación ENTRE PROCESOS del estado de la base tras las mutaciones de
/// la ejecución anterior (T0.I5-A): renombrado persistente, eliminación
/// persistente y conservación EXACTA de las conversaciones no modificadas.
/// Veredicto: «ok» o «error:<detalle>» (etiquetas estables, sin rutas ni
/// contenido de mensajes: la marca sólo lleva el veredicto).
fn verificar_mutaciones(store: &ConversationStore) -> String {
    // (1) Varias conversaciones: sobreviven las dos que no fueron borradas
    //     (la eliminada ya no figura en el listado).
    let listado = match store.list_conversations() {
        Ok(listado) => listado,
        Err(_) => return "error:listado".to_string(),
    };
    let ids: Vec<&str> = listado.iter().map(|summary| summary.id.as_str()).collect();
    if ids.len() != 2
        || !ids.contains(&SEMILLA_TERMINAL_1.id)
        || !ids.contains(&SEMILLA_TERMINAL_2.id)
    {
        return "error:listado-conversaciones".to_string();
    }
    if ids.contains(&SEMILLA_TERMINAL_3.id) {
        return "error:conversacion-borrada-sigue-en-listado".to_string();
    }

    // (2) Renombrado persistente: la segunda conversación lleva el título
    //     nuevo (no el sembrado).
    let segunda = match store.get_conversation_with_messages(SEMILLA_TERMINAL_2.id) {
        Ok(Some(segunda)) => segunda,
        Ok(None) => return "error:conversacion-renombrada-ausente".to_string(),
        Err(_) => return "error:lectura-renombrada".to_string(),
    };
    if segunda.conversation.title != RENOMBRO_TITULO {
        return "error:titulo-renombrado-no-persistido".to_string();
    }
    // (3) Conservación exacta de la conversación renombrada: sólo cambió el
    //     título (historial intacto).
    if let Some(detalle) = verificar_historial(&segunda.messages, &SEMILLA_TERMINAL_2) {
        return detalle;
    }

    // (4) Conservación exacta de la conversación NO modificada (primera):
    //     título sembrado e historial completo.
    let primera = match store.get_conversation_with_messages(SEMILLA_TERMINAL_1.id) {
        Ok(Some(primera)) => primera,
        Ok(None) => {
            return "error:conversacion-no-modificada-ausente".to_string();
        }
        Err(_) => return "error:lectura-no-modificada".to_string(),
    };
    if primera.conversation.title != SEMILLA_TERMINAL_1.titulo {
        return "error:titulo-no-modificado-alterado".to_string();
    }
    if let Some(detalle) = verificar_historial(&primera.messages, &SEMILLA_TERMINAL_1) {
        return detalle;
    }

    // (5) Eliminación persistente: la conversación borrada ya no existe (ni
    //     su historial: la FK la eliminó en cascada).
    match store.get_conversation_with_messages(SEMILLA_TERMINAL_3.id) {
        Ok(None) => "ok".to_string(),
        Ok(Some(_)) => "error:conversacion-borrada-sigue-existe".to_string(),
        Err(_) => "error:lectura-borrada".to_string(),
    }
}

/// Veredicto de la conservación EXACTA del historial de una conversación
/// sembrada (usuario + asistente `completed`): `None` si todo concuerda,
/// `Some(detalle)` en caso contrario.
fn verificar_historial(
    messages: &[crate::storage::MessageRecord],
    semilla: &SemillaTerminal,
) -> Option<String> {
    if messages.len() != 2 {
        return Some("error:historial-dimension".to_string());
    }
    let user = &messages[0];
    if user.role != MessageRole::User
        || user.content != semilla.usuario_contenido
        || user.created_at_ms != semilla.fecha_ms
    {
        return Some("error:usuario-no-conservado".to_string());
    }
    let assistant = &messages[1];
    if assistant.role != MessageRole::Assistant
        || assistant.status != Some(MessageStatus::Completed)
        || assistant.content != semilla.asistente_contenido
        || assistant.reasoning_content.as_deref() != Some(semilla.asistente_razonamiento)
        || assistant.request_id.as_deref() != Some(semilla.asistente_request_id)
        || assistant.model_id.as_deref() != Some(semilla.asistente_modelo)
        || assistant.usage != Some(semilla.usage)
        || assistant.finish_reason.as_deref() != Some("stop")
        || assistant.error.is_some()
        || assistant.created_at_ms != semilla.fecha_ms + 1
    {
        return Some("error:asistente-no-conservado".to_string());
    }
    None
}

/// Siembra una conversación con un turno NO terminal (`streaming`): lo que
/// queda en la base cuando una ejecución muere a mitad de un turno. Lleva
/// `requestId`, perfil, modelo y métricas parciales (todo lo que el persister
/// pudo haber enlazado antes de la interrupción).
fn seed_interrumpido(store: &ConversationStore) {
    store
        .create_conversation(NewConversation {
            id: INTERRUMPIDA_CONVERSACION.to_string(),
            title: "Turno interrumpido".to_string(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: SEMILLA_FECHA_MS + 1000,
            updated_at_ms: SEMILLA_FECHA_MS + 1000,
        })
        .expect("la siembra crea su conversación");
    store
        .append_message(
            INTERRUMPIDA_CONVERSACION,
            NewMessage {
                id: format!("{INTERRUMPIDA_CONVERSACION}-user"),
                role: MessageRole::User,
                content: SEMILLA_USUARIO_CONTENIDO.to_string(),
                reasoning_content: None,
                status: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                created_at_ms: SEMILLA_FECHA_MS + 1000,
                ..Default::default()
            },
        )
        .expect("la siembra appendea su mensaje de usuario");
    store
        .append_message(
            INTERRUMPIDA_CONVERSACION,
            NewMessage {
                id: format!("{INTERRUMPIDA_CONVERSACION}-assistant"),
                role: MessageRole::Assistant,
                content: INTERRUMPIDO_CONTENIDO.to_string(),
                reasoning_content: Some(INTERRUMPIDO_RAZONAMIENTO.to_string()),
                status: Some(MessageStatus::Streaming),
                request_id: Some(INTERRUMPIDO_REQUEST_ID.to_string()),
                profile_id: Some(INTERRUMPIDO_PERFIL.to_string()),
                model_id: Some(INTERRUMPIDO_MODELO.to_string()),
                created_at_ms: SEMILLA_FECHA_MS + 1001,
                ..Default::default()
            },
        )
        .expect("la siembra appendea su turno no terminal");
    // Métricas parciales del turno interrumpido (si el motor las hubiera
    // informado antes de la interrupción): la recuperación debe conservarlas.
    store
        .save_message_progress(
            &format!("{INTERRUMPIDA_CONVERSACION}-assistant"),
            MessageProgress {
                content: None,
                reasoning_content: None,
                status: None,
                request_id: None,
                profile_id: None,
                model_id: None,
                usage: Some(INTERRUMPIDO_USAGE),
                timings: None,
            },
        )
        .expect("la siembra guarda las métricas parciales");
}

// ---------------------------------------------------------------------------
// El supervisor (lanzador del auxiliar desde las pruebas)
// ---------------------------------------------------------------------------

/// Lanza el auxiliar de siembra en modo `zsemilla` sobre `db` (no devuelve
/// hasta que el auxiliar confirma la siembra y ya terminó).
pub(crate) fn lanzar_semilla(db: &Path) {
    let auxiliar = Auxiliar::lanzar_en(MODO_SEMILLA, db, AUXILIAR);
    // El auxiliar en modo semilla TERMINA solo tras publicar «ok»: el Drop
    // solo limpia la marca (su proceso ya murió; `kill` sobre un proceso
    // muerto es inocuo).
    drop(auxiliar);
}

/// Lanza el auxiliar de turno interrumpido en modo `zinterrumpido` sobre
/// `db` y devuelve el supervisor: la prueba puede TERMINARLO de forma
/// abrupta (terminación inesperada del proceso dueño) o dejarlo morir solo
/// (Drop).
pub(crate) fn lanzar_interrumpido(db: &Path) -> Auxiliar {
    Auxiliar::lanzar_en(MODO_INTERRUMPIDO, db, AUXILIAR)
}

/// Lanza el auxiliar de VERIFICACIÓN entre procesos (`zverificar`) sobre
/// `db`: abre la base —la exclusividad debe estar libre (la ejecución
/// anterior cerró su store)— y comprueba en ESE proceso independiente el
/// estado tras las mutaciones (renombrado persistente, eliminación
/// persistente y conservación exacta de las no modificadas). No devuelve
/// hasta que el auxiliar publica su veredicto: «ok» pasa; «error:<detalle>»
/// hace fallar la prueba con el detalle declarado.
pub(crate) fn lanzar_verificacion(db: &Path) {
    let auxiliar = Auxiliar::lanzar_en(MODO_VERIFICAR, db, AUXILIAR);
    // El veredicto ya fue esperado y comprobado por el lanzador; el proceso
    // de verificación terminó solo: el Drop sólo limpia la marca (mismo
    // patrón que [`lanzar_semilla`]).
    drop(auxiliar);
}
