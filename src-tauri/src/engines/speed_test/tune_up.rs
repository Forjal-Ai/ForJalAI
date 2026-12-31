//! «Afinar para este equipo» (T12, parte B): prueba lo que ese equipo puede cambiar, de una
//! cosa en una, y propone quedarse con lo mejor.
//!
//! # Cómo busca
//! Mide cómo va el perfil tal como está. Después cambia un ajuste, lo mide con pocas vueltas y lo
//! compara con lo mejor hasta ese momento: se queda si mejora algo claramente y no empeora nada
//! ([`judge`]). Al final mide otra vez el ganador, entero, contra lo que había. Si no se confirma,
//! no propone nada.
//!
//! # Qué garantiza
//! - Lo mismo que la prueba de velocidad, de la que usa el motor, los textos y el candado: solo
//!   una a la vez, el motor se para pase lo que pase, y cancelar tarda lo mismo.
//! - No pasa de su tope de tiempo ([`Pace::limit`]): un intento que se eterniza se corta, y lo que
//!   no da tiempo a probar se dice. Si ni siquiera cabe medir el perfil dos veces, para enseguida.
//! - No toca el perfil. Lo cambia [`tune_up_keep`], cuando lo pide el usuario, y [`tune_up_undo`]
//!   lo deja como estaba. Ninguno de los dos pisa un perfil editado mientras tanto.

use super::*;
use crate::engines::gguf::GgufInfo;
use crate::engines::llama::Backend;
use crate::engines::machine_log::machine_of;
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind};
use crate::engines::tuning;

mod store;

pub use store::{Attempt, AttemptOutcome, Decision, FILE_NAME, MachineRecord, TuneUp, TuneUpStore};

/// Vueltas de cada intento.
const QUICK_ROUNDS: usize = 2;
/// Lo que se admite perder en lo que no mejora. Criterio propio: por debajo no se distingue de
/// lo que cambia de un arranque a otro.
const TOLERATED_LOSS: f64 = 0.03;
/// Lo que cuesta un intento, respecto de una medida entera. Solo para el primero: después se sabe.
const QUICK_SHARE: f64 = 0.55;

/// Lo que se hace en cada vuelta y cuánto puede durar todo, según lo rápido que va el equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pace {
    load: Load,
    limit: Duration,
}

/// Con tarjeta, o un modelo pequeño: el texto entero, que pasa de 1.024 tokens. Más corto no
/// distinguiría leerlo en trozos de 1.024 o de 2.048.
const FAST: Pace = Pace {
    load: Load {
        write: 96,
        rewrite: 224,
        ..FULL_LOAD
    },
    limit: Duration::from_secs(5 * 60),
};
/// Solo con el procesador, leer tarda varias veces más.
const SLOW: Pace = Pace {
    load: Load {
        paragraphs: 3,
        write: 64,
        rewrite: 128,
        short_file: true,
    },
    limit: Duration::from_secs(10 * 60),
};
/// Tokens leídos por segundo a partir de los que va deprisa. Criterio propio.
const FAST_READING: f64 = 150.0;

impl Pace {
    /// Según lo que tarda en leer la primera vez.
    fn of(warmup: &Round) -> Self {
        let speed = warmup.prompt_tokens as f64 / warmup.prompt_ms * 1000.0;
        if speed >= FAST_READING { FAST } else { SLOW }
    }
}

// ---------------------------------------------------------------------------
// Qué se prueba
// ---------------------------------------------------------------------------

/// Un ajuste con otro valor.
#[derive(Debug, Clone, PartialEq)]
struct Change {
    knob: &'static str,
    value: Value,
}

/// Valores del mismo ajuste, en orden: se pasa al siguiente mientras el anterior gane.
#[derive(Debug, Clone, PartialEq)]
struct Ladder {
    knob: &'static str,
    values: Vec<Value>,
    /// Solo si el ajuste sigue como estaba (la escalera de antes, hacia el otro lado, no ganó).
    if_untouched: bool,
}

