//! Con un motor de mentira que hace lo que hace llama.cpp b13368, medido el 2026-12-26: cada
//! pregunta deja su conversación en un hueco y pasa las demás a las copias de la RAM; descansando no
//! tiene ninguna; y si no caben dos, la segunda no entra.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use tauri::async_runtime::block_on;

use super::shelf::tests::Desk;
use super::slim::tests::saved as saved_by_the_engine;
use super::*;
use crate::engines::http::test_server::{full_response, spawn_capturing_up_to};

#[derive(Debug, Clone, Default)]
struct FakeSlot {
    conversation: String,
    tokens: u64,
    task: Option<i64>,
}

struct Inside {
    folder: PathBuf,
    slots: Vec<FakeSlot>,
    /// Lo que guarda en la RAM de las que ya no están en un hueco. `None` = no guarda.
    copies: Option<HashMap<String, u64>>,
    /// Los tokens que le caben entre todos los huecos.
    room: u64,
    tasks: i64,
    asleep: bool,
    /// Lo que tarda en escribir un archivo.
    slow: Duration,
    /// No quiere ningún archivo.
    stubborn: bool,
    /// Falla al guardar, con el archivo a medias.
    clumsy: bool,
    /// Los puntos a los que sabe volver, si es de los que los necesitan.
    points: Vec<(u64, usize)>,
}

impl Inside {
    fn wake(&mut self) {
        self.asleep = false;
    }

    fn sleep(&mut self) {
        self.asleep = true;
        self.slots.fill(FakeSlot::default());
        if let Some(copies) = &mut self.copies {
            copies.clear();
        }
    }

    fn act(&mut self, slot: usize, action: &str, file: &str) -> Result<Value, &'static str> {
        self.wake();
        let path = self.folder.join(file);
        match action {
            "save" => {
                let now = &self.slots[slot];
                let text = format!("{}\n{}\n", now.conversation, now.tokens);
                let bytes = saved_by_the_engine(text.as_bytes(), &self.points, None);
                std::fs::write(path, bytes).expect("escribir");
                if self.clumsy {
                    return Err("se ha llenado el disco");
                }
                Ok(json!({ "n_saved": now.tokens }))
            }
            "restore" => {
                let bytes = std::fs::read(path).map_err(|_| "no está")?;
                let text = String::from_utf8_lossy(&bytes);
                let mut lines = text.split('\n');
                let conversation = lines.next().ok_or("no vale")?;
                let tokens: u64 = lines
                    .next()
                    .and_then(|tokens| tokens.parse().ok())
                    .ok_or("no vale")?;
                self.slots[slot] = FakeSlot {
                    task: self.slots[slot].task,
                    ..FakeSlot::default()
                };
                let used: u64 = self.slots.iter().map(|slot| slot.tokens).sum();
                if self.stubborn || used + tokens > self.room {
                    return Err("no cabe");
                }
                self.slots[slot].conversation = conversation.to_string();
                self.slots[slot].tokens = tokens;
                Ok(json!({ "n_restored": tokens }))
            }
            _ => {
                self.slots[slot].conversation.clear();
                self.slots[slot].tokens = 0;
                Ok(json!({ "n_erased": 1 }))
            }
        }
    }
}

type Asked = Arc<Mutex<Vec<(String, String, String)>>>;

/// Un motor de mentira, con su carpeta y su modelo.
struct Fake {
    port: u16,
    inside: Arc<Mutex<Inside>>,
    asked: Asked,
}

const ROOM: u64 = 100_000;

impl Fake {
    fn new(folder: PathBuf) -> Self {
        let inside = Arc::new(Mutex::new(Inside {
            folder,
            slots: vec![FakeSlot::default(); 4],
            copies: Some(HashMap::new()),
            room: ROOM,
            tasks: 0,
            asleep: false,
            slow: Duration::ZERO,
            stubborn: false,
            clumsy: false,
            points: Vec::new(),
        }));
        let state = Arc::clone(&inside);
        let (port, asked) = spawn_capturing_up_to(usize::MAX, move |method, path, body| {
            let json = |status, body: Value| {
                full_response(status, "application/json", body.to_string().as_bytes())
            };
            if method == "GET" && path == "/props" {
                return json(
                    "200 OK",
                    json!({ "is_sleeping": state.lock().unwrap().asleep }),
                );
            }
            if method == "GET" && path == "/slots" {
                let mut now = state.lock().unwrap();
                now.wake();
                let room = now.room;
                let slots = now.slots.iter().enumerate().map(|(id, slot)| {
                    let mut told = json!({ "id": id, "n_ctx": room, "is_processing": false });
                    if let Some(task) = slot.task {
                        told["id_task"] = task.into();
                        told["n_prompt_tokens"] = slot.tokens.into();
                    } else if slot.tokens > 0 {
                        told["n_prompt_tokens"] = slot.tokens.into();
                    }
                    told
                });
                return json("200 OK", slots.collect());
            }
            let action = path.strip_prefix("/slots/").expect("solo huecos");
            let (slot, action) = action.split_once("?action=").expect("con acción");
            let file: Value = serde_json::from_str(body).expect("JSON");
            let file = file.get("filename").and_then(Value::as_str).unwrap_or("");
            if action == "save" {
                std::thread::sleep(state.lock().unwrap().slow);
            }
            let done = state
                .lock()
                .unwrap()
                .act(slot.parse().expect("número"), action, file);
            match done {
                Ok(done) => json("200 OK", done),
                Err(why) => json("400 Bad Request", json!({ "error": { "message": why } })),
            }
        });
        Self {
            port,
            inside,
            asked,
        }
    }

