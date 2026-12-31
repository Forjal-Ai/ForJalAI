//! Prueba de velocidad y comparación de dos repartos (T7, fase 3; decisión 111).
//!
//! # Qué mide
//! Arranca llama.cpp por el supervisor, como cualquier perfil, y en cada vuelta le
//! hace leer un texto, escribir sobre él y reescribir un archivo de código. Anota los
//! tiempos que da el propio motor. La primera no cuenta (calentamiento); de las
//! [`ROUNDS`] siguientes salen la mediana y la variabilidad.
//!
//! Cada vuelta pide otra cosa, siempre las mismas y en el mismo orden (T12). Un motor
//! que adelanta los trozos que se repiten recuerda lo que escribió antes: con la misma
//! pregunta otra vez, lo daría por escrito y parecería ir diez veces más rápido.
//!
//! Lo que lo hace repetible está en la documentación de la 1.2.0
//! (`tools/server/README.md`): `temperature` 0, `seed` fija, `ignore_eos` para
//! que escriba siempre los mismos tokens y `cache_prompt`, que decide si vuelve
//! a leer el texto entero. Si la caché estaba fría o caliente lo dice el motor
//! (`cache_n`), no lo que se le pidió.
//!
//! # Qué garantiza
//! - Solo hay motor mientras se mide. Al acabar, cancelar, fallar o entrar en
//!   pánico lo para [`EngineGuard`], y solo si es el de la prueba.
//! - En cada arranque se comprueba la memoria libre (decisión 106), también en
//!   el segundo de una comparación.
//! - El motor de la prueba no lleva el identificador del perfil sino
//!   [`RUN_ID`], que ningún perfil puede tener: el chat no puede usarlo.
//! - Nada cambia en los perfiles. Guardar el mejor reparto lo pide el usuario
//!   y va por los comandos de siempre.

use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{Manager, State};

use super::chat::{CHAT_CONNECT_TIMEOUT, ChatHttpClient, ChatMessage, ChatRequest, ChatRole};
use super::error::EngineError;
use super::free_memory::{free_vram, settled};
use super::gguf;
use super::llama::{self, LlamaLaunchPlan, LlamaProfile, LlamaProfileStore};
use super::operation::OperationGate;
use super::recommender::median;
use super::speed_test_store::{
    CacheState, CardRecord, EngineRecord, Measurement, ModelRecord, ProfileRecord, Round,
    SpeedTest, SpeedTestStore, SystemRecord,
};
use super::strata_serve::strata_store_command_error;
use super::system_facts::SystemFacts;
use super::tuning::Tuning;
use super::types::ServerIdentity;
use crate::processes::ipc::SupervisorCommandError;
use crate::processes::supervisor::{Supervisor, SupervisorState, Turn};
use crate::system::cache::SystemFactsCache;
use crate::ui_text::UiText;

pub mod tune_up;

use tune_up::{RunningTuneDto, TuneUpDto};

#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Con qué identificador corre el motor de una prueba. Los dos puntos no valen
/// en el de un perfil: no puede confundirse con ninguno. La interfaz lo conoce
/// (`src/lib/speedTest.ts`).
pub const RUN_ID: &str = "speed-test:llama-cpp";

/// Cambia cuando cambien los textos o los parámetros de abajo: dos pruebas con
/// métodos distintos no se comparan. La 1 (T7) hacía siempre la misma pregunta y no
/// reescribía nada.
pub const METHOD: u32 = 2;
/// Desde esta, cada vuelta es distinta y se compara con la misma del otro.
const PAIRED_SINCE: u32 = 2;
const TEXT: &str = include_str!("speed_test_text.txt");
const CODE: &str = include_str!("speed_test_code.txt");
/// Repeticiones que cuentan. Con menos de tres no vale; con
/// cinco, una sola que salga rara no mueve la mediana.
pub const ROUNDS: usize = 5;
/// Lo que se pide sobre el texto: la primera, para calentar.
const TASKS: [&str; ROUNDS + 1] = [
    "Escribe la carta con la que el ayuntamiento anuncia a los vecinos que el faro se abre a las visitas.",
    "Explica cómo organizarías tú la apertura del faro durante el primer año: qué se enseña y en qué orden, cómo se protege lo que es frágil y cómo sabrías al final si ha merecido la pena.",
    "Cuenta un día entero de invierno del primer farero, en primera persona, desde que se despierta hasta que enciende la luz.",
    "Cuenta la reunión en la que se decide si se abre la torre: lo que dice una vecina que no quiere y lo que le contesta la técnica.",
    "Explica a un alumno de doce años cómo funcionaba la luz del faro en cada época y por qué fue cambiando.",
    "Escribe el artículo del periódico local sobre lo que el profesor y sus alumnos han encontrado en los cuadernos.",
];
const TASK_STYLE: &str = "Escríbelo largo y en prosa, sin listas ni títulos. Empieza directamente, sin saludar y sin repetir estas instrucciones.";
/// Con qué nombre sale el archivo en cada vuelta.
const FILES: [&str; ROUNDS + 1] = ["Centro", "Norte", "Sur", "Este", "Oeste", "Puerto"];
/// Con menos, los tiempos no son de fiar.
const MIN_OUTPUT_TOKENS: u64 = 64;
const SEED: u32 = 42;
/// Una repetición en un reparto muy lento puede tardar minutos.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(900);
/// Diferencia mínima para decir que un reparto es más rápido. Criterio propio: por
/// debajo, dos arranques del mismo perfil también pueden diferir.
const CLEAR_DIFFERENCE: f64 = 0.05;
/// Lo que se espera a que la tarjeta suelte la memoria del primer reparto.
const SETTLE: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(100);

