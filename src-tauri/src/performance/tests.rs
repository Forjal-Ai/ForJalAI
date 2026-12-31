//! Pruebas de Rendimiento (T6, fase 4), con una base real en una carpeta
//! temporal: lo que se cuenta es lo que el chat guarda de verdad.

use super::*;
use crate::engines::golden::assert_golden;
use crate::engines::model_inventory::{FileProfileRef, StrataProfileRef};
use crate::engines::recommender::{SPEED_SAMPLES_READ, measured_speeds};
use crate::storage::store::ANSWER_METRICS_SQL;
use crate::storage::{
    ConversationStore, MessageFinish, MessageRole, NewConversation, NewMessage, StoredError,
    StoredTimings, StoredUsage,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

const GPT_OSS: &str = "llama-cpp:gpt-oss-20b-MXFP4";
const GSQ: &str = "strata:inkling-2-mini/GSQ-RCO-IQ3_S";
/// 2026-12-22 10:00 UTC.
const T0: i64 = 1_797_933_600_000;
const MINUTE: i64 = 60_000;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "lawa-performance-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            if std::fs::create_dir(&dir).is_ok() {
                return Self(dir);
            }
        }
    }

    fn db(&self) -> PathBuf {
        self.0.join("conversations.sqlite3")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Una respuesta tal como la cierra el chat.
#[derive(Clone)]
struct Answer {
    profile: Option<&'static str>,
    model: Option<&'static str>,
    status: MessageStatus,
    tokens: Option<u64>,
    prompt_ms: Option<f64>,
    predicted_ms: Option<f64>,
    speed: Option<f64>,
}

const DONE: Answer = Answer {
    profile: Some("llama_gpt"),
    model: Some("gpt-oss-20b-MXFP4"),
    status: MessageStatus::Completed,
    tokens: Some(200),
    prompt_ms: Some(400.0),
    predicted_ms: Some(3_000.0),
    speed: Some(60.0),
};

fn at(speed: f64) -> Answer {
    Answer {
        speed: Some(speed),
        ..DONE
    }
}

fn broken(status: MessageStatus) -> Answer {
    Answer {
        model: None,
        status,
        tokens: None,
        prompt_ms: None,
        predicted_ms: None,
        speed: None,
        ..DONE
    }
}

/// Guarda una conversación con sus respuestas, una por minuto desde `start`.
fn save(store: &ConversationStore, id: &str, title: &str, start: i64, answers: &[Answer]) {
    store
        .create_conversation(NewConversation {
            id: id.into(),
            title: title.into(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: start,
            updated_at_ms: start,
        })
        .unwrap();
    for (index, answer) in answers.iter().enumerate() {
        let message = format!("{id}-{index}");
        let created_at_ms = start + index as i64 * MINUTE;
        store
            .append_message(
                id,
                NewMessage {
                    id: message.clone(),
                    role: MessageRole::Assistant,
                    content: String::new(),
                    reasoning_content: None,
                    status: Some(MessageStatus::Streaming),
                    request_id: None,
                    profile_id: answer.profile.map(str::to_string),
                    model_id: None,
                    created_at_ms,
                    ..Default::default()
                },
            )
            .unwrap();
        if !answer.status.is_terminal() {
            continue;
        }
        store
            .finish_message(
                &message,
                MessageFinish {
                    status: answer.status,
                    content: "respuesta".into(),
                    reasoning_content: None,
                    request_id: None,
                    profile_id: answer.profile.map(str::to_string),
                    model_id: answer.model.map(str::to_string),
                    finish_reason: None,
                    error: None,
                    usage: answer.tokens.map(|completion_tokens| StoredUsage {
                        prompt_tokens: 10,
                        completion_tokens,
                        total_tokens: completion_tokens + 10,
                    }),
                    timings: Some(StoredTimings {
                        prompt_ms: answer.prompt_ms,
                        prompt_per_second: None,
                        prompt_per_token_ms: None,
                        predicted_ms: answer.predicted_ms,
                        predicted_per_second: answer.speed,
                        predicted_per_token_ms: None,
                    }),
                },
            )
            .unwrap();
    }
}

/// Guarda las conversaciones y las lee por donde lo hace el comando.
fn rows(fill: impl FnOnce(&ConversationStore)) -> PerformanceRows {
    let dir = TempDir::new();
    fill(&ConversationStore::open(&dir.db()).unwrap());
    let state = StorageState::open(&dir.db());
    read_rows(&state).unwrap()
}

fn profiles() -> SavedProfiles {
    let gguf = |id: &str, name: &str, file: &str| FileProfileRef {
        id: id.into(),
        name: name.into(),
        model_path: PathBuf::from(r"C:\modelos").join(file),
    };
    SavedProfiles {
        basalt: Vec::new(),
        strata: vec![StrataProfileRef {
            id: "strata-gsq".into(),
            name: "Inkling".into(),
            family: "inkling-2-mini".into(),
            model: "GSQ-RCO-IQ3_S".into(),
        }],
        llama: vec![
            gguf(
                "llama_gpt",
                "gpt-oss en la tarjeta",
                "gpt-oss-20b-MXFP4.gguf",
            ),
            gguf(
                "llama_gpt-2",
                "gpt-oss con una capa",
                "gpt-oss-20b-MXFP4.gguf",
            ),
            gguf("llama_mio", "Mi modelo", "mi-modelo.gguf"),
        ],
        warning: None,
    }
}

fn model<'a>(report: &'a PerformanceReportDto, key: &str) -> &'a ModelSpeedDto {
    report.models.iter().find(|m| m.key == key).unwrap()
}