    fn now(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap()
    }

    /// Contesta como llama.cpp. Devuelve lo que ya tenía leído de ella.
    fn chat(&self, conversation: &str, tokens: u64) -> u64 {
        let mut now = self.now();
        now.wake();
        now.tasks += 1;
        let hers = |slot: &FakeSlot| slot.tokens > 0 && slot.conversation == conversation;
        let empty = |slot: &FakeSlot| slot.tokens == 0;
        let slot = now
            .slots
            .iter()
            .position(hers)
            .or_else(|| now.slots.iter().position(empty))
            .unwrap_or(0);
        let copied = now
            .copies
            .as_ref()
            .and_then(|copies| copies.get(conversation));
        let had = if hers(&now.slots[slot]) {
            now.slots[slot].tokens
        } else {
            copied.copied().unwrap_or(0)
        };
        let task = Some(now.tasks);
        now.slots[slot] = FakeSlot {
            conversation: conversation.to_string(),
            tokens,
            task,
        };
        if now.copies.is_some() {
            let mut slots = std::mem::take(&mut now.slots);
            for (at, other) in slots.iter_mut().enumerate() {
                if at != slot && other.tokens > 0 {
                    let copies = now.copies.as_mut().expect("con copias");
                    copies.insert(std::mem::take(&mut other.conversation), other.tokens);
                    other.tokens = 0;
                }
            }
            now.slots = slots;
        }
        had
    }

    /// Lo que se le ha pedido desde la última vez, sin los archivos.
    fn asked(&self) -> Vec<String> {
        let asked = std::mem::take(&mut *self.asked.lock().unwrap());
        asked
            .into_iter()
            .map(|(_, path, _)| path.replace("/slots/", "").replace("?action=", " "))
            .collect()
    }
}

/// ForJalAI, su disco y el motor que tenga en marcha.
struct Home {
    desk: Desk,
    memory: Arc<DiskMemory>,
    fake: Fake,
    generation: u64,
}

const SPEED: f64 = 1_000.0;
const PROGRAM: &str = "motor/llama-server.exe";

impl Home {
    fn new() -> Self {
        Self::with(&[])
    }

    fn with(more: &[&str]) -> Self {
        let desk = Desk::new();
        std::fs::create_dir(desk.root.join("motor")).expect("carpeta");
        for name in ["modelo.gguf", "otro.gguf", PROGRAM, "motor/llama.dll"] {
            std::fs::write(desk.root.join(name), name).expect("escribir");
        }
        let memory = Arc::new(DiskMemory::new(desk.open()));
        let fake = Fake::new(desk.folder());
        let mut home = Self {
            desk,
            memory,
            fake,
            generation: 0,
        };
        home.start("modelo.gguf", more);
        home
    }

    /// Arranca un motor, sin nada leído.
    fn start(&mut self, model: &str, more: &[&str]) {
        self.memory.folder().expect("se puede crear");
        self.fake = Fake::new(self.desk.folder());
        self.generation += 1;
        let model = self.desk.root.join(model);
        let mut args: Vec<String> = ["--model", &model.to_string_lossy(), SAVE_OPTION, "x"]
            .map(str::to_string)
            .to_vec();
        args.extend(more.iter().map(|arg| arg.to_string()));
        if given(&args, "--cache-ram") == Some("0") {
            self.fake.now().copies = None;
        }
        let program = self.desk.root.join(PROGRAM);
        self.memory
            .started(self.generation, self.fake.port, &program, &args);
    }

    fn restart(&mut self) {
        block_on(self.memory.leave(UNHURRIED));
        self.memory.stopped();
        self.start("modelo.gguf", &[]);
    }