// ---------------------------------------------------------------------------
// Errores
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedTestError {
    pub code: String,
    pub message: UiText,
}

impl SpeedTestError {
    fn new(code: &str, message: UiText) -> Self {
        Self {
            code: code.to_string(),
            message,
        }
    }
}

impl From<SupervisorCommandError> for SpeedTestError {
    fn from(error: SupervisorCommandError) -> Self {
        Self {
            code: error.code,
            message: error.message,
        }
    }
}

/// Por qué no se llegó al final.
#[derive(Debug, Clone, PartialEq)]
enum Stop {
    Cancelled,
    /// Se ha pasado de su hora ([`Runner::until`]).
    Late,
    Failed(SpeedTestError),
}

impl<E: Into<SpeedTestError>> From<E> for Stop {
    fn from(error: E) -> Self {
        Self::Failed(error.into())
    }
}

fn internal() -> SpeedTestError {
    SpeedTestError::new("internal", UiText::new("speedTest.error.internal"))
}

// ---------------------------------------------------------------------------
// La medida
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    A,
    B,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// Arrancando el motor y cargando el modelo.
    Starting,
    /// La primera vez, que no cuenta.
    Warmup,
    Measuring,
    Stopping,
}

/// Lo que cambia en las pruebas del módulo respecto de la app.
struct Runner<'a> {
    supervisor: &'a Supervisor,
    cancel: &'a AtomicBool,
    facts: &'a dyn Fn() -> SystemFacts,
    plan: &'a dyn Fn(&LlamaProfile) -> Result<LlamaLaunchPlan, SupervisorCommandError>,
    progress: &'a dyn Fn(Side, Step, usize),
    client: Arc<ChatHttpClient>,
    settle: Duration,
    /// Cuándo tiene que haber acabado, si tiene una hora (al afinar).
    until: std::cell::Cell<Option<Instant>>,
}

/// Para el motor de la prueba pase lo que pase, y solo ese.
struct EngineGuard<'a>(&'a Supervisor);

impl Drop for EngineGuard<'_> {
    fn drop(&mut self) {
        self.0.stop_run(RUN_ID);
    }
}

struct Measured {
    measurement: Measurement,
    build: Option<String>,
    /// El equipo justo antes de arrancar.
    facts: SystemFacts,
}

/// El motor de la prueba, listo.
struct Service {
    port: u16,
    model: String,
}

/// Cuánto se lee y se escribe en cada vuelta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Load {
    /// Párrafos del texto.
    paragraphs: usize,
    /// Tokens que se escriben sobre él.
    write: u32,
    /// Tokens del archivo que se reescriben.
    rewrite: u32,
    /// Solo el principio del archivo.
    short_file: bool,
}

/// Lo de siempre: el texto entero, unos 1.800 tokens.
const FULL_LOAD: Load = Load {
    paragraphs: usize::MAX,
    write: 200,
    rewrite: 256,
    short_file: false,
};
/// Para calentar basta con leer un rato: la primera vez tras cargar un modelo lee bastante más
/// despacio, y las siguientes ya no.
const WARMUP_LOAD: Load = Load {
    paragraphs: 7,
    write: 16,
    rewrite: 64,
    short_file: false,
};

/// La pregunta de una vuelta: el texto y lo que se pide sobre él.
fn question(lap: usize, paragraphs: usize) -> String {
    let text = TEXT.replace("\r\n", "\n");
    let shown: Vec<&str> = text.trim().split("\n\n").take(paragraphs).collect();
    let task = TASKS[lap % TASKS.len()];
    format!("{}\n\n{task} {TASK_STYLE}", shown.join("\n\n"))
}

/// Un archivo de código y lo que se pide: devolverlo entero con un cambio, como lo pediría una
/// persona. El cambio está más allá de lo que da tiempo a escribir: se mide copiar, que es casi
/// todo lo que hace un modelo al devolver un archivo.
fn rewriting(lap: usize, short: bool) -> String {
    let name = FILES[lap % FILES.len()];
    let mut code = CODE.replace("\r\n", "\n").replace("{n}", name);
    if short {
        let end = code.find("/** Lo que vale").unwrap_or(code.len());
        code.truncate(end);
    }
    format!(
        "Este es el archivo almacen{name}.ts:\n\n```ts\n{}\n```\n\nEn porPedir{name}, llama «pendientes» a la variable «faltan». Devuelve el archivo completo dentro de un bloque de código, sin explicaciones.",
        code.trim_end()
    )
}