/// Un poco de todo: dos perfiles y uno borrado, respuestas cortas, sin
/// tokens, con error, detenidas, a medias, y modelos que no se reconocen.
fn varied(store: &ConversationStore) {
    let on = |profile, speed| Answer {
        profile: Some(profile),
        ..at(speed)
    };
    save(
        store,
        "c1",
        "Resume este texto",
        T0,
        &[
            at(66.94),
            at(60.0),
            at(58.0),
            on("llama_gpt-2", 30.0),
            on("llama_gpt-2", 31.0),
            on("llama_gpt-2", 33.0),
        ],
    );
    save(
        store,
        "c2",
        "=HYPERLINK(\"http://ejemplo\")",
        T0 + 60 * MINUTE,
        &[
            // Las de llama.cpp de antes del 2026-12-22: velocidad sin tokens.
            Answer {
                tokens: None,
                ..at(16.5)
            },
            // Corta: su velocidad no dice nada.
            Answer {
                tokens: Some(3),
                ..at(250.0)
            },
            on("llama_borrado", 61.0),
            broken(MessageStatus::Failed),
            broken(MessageStatus::Disconnected),
            broken(MessageStatus::Cancelled),
        ],
    );
    save(
        store,
        "c3",
        "Otros modelos",
        T0 + 120 * MINUTE,
        &[
            Answer {
                profile: Some("llama_mio"),
                model: Some("mi-modelo"),
                ..at(45.0)
            },
            Answer {
                profile: Some("llama_mio"),
                model: Some("mi-modelo"),
                ..at(47.0)
            },
            Answer {
                profile: Some("strata-gsq"),
                model: None,
                ..at(80.0)
            },
            Answer {
                profile: None,
                model: None,
                ..at(12.0)
            },
        ],
    );
    save(store, "c4", "Sin respuestas", T0 + 180 * MINUTE, &[]);
    save(
        store,
        "c5",
        "Todavía escribiendo",
        T0 + 200 * MINUTE,
        &[broken(MessageStatus::Streaming)],
    );
}

/// El informe, con todo medido en este equipo.
fn compose(rows: &PerformanceRows, profiles: &SavedProfiles) -> PerformanceReportDto {
    super::compose(rows, profiles, &MeasuredHere::default())
}

/// T11: con el disco en otro ordenador, lo de antes sigue en sus conversaciones,
/// pero no dice lo rápido que va aquí.
#[test]
fn lo_medido_en_otro_equipo_no_da_velocidad() {
    let rows = rows(varied);
    let before = compose(&rows, &profiles());
    let after = super::compose(&rows, &profiles(), &MeasuredHere::since(T0 + 30 * MINUTE));
    // Las 6 de c1.
    assert_eq!((before.elsewhere, after.elsewhere), (0, 6));
    let gpt = &model(&after, GPT_OSS).speed;
    assert_eq!((gpt.answers, gpt.counted, gpt.enough), (3, 1, false));
    assert_eq!(gpt.tokens_per_second, Some(61.0));
    assert_eq!(after.conversations, before.conversations);
    assert_eq!(after.summary.answers, before.summary.answers);
    // Tampoco dice lo que tarda en leer.
    let none = super::compose(&rows, &profiles(), &MeasuredHere::since(T0 + 900 * MINUTE));
    assert!(before.summary.prompt_read_ms_median.is_some());
    assert_eq!(none.summary.prompt_read_ms_median, None);
    assert!(none.models.is_empty());
}