    /// ForJalAI se cierra y se vuelve a abrir.
    fn reopen(&mut self) {
        self.memory = Arc::new(DiskMemory::new(self.desk.open()));
        self.start("modelo.gguf", &[]);
    }

    /// Una pregunta que deja la conversación en `tokens`. Devuelve los que ha tenido que leer.
    fn talk(&self, conversation: &str, tokens: u64) -> u64 {
        self.talk_about(conversation, tokens, false)
    }

    /// Lo mismo, con alguna imagen en la conversación.
    fn talk_about(&self, conversation: &str, tokens: u64, images: bool) -> u64 {
        let watch = self
            .memory
            .turn(self.generation, conversation)
            .expect("sabe guardar");
        if images {
            watch.with_images();
        }
        block_on(watch.prepare());
        let had = self.fake.chat(conversation, tokens);
        let asked = tokens - 10;
        let read = asked.saturating_sub(had.min(asked)).max(1);
        watch.answered(Some(&usage(asked, 10)), Some(&reading_of(read)));
        read
    }

    fn open(&self, conversation: &str) {
        block_on(self.memory.open(Some(conversation)));
    }

    fn leave(&self) {
        block_on(self.memory.leave(UNHURRIED));
    }

    /// Lo guardado de esa conversación con el modelo de siempre.
    fn kept(&self, conversation: &str) -> Option<Kept> {
        let model = FileId::of(&self.desk.root.join("modelo.gguf")).expect("está");
        self.memory.shelf.find(conversation, &model)
    }

    fn saved(&self) -> Vec<String> {
        let mut names: Vec<String> = ["a", "b", "c", "d"]
            .into_iter()
            .filter(|name| self.memory.shelf.bytes_of(name).is_some())
            .map(str::to_string)
            .collect();
        names.sort();
        names
    }
}

fn usage(prompt: u64, completion: u64) -> ChatUsage {
    ChatUsage {
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: prompt + completion,
    }
}

/// Lo que dice el motor de haber leído tantos tokens, a [`SPEED`].
fn reading_of(tokens: u64) -> ChatTimings {
    ChatTimings {
        prompt_ms: Some(tokens as f64 / SPEED * 1_000.0),
        prompt_per_second: Some(SPEED),
        prompt_per_token_ms: None,
        predicted_ms: None,
        predicted_per_second: None,
        predicted_per_token_ms: None,
    }
}

const NOTHING: [&str; 0] = [];

#[test]
fn tras_apagar_y_encender_no_la_relee() {
    let mut home = Home::new();
    assert_eq!(
        home.talk("a", 15_000),
        14_990,
        "la primera vez la lee entera"
    );
    home.restart();
    home.open("a");
    assert_eq!(home.fake.asked(), ["/props", "/slots", "0 restore"]);
    assert_eq!(home.talk("a", 15_100), 90, "solo lo nuevo");

    let about = home.memory.about("a");
    assert!(about.works && about.bytes.is_some());
    assert_eq!(
        about.reread_ms,
        Some(15_000),
        "15.000 tokens a 1.000 por segundo"
    );
    assert!(about.recovered_ms.is_some_and(|ms| ms < 15_000));
    assert_eq!(
        home.memory.about("b"),
        AboutDto {
            works: true,
            ..AboutDto::default()
        }
    );
}

#[test]
fn si_no_se_ha_abierto_antes_se_recupera_al_preguntar() {
    let mut home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    home.reopen();
    assert_eq!(home.talk("a", 15_100), 90);
}

#[test]
fn las_que_se_releen_enseguida_no_se_guardan() {
    let home = Home::new();
    home.talk("a", 1_900);
    home.fake.asked();
    home.leave();
    assert_eq!(home.fake.asked(), NOTHING, "ni se le pregunta");
    assert_eq!(home.saved(), NOTHING);
    home.talk("a", 2_100);
    home.leave();
    assert_eq!(home.saved(), ["a"]);
}

#[test]
fn no_se_vuelve_a_guardar_por_poco() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    home.fake.asked();
    home.talk("a", 15_900);
    home.leave();
    let asked = home.fake.asked();
    assert!(!asked.iter().any(|it| it.ends_with("save")), "{asked:?}");
    // Con más de un segundo por releer, sí.
    home.talk("a", 16_200);
    home.leave();
    assert_eq!(home.fake.asked().last().map(String::as_str), Some("0 save"));
    let kept = home.kept("a").expect("guardada");
    assert_eq!(kept.reading.tokens, 16_200);
}