impl Runner<'_> {
    fn check_cancel(&self) -> Result<(), Stop> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(Stop::Cancelled)
        } else if self
            .until
            .get()
            .is_some_and(|until| Instant::now() >= until)
        {
            Err(Stop::Late)
        } else {
            Ok(())
        }
    }

    /// Espera `work` sin dejar de atender a la cancelación. Al cancelar se
    /// abandona la petición, y con ella la conexión.
    fn wait<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, Stop> {
        let (sender, receiver) = mpsc::channel();
        let task = tauri::async_runtime::spawn(async move {
            let _ = sender.send(work.await);
        });
        loop {
            if let Err(stop) = self.check_cancel() {
                task.abort();
                return Err(stop);
            }
            match receiver.recv_timeout(POLL) {
                Ok(value) => return Ok(value),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(internal().into()),
            }
        }
    }

    /// Cómo está el motor de la prueba. `Ok(true)` = listo.
    fn engine_ready(&self) -> Result<bool, SpeedTestError> {
        let status = self.supervisor.status();
        let ours = status.run_label.as_deref() == Some(RUN_ID);
        match status.state {
            SupervisorState::Ready if ours => Ok(true),
            SupervisorState::Starting if ours => Ok(false),
            SupervisorState::Error if ours => Err(SpeedTestError::new(
                "engineFailed",
                match status.last_error {
                    Some(reason) => {
                        UiText::new("speedTest.error.engineFailedBecause").ui("reason", reason)
                    }
                    None => UiText::new("speedTest.error.engineFailed"),
                },
            )),
            // Lo han parado desde otra pantalla.
            _ => Err(SpeedTestError::new(
                "engineStopped",
                UiText::new("speedTest.error.engineStopped"),
            )),
        }
    }

    fn wait_ready(&self) -> Result<(), Stop> {
        // El propio supervisor pone el plazo del arranque.
        while !self.engine_ready()? {
            self.check_cancel()?;
            std::thread::sleep(POLL);
        }
        Ok(())
    }

    /// Un fallo de la petición: si el motor ha caído, eso es lo que pasó. El
    /// supervisor puede tardar un momento en verlo.
    fn request_failed(&self, error: &EngineError) -> SpeedTestError {
        if let EngineError::ContextFull { tokens, limit } = error {
            return SpeedTestError::new(
                "contextSmall",
                UiText::new("speedTest.error.contextSmall")
                    .int("tokens", *tokens)
                    .int("limit", *limit),
            );
        }
        for _ in 0..20 {
            if let Err(engine) = self.engine_ready() {
                return engine;
            }
            std::thread::sleep(POLL);
        }
        SpeedTestError::new(
            error.code(),
            UiText::new("speedTest.error.request").ui("reason", error.text()),
        )
    }

    /// Una vuelta: leer el texto y escribir sobre él, y reescribir el archivo.
    fn lap(
        &self,
        service: &Service,
        load: Load,
        lap: usize,
        reuse: bool,
    ) -> Result<(Round, Round), Stop> {
        let port = service.port;
        let ask = |content: String, tokens: u32| ChatRequest {
            model: service.model.clone(),
            messages: vec![ChatMessage::new(ChatRole::User, content)],
            temperature: Some(0.0),
            max_tokens: Some(tokens),
            thinking: None,
        };
        let fields = |more: &[(&str, Value)]| -> serde_json::Map<String, Value> {
            let always = [
                ("seed", json!(SEED)),
                ("ignore_eos", json!(true)),
                ("cache_prompt", json!(reuse)),
            ];
            let all = always.iter().chain(more);
            all.map(|(key, value)| (key.to_string(), value.clone()))
                .collect()
        };
        let request = ask(question(lap, load.paragraphs), load.write);
        let (client, extra) = (Arc::clone(&self.client), fields(&[]));
        let written = self.timed(load.write, async move {
            client.send_with(port, &request, extra).await
        })?;
        // Pensando poco: lo que se mide es devolver el archivo, no pensarlo.
        let request = ask(rewriting(lap, load.short_file), load.rewrite);
        let brief = fields(&[
            ("reasoning_effort", json!("low")),
            ("chat_template_kwargs", json!({"enable_thinking": false})),
        ]);
        let (client, extra) = (Arc::clone(&self.client), fields(&[]));
        let rewritten = self.timed(load.rewrite, async move {
            match client.send_with(port, &request, brief).await {
                // La plantilla de algún modelo no admite ese nivel: entonces, como piense él.
                Err(EngineError::HttpStatus(_)) => client.send_with(port, &request, extra).await,
                answer => answer,
            }
        })?;
        Ok((written, rewritten))
    }

    /// Los tiempos que da el motor de una petición en la que escribe `tokens`.
    fn timed(
        &self,
        tokens: u32,
        request: impl Future<Output = Result<Value, EngineError>> + Send + 'static,
    ) -> Result<Round, Stop> {
        let answer = self
            .wait(request)?
            .map_err(|error| self.request_failed(&error))?;
        let round = round_of(&answer).ok_or_else(|| {
            SpeedTestError::new("noTimings", UiText::new("speedTest.error.noTimings"))
        })?;
        let minimum = MIN_OUTPUT_TOKENS.min(u64::from(tokens));
        if round.written_tokens < minimum {
            return Err(SpeedTestError::new(
                "shortAnswer",
                UiText::new("speedTest.error.shortAnswer")
                    .int("tokens", round.written_tokens)
                    .int("minimum", minimum),
            )
            .into());
        }
        Ok(round)
    }

    /// Arranca el motor con un perfil, hace lo que diga `work` y lo para. `work` recibe
    /// el motor y deja las vueltas que cuentan.
    fn measure(
        &self,
        side: Side,
        profile: &LlamaProfile,
        wanted_vram: Option<u64>,
        work: impl FnOnce(&Service) -> Result<Vec<(Round, Round)>, Stop>,
    ) -> Result<Measured, Stop> {
        (self.progress)(side, Step::Starting, 0);
        // Sin esperar a que vuelva la memoria, el segundo reparto arrancaría
        // con menos que el primero y perdería por ello.
        let facts = settled(self.facts, wanted_vram, self.settle, &|| {
            self.check_cancel()
        })?;
        let mut plan = (self.plan)(profile)?;
        plan.profile_id = RUN_ID.to_string();
        plan.fit(&facts)?;
        self.check_cancel()?;

        let guard = EngineGuard(self.supervisor);
        llama::launch(self.supervisor, &plan, Turn::Only)?;
        self.wait_ready()?;
        let port = plan.port;
        let service = self.wait(async move { llama::check(port).await })?;
        let model = match (service.identity, service.models.into_iter().next()) {
            (ServerIdentity::Verified, Some(model)) => model,
            _ => {
                return Err(SpeedTestError::new(
                    "notLlama",
                    UiText::new("supervisor.service.notLlama"),
                )
                .into());
            }
        };
        let build = self.wait(async move { llama::build_info(port).await })?;

        let service = Service {
            port,
            model: model.id,
        };
        let (rounds, rewrites): (Vec<Round>, Vec<Round>) = work(&service)?.into_iter().unzip();
        (self.progress)(side, Step::Stopping, rounds.len());
        drop(guard);
        Ok(Measured {
            measurement: Measurement {
                tuning: profile.tuning.clone(),
                args: plan.options.args,
                context_tokens: model.context_tokens,
                free_ram_bytes: facts.ram_available_bytes,
                free_vram_bytes: free_vram(&facts),
                cache: cache_state(&rounds),
                rounds,
                rewrites,
            },
            build,
            facts,
        })
    }

    /// Las vueltas que cuentan. La 0 es la del calentamiento.
    fn counted(
        &self,
        side: Side,
        service: &Service,
        load: Load,
        laps: std::ops::RangeInclusive<usize>,
        reuse: bool,
    ) -> Result<Vec<(Round, Round)>, Stop> {
        laps.map(|lap| {
            (self.progress)(side, Step::Measuring, lap);
            self.lap(service, load, lap, reuse)
        })
        .collect()
    }
}