#[test]
fn contrato_del_informe() {
    let mut full = compose(&rows(varied), &profiles());
    full.elsewhere = 4;
    let empty = compose(&rows(|_| ()), &SavedProfiles::default());
    assert_eq!(empty.summary.answers, 0);
    assert!(empty.models.is_empty() && empty.conversations.is_empty());
    assert_golden("performance_report", &[full, empty]);
}

#[test]
fn la_velocidad_de_cada_modelo_es_la_del_recomendador() {
    // Aceptación de la fase. Además de los casos raros, más de una ventana de
    // respuestas: las antiguas no cuentan.
    let rows = rows(|store| {
        varied(store);
        let many: Vec<Answer> = (0..30)
            .map(|index| Answer {
                profile: Some("strata-gsq"),
                model: None,
                ..at(if index < 10 {
                    5.0
                } else {
                    70.0 + f64::from(index)
                })
            })
            .collect();
        save(store, "c6", "Larga", T0 + 300 * MINUTE, &many);
    });
    let profiles = profiles();
    let report = compose(&rows, &profiles);
    // Lo mismo que hace `gather_local` con las filas de la base.
    let samples: Vec<SpeedSample> = rows.speeds.iter().cloned().map(SpeedSample::from).collect();
    let recommended = measured_speeds(&samples, &profiles.variants());
    assert_eq!(recommended.len(), 2);
    for theirs in &recommended {
        let ours = &model(&report, &theirs.variant_id).speed;
        assert_eq!(ours.tokens_per_second, Some(theirs.tokens_per_second));
        assert_eq!((ours.counted, ours.enough), (theirs.answers, theirs.counts));
    }
    assert_eq!(
        report.models.iter().filter(|m| m.recognized).count(),
        recommended.len()
    );
    let gsq = &model(&report, GSQ).speed;
    assert_eq!((gsq.answers, gsq.counted), (31, MEASURED_WINDOW));
    // Las 20 últimas van de 80 a 99; ni las lentas ni la de 80 de antes.
    assert_eq!(gsq.tokens_per_second, Some(89.5));
}

#[test]
fn sin_tokens_la_respuesta_cuenta_pero_no_su_velocidad() {
    let report = compose(&rows(varied), &profiles());
    let gpt = model(&report, GPT_OSS);
    // 6 de c1 y 3 de c2: la que no guarda tokens y la corta no dan velocidad.
    assert_eq!((gpt.speed.answers, gpt.speed.counted), (9, 7));
    assert_eq!(gpt.speed.tokens_per_second, Some(58.0));
    let c2 = report.conversations.iter().find(|c| c.id == "c2").unwrap();
    assert_eq!((c2.answers, c2.failed), (3, 2));
    assert_eq!(c2.completion_tokens, None, "no se suma a medias");
    assert_eq!(c2.tokens_per_second, Some(61.0));
    assert_eq!(c2.duration_ms, Some(10_200.0));
}