/// Dónde trabaja el modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Todo en el procesador.
    Processor,
    /// Cabe entero en la tarjeta.
    Card,
    /// Repartido entre la tarjeta y la RAM.
    Shared,
    /// Solo con la gráfica que va dentro del procesador, que usa la misma RAM.
    Integrated,
    /// Con tarjeta, y sin saber si cabe.
    Unknown,
}

fn place(model: &GgufInfo, tuning: &Tuning, backend: Backend, facts: &SystemFacts) -> Place {
    if backend.has_no_card(facts) {
        return Place::Processor;
    }
    let Some(free) = backend.free_memory(facts) else {
        let inside = |card: &GpuFacts| card.memory_kind == GpuMemoryKind::Unified;
        return if !facts.gpus.is_empty() && facts.gpus.iter().all(inside) {
            Place::Integrated
        } else {
            Place::Unknown
        };
    };
    let tokens = tuning::llama_context(tuning).or(model.context_length);
    let layers = u64::from(model.block_count.unwrap_or(0));
    let conversation =
        model.conversation_bytes.unwrap_or(0) * layers * u64::from(tokens.unwrap_or(0));
    if model.size_bytes + conversation <= free {
        Place::Card
    } else {
        Place::Shared
    }
}

/// Qué puede cambiar en este equipo, empezando por lo que más suele dar. Lo que no puede ganar
/// no se prueba: gastaría el tiempo de otra cosa.
fn ladders(
    model: &GgufInfo,
    tuning: &Tuning,
    backend: Backend,
    own: bool,
    facts: &SystemFacts,
) -> Vec<Ladder> {
    let place = place(model, tuning, backend, facts);
    let one = |knob, value: Value| Ladder {
        knob,
        values: vec![value],
        if_untouched: false,
    };
    let mut found = Vec::new();
    // Adelantar texto.
    if !tuning::llama_repeats(tuning, own) {
        found.push(one(tuning::REPEATS, json!("on")));
    }
    if let Some(on) = tuning::llama_drafting(model, tuning, own) {
        found.push(one(tuning::DRAFTING, json!(if on { "off" } else { "mtp" })));
    }
    // La gráfica del procesador no siempre gana: a veces va mejor sin ella.
    if place == Place::Integrated && tuning::llama_split(tuning).is_none() {
        found.push(one(tuning::LLAMA_CARD_LAYERS, json!(0)));
    }
    // Leer en trozos mayores o menores. Con el procesador no hay nada que copiar a la tarjeta.
    let block = tuning::llama_read_block(tuning).unwrap_or_else(|| backend.read_block(own));
    let blocks = |wanted: [u64; 2], if_untouched: bool| Ladder {
        knob: tuning::READ_BLOCK,
        values: wanted
            .into_iter()
            .filter(|it| {
                if if_untouched {
                    *it < block
                } else {
                    *it > block
                }
            })
            .map(|it| json!(it))
            .collect(),
        if_untouched,
    };
    if place != Place::Processor {
        found.push(blocks([1_024, 2_048], false));
    }
    // La memoria que se deja libre: solo si el modelo no cabe y el motor deja elegirla.
    let by_hand = tuning::llama_split(tuning).is_some();
    if place == Place::Shared && !by_hand {
        let kept = |wanted| backend.kept_mib(wanted, own);
        let now = kept(tuning::llama_reserve(tuning));
        let values: Vec<Value> = [512, 256]
            .into_iter()
            .filter(|wanted| kept(Some(*wanted)) < now)
            .map(|wanted| json!(wanted))
            .collect();
        if !values.is_empty() {
            found.push(Ladder {
                knob: tuning::LLAMA_RESERVE,
                values,
                if_untouched: false,
            });
        }
    }
    // La conversación en 8 bits deja sitio en la tarjeta para el modelo.
    if place == Place::Shared && tuning::llama_full_precision(tuning) {
        found.push(one(tuning::KV, json!("q8_0")));
    }
    // Los hilos, si el procesador trabaja.
    if matches!(place, Place::Processor | Place::Shared | Place::Integrated) {
        let chosen = |id: &str| tuning.contains_key(id);
        // Con dos clases de núcleos, los lentos hacen esperar a los rápidos.
        let fast = facts
            .fast_cores
            .filter(|fast| facts.physical_cores.is_some_and(|all| *fast < all));
        if let Some(fast) = fast.filter(|_| !chosen(tuning::LLAMA_THREADS)) {
            found.push(one(tuning::LLAMA_THREADS, json!(fast)));
        }
        if place != Place::Shared && !chosen(tuning::LLAMA_READ_THREADS) {
            let fewer = fast.or(facts.physical_cores);
            let more = facts.logical_cores;
            // Sin tarjeta, un motor de ForJalAI ya lee con todos.
            let other = if own && place == Place::Processor {
                fewer
            } else {
                more
            };
            if let Some(other) = other.filter(|_| fewer != more) {
                found.push(one(tuning::LLAMA_READ_THREADS, json!(other)));
            }
        }
    }
    // Leer en trozos menores rara vez gana: lo último, por si no da tiempo.
    if place != Place::Processor {
        found.push(blocks([1_024, 512], true));
    }
    found.retain(|ladder| !ladder.values.is_empty());
    found
}