/// Lo que dice el motor de una respuesta. `None` = no trae tiempos que valgan.
fn round_of(answer: &Value) -> Option<Round> {
    let timings = answer.get("timings")?;
    let count = |key: &str| timings.get(key).and_then(Value::as_u64);
    let time = |key: &str| {
        timings
            .get(key)
            .and_then(Value::as_f64)
            .filter(|ms| ms.is_finite() && *ms > 0.0)
    };
    Some(Round {
        prompt_tokens: count("prompt_n")?,
        cached_tokens: count("cache_n")?,
        prompt_ms: time("prompt_ms")?,
        written_tokens: count("predicted_n")?,
        written_ms: time("predicted_ms")?,
    })
}

fn cache_state(rounds: &[Round]) -> CacheState {
    if rounds.iter().all(|round| round.cached_tokens == 0) {
        CacheState::Cold
    } else if rounds
        .iter()
        .all(|round| round.cached_tokens > round.prompt_tokens)
    {
        CacheState::Warm
    } else {
        CacheState::Mixed
    }
}

// ---------------------------------------------------------------------------
// Cuentas
// ---------------------------------------------------------------------------

/// Una velocidad (tokens por segundo) y cuánto cambió entre repeticiones.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FigureDto {
    pub median: f64,
    pub min: f64,
    pub max: f64,
    /// La mitad de la distancia entre la más lenta y la más rápida, respecto
    /// de la mediana: el «± %» que se enseña.
    pub variation_percent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FiguresDto {
    /// `None` = el motor ya tenía leído el texto: no hay lectura que medir.
    pub read: Option<FigureDto>,
    pub write: FigureDto,
    /// Reescribir un archivo. `None` = una prueba de antes de T12.
    pub rewrite: Option<FigureDto>,
}

