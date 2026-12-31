//! Con llama.cpp de verdad, a mano: guardar, apagar, encender, recuperar y seguir, y que conteste lo
//! mismo que sin apagar. `cargo test` la salta.
//!
//! El motor no promete mantener el formato de sus archivos ([`super::slim`]) ni cómo reparte sus
//! huecos ([`super::engine`]): hay que pasarla al subir de versión, con un modelo que no sepa
//! retroceder (Ornith, Qwen) y con otro que sí o casi (gpt-oss).
//!
//! ```text
//! LAWA_LIVE_ENGINE=<llama-server.exe> LAWA_LIVE_MODEL=<modelo.gguf> [LAWA_LIVE_ARGS="…"]
//! cargo test --lib memoria_en_disco_de_verdad -- --ignored --nocapture
//! ```

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};
use tauri::async_runtime::block_on;

use super::shelf::tests::Desk;
use super::*;
use crate::engines::http::LocalHttpClient;

/// Un texto largo y de verdad.
const TEXT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/ARCHITECTURE.md");
const PORT: u16 = 8_097;

/// El motor, que se para pase lo que pase.
struct Live(Child);

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Bench {
    /// Lo que cuenta el motor, por si algo va mal.
    log: PathBuf,
    memory: Arc<DiskMemory>,
    exe: PathBuf,
    args: Vec<String>,
    generation: u64,
}

fn http() -> LocalHttpClient {
    LocalHttpClient::with_timeouts(Duration::from_secs(3), Duration::from_secs(300))
}

impl Bench {
    fn start(&mut self) -> Live {
        let folder = self.memory.folder().expect("carpeta");
        let mut args = self.args.clone();
        args.extend([SAVE_OPTION.to_string(), folder.to_string_lossy().into()]);
        let log = std::fs::File::create(&self.log).expect("registro");
        let child = Command::new(&self.exe)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("arranca");
        let live = Live(child);
        let until = Instant::now() + Duration::from_secs(120);
        while block_on(http().get_json(PORT, "/health")).is_err() {
            assert!(Instant::now() < until, "no carga");
            std::thread::sleep(Duration::from_millis(100));
        }
        self.generation += 1;
        self.memory.started(self.generation, PORT, &self.exe, &args);
        live
    }

    /// Una petición de la respuesta. Devuelve lo que contesta y cuántos tokens ha leído.
    fn ask(&self, watch: &Watch, messages: &[Value]) -> (String, u64) {
        let body = json!({
            "messages": messages, "temperature": 0, "seed": 42, "max_tokens": 40,
            "reasoning_effort": "low", "chat_template_kwargs": { "enable_thinking": false },
            "tools": [{ "type": "function", "function": {
                "name": "read_file", "description": "Lee un archivo",
                "parameters": { "type": "object", "properties": { "path": { "type": "string" } } },
            } }],
        });
        let answer = block_on(http().post_json(PORT, "/v1/chat/completions", &body));
        let answer = answer.unwrap_or_else(|error| {
            let log = std::fs::read(&self.log).unwrap_or_default();
            let log = String::from_utf8_lossy(&log).into_owned();
            let from = log.len().saturating_sub(4_000);
            let from = (from..log.len()).find(|at| log.is_char_boundary(*at));
            panic!("{error:?}\n{}", &log[from.unwrap_or(0)..]);
        });
        let mut answer = answer.json;
        // Un número al azar para cada herramienta que pide.
        if let Some(call) = answer.pointer_mut("/choices/0/message/tool_calls/0/id") {
            *call = Value::Null;
        }
        let number = |path: &str| answer.pointer(path).and_then(Value::as_f64).expect("cifra");
        let read = number("/timings/prompt_n");
        watch.answered(
            Some(&ChatUsage {
                prompt_tokens: number("/usage/prompt_tokens") as u64,
                completion_tokens: number("/usage/completion_tokens") as u64,
                total_tokens: number("/usage/total_tokens") as u64,
            }),
            Some(&ChatTimings {
                prompt_ms: Some(number("/timings/prompt_ms")),
                prompt_per_second: Some(number("/timings/prompt_per_second")),
                prompt_per_token_ms: None,
                predicted_ms: None,
                predicted_per_second: None,
                predicted_per_token_ms: None,
            }),
        );
        let said = answer.pointer("/choices/0/message").expect("mensaje");
        (said.to_string(), read as u64)
    }