// ---------------------------------------------------------------------------
// La búsqueda
// ---------------------------------------------------------------------------

/// Qué se está midiendo.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage<'a> {
    /// El perfil tal como está.
    Before,
    /// Un cambio, y cuántos quedan como mucho.
    Trying(&'a Change),
    /// El ganador, entero.
    Final,
}

/// Quien mide: el motor de verdad, o uno inventado en las pruebas.
trait Lab {
    /// Con `until`, tiene que haber acabado cuando se lleve ese tiempo: si no, [`Stop::Late`].
    fn measure(
        &self,
        stage: Stage<'_>,
        tuning: &Tuning,
        laps: usize,
        until: Option<Duration>,
    ) -> Result<Measured, Stop>;
    /// Lo que se lleva.
    fn elapsed(&self) -> Duration;
    /// Lo que puede durar todo. Se sabe tras la primera medida.
    fn limit(&self) -> Duration;
}

/// Lo que ha salido de la búsqueda.
struct Found {
    before: Measured,
    attempts: Vec<Attempt>,
    skipped: Vec<String>,
    after: Option<Measurement>,
}

/// ¿Es `b` mejor que `a`? Tiene que ganar claramente en algo y no perder en nada.
fn judge(a: &Measurement, b: &Measurement) -> AttemptOutcome {
    let loses = |measure| {
        let (a, b) = (speeds(a, measure), speeds(b, measure));
        let ratios: Vec<f64> = a.iter().zip(&b).map(|(a, b)| b / a).collect();
        ratios.iter().all(|ratio| *ratio < 1.0)
            && median(ratios).is_some_and(|ratio| ratio <= 1.0 - TOLERATED_LOSS)
    };
    let all = [Measure::Write, Measure::Rewrite, Measure::Read];
    let wins = compared(METHOD, a, b)
        .iter()
        .any(|(_, side, _)| *side == Side::B);
    if all.into_iter().any(loses) {
        AttemptOutcome::Worse
    } else if wins {
        AttemptOutcome::Better
    } else {
        AttemptOutcome::Same
    }
}