/// Lo que se mide, en el orden en que decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Measure {
    Write,
    Rewrite,
    Read,
}

/// Qué reparto va mejor. Manda la escritura; si empatan, reescribir, y después la
/// lectura.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerdictDto {
    /// `None` = no hay diferencia clara.
    pub winner: Option<Side>,
    pub by: Option<Measure>,
    /// Cuánto más rápido es el que gana, en lo que decide.
    pub gain_percent: Option<f64>,
    /// En qué es claramente más lento el que gana.
    pub slower: Vec<Measure>,
}

/// Un resultado con sus cuentas.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedTestDto {
    #[serde(flatten)]
    pub test: SpeedTest,
    /// Se hizo como las de ahora: sus cifras se pueden comparar con ellas.
    pub current_method: bool,
    pub figures_a: FiguresDto,
    pub figures_b: Option<FiguresDto>,
    pub verdict: Option<VerdictDto>,
}

fn one_decimal(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn figure(speeds: Vec<f64>) -> Option<FigureDto> {
    let min = speeds.iter().copied().reduce(f64::min)?;
    let max = speeds.iter().copied().reduce(f64::max)?;
    let median = median(speeds).filter(|speed| speed.is_finite() && *speed > 0.0)?;
    Some(FigureDto {
        median: one_decimal(median),
        min: one_decimal(min),
        max: one_decimal(max),
        variation_percent: one_decimal((max - min) / 2.0 / median * 100.0),
    })
}

/// Tokens por segundo de cada vuelta. Vacío = no se midió.
fn speeds(measurement: &Measurement, measure: Measure) -> Vec<f64> {
    let written = |round: &Round| round.written_tokens as f64 / round.written_ms * 1000.0;
    match measure {
        Measure::Write => measurement.rounds.iter().map(written).collect(),
        Measure::Rewrite => measurement.rewrites.iter().map(written).collect(),
        Measure::Read if measurement.cache == CacheState::Cold => measurement
            .rounds
            .iter()
            .map(|round| round.prompt_tokens as f64 / round.prompt_ms * 1000.0)
            .collect(),
        Measure::Read => Vec::new(),
    }
}

fn figures(measurement: &Measurement) -> Option<FiguresDto> {
    let shown = |measure| figure(speeds(measurement, measure));
    Some(FiguresDto {
        read: shown(Measure::Read),
        write: shown(Measure::Write)?,
        rewrite: shown(Measure::Rewrite),
    })
}

/// El claramente más rápido y cuánto (%).
///
/// Con el método 1 todas las vueltas eran iguales: ni la peor del rápido llega a la mejor
/// del lento. Desde el 2 cada una lleva su texto, y unos se escriben más deprisa que otros:
/// se compara cada vuelta con la misma del otro, y tiene que ganar en todas.
fn faster(method: u32, a: &[f64], b: &[f64]) -> Option<(Side, f64)> {
    let (side, gain, clear) = if method < PAIRED_SINCE {
        let (a, b) = (figure(a.to_vec())?, figure(b.to_vec())?);
        let (side, fast, slow) = if a.median >= b.median {
            (Side::A, a, b)
        } else {
            (Side::B, b, a)
        };
        (side, fast.median / slow.median - 1.0, fast.min > slow.max)
    } else {
        let ratios: Vec<f64> = a.iter().zip(b).map(|(a, b)| b / a).collect();
        let middle = median(ratios.clone()).filter(|it| it.is_finite() && *it > 0.0)?;
        if middle >= 1.0 {
            (Side::B, middle - 1.0, ratios.iter().all(|it| *it > 1.0))
        } else {
            (
                Side::A,
                1.0 / middle - 1.0,
                ratios.iter().all(|it| *it < 1.0),
            )
        }
    };
    (clear && gain >= CLEAR_DIFFERENCE).then(|| (side, one_decimal(gain * 100.0)))
}

/// Quién es claramente más rápido en cada cosa.
fn compared(method: u32, a: &Measurement, b: &Measurement) -> Vec<(Measure, Side, f64)> {
    [Measure::Write, Measure::Rewrite, Measure::Read]
        .into_iter()
        .filter_map(|measure| {
            let (side, gain) = faster(method, &speeds(a, measure), &speeds(b, measure))?;
            Some((measure, side, gain))
        })
        .collect()
}

fn verdict(method: u32, a: &Measurement, b: &Measurement) -> VerdictDto {
    let found = compared(method, a, b);
    let first = found.first().copied();
    VerdictDto {
        winner: first.map(|(_, side, _)| side),
        by: first.map(|(measure, _, _)| measure),
        gain_percent: first.map(|(_, _, gain)| gain),
        slower: found
            .iter()
            .filter(|(_, side, _)| first.is_some_and(|(_, winner, _)| winner != *side))
            .map(|(measure, _, _)| *measure)
            .collect(),
    }
}

/// `None` = un resultado sin cifras que valgan (un archivo tocado a mano).
fn dto(test: SpeedTest) -> Option<SpeedTestDto> {
    let figures_a = figures(&test.a)?;
    let figures_b = match &test.b {
        Some(b) => Some(figures(b)?),
        None => None,
    };
    Some(SpeedTestDto {
        verdict: test.b.as_ref().map(|b| verdict(test.method, &test.a, b)),
        current_method: test.method == METHOD,
        figures_a,
        figures_b,
        test,
    })
}

// ---------------------------------------------------------------------------
// La prueba en curso
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningTestDto {
    pub profile_id: String,
    pub profile_name: String,
    /// ¿Se comparan dos repartos?
    pub comparing: bool,
    pub side: Side,
    pub step: Step,
    /// Repetición en curso (0 = ninguna todavía).
    pub round: usize,
    pub rounds: usize,
    pub started_at_ms: u64,
    pub cancelling: bool,
    /// Se está afinando (T12): qué se prueba ahora. `None` = es una prueba de velocidad.
    pub tune: Option<RunningTuneDto>,
}

/// Qué se empieza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Test { comparing: bool },
    TuneUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Completed,
    Cancelled,
    Failed,
}