#[test]
fn si_escribirla_cuesta_mas_que_releer_lo_nuevo_espera() {
    let mut held = Held::new("a");
    held.tokens = Some(10_000);
    held.useful = 10_000;
    held.covered = 7_000;
    assert!(held.is_worth_keeping(SPEED), "3 s de lectura");
    held.save_took = Duration::from_secs(4);
    assert!(!held.is_worth_keeping(SPEED), "y 4 escribiéndola");
    held.covered = 5_000;
    assert!(held.is_worth_keeping(SPEED));
    // Sin tarjeta, releer es lo caro.
    held.covered = 9_800;
    assert!(!held.is_worth_keeping(SPEED));
    assert!(held.is_worth_keeping(40.0));
    held.tokens = None;
    assert!(
        !held.is_worth_keeping(40.0),
        "no se sabe qué hay en el hueco"
    );
}

#[test]
fn mientras_contesta_no_se_toca_nada() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.fake.asked();
    let watch = home
        .memory
        .turn(home.generation, "a")
        .expect("sabe guardar");
    assert!(!home.memory.has_news());
    home.leave();
    home.open("b");
    assert_eq!(home.fake.asked(), NOTHING);
    drop(watch);
    // No llegó a preguntarle: sigue por guardar.
    assert!(home.memory.has_news());
    home.leave();
    assert_eq!(home.saved(), ["a"]);
}

#[test]
fn al_abrir_otra_se_guarda_la_que_se_deja() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.open("b");
    assert_eq!(home.saved(), ["a"]);
    // Y una nueva, que aún no tiene nombre, también.
    home.talk("b", 9_000);
    block_on(home.memory.open(None));
    assert_eq!(home.saved(), ["a", "b"]);
}

#[test]
fn si_no_ha_dado_tiempo_a_abrir_se_guarda_al_preguntar_en_la_otra() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.talk("b", 500);
    assert_eq!(home.saved(), ["a"]);
}

#[test]
fn seguir_en_la_misma_casi_no_molesta_al_motor() {
    let home = Home::new();
    home.talk("a", 1_000);
    home.fake.asked();
    home.talk("a", 1_100);
    home.open("a");
    assert_eq!(home.fake.asked(), NOTHING, "sin nada guardado, nada");
    home.talk("a", 9_000);
    home.leave();
    home.fake.asked();
    home.talk("a", 9_100);
    assert_eq!(
        home.fake.asked(),
        ["/props", "/slots"],
        "solo mira si la tiene"
    );
}

#[test]
fn las_que_el_motor_guarda_en_la_ram_no_se_leen_del_disco() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.talk("b", 15_000);
    home.fake.asked();
    assert_eq!(home.talk("a", 15_100), 90, "de las copias de la RAM");
    let asked = home.fake.asked();
    assert!(!asked.iter().any(|it| it.ends_with("restore")), "{asked:?}");
}

#[test]
fn sin_copias_en_la_ram_se_recupera_del_disco() {
    let home = Home::with(&["--cache-ram", "0"]);
    // Con sitio para una: la segunda se lleva por delante a la primera.
    home.fake.now().room = 20_000;
    home.talk("a", 15_000);
    home.talk("b", 15_000);
    home.fake.now().slots[0] = FakeSlot::default();
    home.fake.asked();
    assert_eq!(home.talk("a", 15_100), 90);
    assert_eq!(
        home.fake.asked(),
        [
            "/props",
            "/props",
            "/slots",
            "1 save",
            "/slots",
            "0 restore",
            "1 erase",
            "0 restore"
        ],
        "guarda la otra y, como no caben, la quita"
    );
}

#[test]
fn por_si_acaso_no_se_le_quita_el_sitio_a_ninguna() {
    let mut home = Home::new();
    home.talk("a", 15_000);
    home.restart();
    home.fake.now().room = 20_000;
    home.talk("b", 9_000);
    home.fake.asked();
    home.open("a");
    let asked = home.fake.asked();
    assert_eq!(asked.last().map(String::as_str), Some("1 restore"));
    assert!(!asked.iter().any(|it| it.ends_with("erase")), "{asked:?}");
    assert_eq!(home.talk("b", 9_100), 90, "la otra sigue ahí");
    // Pero al preguntar en ella, sí.
    assert_eq!(home.talk("a", 15_100), 90);
}