fn search(lab: &dyn Lab, start: &Tuning, ladders: &[Ladder]) -> Result<Found, Stop> {
    let before = lab.measure(Stage::Before, start, ROUNDS, None)?;
    // Lo que costará medir el ganador: se reserva siempre.
    let whole = lab.elapsed();
    let until = lab.limit().saturating_sub(whole);
    let mut quick: Option<Duration> = None;
    let mut best = before.measurement.clone();
    let mut attempts = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    for ladder in ladders {
        let touched = best.tuning.get(ladder.knob) != start.get(ladder.knob);
        if ladder.if_untouched && touched {
            continue;
        }
        for value in &ladder.values {
            let cost = quick.unwrap_or_else(|| whole.mul_f64(QUICK_SHARE));
            if lab.elapsed() + cost > until {
                if !skipped.iter().any(|knob| knob == ladder.knob) {
                    skipped.push(ladder.knob.to_string());
                }
                break;
            }
            let change = Change {
                knob: ladder.knob,
                value: value.clone(),
            };
            let mut tuning = best.tuning.clone();
            tuning.insert(change.knob.to_string(), change.value.clone());
            let from = lab.elapsed();
            let stage = Stage::Trying(&change);
            let (outcome, measured) = match lab.measure(stage, &tuning, QUICK_ROUNDS, Some(until)) {
                Ok(done) => (judge(&best, &done.measurement), Some(done.measurement)),
                Err(Stop::Cancelled) => return Err(Stop::Cancelled),
                Err(Stop::Late) => (AttemptOutcome::Slow, None),
                // Así no arranca, o se queda sin memoria: es una respuesta, no un fallo de la
                // búsqueda.
                Err(Stop::Failed(_)) => (AttemptOutcome::Failed, None),
            };
            quick = quick.max(Some(lab.elapsed().saturating_sub(from)));
            attempts.push(Attempt {
                knob: change.knob.to_string(),
                value: change.value,
                outcome,
                measurement: measured.clone(),
            });
            match measured.filter(|_| outcome == AttemptOutcome::Better) {
                Some(better) => best = better,
                None => break,
            }
        }
    }
    let after = if best.tuning == *start {
        None
    } else {
        match lab.measure(Stage::Final, &best.tuning, ROUNDS, Some(lab.limit())) {
            Ok(Measured { measurement, .. }) => (judge(&before.measurement, &measurement)
                == AttemptOutcome::Better)
                .then_some(measurement),
            // Sin confirmar no se propone.
            Err(Stop::Late) => None,
            Err(stop) => return Err(stop),
        }
    };
    Ok(Found {
        before,
        attempts,
        skipped,
        after,
    })
}

/// El motor de verdad.
struct Engine<'a> {
    runner: &'a Runner<'a>,
    profile: &'a LlamaProfile,
    started: Instant,
    pace: std::cell::Cell<Pace>,
    /// Memoria libre antes de la primera medida: las siguientes esperan a tener la misma.
    free: std::cell::Cell<Option<u64>>,
    tell: &'a dyn Fn(Stage<'_>, Duration),
}

/// Lo que ha costado una vuelta, según el motor.
fn cost((written, rewritten): &(Round, Round)) -> Duration {
    let ms: f64 = [written, rewritten]
        .iter()
        .map(|round| round.prompt_ms + round.written_ms)
        .sum();
    Duration::from_secs_f64(ms / 1000.0)
}

impl Engine<'_> {
    /// La primera medida: dice a qué paso va el equipo y, con una vuelta, si cabe afinarlo.
    fn first(
        &self,
        service: &Service,
        warmup: &Round,
        laps: usize,
    ) -> Result<Vec<(Round, Round)>, Stop> {
        self.pace.set(Pace::of(warmup));
        (self.tell)(Stage::Before, self.limit());
        let load = self.pace.get().load;
        let mut all = self.runner.counted(Side::A, service, load, 1..=1, false)?;
        // Faltan las demás y, al final, confirmar el ganador con otras tantas.
        let left = cost(&all[0]) * (2 * laps as u32 - 1);
        if self.elapsed() + left > self.limit() {
            let minutes = self.limit().as_secs() / 60;
            return Err(SpeedTestError::new(
                "tooSlow",
                UiText::new("tuneUp.error.tooSlow").int("minutes", minutes),
            )
            .into());
        }
        all.extend(
            self.runner
                .counted(Side::A, service, load, 2..=laps, false)?,
        );
        Ok(all)
    }
}