    fn turn(&self) -> Watch {
        let watch = self
            .memory
            .turn(self.generation, "a")
            .expect("sabe guardar");
        block_on(watch.prepare());
        watch
    }
}

#[test]
#[ignore = "necesita un motor y un modelo de verdad"]
fn memoria_en_disco_de_verdad() {
    let given = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("falta {name}"));
    let text = std::fs::read_to_string(TEXT).expect("el texto");
    let piece = |from, letters| -> String { text.chars().skip(from).take(letters).collect() };
    let desk = Desk::new();
    let mut args = vec!["--model".to_string(), given("LAWA_LIVE_MODEL")];
    let fixed = format!("--host 127.0.0.1 --port {PORT} --offline --no-ui --ctx-size 32768");
    let more = std::env::var("LAWA_LIVE_ARGS").unwrap_or_default();
    args.extend(
        fixed
            .split(' ')
            .chain(more.split_whitespace())
            .map(str::to_string),
    );
    let mut bench = Bench {
        log: desk.root.join("motor.log"),
        memory: Arc::new(DiskMemory::new(desk.open())),
        exe: given("LAWA_LIVE_ENGINE").into(),
        args,
        generation: 0,
    };

    // Una pregunta sobre un texto largo, y otra en la que lee cinco archivos.
    let live = bench.start();
    let user = |text: &str| json!({ "role": "user", "content": text });
    let said = |text: &str| json!({ "role": "assistant", "content": text });
    let mut history = vec![
        json!({ "role": "system", "content": format!("Ayudas a programar.\n{}", piece(0, 22_000)) }),
        user("¿De qué va el proyecto? Una frase."),
    ];
    let watch = bench.turn();
    let (_, whole) = bench.ask(&watch, &history);
    drop(watch);
    history.extend([
        said("De una aplicación de escritorio."),
        user("Mira los archivos."),
    ]);
    let watch = bench.turn();
    let mut steps = history.clone();
    for step in 0..5 {
        bench.ask(&watch, &steps);
        let id = format!("c{step}");
        steps.push(json!({ "role": "assistant", "content": "", "tool_calls": [{
            "id": id, "type": "function",
            "function": { "name": "read_file", "arguments": format!("{{\"path\":\"{step}.ts\"}}") },
        }] }));
        let text = piece(30_000 + step * 2_200, 2_200);
        steps.push(json!({ "role": "tool", "tool_call_id": id, "content": text }));
    }
    bench.ask(&watch, &steps);
    drop(watch);

    // Se guarda, y se sigue sin apagar. En un equipo que lee deprisa no compensaría.
    if let Some(run) = bench.memory.now().run.as_mut() {
        run.speed = Some(500.0);
    }
    let started = Instant::now();
    block_on(bench.memory.leave(UNHURRIED));
    let took = started.elapsed();
    let model = bench
        .memory
        .now()
        .run
        .as_ref()
        .map(|run| run.read_with.model.clone());
    let kept = bench.memory.shelf.find("a", &model.expect("en marcha"));
    let kept = kept.expect("guardada");
    println!(
        "guardada en {took:?}: {} tokens, {} MB de {}",
        kept.reading.tokens,
        kept.bytes / 1_000_000,
        kept.raw / 1_000_000
    );
    history.extend([
        said("No veo ningún fallo."),
        user("¿Y en qué sistema funciona?"),
    ]);
    let watch = bench.turn();
    let (without, read) = bench.ask(&watch, &history);
    drop(watch);
    println!("sin apagar lee {read} de {whole}: {without}");
    drop(live);
    bench.memory.stopped();

    // Se apaga, se enciende y se sigue.
    let _live = bench.start();
    let watch = bench.turn();
    let (after, read_after) = bench.ask(&watch, &history);
    drop(watch);
    let about = bench.memory.about("a");
    println!(
        "tras apagar lee {read_after}, recuperada en {:?} ms",
        about.recovered_ms
    );
    assert_eq!(after, without, "contesta lo mismo");
    assert!(
        read_after <= read + 16,
        "y no lee más que si no se hubiera apagado"
    );
    assert!(read_after * 10 < whole, "que es mucho menos que releerla");
}