/// Cómo acabó la última prueba de esta sesión.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishedTestDto {
    pub outcome: Outcome,
    pub profile_name: String,
    /// Era una de afinar (T12).
    pub tuning: bool,
    /// El resultado, también si no se pudo guardar.
    pub result: Option<SpeedTestDto>,
    /// El de afinar.
    pub tune_up: Option<TuneUpDto>,
    pub saved: bool,
    /// Qué falló: la prueba o, si acabó, guardarla.
    pub message: Option<UiText>,
    pub finished_at_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedTestStatusDto {
    pub running: Option<RunningTestDto>,
    pub last: Option<FinishedTestDto>,
}

/// Una sola prueba a la vez.
#[derive(Debug, Default)]
pub struct SpeedTests {
    status: Mutex<SpeedTestStatusDto>,
    cancel: AtomicBool,
}

impl SpeedTests {
    fn lock(&self) -> std::sync::MutexGuard<'_, SpeedTestStatusDto> {
        self.status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn status(&self) -> SpeedTestStatusDto {
        self.lock().clone()
    }

    fn begin(&self, profile: &LlamaProfile, kind: Kind) -> Result<(), SpeedTestError> {
        let mut status = self.lock();
        if status.running.is_some() {
            return Err(SpeedTestError::new(
                "alreadyRunning",
                UiText::new("speedTest.error.alreadyRunning"),
            ));
        }
        self.cancel.store(false, Ordering::Relaxed);
        *status = SpeedTestStatusDto {
            running: Some(RunningTestDto {
                profile_id: profile.id.clone(),
                profile_name: profile.name.clone(),
                comparing: kind == Kind::Test { comparing: true },
                side: Side::A,
                step: Step::Starting,
                round: 0,
                rounds: ROUNDS,
                started_at_ms: super::basalt::now_ms(),
                cancelling: false,
                tune: (kind == Kind::TuneUp).then(RunningTuneDto::starting),
            }),
            last: None,
        };
        Ok(())
    }

    fn advance(&self, side: Side, step: Step, round: usize) {
        if let Some(running) = self.lock().running.as_mut() {
            running.side = side;
            running.step = step;
            running.round = round;
        }
    }

    /// Qué se está probando al afinar.
    fn advance_tune(&self, change: impl FnOnce(&mut RunningTuneDto)) {
        if let Some(tune) = self.lock().running.as_mut().and_then(|it| it.tune.as_mut()) {
            change(tune);
        }
    }

    fn finish(&self, last: FinishedTestDto) {
        *self.lock() = SpeedTestStatusDto {
            running: None,
            last: Some(last),
        };
    }