#[test]
fn desglose_por_perfil_con_la_misma_regla() {
    let report = compose(&rows(varied), &profiles());
    let by = &model(&report, GPT_OSS).profiles;
    let seen: Vec<_> = by
        .iter()
        .map(|p| {
            let speed = &p.speed;
            (
                p.id.as_deref().unwrap(),
                p.name.as_deref(),
                speed.answers,
                speed.counted,
                speed.tokens_per_second,
                speed.enough,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (
                "llama_gpt",
                Some("gpt-oss en la tarjeta"),
                5,
                3,
                Some(60.0),
                true
            ),
            (
                "llama_gpt-2",
                Some("gpt-oss con una capa"),
                3,
                3,
                Some(31.0),
                true
            ),
            // Borrado: se reconoce por el nombre del modelo.
            ("llama_borrado", None, 1, 1, Some(61.0), false),
        ]
    );
    for model in &report.models {
        let parts: usize = model.profiles.iter().map(|p| p.speed.answers).sum();
        assert_eq!(parts, model.speed.answers, "{}", model.key);
    }
}

#[test]
fn lo_no_reconocido_va_aparte_con_su_nombre() {
    let report = compose(&rows(varied), &profiles());
    let keys: Vec<_> = report
        .models
        .iter()
        .map(|m| (m.key.as_str(), m.recognized, m.name.as_deref(), m.engine))
        .collect();
    assert_eq!(
        keys,
        [
            (GPT_OSS, true, Some("gpt-oss 20B"), Some("llama-cpp")),
            (
                GSQ,
                true,
                model(&report, GSQ).name.as_deref(),
                Some("strata")
            ),
            (
                "other:mi-modelo",
                false,
                Some("mi-modelo"),
                Some("llama-cpp")
            ),
            ("other:", false, None, None),
        ]
    );
}

/// Con los nombres de la lista de velocidades, y sin inventar el que no se guardó.
#[test]
fn cada_conversacion_dice_con_que_modelos_contesto() {
    let named = |report: &PerformanceReportDto, id: &str| -> Vec<(String, Option<&str>)> {
        let found = report.conversations.iter().find(|one| one.id == id);
        let models = &found.expect("la conversación").models;
        models.iter().map(|m| (m.name.clone(), m.label)).collect()
    };
    let gpt = ("gpt-oss 20B".to_string(), Some("gpt-oss 20B MXFP4"));
    let mine = ("mi-modelo".to_string(), None);
    let report = compose(&rows(varied), &profiles());
    // Con dos perfiles del mismo modelo, una vez.
    assert_eq!(named(&report, "c1"), std::slice::from_ref(&gpt));
    let gsq = model(&report, GSQ);
    let gsq = (gsq.name.clone().expect("del catálogo"), gsq.label);
    assert_eq!(named(&report, "c3"), [mine.clone(), gsq]);

    let report = compose(
        &rows(|store| {
            let other = Answer {
                profile: Some("llama_mio"),
                model: Some("mi-modelo"),
                ..DONE
            };
            let unknown = Answer {
                profile: None,
                model: None,
                ..DONE
            };
            save(store, "varios", "x", T0, &[DONE, other.clone(), other]);
            save(store, "fallida", "x", T0, &[broken(MessageStatus::Failed)]);
            save(store, "antigua", "x", T0, &[unknown]);
        }),
        &profiles(),
    );
    // El que más contestó, delante.
    assert_eq!(named(&report, "varios"), [mine, gpt.clone()]);
    // De una respuesta que falló lo dice su perfil.
    assert_eq!(named(&report, "fallida"), [gpt]);
    assert_eq!(named(&report, "antigua"), []);
}

#[test]
fn el_resumen_cuenta_por_estado_y_la_lectura_tiene_minimo_y_ventana() {
    let report = compose(&rows(varied), &profiles());
    let summary = &report.summary;
    assert_eq!(
        (
            summary.answers,
            summary.measured,
            summary.failed,
            summary.cancelled
        ),
        (13, 13, 2, 1)
    );
    let reading = |ms: f64| Answer {
        prompt_ms: Some(ms),
        speed: None,
        ..DONE
    };
    let read = |answers: &[Answer]| {
        let rows = rows(|store| save(store, "c", "x", T0, answers));
        compose(&rows, &profiles()).summary
    };
    // Con dos no hay cifra; sin velocidad, no está medida.
    let two = read(&[reading(100.0), reading(200.0)]);
    assert_eq!((two.answers, two.measured), (2, 0));
    assert_eq!(two.prompt_read_ms_median, None);
    // Solo las 20 más recientes, que son las últimas guardadas.
    let mut many = vec![reading(9_000.0); 25];
    many.extend(vec![reading(300.0); MEASURED_WINDOW]);
    assert_eq!(read(&many).prompt_read_ms_median, Some(300.0));
}

#[test]
fn la_duracion_exige_lectura_y_escritura_en_todas() {
    let one = |answer: Answer| {
        let rows = rows(|store| save(store, "c", "x", T0, &[DONE, answer]));
        compose(&rows, &profiles()).conversations[0].duration_ms
    };
    assert_eq!(one(DONE), Some(6_800.0));
    assert_eq!(
        one(Answer {
            prompt_ms: None,
            ..DONE
        }),
        None
    );
    assert_eq!(
        one(Answer {
            predicted_ms: None,
            ..DONE
        }),
        None
    );
    // Solo fallos: aparece, sin cifras.
    let rows = rows(|store| save(store, "c", "x", T0, &[broken(MessageStatus::Failed)]));
    let only = &compose(&rows, &profiles()).conversations[0];
    assert_eq!((only.answers, only.failed), (0, 1));
    assert_eq!(
        (
            only.completion_tokens,
            only.tokens_per_second,
            only.duration_ms
        ),
        (None, None, None)
    );
}

#[test]
fn nada_de_lo_escrito_en_el_chat_sale_de_la_base() {
    // Ni la consulta nombra esas columnas…
    for column in ["content", "error_message", "*"] {
        assert!(!ANSWER_METRICS_SQL.contains(column), "{column}");
    }
    // …ni una frase guardada en cada una aparece en el informe o en el CSV.
    const PHRASE: &str = "frase-secreta-del-chat";
    let rows = rows(|store| {
        save(store, "c", "Título", T0, &[DONE]);
        store
            .append_message(
                "c",
                NewMessage {
                    id: "pregunta".into(),
                    role: MessageRole::User,
                    content: PHRASE.into(),
                    reasoning_content: None,
                    status: None,
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: T0,
                    ..Default::default()
                },
            )
            .unwrap();
        store
            .append_message(
                "c",
                NewMessage {
                    id: "respuesta".into(),
                    role: MessageRole::Assistant,
                    content: String::new(),
                    reasoning_content: None,
                    status: Some(MessageStatus::Streaming),
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: T0,
                    ..Default::default()
                },
            )
            .unwrap();
        store
            .finish_message(
                "respuesta",
                MessageFinish {
                    status: MessageStatus::Failed,
                    content: PHRASE.into(),
                    reasoning_content: Some(PHRASE.into()),
                    request_id: None,
                    profile_id: None,
                    model_id: None,
                    finish_reason: None,
                    error: Some(StoredError {
                        code: "engineRejected".into(),
                        message: PHRASE.into(),
                    }),
                    usage: None,
                    timings: None,
                },
            )
            .unwrap();
    });
    let report = compose(&rows, &profiles());
    assert_eq!(report.summary.failed, 1, "la respuesta sí se cuenta");
    let json = serde_json::to_string(&report).unwrap();
    let (csv, _) = compose_csv(&rows, &profiles(), &request(CsvLanguage::Es));
    assert!(json.contains("Título") && csv.contains("Título"));
    assert!(!json.contains(PHRASE) && !csv.contains(PHRASE));
}

#[test]
fn una_base_que_no_se_abre_es_un_error_y_no_un_informe_vacio() {
    let dir = TempDir::new();
    std::fs::write(dir.db(), "esto no es una base de datos, ni se le parece").unwrap();
    let error = read_rows(&StorageState::open(&dir.db())).unwrap_err();
    assert_eq!(error.code, "performance.error.storage");
    let json = serde_json::to_value(&error).unwrap();
    assert_eq!(crate::ui_text::unregistered(&json), Vec::<String>::new());
}

// ── CSV ──

fn request(language: CsvLanguage) -> CsvRequestDto {
    // La forma en la que lo pide la interfaz.
    serde_json::from_value(serde_json::json!({
        "language": match language { CsvLanguage::Es => "es", CsvLanguage::En => "en" },
        "dialogTitle": "Guardar",
        "fileName": "forjal.csv",
        "fileType": "CSV",
        "columns": {
            "title": "Conversación", "model": "Modelo", "date": "Fecha", "answers": "Respuestas",
            "failed": "Con error", "tokens": "Tokens", "speed": "Tokens/s",
            "seconds": "Segundos",
        },
    }))
    .unwrap()
}

#[test]
fn csv_en_cada_idioma_con_huecos_y_formulas_neutralizadas() {
    let rows = rows(varied);
    let dates: Vec<&str> = rows
        .conversations
        .iter()
        .map(|header| header.created_local.as_str())
        .collect();
    // Hora del equipo donde corre la prueba: se comprueba la forma.
    for date in &dates {
        let shape: String = date
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        assert_eq!(shape, "0000-00-00 00:00");
    }
    // `dates`: c5 y c4 (sin nada que contar), c3, c2 y c1.
    let gsq = model(&compose(&rows, &profiles()), GSQ).label.unwrap();
    let (es, count) = compose_csv(&rows, &profiles(), &request(CsvLanguage::Es));
    assert_eq!(count, 3);
    assert_eq!(
        es,
        format!(
            "\u{FEFF}\"Conversación\";\"Modelo\";\"Fecha\";\"Respuestas\";\"Con error\";\"Tokens\";\"Tokens/s\";\"Segundos\"\r\n\
             \"Otros modelos\";\"mi-modelo, {gsq}\";{};4;0;800;46,0;13,6\r\n\
             \"'=HYPERLINK(\"\"http://ejemplo\"\")\";\"gpt-oss 20B MXFP4\";{};3;2;;61,0;10,2\r\n\
             \"Resume este texto\";\"gpt-oss 20B MXFP4\";{};6;0;1200;45,5;20,4\r\n",
            dates[2], dates[3], dates[4]
        )
    );
    let (en, _) = compose_csv(&rows, &profiles(), &request(CsvLanguage::En));
    assert!(en.contains(&format!(
        "\"Otros modelos\",\"mi-modelo, {gsq}\",{},4,0,800,46.0,13.6\r\n",
        dates[2]
    )));
}

#[test]
fn una_celda_que_empieza_como_formula_queda_en_texto() {
    for title in [
        "=1+1",
        "+34 600",
        "-3 grados",
        "@SUMA(A1)",
        "  =1+1",
        "\t=1",
        "\nhola",
        "\u{FF1D}1",
    ] {
        assert!(text_cell(title).starts_with("\"'"), "{title:?}");
    }
    assert_eq!(text_cell("a = b; c, d"), "\"a = b; c, d\"");
    assert_eq!(
        text_cell("dice \"hola\"\ny sigue"),
        "\"dice \"\"hola\"\"\ny sigue\""
    );
}

#[test]
fn guardar_escribe_el_texto_tal_cual_y_un_fallo_se_dice() {
    let dir = TempDir::new();
    let path = dir.0.join("rendimiento.csv");
    std::fs::write(&path, "lo de antes, más largo que lo nuevo").unwrap();
    write_csv(&path, "\u{FEFF}\"ñ\"\r\n").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "\u{FEFF}\"ñ\"\r\n");
    // Una carpeta no se puede escribir.
    let error = write_csv(&dir.0, "x").unwrap_err();
    assert_eq!(error.code, "performance.error.write");
}