#[test]
fn abrir_varias_solo_deja_puesta_la_ultima() {
    let mut home = Home::new();
    for name in ["a", "b", "c"] {
        home.talk(name, 15_000);
        home.leave();
    }
    home.reopen();
    for name in ["a", "b", "c"] {
        home.open(name);
    }
    let now: Vec<String> = home
        .fake
        .now()
        .slots
        .iter()
        .map(|slot| slot.conversation.clone())
        .collect();
    assert_eq!(now, ["c", "", "", ""], "las otras dos no se han usado");
    // Volver a la primera la vuelve a poner.
    home.open("a");
    assert_eq!(
        home.fake.asked().last().map(String::as_str),
        Some("0 restore")
    );
    assert_eq!(home.talk("a", 15_100), 90);
}

#[test]
fn abrir_una_no_despierta_al_motor_y_preguntarle_si() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    home.fake.now().sleep();
    home.fake.asked();
    home.open("a");
    assert_eq!(home.fake.asked(), ["/props"]);
    assert!(home.fake.now().asleep);
    assert_eq!(home.talk("a", 15_100), 90, "la recupera al despertar");
}

#[test]
fn no_se_le_despierta_para_guardar() {
    let home = Home::new();
    home.talk("a", 15_000);
    // Se ha dormido antes de poder guardarla.
    home.fake.now().sleep();
    home.fake.asked();
    home.leave();
    assert_eq!(home.fake.asked(), ["/props"]);
    home.open("b");
    assert!(home.fake.now().asleep);
    assert_eq!(home.saved(), NOTHING);
    assert!(
        !home.memory.has_news(),
        "ya no la tiene: no hay nada que guardar"
    );
}

#[test]
fn si_se_ha_dormido_y_despertado_sin_que_se_viera_tambien_la_recupera() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    home.fake.now().sleep();
    home.fake.now().wake();
    assert_eq!(home.talk("a", 15_100), 90);
}

#[test]
fn con_otro_modelo_no_se_usa_y_al_volver_al_suyo_si() {
    let mut home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    home.memory.stopped();
    let bytes = |home: &Home| home.memory.about("a").bytes;
    assert!(bytes(&home).is_some(), "sin motor, lo que ocupa");
    home.start("otro.gguf", &[]);
    home.open("a");
    assert_eq!(home.fake.asked(), NOTHING);
    assert_eq!(
        (home.saved(), bytes(&home)),
        (vec!["a".to_string()], None),
        "se queda"
    );
    home.memory.stopped();
    home.start(
        "modelo.gguf",
        &["--cache-type-k", "q8_0", "--cache-type-v", "q8_0"],
    );
    home.open("a");
    assert_eq!(
        home.fake.asked(),
        NOTHING,
        "guarda la conversación de otra forma"
    );
    assert_eq!(bytes(&home), None, "y no le sirve");
    home.memory.stopped();
    home.start("modelo.gguf", &[]);
    assert_eq!(home.talk("a", 15_100), 90);
}

#[test]
fn preguntar_lo_mismo_a_otro_modelo_no_pierde_lo_del_primero() {
    let mut home = Home::new();
    home.talk("a", 15_000);
    for (model, tokens) in [
        ("otro.gguf", 15_000),
        ("modelo.gguf", 15_100),
        ("otro.gguf", 15_200),
    ] {
        home.leave();
        home.memory.stopped();
        home.start(model, &[]);
        home.open("a");
        let read = home.talk("a", tokens);
        let first = tokens == 15_000;
        assert_eq!(read < 1_000, !first, "{model}: ha leído {read}");
    }
    assert_eq!(home.saved(), ["a"]);
}

/// T13. Con b13368: lo guardado con imágenes solo lo quiere un motor que ve, y lo demás les vale a
/// los dos.
#[test]
fn con_imagenes_solo_la_recupera_un_motor_que_ve() {
    const SIGHT: [&str; 2] = ["--mmproj", "ver.gguf"];
    let mut home = Home::with(&SIGHT);
    home.talk_about("a", 15_000, true);
    home.leave();
    home.talk("b", 15_000);
    home.leave();
    assert_eq!(home.saved(), ["a", "b"]);
    // Sin ver: la de solo texto sigue valiendo, y a la otra ni se la enseña.
    home.memory.stopped();
    home.start("modelo.gguf", &[]);
    assert_eq!(home.memory.about("a").bytes, None);
    home.open("a");
    assert_eq!(home.fake.asked(), NOTHING);
    assert_eq!(home.talk("b", 15_100), 90);
    // Y no se ha perdido: al volver a uno que ve, la recupera, también tras cerrar ForJalAI.
    home.memory.stopped();
    home.memory = Arc::new(DiskMemory::new(home.desk.open()));
    home.start("modelo.gguf", &SIGHT);
    assert!(home.memory.about("a").bytes.is_some());
    assert_eq!(home.talk_about("a", 15_100, true), 90);
}