    fn request_cancel(&self) {
        if let Some(running) = self.lock().running.as_mut() {
            running.cancelling = true;
            self.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Lo que se va a medir, ya comprobado.
struct Order {
    a: LlamaProfile,
    b: Option<LlamaProfile>,
    /// Dejar que el motor conserve lo leído entre repeticiones.
    reuse: bool,
    engine_version: Option<String>,
}

fn run(runner: &Runner<'_>, order: &Order) -> Result<SpeedTest, Stop> {
    let path = Path::new(&order.a.model_path);
    let model = gguf::read(path).map_err(|problem| {
        let (code, message) = llama::problem_text(problem);
        SpeedTestError::new(code, message)
    })?;
    let measure = |side, profile: &LlamaProfile, wanted_vram| {
        runner.measure(side, profile, wanted_vram, |service| {
            (runner.progress)(side, Step::Warmup, 0);
            runner.lap(service, WARMUP_LOAD, 0, order.reuse)?;
            runner.counted(side, service, FULL_LOAD, 1..=ROUNDS, order.reuse)
        })
    };
    let a = measure(Side::A, &order.a, None)?;
    let b = match &order.b {
        Some(profile) => Some(measure(Side::B, profile, a.measurement.free_vram_bytes)?),
        None => None,
    };
    let now = super::basalt::now_ms();
    Ok(SpeedTest {
        id: format!("test-{now}"),
        finished_at_ms: now,
        method: METHOD,
        profile: ProfileRecord {
            id: order.a.id.clone(),
            name: order.a.name.clone(),
        },
        engine: EngineRecord {
            id: llama::ENGINE_ID.to_string(),
            version: order.engine_version.clone(),
            build: a.build,
        },
        system: SystemRecord {
            cpu: a.facts.cpu_model.clone(),
            ram_total_bytes: a.facts.ram_total_bytes,
            cards: a
                .facts
                .gpus
                .iter()
                .map(|gpu| CardRecord {
                    name: gpu.name.clone(),
                    driver: gpu.driver_version.clone(),
                    memory_total_bytes: gpu.memory_total_bytes,
                })
                .collect(),
        },
        model: model_record(path, model),
        a: a.measurement,
        b: b.map(|measured| measured.measurement),
    })
}

fn model_record(path: &Path, model: gguf::GgufInfo) -> ModelRecord {
    ModelRecord {
        file: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        name: model.name,
        architecture: model.architecture,
        quantization: model.quantization.map(str::to_string),
        size_bytes: model.size_bytes,
    }
}

/// Cómo se cuenta el final. Una prueba que no termina no se guarda.
fn finished(
    result: Result<SpeedTest, Stop>,
    profile_name: String,
    store: &SpeedTestStore,
) -> FinishedTestDto {
    let (outcome, result, saved, message) = match result {
        Ok(test) => match store.add(test.clone()) {
            Ok(()) => (Outcome::Completed, dto(test), true, None),
            Err(error) => (Outcome::Completed, dto(test), false, Some(error.text())),
        },
        Err(Stop::Cancelled) => (Outcome::Cancelled, None, false, None),
        // Esta no tiene hora.
        Err(Stop::Late) => (Outcome::Failed, None, false, Some(internal().message)),
        Err(Stop::Failed(error)) => (Outcome::Failed, None, false, Some(error.message)),
    };
    FinishedTestDto {
        outcome,
        profile_name,
        tuning: false,
        result,
        tune_up: None,
        saved,
        message,
        finished_at_ms: super::basalt::now_ms(),
    }
}

/// Versión de la instalación de ForJalAI a la que pertenece un ejecutable.
fn installed_version(app: &tauri::AppHandle, exe_path: &str) -> Option<String> {
    use super::model_folders::path_key;
    let root = super::install::app_installation_root(app)?;
    let wanted = path_key(exe_path);
    super::install::scan_receipts(&root)
        .receipts
        .into_iter()
        .find(|receipt| {
            receipt
                .exe_path()
                .is_some_and(|exe| path_key(&exe.to_string_lossy()) == wanted)
        })
        .map(|receipt| receipt.version)
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpeedTestRequestDto {
    pub profile_id: String,
    /// El otro reparto, para comparar. `None` = solo el perfil.
    pub compare_with: Option<Tuning>,
    /// Medir con el texto ya leído (caché caliente).
    pub reuse: bool,
}

/// ¿Se puede arrancar un motor para medir? No, con otro en marcha o con una operación a medias.
fn check_free(gate: &OperationGate, supervisor: &Supervisor) -> Result<(), SpeedTestError> {
    if let Some(operation) = gate.current() {
        return Err(SpeedTestError::new(
            "busy",
            UiText::new("speedTest.error.busy").ui("operation", operation.label()),
        ));
    }
    if !matches!(
        supervisor.status().state,
        SupervisorState::Stopped | SupervisorState::Error
    ) {
        return Err(SpeedTestError::new(
            "engineRunning",
            UiText::new("speedTest.error.engineRunning"),
        ));
    }
    Ok(())
}

/// Hace `work` con el motor de verdad. Bloqueante: en su propio hilo.
fn with_runner<T>(
    app: &tauri::AppHandle,
    supervisor: &Supervisor,
    tests: &SpeedTests,
    own: bool,
    work: impl FnOnce(&Runner<'_>) -> T,
) -> T {
    let cache = SystemFactsCache::clone(&app.state::<SystemFactsCache>());
    let data_dir = app.path().app_data_dir().ok();
    work(&Runner {
        supervisor,
        cancel: &tests.cancel,
        facts: &|| cache.resolve(true, false, data_dir.as_deref()).facts,
        plan: &|profile| llama::plan_for(profile.clone(), own),
        progress: &|side, step, round| tests.advance(side, step, round),
        client: Arc::new(ChatHttpClient::with_timeouts(
            CHAT_CONNECT_TIMEOUT,
            ANSWER_TIMEOUT,
        )),
        settle: SETTLE,
        until: std::cell::Cell::new(None),
    })
}

/// Empieza una prueba y vuelve enseguida: se sigue con [`speed_test_status`].
/// Todo lo que se puede rechazar sin arrancar nada se rechaza aquí.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn speed_test_start(
    app: tauri::AppHandle,
    request: SpeedTestRequestDto,
    tests: State<'_, Arc<SpeedTests>>,
    supervisor: State<'_, Arc<Supervisor>>,
    profiles: State<'_, LlamaProfileStore>,
    results: State<'_, Arc<SpeedTestStore>>,
    gate: State<'_, Arc<OperationGate>>,
) -> Result<SpeedTestStatusDto, SpeedTestError> {
    check_free(&gate, &supervisor)?;
    let a = profiles
        .get(&request.profile_id)
        .map_err(|error| strata_store_command_error(&error))?
        .profile;
    let b = request.compare_with.map(|tuning| LlamaProfile {
        tuning,
        ..a.clone()
    });
    if b.as_ref().is_some_and(|b| b.tuning == a.tuning) {
        return Err(SpeedTestError::new(
            "sameSettings",
            UiText::new("speedTest.error.sameSettings"),
        ));
    }
    // Los dos repartos son del mismo motor.
    let own = llama::own_engine(&app, &a.exe_path);
    for profile in [Some(&a), b.as_ref()].into_iter().flatten() {
        llama::plan_for(profile.clone(), own)?;
    }
    // Mejor saberlo antes de esperar varios minutos.
    results
        .list()
        .map_err(|error| SpeedTestError::new("store", error.text()))?;

    let tests = Arc::clone(&tests);
    let comparing = b.is_some();
    tests.begin(&a, Kind::Test { comparing })?;
    let started = tests.status();
    let supervisor = Arc::clone(&supervisor);
    let results = Arc::clone(&results);
    tauri::async_runtime::spawn(async move {
        let name = a.name.clone();
        let order = Order {
            engine_version: installed_version(&app, &a.exe_path),
            a,
            b,
            reuse: request.reuse,
        };
        let worker = Arc::clone(&tests);
        // En su propio hilo: arrancar, parar y sondear bloquean.
        let result = tauri::async_runtime::spawn_blocking(move || {
            with_runner(&app, &supervisor, &worker, own, |runner| {
                run(runner, &order)
            })
        })
        .await
        .unwrap_or_else(|_| Err(internal().into()));
        tests.finish(finished(result, name, &results));
    });
    Ok(started)
}

/// La prueba en curso y cómo acabó la última. Solo lectura.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn speed_test_status(tests: State<'_, Arc<SpeedTests>>) -> SpeedTestStatusDto {
    tests.status()
}

/// Pide cancelar. El motor se para enseguida; el final lo dice el estado.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn speed_test_cancel(tests: State<'_, Arc<SpeedTests>>) -> SpeedTestStatusDto {
    tests.request_cancel();
    tests.status()
}

/// Resultados guardados, del más nuevo al más antiguo.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command(async)]
pub fn speed_test_results(
    results: State<'_, Arc<SpeedTestStore>>,
) -> Result<Vec<SpeedTestDto>, UiText> {
    let tests = results.list().map_err(|error| error.text())?;
    Ok(tests.into_iter().rev().filter_map(dto).collect())
}

#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command(async)]
pub fn speed_test_delete(
    id: String,
    results: State<'_, Arc<SpeedTestStore>>,
) -> Result<(), UiText> {
    results.delete(&id).map_err(|error| error.text())
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("speedTest.error.internal", &[]),
    UiCode::new("speedTest.error.engineFailed", &[]),
    UiCode::new(
        "speedTest.error.engineFailedBecause",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("speedTest.error.engineStopped", &[]),
    UiCode::new(
        "speedTest.error.contextSmall",
        &[("tokens", ParamKind::Int), ("limit", ParamKind::Int)],
    ),
    UiCode::new("speedTest.error.request", &[("reason", ParamKind::UiText)]),
    UiCode::new("speedTest.error.noTimings", &[]),
    UiCode::new(
        "speedTest.error.shortAnswer",
        &[("tokens", ParamKind::Int), ("minimum", ParamKind::Int)],
    ),
    UiCode::new("speedTest.error.alreadyRunning", &[]),
    UiCode::new("speedTest.error.busy", &[("operation", ParamKind::UiText)]),
    UiCode::new("speedTest.error.engineRunning", &[]),
    UiCode::new("speedTest.error.sameSettings", &[]),
];

#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod tests;