/// Comprobación MANUAL con los datos de este equipo: compara cada velocidad
/// con la del recomendador. Lee una COPIA de la base (`LAWA_REAL_DB_COPY`) y
/// los perfiles de `LAWA_REAL_APP_DATA`; solo imprime cifras, nunca títulos.
#[test]
#[ignore = "manual: datos reales del equipo"]
fn equipo_real_coincide_con_el_recomendador() {
    let copy = std::env::var("LAWA_REAL_DB_COPY").expect("ruta de una COPIA de la base");
    let data = PathBuf::from(std::env::var("LAWA_REAL_APP_DATA").expect("carpeta de datos"));
    let profiles = saved_profiles(
        &crate::engines::store::ProfileStore::new(data.join("profiles")),
        &crate::engines::strata_service::StrataProfileStore::new(data.join("strata-profiles")),
        &crate::engines::llama::LlamaProfileStore::new(data.join("llama-profiles")),
    );
    let state = StorageState::open(Path::new(&copy));
    let report = compose(&read_rows(&state).unwrap(), &profiles);
    println!("{:#?}\n{:#?}", report.summary, report.models);
    println!("conversaciones: {}", report.conversations.len());
    let samples: Vec<SpeedSample> = state
        .speed_samples(SPEED_SAMPLES_READ)
        .into_iter()
        .map(SpeedSample::from)
        .collect();
    let recommended = measured_speeds(&samples, &profiles.variants());
    println!("recomendador: {recommended:#?}");
    for theirs in &recommended {
        let ours = &model(&report, &theirs.variant_id).speed;
        assert_eq!(ours.tokens_per_second, Some(theirs.tokens_per_second));
        assert_eq!(ours.counted, theirs.answers);
    }
}