impl Lab for Engine<'_> {
    fn measure(
        &self,
        stage: Stage<'_>,
        tuning: &Tuning,
        laps: usize,
        until: Option<Duration>,
    ) -> Result<Measured, Stop> {
        (self.tell)(stage, self.limit());
        self.runner
            .until
            .set(until.map(|until| self.started + until));
        let profile = LlamaProfile {
            tuning: tuning.clone(),
            ..self.profile.clone()
        };
        let side = Side::A;
        let measured = self
            .runner
            .measure(side, &profile, self.free.get(), |service| {
                (self.runner.progress)(side, Step::Warmup, 0);
                let (warmup, _) = self.runner.lap(service, WARMUP_LOAD, 0, false)?;
                if stage == Stage::Before {
                    return self.first(service, &warmup, laps);
                }
                self.runner
                    .counted(side, service, self.pace.get().load, 1..=laps, false)
            })?;
        if stage == Stage::Before {
            self.free.set(measured.measurement.free_vram_bytes);
        }
        Ok(measured)
    }

    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn limit(&self) -> Duration {
        self.pace.get().limit
    }
}

/// Lo que se va a afinar, ya comprobado.
struct Order {
    profile: LlamaProfile,
    own: bool,
    engine_version: Option<String>,
}

fn run(
    runner: &Runner<'_>,
    order: &Order,
    tell: &dyn Fn(Stage<'_>, Duration, usize),
) -> Result<TuneUp, Stop> {
    let path = Path::new(&order.profile.model_path);
    let model = llama::read_model(path).map_err(|problem| {
        let (code, message) = llama::problem_text(problem);
        SpeedTestError::new(code, message)
    })?;
    let backend = Backend::of(Path::new(&order.profile.exe_path));
    let start = &order.profile.tuning;
    let ladders = ladders(&model, start, backend, order.own, &(runner.facts)());
    let most = ladders.iter().map(|ladder| ladder.values.len()).sum();
    let lab = Engine {
        runner,
        profile: &order.profile,
        started: Instant::now(),
        pace: std::cell::Cell::new(FAST),
        free: std::cell::Cell::new(None),
        tell: &|stage, limit| tell(stage, limit, most),
    };
    let found = search(&lab, start, &ladders)?;
    let now = crate::engines::basalt::now_ms();
    Ok(TuneUp {
        id: format!("tune-{now}"),
        finished_at_ms: now,
        method: METHOD,
        profile: ProfileRecord {
            id: order.profile.id.clone(),
            name: order.profile.name.clone(),
        },
        engine: EngineRecord {
            id: llama::ENGINE_ID.to_string(),
            version: order.engine_version.clone(),
            build: found.before.build,
        },
        machine: machine_of(&found.before.facts).map(|(cpu, cards)| MachineRecord { cpu, cards }),
        model: model_record(path, model),
        before: found.before.measurement,
        attempts: found.attempts,
        skipped: found.skipped,
        after: found.after,
        decision: Decision::Pending,
    })
}

// ---------------------------------------------------------------------------
// Lo que se enseña
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttemptDto {
    pub knob: String,
    pub value: Value,
    pub outcome: AttemptOutcome,
    /// `None` = no se pudo medir: no arrancó así, o tardaba demasiado.
    pub changes: Option<ChangesDto>,
}

/// Lo que cambia un intento frente a lo mejor hasta ese momento, en tanto por ciento y vuelta a
/// vuelta: con dos vueltas, sus cifras no se pueden poner al lado de las de cinco. `None` = no se
/// midió.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangesDto {
    pub read: Option<f64>,
    pub write: Option<f64>,
    pub rewrite: Option<f64>,
}