#[test]
fn si_el_archivo_del_modelo_o_del_motor_ha_cambiado_no_se_usa() {
    for changed in ["modelo.gguf", "motor/llama.dll"] {
        let mut home = Home::new();
        home.talk("a", 15_000);
        home.leave();
        home.memory.stopped();
        std::fs::write(home.desk.root.join(changed), "una versión nueva").expect("escribir");
        home.start("modelo.gguf", &[]);
        home.open("a");
        assert_eq!(home.fake.asked(), NOTHING, "{changed}");
        assert_eq!(home.talk("a", 15_100), 15_090, "{changed}: relee");
    }
}

#[test]
fn un_archivo_danado_no_llega_al_motor() {
    let mut home = Home::new();
    home.talk("a", 15_000);
    home.restart();
    let kept = home.kept("a").expect("guardada");
    std::fs::write(home.desk.folder().join(&kept.file), "a\n99999").expect("dañar");
    home.open("a");
    assert_eq!(home.fake.asked(), ["/props", "/slots"]);
    assert_eq!(home.saved(), NOTHING);
    assert_eq!(home.talk("a", 15_100), 15_090, "la relee, como sin esto");
}

#[test]
fn si_el_motor_no_la_quiere_ni_con_sitio_se_borra() {
    let mut home = Home::new();
    home.talk("a", 15_000);
    home.restart();
    home.fake.now().stubborn = true;
    home.open("a");
    assert_eq!(home.saved(), ["a"], "por si acaso no se decide nada");
    assert_eq!(home.talk("a", 15_100), 15_090);
    // Se fue al preguntar; lo que hay ahora es lo que se guarde después.
    assert_eq!(home.saved(), NOTHING);
}

#[test]
fn si_ya_no_le_cabe_por_el_contexto_ni_se_intenta() {
    let mut home = Home::new();
    home.talk("a", 15_000);
    home.restart();
    home.fake.now().room = 14_000;
    home.talk("a", 13_000);
    let asked = home.fake.asked();
    assert_eq!(asked, ["/props", "/slots"]);
}

#[test]
fn lo_que_haya_preguntado_otro_programa_no_se_guarda() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.fake.chat("de otro programa", 8_000);
    home.fake.asked();
    home.leave();
    assert_eq!(home.fake.asked(), ["/props", "/slots"]);
    assert_eq!(home.saved(), NOTHING);
}

#[test]
fn una_respuesta_cortada_no_se_guarda_y_la_siguiente_si() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    let watch = home
        .memory
        .turn(home.generation, "a")
        .expect("sabe guardar");
    block_on(watch.prepare());
    home.fake.chat("a", 17_000);
    drop(watch);
    assert!(!home.memory.has_news(), "no dijo lo que ocupa");
    home.talk("a", 18_000);
    assert!(home.memory.has_news());
    home.leave();
    let kept = home.kept("a").expect("guardada");
    assert_eq!(kept.reading.tokens, 18_000);

    // Tampoco si lo de antes estaba por guardar: en el hueco ya hay más.
    home.talk("b", 15_000);
    let watch = home
        .memory
        .turn(home.generation, "b")
        .expect("sabe guardar");
    block_on(watch.prepare());
    drop(watch);
    assert!(!home.memory.has_news());
}

#[test]
fn con_herramientas_cuenta_lo_que_se_le_volvera_a_enviar() {
    let home = Home::new();
    let watch = home
        .memory
        .turn(home.generation, "a")
        .expect("sabe guardar");
    block_on(watch.prepare());
    for (asked, read) in [(6_000, 6_000), (8_000, 1_900), (11_000, 2_900)] {
        home.fake.chat("a", asked + 50);
        // Las cifras, en dos veces.
        watch.answered(None, Some(&reading_of(read)));
        watch.answered(Some(&usage(asked, 50)), None);
    }
    drop(watch);
    {
        let now = home.memory.now();
        let held = now.run.as_ref().and_then(|run| run.held.last()).cloned();
        let held = held.expect("la tiene");
        assert_eq!(
            (held.tokens, held.asked, held.useful),
            (Some(11_050), Some(6_000), 6_000)
        );
    }
    home.leave();
    let kept = home.kept("a").expect("guardada");
    assert_eq!((kept.reading.tokens, kept.reading.useful), (11_050, 6_000));
}