fn changes(from: &Measurement, to: &Measurement) -> ChangesDto {
    let of = |measure| {
        let (from, to) = (speeds(from, measure), speeds(to, measure));
        let ratios = from.iter().zip(&to).map(|(from, to)| to / from).collect();
        median(ratios)
            .filter(|it: &f64| it.is_finite())
            .map(|ratio| one_decimal((ratio - 1.0) * 100.0))
    };
    ChangesDto {
        read: of(Measure::Read),
        write: of(Measure::Write),
        rewrite: of(Measure::Rewrite),
    }
}

/// En qué va más rápido lo propuesto, y cuánto.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GainDto {
    pub measure: Measure,
    pub gain_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneUpDto {
    pub id: String,
    pub finished_at_ms: u64,
    pub profile: ProfileRecord,
    pub engine: EngineRecord,
    pub machine: Option<MachineRecord>,
    pub model: ModelRecord,
    /// Los ajustes que tenía el perfil.
    pub before: Tuning,
    /// Los que se proponen. `None` = no se ha encontrado nada mejor.
    pub after: Option<Tuning>,
    pub figures_before: FiguresDto,
    pub figures_after: Option<FiguresDto>,
    pub gains: Vec<GainDto>,
    pub attempts: Vec<AttemptDto>,
    /// Ajustes que no dio tiempo a probar.
    pub skipped: Vec<String>,
    pub decision: Decision,
    /// ¿Se hizo en el equipo de ahora? `None` = no se sabe.
    pub here: Option<bool>,
}

/// `None` = sin cifras que valgan (un archivo tocado a mano).
fn shown(done: TuneUp, machine: Option<&MachineRecord>) -> Option<TuneUpDto> {
    let gains = done.after.as_ref().map_or_else(Vec::new, |after| {
        compared(done.method, &done.before, after)
            .into_iter()
            .filter(|(_, side, _)| *side == Side::B)
            .map(|(measure, _, gain_percent)| GainDto {
                measure,
                gain_percent,
            })
            .collect()
    });
    let mut best = &done.before;
    let mut attempts = Vec::with_capacity(done.attempts.len());
    for attempt in &done.attempts {
        attempts.push(AttemptDto {
            knob: attempt.knob.clone(),
            value: attempt.value.clone(),
            outcome: attempt.outcome,
            changes: attempt.measurement.as_ref().map(|it| changes(best, it)),
        });
        // Lo siguiente se probó encima de lo que ganó.
        if let Some(better) = &attempt.measurement
            && attempt.outcome == AttemptOutcome::Better
        {
            best = better;
        }
    }
    Some(TuneUpDto {
        figures_before: figures(&done.before)?,
        figures_after: match &done.after {
            Some(after) => Some(figures(after)?),
            None => None,
        },
        gains,
        attempts,
        here: done
            .machine
            .as_ref()
            .zip(machine)
            .map(|(then, now)| then == now),
        id: done.id,
        finished_at_ms: done.finished_at_ms,
        profile: done.profile,
        engine: done.engine,
        machine: done.machine,
        model: done.model,
        before: done.before.tuning,
        after: done.after.map(|after| after.tuning),
        skipped: done.skipped,
        decision: done.decision,
    })
}

/// Qué se está probando, para la pantalla.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningTuneDto {
    pub stage: TuneStage,
    /// El ajuste que se prueba, y con qué valor.
    pub knob: Option<String>,
    pub value: Option<Value>,
    /// Qué intento es (0 = ninguno todavía) y cuántos puede llegar a haber.
    pub attempt: usize,
    pub attempts: usize,
    /// Lo que puede durar como mucho.
    pub limit_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TuneStage {
    Before,
    Trying,
    Final,
}

impl RunningTuneDto {
    pub(super) fn starting() -> Self {
        Self {
            stage: TuneStage::Before,
            knob: None,
            value: None,
            attempt: 0,
            attempts: 0,
            limit_ms: FAST.limit.as_millis() as u64,
        }
    }

    fn at(&mut self, stage: Stage<'_>, limit: Duration, attempts: usize) {
        self.limit_ms = limit.as_millis() as u64;
        self.attempts = attempts;
        let (now, change) = match stage {
            Stage::Before => (TuneStage::Before, None),
            Stage::Trying(change) => (TuneStage::Trying, Some(change)),
            Stage::Final => (TuneStage::Final, None),
        };
        self.stage = now;
        self.knob = change.map(|change| change.knob.to_string());
        self.value = change.map(|change| change.value.clone());
        self.attempt += usize::from(change.is_some());
    }
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

/// El equipo de ahora, como se apunta.
fn machine_now(facts: &SystemFacts) -> Option<MachineRecord> {
    machine_of(facts).map(|(cpu, cards)| MachineRecord { cpu, cards })
}

/// Empieza a afinar un perfil y vuelve enseguida: se sigue con [`speed_test_status`], y se
/// cancela con [`speed_test_cancel`]. Lo que se puede rechazar sin arrancar nada se rechaza aquí.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn tune_up_start(
    app: tauri::AppHandle,
    profile_id: String,
    tests: State<'_, Arc<SpeedTests>>,
    supervisor: State<'_, Arc<Supervisor>>,
    profiles: State<'_, LlamaProfileStore>,
    results: State<'_, Arc<TuneUpStore>>,
    gate: State<'_, Arc<OperationGate>>,
) -> Result<SpeedTestStatusDto, SpeedTestError> {
    check_free(&gate, &supervisor)?;
    let profile = profiles
        .get(&profile_id)
        .map_err(|error| strata_store_command_error(&error))?
        .profile;
    let own = llama::own_engine(&app, &profile.exe_path);
    llama::plan_for(profile.clone(), own)?;
    results
        .list()
        .map_err(|error| SpeedTestError::new("store", error.text()))?;

    let tests = Arc::clone(&tests);
    tests.begin(&profile, Kind::TuneUp)?;
    let started = tests.status();
    let supervisor = Arc::clone(&supervisor);
    let results = Arc::clone(&results);
    tauri::async_runtime::spawn(async move {
        let name = profile.name.clone();
        let order = Order {
            engine_version: installed_version(&app, &profile.exe_path),
            profile,
            own,
        };
        let worker = Arc::clone(&tests);
        let result = tauri::async_runtime::spawn_blocking(move || {
            with_runner(&app, &supervisor, &worker, own, |runner| {
                run(runner, &order, &|stage, limit, attempts| {
                    worker.advance_tune(|tune| tune.at(stage, limit, attempts));
                })
            })
        })
        .await
        .unwrap_or_else(|_| Err(internal().into()));
        tests.finish(finished_tune(result, name, &results));
    });
    Ok(started)
}

/// Cómo se cuenta el final. Lo que no termina no se guarda.
fn finished_tune(
    result: Result<TuneUp, Stop>,
    profile_name: String,
    store: &TuneUpStore,
) -> FinishedTestDto {
    let (outcome, tune, saved, message) = match result {
        Ok(done) => {
            // Acaba de medirse aquí.
            let machine = done.machine.clone();
            let dto = shown(done.clone(), machine.as_ref());
            match store.add(done) {
                Ok(()) => (Outcome::Completed, dto, true, None),
                Err(error) => (Outcome::Completed, dto, false, Some(error.text())),
            }
        }
        Err(Stop::Cancelled) => (Outcome::Cancelled, None, false, None),
        // La búsqueda ya ha contado lo que tarda demasiado: aquí no llega.
        Err(Stop::Late) => (Outcome::Failed, None, false, Some(internal().message)),
        Err(Stop::Failed(error)) => (Outcome::Failed, None, false, Some(error.message)),
    };
    FinishedTestDto {
        outcome,
        profile_name,
        result: None,
        tune_up: tune,
        tuning: true,
        saved,
        message,
        finished_at_ms: crate::engines::basalt::now_ms(),
    }
}