#[test]
fn tras_muchisimos_pasos_vale_lo_de_antes() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    // El motor solo sabe volver a mitad de los pasos, que ya no se le vuelven a enviar.
    home.fake.now().points = vec![(20_000, 2_000), (25_000, 2_000)];
    let watch = home
        .memory
        .turn(home.generation, "a")
        .expect("sabe guardar");
    block_on(watch.prepare());
    for (asked, read) in [(17_500, 2_500), (20_000, 2_450), (28_000, 7_950)] {
        home.fake.chat("a", asked + 50);
        watch.answered(Some(&usage(asked, 50)), Some(&reading_of(read)));
    }
    drop(watch);
    home.fake.asked();
    home.leave();
    assert_eq!(home.fake.asked(), ["/props", "/slots", "0 save", "0 erase"]);
    let kept = home.kept("a").expect("la de antes");
    assert_eq!(kept.reading.tokens, 15_000);
    assert!(!home.memory.has_news(), "no lo intenta otra vez");
    // La siguiente pregunta la haría releer entera: con lo de antes, solo desde ahí.
    home.fake.now().points.clear();
    assert_eq!(home.talk("a", 17_600), 2_590);
}

#[test]
fn si_cambia_el_principio_lo_guardado_ya_no_cuenta() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    // Ha cambiado las instrucciones: lo relee todo, con lo mismo de largo.
    let watch = home
        .memory
        .turn(home.generation, "a")
        .expect("sabe guardar");
    block_on(watch.prepare());
    home.fake.chat("a", 15_100);
    watch.answered(Some(&usage(15_090, 10)), Some(&reading_of(15_090)));
    drop(watch);
    home.leave();
    let kept = home.kept("a").expect("guardada");
    assert_eq!(kept.reading.tokens, 15_100, "se guarda otra vez");
}

#[test]
fn borrarla_quita_lo_suyo_aunque_se_este_guardando() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    home.memory.forget("a");
    assert_eq!(home.saved(), NOTHING);
    assert!(home.desk.files().is_empty());

    home.talk("b", 15_000);
    home.fake.now().slow = Duration::from_millis(400);
    let saving = std::thread::spawn({
        let memory = Arc::clone(&home.memory);
        move || block_on(memory.leave(UNHURRIED))
    });
    std::thread::sleep(Duration::from_millis(150));
    home.memory.forget("b");
    saving.join().expect("acaba");
    assert_eq!(home.saved(), NOTHING);
    assert!(home.desk.files().is_empty(), "{:?}", home.desk.files());
}

#[test]
fn si_no_da_tiempo_se_queda_lo_de_antes_y_nada_a_medias() {
    let mut home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    let before = home.kept("a").expect("guardada");
    home.talk("a", 30_000);
    home.fake.now().slow = Duration::from_millis(600);
    let started = Instant::now();
    block_on(home.memory.leave(Duration::from_millis(100)));
    assert!(started.elapsed() < Duration::from_millis(500), "no espera");
    assert_eq!(home.kept("a"), Some(before.clone()));
    // El motor acaba de escribirlo por su cuenta, y al pararse se quita.
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(home.desk.files().len(), 2);
    home.memory.stopped();
    assert_eq!(home.desk.files(), std::slice::from_ref(&before.file));
    home.start("modelo.gguf", &[]);
    assert_eq!(home.talk("a", 30_100), 15_090, "vale lo de antes");
}

#[test]
fn si_no_cabe_ni_sola_no_se_escribe_una_y_otra_vez() {
    let mut home = Home::new();
    // Cinco «GB» de un byte: el archivo ocupa más.
    home.memory = Arc::new(DiskMemory::new(home.desk.open_with(1)));
    home.memory.set_max_gb(5).expect("5 «GB»");
    home.start("modelo.gguf", &[]);
    home.talk("a", 15_000);
    home.leave();
    assert_eq!(home.fake.asked(), ["/props", "/slots", "0 save"]);
    assert_eq!((home.saved(), home.desk.files().len()), (Vec::new(), 0));
    home.talk("a", 30_000);
    assert!(!home.memory.has_news());
    home.leave();
    assert_eq!(home.fake.asked(), NOTHING);
    // Con otro tope puede que sí.
    home.memory.set_max_gb(50).expect("50 «GB»");
    assert!(home.memory.has_news());
}

#[test]
fn si_el_motor_falla_al_guardar_no_queda_nada_a_medias() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.fake.now().clumsy = true;
    home.leave();
    assert_eq!((home.saved(), home.desk.files().len()), (Vec::new(), 0));
    home.fake.now().clumsy = false;
    home.leave();
    assert_eq!(home.saved(), ["a"], "la próxima vez, sí");
}

#[test]
fn al_rato_de_no_preguntar_se_guarda_sola() {
    // Medio segundo: la mitad de lo que tarda en ponerse a descansar.
    let home = Home::with(&["--sleep-idle-seconds", "1"]);
    home.talk("a", 15_000);
    std::thread::sleep(Duration::from_millis(250));
    // Otra pregunta: vuelve a contar.
    home.talk("a", 16_100);
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(home.saved(), NOTHING, "todavía no");
    let until = Instant::now() + Duration::from_secs(10);
    while home.saved().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let kept = home.kept("a").expect("guardada");
    assert_eq!(kept.reading.tokens, 16_100);
    std::thread::sleep(Duration::from_millis(700));
    home.fake.asked();
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(home.fake.asked(), NOTHING, "y no hace nada más");
    assert!(!home.memory.now().waiting);
}

#[test]
fn un_envio_que_no_sale_no_impide_que_se_guarde_sola() {
    let home = Home::with(&["--sleep-idle-seconds", "1"]);
    home.talk("a", 15_000);
    let watch = home
        .memory
        .turn(home.generation, "a")
        .expect("sabe guardar");
    // Pasa el rato con el envío a medias, y al final no sale.
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(home.saved(), NOTHING);
    drop(watch);
    let until = Instant::now() + Duration::from_secs(10);
    while home.saved().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(home.saved(), ["a"]);
}

#[test]
fn apagada_no_hace_nada() {
    let home = Home::new();
    home.memory.set_max_gb(0).expect("apagar");
    home.talk("a", 15_000);
    home.leave();
    home.open("b");
    assert_eq!(home.fake.asked(), NOTHING);
    assert!(!home.memory.has_news() && !home.memory.about("a").works);
    // Al encenderla, vale desde ya.
    home.memory.set_max_gb(5).expect("encender");
    home.leave();
    assert_eq!(home.saved(), ["a"]);
}

#[test]
fn despues_de_vaciar_se_vuelve_a_guardar() {
    let home = Home::new();
    home.talk("a", 15_000);
    home.leave();
    assert!(!home.memory.has_news());
    home.memory.clear().expect("vaciar");
    assert_eq!(home.saved(), NOTHING);
    assert!(home.memory.has_news());
}

#[test]
fn con_un_motor_que_no_sabe_guardar_no_se_hace_nada() {
    let home = Home::new();
    let program = home.desk.root.join(PROGRAM);
    let model = home
        .desk
        .root
        .join("modelo.gguf")
        .to_string_lossy()
        .into_owned();
    let args = ["--model".to_string(), model];
    home.memory.started(9, home.fake.port, &program, &args);
    assert!(home.memory.turn(9, "a").is_none());
    assert!(!home.memory.about("a").works);
}

#[test]
fn un_turno_de_otro_arranque_no_cuenta() {
    let home = Home::new();
    home.talk("a", 15_000);
    assert!(home.memory.turn(home.generation + 1, "a").is_none());
    assert!(!home.memory.has_news(), "el motor de antes ya no está");
}

#[test]
fn del_arranque_se_saca_lo_que_importa() {
    let home = Home::new();
    let program = home.desk.root.join(PROGRAM);
    let model = home
        .desk
        .root
        .join("modelo.gguf")
        .to_string_lossy()
        .into_owned();
    let run = |more: &[&str]| {
        let mut args = vec!["--model".to_string(), model.clone()];
        args.extend([SAVE_OPTION, "x"].map(str::to_string));
        args.extend(more.iter().map(|arg| arg.to_string()));
        Run::of(1, 8_080, &program, &args)
    };
    let plain = run(&[]).expect("vale");
    assert_eq!((plain.copies_bytes, plain.quiet), (8 << 30, QUIET));
    assert_eq!(plain.read_with.kv, "");
    let tuned = run(&[
        "--cache-type-k",
        "q8_0",
        "--cache-type-v",
        "q4_0",
        "--cache-ram",
        "100",
        "--cache-ram",
        "512",
        "--sleep-idle-seconds",
        "30",
    ])
    .expect("vale");
    assert_eq!(tuned.read_with.kv, "q8_0 q4_0");
    assert_eq!(tuned.copies_bytes, 512 << 20, "manda la última");
    assert_eq!(tuned.quiet, Duration::from_secs(15));
    let unlimited = run(&["--cache-ram", "-1", "--sleep-idle-seconds", "-1"]).expect("vale");
    assert_eq!((unlimited.copies_bytes, unlimited.quiet), (u64::MAX, QUIET));
    assert!(Run::of(1, 1, &program, &["--model".to_string(), model]).is_none());
    let nowhere = home.desk.root.join("motor/no existe.exe");
    let args = ["--model", "x", SAVE_OPTION, "x"].map(str::to_string);
    assert!(Run::of(1, 1, &nowhere, &args).is_none());
}