/// Lo que se ha afinado, del más nuevo al más antiguo.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn tune_ups(
    app: tauri::AppHandle,
    cache: State<'_, SystemFactsCache>,
    results: State<'_, Arc<TuneUpStore>>,
) -> Result<Vec<TuneUpDto>, UiText> {
    let facts = crate::system::ipc::resolve_system_facts(&app, &cache, false).await;
    let machine = facts.ok().and_then(|now| machine_now(&now.facts));
    let done = results.list().map_err(|error| error.text())?;
    Ok(done
        .into_iter()
        .rev()
        .filter_map(|one| shown(one, machine.as_ref()))
        .collect())
}

fn gone() -> SpeedTestError {
    SpeedTestError::new("tuneUpGone", UiText::new("tuneUp.error.gone"))
}

/// Cambia los ajustes de un perfil por `next`, si todavía tiene `expected`.
fn swap_tuning(
    profiles: &LlamaProfileStore,
    profile_id: &str,
    expected: &Tuning,
    next: &Tuning,
) -> Result<(), SpeedTestError> {
    let mut profile = profiles
        .get(profile_id)
        .map_err(|error| strata_store_command_error(&error))?
        .profile;
    if profile.tuning != *expected {
        return Err(SpeedTestError::new(
            "profileChanged",
            UiText::new("tuneUp.error.profileChanged").text("profile", profile.name),
        ));
    }
    profile.tuning = next.clone();
    profiles
        .update(&profile)
        .map_err(|error| strata_store_command_error(&error))?;
    Ok(())
}

/// Pone en el perfil lo que se propuso.
fn keep(
    profiles: &LlamaProfileStore,
    results: &TuneUpStore,
    id: &str,
) -> Result<(), SpeedTestError> {
    let done = find(results, id)?;
    let after = done.after.ok_or_else(gone)?.tuning;
    swap_tuning(profiles, &done.profile.id, &done.before.tuning, &after)?;
    decide(results, id, Decision::Kept)
}

/// Deja el perfil como estaba antes de guardarlo.
fn undo(
    profiles: &LlamaProfileStore,
    results: &TuneUpStore,
    id: &str,
) -> Result<(), SpeedTestError> {
    let done = find(results, id)?;
    let after = done.after.ok_or_else(gone)?.tuning;
    swap_tuning(profiles, &done.profile.id, &after, &done.before.tuning)?;
    decide(results, id, Decision::Undone)
}

fn find(results: &TuneUpStore, id: &str) -> Result<TuneUp, SpeedTestError> {
    let all = results
        .list()
        .map_err(|error| SpeedTestError::new("store", error.text()))?;
    all.into_iter().find(|one| one.id == id).ok_or_else(gone)
}

fn decide(results: &TuneUpStore, id: &str, decision: Decision) -> Result<(), SpeedTestError> {
    results
        .decide(id, decision)
        .map_err(|error| SpeedTestError::new("store", error.text()))
}

/// Guarda lo afinado en su perfil. Lo pide el usuario.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command(async)]
pub fn tune_up_keep(
    id: String,
    profiles: State<'_, LlamaProfileStore>,
    results: State<'_, Arc<TuneUpStore>>,
) -> Result<(), SpeedTestError> {
    keep(&profiles, &results, &id)
}

/// Deshace [`tune_up_keep`].
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command(async)]
pub fn tune_up_undo(
    id: String,
    profiles: State<'_, LlamaProfileStore>,
    results: State<'_, Arc<TuneUpStore>>,
) -> Result<(), SpeedTestError> {
    undo(&profiles, &results, &id)
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("tuneUp.error.gone", &[]),
    UiCode::new("tuneUp.error.tooSlow", &[("minutes", ParamKind::Int)]),
    UiCode::new(
        "tuneUp.error.profileChanged",
        &[("profile", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod tests;
