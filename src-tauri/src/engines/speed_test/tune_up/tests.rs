//! Pruebas de «Afinar». La búsqueda se prueba con un equipo inventado, que dice a qué velocidad va
//! con cada ajuste; el recorrido con el supervisor, con el motor de mentira de la prueba de
//! velocidad. Con el motor real, en `live_tests` (a mano).

use std::cell::{Cell, RefCell};

use super::super::tests::{Bench, facts, rounds, tuning};
use super::*;
use crate::engines::golden::assert_golden;
use crate::engines::system_facts::{GpuMemoryKind, GpuVendor};
use crate::processes::native_tests as wtests;

/// Lo que lee, escribe y reescribe con unos ajustes.
type Speeds = (f64, f64, f64);

/// Un equipo inventado: a qué velocidad va y cuánto tarda en medirse.
struct Machine<'a> {
    speed: &'a dyn Fn(&Tuning) -> Result<Speeds, Stop>,
    clock: Cell<Duration>,
    limit: Duration,
    /// Con este ajuste, cada vuelta tarda diez veces más.
    drags: &'static str,
    asked: RefCell<Vec<(Tuning, usize)>>,
}

const LAP: Duration = Duration::from_secs(12);
const LOAD: Duration = Duration::from_secs(15);

impl<'a> Machine<'a> {
    fn new(speed: &'a dyn Fn(&Tuning) -> Result<Speeds, Stop>) -> Self {
        Self {
            speed,
            clock: Cell::new(Duration::ZERO),
            limit: Duration::from_secs(300),
            drags: "",
            asked: RefCell::default(),
        }
    }

    fn asked(&self) -> Vec<String> {
        let text = |(tuning, laps): &(Tuning, usize)| {
            format!("{} ×{laps}", serde_json::to_string(tuning).unwrap())
        };
        self.asked.borrow().iter().map(text).collect()
    }
}

fn measured(chosen: &Tuning, (read, write, rewrite): Speeds, laps: usize) -> Measurement {
    // Cada vuelta lleva un texto: unos se escriben más deprisa que otros.
    let texts = [1.0, 0.93, 1.05, 0.97, 1.02];
    let each = |speed: f64| -> Vec<f64> { texts.iter().take(laps).map(|it| speed * it).collect() };
    Measurement {
        tuning: chosen.clone(),
        args: Vec::new(),
        context_tokens: Some(32_768),
        free_ram_bytes: None,
        free_vram_bytes: None,
        cache: CacheState::Cold,
        rounds: rounds(read, &each(write)),
        rewrites: rounds(read, &each(rewrite)),
    }
}

impl Lab for Machine<'_> {
    fn measure(
        &self,
        _: Stage<'_>,
        tuning: &Tuning,
        laps: usize,
        until: Option<Duration>,
    ) -> Result<Measured, Stop> {
        self.asked.borrow_mut().push((tuning.clone(), laps));
        let times = if tuning.contains_key(self.drags) {
            10
        } else {
            1
        };
        let end = self.clock.get() + LOAD + LAP * laps as u32 * times;
        if let Some(until) = until.filter(|until| end > *until) {
            self.clock.set(until);
            return Err(Stop::Late);
        }
        self.clock.set(end);
        Ok(Measured {
            measurement: measured(tuning, (self.speed)(tuning)?, laps),
            build: None,
            facts: facts(8),
        })
    }

    fn elapsed(&self) -> Duration {
        self.clock.get()
    }

    fn limit(&self) -> Duration {
        self.limit
    }
}

fn ladder(knob: &'static str, values: Value) -> Ladder {
    Ladder {
        knob,
        values: values.as_array().expect("lista").clone(),
        if_untouched: false,
    }
}

fn block(tuning: &Tuning) -> u64 {
    tuning::llama_read_block(tuning).unwrap_or(1_024)
}

#[test]
fn se_queda_con_lo_que_mejora_y_lo_confirma_al_final() {
    let speed = |tuning: &Tuning| {
        let read = [(512, 470.0), (1_024, 604.0), (2_048, 702.0)];
        let (_, read) = read
            .into_iter()
            .find(|(at, _)| *at == block(tuning))
            .unwrap();
        let eight = tuning.contains_key("kv");
        Ok((read, if eight { 27.7 } else { 27.0 }, 90.0))
    };
    let lab = Machine::new(&speed);
    let down = Ladder {
        if_untouched: true,
        ..ladder("promptBatch", json!([512]))
    };
    let ladders = [
        ladder("promptBatch", json!([2_048])),
        down,
        ladder("kv", json!(["q8_0"])),
    ];
    let found = search(&lab, &Tuning::new(), &ladders).expect("termina");
    // Como 2.048 gana, no se prueba 512. Y lo siguiente se prueba encima de lo que ganó.
    assert_eq!(
        lab.asked(),
        [
            "{} ×5",
            r#"{"promptBatch":2048} ×2"#,
            r#"{"kv":"q8_0","promptBatch":2048} ×2"#,
            r#"{"promptBatch":2048} ×5"#,
        ]
    );
    let outcomes: Vec<AttemptOutcome> = found.attempts.iter().map(|it| it.outcome).collect();
    // Un 2,6 % no es una diferencia clara.
    assert_eq!(outcomes, [AttemptOutcome::Better, AttemptOutcome::Same]);
    assert_eq!(
        found.after.expect("mejor").tuning,
        tuning(json!({"promptBatch": 2048}))
    );
    assert!(found.skipped.is_empty());
}

#[test]
fn lo_que_mejora_una_cosa_y_empeora_otra_no_se_queda() {
    // Ornith 9B en una RX 6650 XT: en trozos de 2.048 lee más y escribe un 25 % menos.
    let speed = |tuning: &Tuning| match block(tuning) {
        2_048 => Ok((800.0, 41.0, 200.0)),
        512 => Ok((500.0, 55.0, 200.0)),
        _ => Ok((678.0, 55.0, 200.0)),
    };
    let lab = Machine::new(&speed);
    let ladders = [
        ladder("promptBatch", json!([2_048])),
        ladder("promptBatch", json!([512])),
    ];
    let found = search(&lab, &Tuning::new(), &ladders).expect("termina");
    let outcomes: Vec<AttemptOutcome> = found.attempts.iter().map(|it| it.outcome).collect();
    assert_eq!(outcomes, [AttemptOutcome::Worse, AttemptOutcome::Worse]);
    // Nada mejor: no se propone nada, y no se gasta tiempo en confirmarlo.
    assert_eq!(found.after, None);
    assert_eq!(lab.asked().len(), 3);
}

/// La tabla dice cuánto cambia cada intento frente a lo mejor hasta ahí, con las mismas vueltas: las
/// de un intento son dos, y no se pueden poner al lado de las cinco del principio.
#[test]
fn cada_intento_dice_lo_que_cambia_frente_a_lo_mejor_hasta_ahi() {
    let speed = |tuning: &Tuning| {
        let read = if block(tuning) == 2_048 { 660.0 } else { 600.0 };
        let write = if tuning.contains_key("kv") {
            27.0
        } else {
            30.0
        };
        Ok((read, write, 90.0))
    };
    let lab = Machine::new(&speed);
    let ladders = [
        ladder("promptBatch", json!([2_048])),
        ladder("kv", json!(["q8_0"])),
    ];
    let found = search(&lab, &Tuning::new(), &ladders).expect("termina");
    let mut done = shelf("afinar-cambios")
        .results
        .list()
        .expect("leer")
        .remove(0);
    (done.before, done.attempts, done.after) =
        (found.before.measurement, found.attempts, found.after);
    let shown = shown(done, None).expect("cifras");
    let changes: Vec<ChangesDto> = shown
        .attempts
        .iter()
        .map(|it| it.changes.unwrap())
        .collect();
    let of = |read, write, rewrite| ChangesDto {
        read,
        write,
        rewrite,
    };
    // El segundo se compara con el primero, que ganó, y no con lo que había.
    let expected = [
        of(Some(10.0), Some(0.0), Some(0.0)),
        of(Some(0.0), Some(-10.0), Some(0.0)),
    ];
    assert_eq!(changes, expected);
}

#[test]
fn si_el_ganador_no_se_confirma_no_se_propone() {
    // En el intento pareció más rápido; medido entero, no.
    let tries = Cell::new(0);
    let speed = |tuning: &Tuning| {
        if tuning.is_empty() {
            return Ok((600.0, 27.0, 90.0));
        }
        tries.set(tries.get() + 1);
        Ok((if tries.get() == 1 { 700.0 } else { 603.0 }, 27.0, 90.0))
    };
    let lab = Machine::new(&speed);
    let found = search(
        &lab,
        &Tuning::new(),
        &[ladder("promptBatch", json!([2_048]))],
    );
    let found = found.expect("termina");
    assert_eq!(found.attempts[0].outcome, AttemptOutcome::Better);
    assert_eq!(found.after, None);
}

#[test]
fn una_escalera_sigue_mientras_gana() {
    let speed = |tuning: &Tuning| {
        let kept = tuning::llama_reserve(tuning).unwrap_or(1_024);
        Ok((
            1_300.0,
            if kept == 256 {
                90.0
            } else if kept == 512 {
                81.0
            } else {
                73.0
            },
            200.0,
        ))
    };
    let lab = Machine::new(&speed);
    let found = search(
        &lab,
        &Tuning::new(),
        &[ladder("vramReserveMib", json!([512, 256]))],
    );
    let found = found.expect("termina");
    assert_eq!(found.attempts.len(), 2);
    assert_eq!(
        found.after.expect("mejor").tuning,
        tuning(json!({"vramReserveMib": 256}))
    );
}

/// Si dejar menos libre no gana, dejar menos todavía tampoco: solo gastaría tiempo.
#[test]
fn una_escalera_se_para_en_cuanto_no_gana() {
    let speed = |_: &Tuning| Ok((600.0, 27.0, 90.0));
    let lab = Machine::new(&speed);
    let ladders = [
        ladder("vramReserveMib", json!([512, 256])),
        ladder("kv", json!(["q8_0"])),
    ];
    search(&lab, &Tuning::new(), &ladders).expect("termina");
    let tried = [
        "{} ×5",
        r#"{"vramReserveMib":512} ×2"#,
        r#"{"kv":"q8_0"} ×2"#,
    ];
    assert_eq!(lab.asked(), tried);
}

#[test]
fn no_pasa_de_su_tope_y_dice_lo_que_se_queda_sin_probar() {
    let speed = |tuning: &Tuning| Ok((600.0 + tuning.len() as f64 * 100.0, 27.0, 90.0));
    let lab = Machine::new(&speed);
    let ladders = [
        ladder("promptBatch", json!([2_048])),
        ladder("kv", json!(["q8_0"])),
        ladder("cpuThreads", json!([8])),
        ladder("readThreads", json!([8])),
    ];
    let found = search(&lab, &Tuning::new(), &ladders).expect("termina");
    assert!(lab.elapsed() <= lab.limit(), "{:?}", lab.elapsed());
    // Con 75 s por medida entera y 39 por intento caben tres.
    assert_eq!(found.attempts.len(), 3);
    assert_eq!(found.skipped, ["readThreads"]);
    assert!(found.after.is_some(), "se reserva tiempo para confirmar");
}

/// Ni con un ajuste que lo vuelve lentísimo, que tardaría más que todo lo demás junto.
#[test]
fn un_intento_que_se_eterniza_se_corta_y_no_se_pasa_del_tope() {
    let speed = |tuning: &Tuning| Ok((600.0, 27.0 + 3.0 * tuning.len() as f64, 90.0));
    let mut lab = Machine::new(&speed);
    lab.drags = "gpuLayers";
    let ladders = [
        ladder("kv", json!(["q8_0"])),
        ladder("gpuLayers", json!([0])),
        ladder("cpuThreads", json!([8])),
    ];
    let found = search(&lab, &Tuning::new(), &ladders).expect("termina");
    let outcomes: Vec<AttemptOutcome> = found.attempts.iter().map(|it| it.outcome).collect();
    assert_eq!(outcomes, [AttemptOutcome::Better, AttemptOutcome::Slow]);
    assert_eq!(found.attempts[1].measurement, None);
    assert_eq!(found.skipped, ["cpuThreads"]);
    // Queda sitio para confirmar lo que ya había ganado.
    assert!(lab.elapsed() <= lab.limit(), "{:?}", lab.elapsed());
    let after = found.after.expect("mejor");
    assert_eq!(after.tuning, tuning(json!({"kv": "q8_0"})));
}

/// Hasta hacer uno, lo que cuesta un intento se calcula por lo alto: después se sabe, y caben más.
#[test]
fn con_un_intento_hecho_ya_se_sabe_lo_que_cuesta_otro() {
    let speed = |_: &Tuning| Ok((600.0, 27.0, 90.0));
    let mut lab = Machine::new(&speed);
    // 75 s la medida entera y 39 cada intento, aunque el primero se calcula en 41.
    lab.limit = Duration::from_secs(75 + 2 * 39 + 75 + 1);
    let ladders = [
        ladder("promptBatch", json!([2_048])),
        ladder("kv", json!(["q8_0"])),
    ];
    let found = search(&lab, &Tuning::new(), &ladders).expect("termina");
    assert_eq!(found.attempts.len(), 2);
    assert!(found.skipped.is_empty());
}

#[test]
fn un_ajuste_con_el_que_no_arranca_no_estropea_la_busqueda() {
    let speed = |tuning: &Tuning| match block(tuning) {
        2_048 => Err(internal().into()),
        _ => Ok((
            600.0,
            if tuning.contains_key("kv") {
                30.0
            } else {
                27.0
            },
            90.0,
        )),
    };
    let lab = Machine::new(&speed);
    let ladders = [
        ladder("promptBatch", json!([2_048])),
        ladder("kv", json!(["q8_0"])),
    ];
    let found = search(&lab, &Tuning::new(), &ladders).expect("termina");
    assert_eq!(found.attempts[0].outcome, AttemptOutcome::Failed);
    assert_eq!(found.attempts[0].measurement, None);
    assert_eq!(
        found.after.expect("mejor").tuning,
        tuning(json!({"kv": "q8_0"}))
    );
    // Cancelar sí la corta, y si no arranca el perfil tal como está, también.
    let cancels = |tuning: &Tuning| {
        if tuning.is_empty() {
            Ok((600.0, 27.0, 90.0))
        } else {
            Err(Stop::Cancelled)
        }
    };
    let result = search(&Machine::new(&cancels), &Tuning::new(), &ladders);
    assert!(matches!(result, Err(Stop::Cancelled)));
    let broken = |_: &Tuning| Err(internal().into());
    let result = search(&Machine::new(&broken), &Tuning::new(), &ladders);
    assert!(matches!(result, Err(Stop::Failed(_))));
}

// ---------------------------------------------------------------------------
// Qué se prueba en cada equipo
// ---------------------------------------------------------------------------

fn machine(vendor: Option<GpuVendor>, free_gb: u64, cores: (u32, u32, Option<u32>)) -> SystemFacts {
    let mut machine = facts(free_gb);
    match vendor {
        Some(vendor) => machine.gpus[0].vendor = vendor,
        None => machine.gpus.clear(),
    }
    machine
        .gpus
        .iter_mut()
        .for_each(|gpu| gpu.memory_kind = GpuMemoryKind::Vram);
    (
        machine.physical_cores,
        machine.logical_cores,
        machine.fast_cores,
    ) = (Some(cores.0), Some(cores.1), cores.2);
    machine
}

/// Un modelo que pesa eso, con la conversación aparte.
fn weighing(gb: u64) -> GgufInfo {
    GgufInfo {
        architecture: "gpt-oss".into(),
        size_bytes: gb * 1_000_000_000,
        block_count: Some(24),
        conversation_bytes: Some(2_048),
        ..GgufInfo::default()
    }
}

fn tried(
    model: &GgufInfo,
    chosen: Value,
    backend: Backend,
    own: bool,
    now: &SystemFacts,
) -> String {
    let mut chosen = tuning(chosen);
    chosen
        .entry("maxContext".to_string())
        .or_insert(json!(8_192));
    let text = |ladder: &Ladder| {
        let values: Vec<String> = ladder.values.iter().map(|it| it.to_string()).collect();
        let mark = if ladder.if_untouched { "?" } else { "" };
        format!(
            "{}{mark}={}",
            ladder.knob,
            values.join(",").replace('"', "")
        )
    };
    let found = ladders(model, &chosen, backend, own, now);
    found.iter().map(text).collect::<Vec<_>>().join(" ")
}

#[test]
fn solo_se_prueba_lo_que_ese_equipo_puede_cambiar() {
    let ryzen = (6, 12, None);
    let radeon = machine(Some(GpuVendor::Amd), 7, ryzen);
    let nvidia = machine(Some(GpuVendor::Nvidia), 11, (16, 24, Some(8)));
    let none = machine(None, 0, ryzen);
    let auto = || json!({});
    // gpt-oss en la Radeon de 8 GB: ya lee en trozos de 1.024 y deja lo mínimo libre.
    assert_eq!(
        tried(&weighing(12), auto(), Backend::Rocm, true, &radeon),
        "promptBatch=2048 kv=q8_0 promptBatch?=512"
    );
    // En la NVIDIA de 12 GB, con un procesador con dos clases de núcleos.
    assert_eq!(
        tried(&weighing(12), auto(), Backend::Cuda, true, &nvidia),
        "promptBatch=1024,2048 vramReserveMib=512,256 kv=q8_0 cpuThreads=8"
    );
    // Uno que cabe entero no gana sitio con nada, y el procesador no trabaja.
    assert_eq!(
        tried(&weighing(5), auto(), Backend::Cuda, true, &nvidia),
        "promptBatch=1024,2048"
    );
    // Sin tarjeta: con cuántos hilos lee, que en automático son todos.
    assert_eq!(
        tried(&weighing(12), auto(), Backend::Cpu, true, &none),
        "readThreads=6"
    );
    // Con la gráfica de dentro del procesador, si va mejor sin ella; y entonces, con más hilos.
    let mut inside = machine(Some(GpuVendor::Intel), 1, ryzen);
    inside.gpus[0].memory_kind = GpuMemoryKind::Unified;
    assert_eq!(
        tried(&weighing(5), auto(), Backend::Vulkan, true, &inside),
        "gpuLayers=0 promptBatch=2048 readThreads=12 promptBatch?=512"
    );
    // Un motor que no instaló ForJalAI no lleva nada encendido.
    assert_eq!(
        tried(&weighing(12), auto(), Backend::Cpu, false, &none),
        "repeats=on readThreads=12"
    );
    // Lo elegido a mano se prueba al revés, o se respeta.
    let chosen = json!({"repeats": "off", "promptBatch": 2048, "kv": "q8_0", "gpuLayers": 9});
    assert_eq!(
        tried(&weighing(12), chosen, Backend::Cuda, true, &nvidia),
        "repeats=on cpuThreads=8 promptBatch?=1024,512"
    );
    let own_draft = GgufInfo {
        architecture: "qwen35".into(),
        own_draft: true,
        ..weighing(5)
    };
    assert!(tried(&own_draft, auto(), Backend::Rocm, true, &radeon).starts_with("drafting=off "));
    let off = json!({"drafting": "off"});
    assert!(tried(&own_draft, off, Backend::Rocm, true, &radeon).starts_with("drafting=mtp "));
}

#[test]
fn en_un_equipo_lento_se_lee_menos_y_hay_mas_tiempo() {
    let warmup = |read| Pace::of(&rounds(read, &[20.0])[0]);
    assert_eq!(warmup(400.0), FAST);
    assert_eq!(warmup(64.0), SLOW);
    // Con cuatro medidas (dos enteras) a la velocidad de gpt-oss sin tarjeta, cabe.
    let text = question(1, SLOW.load.paragraphs).len() as f64 / 4.2;
    let file = rewriting(1, SLOW.load.short_file).len() as f64 / 3.5;
    let lap = (text + file) / 60.0 + f64::from(SLOW.load.write + SLOW.load.rewrite) / 13.0;
    let all = lap * (2 * ROUNDS + 2 * QUICK_ROUNDS) as f64 + 4.0 * 20.0;
    assert!(all < SLOW.limit.as_secs_f64(), "{all:.0} s");
}

// ---------------------------------------------------------------------------
// Con el supervisor
// ---------------------------------------------------------------------------

fn order(bench: &Bench, chosen: Value) -> Order {
    Order {
        profile: bench.profile(chosen),
        own: false,
        engine_version: Some("1.2.0".to_string()),
    }
}

#[test]
fn afina_de_principio_a_fin_y_no_deja_nada_en_marcha() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("afinar");
    let stages = RefCell::new(Vec::new());
    // Este motor de mentira escribe a 50, y reescribe a 150 si adelanta lo que se repite.
    let done = bench.with(
        |plan| match plan.options.args.iter().any(|arg| arg == "ngram-mod") {
            true => "50,1000,150",
            false => "50,1000,50",
        },
        |runner| {
            run(
                runner,
                &order(&bench, json!({"maxContext": 8192})),
                &|stage, _, _| {
                    stages.borrow_mut().push(match stage {
                        Stage::Before => "antes".to_string(),
                        Stage::Trying(change) => change.knob.to_string(),
                        Stage::Final => "final".to_string(),
                    });
                },
            )
        },
    );
    bench.assert_clean();
    let done = done.expect("termina");
    let mut stages = stages.into_inner();
    stages.dedup();
    assert_eq!(stages.first().map(String::as_str), Some("antes"));
    assert_eq!(stages.last().map(String::as_str), Some("final"));
    assert!(stages.contains(&"repeats".to_string()), "{stages:?}");
    let after = done.after.as_ref().expect("mejor");
    assert_eq!(
        after.tuning,
        tuning(json!({"maxContext": 8192, "repeats": "on"}))
    );
    assert_eq!(after.rounds.len(), ROUNDS);
    assert_eq!(done.before.tuning, tuning(json!({"maxContext": 8192})));
    let machine = done.machine.clone().expect("se ve entero");
    assert_eq!(machine.cards, ["Tarjeta de prueba 11 GB"]);
    let shown = shown(done, Some(&machine)).expect("cifras");
    assert_eq!(shown.here, Some(true));
    let gains: Vec<(Measure, f64)> = shown
        .gains
        .iter()
        .map(|it| (it.measure, it.gain_percent))
        .collect();
    assert_eq!(gains, [(Measure::Rewrite, 200.0)]);
}

/// Un motor que no contesta: a su hora se corta, y se para.
#[test]
fn a_su_hora_se_corta_y_no_deja_nada_en_marcha() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("afinar-hora");
    let started = Instant::now();
    let result = bench.with_behavior(
        "llama-slow",
        |_| "50",
        |runner| {
            runner
                .until
                .set(Some(started + Duration::from_millis(2_500)));
            runner.measure(Side::A, &bench.profile(json!({})), None, |service| {
                runner.counted(Side::A, service, FULL_LOAD, 1..=1, false)
            })
        },
    );
    let elapsed = started.elapsed();
    assert!(matches!(result, Err(Stop::Late)));
    assert!(elapsed < Duration::from_millis(5_500), "tardó {elapsed:?}");
    bench.assert_clean();
}

/// Con una vuelta de más de ocho minutos no cabe ni medirlo dos veces: se dice entonces, y no a
/// los diez minutos.
#[test]
fn si_el_equipo_va_demasiado_despacio_para_enseguida() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("afinar-lento");
    let result = bench.with(
        |_| "0.5,20,0.5",
        |runner| run(runner, &order(&bench, json!({})), &|_, _, _| {}),
    );
    bench.assert_clean();
    let Err(Stop::Failed(error)) = result else {
        panic!("se esperaba que no cupiera");
    };
    assert_eq!(error.code, "tooSlow");
    let expected = UiText::new("tuneUp.error.tooSlow").int("minutes", 10_u64);
    assert_eq!(error.message, expected);
}

#[test]
fn cancelar_tarda_menos_de_tres_segundos_y_no_propone_nada() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("afinar-cancelar");
    let asked = Cell::new(None);
    let result = bench.with_behavior(
        "llama-slow",
        |_| "50",
        |runner| {
            std::thread::scope(|scope| {
                run(runner, &order(&bench, json!({})), &|stage, _, _| {
                    if stage == Stage::Before && asked.get().is_none() {
                        asked.set(Some(Instant::now()));
                        scope.spawn(|| {
                            // Da tiempo a que el motor esté listo y preguntando.
                            std::thread::sleep(Duration::from_millis(2_500));
                            bench.cancel.store(true, Ordering::Relaxed);
                        });
                    }
                })
            })
        },
    );
    let elapsed = asked.get().expect("empezó").elapsed();
    assert!(matches!(result, Err(Stop::Cancelled)));
    assert!(elapsed < Duration::from_millis(5_500), "tardó {elapsed:?}");
    bench.assert_clean();
}

// ---------------------------------------------------------------------------
// Guardar y deshacer
// ---------------------------------------------------------------------------

fn sample(id: &str, profile: &LlamaProfile, after: Option<Value>) -> TuneUp {
    let speeds = (604.0, 27.2, 91.0);
    TuneUp {
        id: id.to_string(),
        finished_at_ms: 1_798_000_000_000,
        method: METHOD,
        profile: ProfileRecord {
            id: profile.id.clone(),
            name: profile.name.clone(),
        },
        engine: EngineRecord {
            id: llama::ENGINE_ID.to_string(),
            version: Some("1.2.0".to_string()),
            build: Some("b13368-0abc123".to_string()),
        },
        machine: Some(MachineRecord {
            cpu: "Procesador de prueba".to_string(),
            cards: vec!["Tarjeta de prueba 8 GB".to_string()],
        }),
        model: ModelRecord {
            file: "gpt-oss-20b-MXFP4.gguf".to_string(),
            name: Some("Gpt Oss 20b".to_string()),
            architecture: "gpt-oss".to_string(),
            quantization: Some("MXFP4".to_string()),
            size_bytes: 12_100_000_000,
        },
        before: measured(&profile.tuning, speeds, ROUNDS),
        attempts: vec![
            Attempt {
                knob: "promptBatch".to_string(),
                value: json!(2_048),
                outcome: AttemptOutcome::Better,
                measurement: Some(measured(&profile.tuning, (702.0, 27.3, 91.0), 2)),
            },
            Attempt {
                knob: "kv".to_string(),
                value: json!("q8_0"),
                outcome: AttemptOutcome::Failed,
                measurement: None,
            },
        ],
        skipped: vec!["cpuThreads".to_string()],
        after: after.map(|after| measured(&tuning(after), (702.0, 27.3, 91.5), ROUNDS)),
        decision: Decision::Pending,
    }
}

struct Shelf {
    _dir: wtests::TestDir,
    profiles: LlamaProfileStore,
    results: TuneUpStore,
    profile: LlamaProfile,
}

/// Un perfil guardado con 8.192 de contexto y una propuesta de leer en trozos de 2.048.
fn shelf(tag: &str) -> Shelf {
    let bench = Bench::new(tag);
    let dir = wtests::TestDir::new(&format!("{tag}-datos"));
    let profiles = LlamaProfileStore::new(dir.path().join("llama-profiles"));
    let profile = bench.profile(json!({"maxContext": 8192}));
    profiles.create(&profile).expect("crear");
    let results = TuneUpStore::new(dir.path().join(FILE_NAME));
    let after = json!({"maxContext": 8192, "promptBatch": 2048});
    results
        .add(sample("a", &profile, Some(after)))
        .expect("guardar");
    Shelf {
        _dir: dir,
        profiles,
        results,
        profile,
    }
}

impl Shelf {
    fn now(&self) -> Tuning {
        self.profiles
            .get(&self.profile.id)
            .expect("perfil")
            .profile
            .tuning
    }

    fn decision(&self) -> Decision {
        self.results.list().expect("leer")[0].decision
    }
}

#[test]
fn guardar_cambia_el_perfil_y_deshacer_lo_deja_como_estaba() {
    let shelf = shelf("afinar-guardar");
    keep(&shelf.profiles, &shelf.results, "a").expect("guardar");
    assert_eq!(
        shelf.now(),
        tuning(json!({"maxContext": 8192, "promptBatch": 2048}))
    );
    assert_eq!(shelf.decision(), Decision::Kept);
    undo(&shelf.profiles, &shelf.results, "a").expect("deshacer");
    let after = shelf
        .profiles
        .get(&shelf.profile.id)
        .expect("perfil")
        .profile;
    assert_eq!(after, shelf.profile, "no solo los ajustes");
    assert_eq!(shelf.decision(), Decision::Undone);
}

#[test]
fn un_perfil_editado_mientras_tanto_no_se_pisa() {
    let shelf = shelf("afinar-editado");
    let mut edited = shelf.profile.clone();
    edited
        .tuning
        .insert("maxContext".to_string(), json!(16_384));
    shelf.profiles.update(&edited).expect("editar");
    let error = keep(&shelf.profiles, &shelf.results, "a").expect_err("no es el que se midió");
    assert_eq!(error.code, "profileChanged");
    assert_eq!(
        (shelf.now(), shelf.decision()),
        (edited.tuning, Decision::Pending)
    );
    // Y al deshacer, tampoco: ya no tiene lo que se guardó.
    let error = undo(&shelf.profiles, &shelf.results, "a").expect_err("tampoco");
    assert_eq!(error.code, "profileChanged");
    // Lo que ya no está, o no proponía nada.
    let nothing = sample("b", &shelf.profile, None);
    shelf.results.add(nothing).expect("guardar");
    for id in ["b", "c"] {
        let error = keep(&shelf.profiles, &shelf.results, id).expect_err("nada que guardar");
        assert_eq!(error.code, "tuneUpGone");
    }
}

#[test]
fn al_llegar_al_tope_no_se_va_lo_que_esta_guardado_en_un_perfil() {
    let shelf = shelf("afinar-tope");
    keep(&shelf.profiles, &shelf.results, "a").expect("guardar");
    for n in 0..store::MAX_RESULTS {
        let one = sample(&n.to_string(), &shelf.profile, None);
        shelf.results.add(one).expect("guardar");
    }
    let left = shelf.results.list().expect("leer");
    assert_eq!(left.len(), store::MAX_RESULTS);
    assert_eq!((left[0].id.as_str(), left[1].id.as_str()), ("a", "1"));
}

#[test]
fn lo_afinado_en_otro_equipo_se_dice() {
    let shelf = shelf("afinar-mudanza");
    let one = || shelf.results.list().expect("leer").remove(0);
    let here = one().machine.expect("equipo");
    let there = MachineRecord {
        cards: vec!["NVIDIA GeForce RTX 3060 12 GB".to_string()],
        ..here.clone()
    };
    let shown_in = |machine| shown(one(), machine).expect("cifras").here;
    assert_eq!(shown_in(Some(&here)), Some(true));
    assert_eq!(shown_in(Some(&there)), Some(false));
    // Si no se ve el equipo entero, no se afirma nada.
    assert_eq!(shown_in(None), None);
}

/// Lo leen `tuneUp.golden.test.ts` y las pruebas de Pruebas de velocidad.
#[test]
fn golden_de_afinar() {
    let bench = Bench::new("afinar-golden");
    let profile = bench.profile(json!({"maxContext": 32768}));
    let after = json!({"maxContext": 32768, "promptBatch": 2048});
    let proposed = sample("tune-1", &profile, Some(after.clone()));
    let kept = TuneUp {
        decision: Decision::Kept,
        ..sample("tune-2", &profile, Some(after))
    };
    let nothing = sample("tune-3", &profile, None);
    let here = proposed.machine.clone();
    let list: Vec<TuneUpDto> = [
        shown(proposed.clone(), here.as_ref()),
        shown(kept, None),
        shown(nothing, here.as_ref()),
    ]
    .into_iter()
    .map(|one| one.expect("cifras"))
    .collect();

    let tests = SpeedTests::default();
    tests.begin(&profile, Kind::TuneUp).expect("libre");
    let pinned = |tests: &SpeedTests| {
        let mut status = tests.status();
        status.running.as_mut().unwrap().started_at_ms = 1_798_000_000_000;
        status
    };
    let starting = pinned(&tests);
    let change = Change {
        knob: "promptBatch",
        value: json!(2_048),
    };
    tests.advance_tune(|tune| tune.at(Stage::Trying(&change), FAST.limit, 3));
    tests.advance(Side::A, Step::Measuring, 2);
    let trying = pinned(&tests);
    let results = TuneUpStore::new(bench.dir.path().join(FILE_NAME));
    let ended = |result| SpeedTestStatusDto {
        running: None,
        last: Some(FinishedTestDto {
            finished_at_ms: 1_798_000_000_000,
            ..finished_tune(result, "Mi modelo".to_string(), &results)
        }),
    };
    let value = json!({
        "list": list,
        "status": {
            "starting": starting,
            "trying": trying,
            "completed": ended(Ok(proposed)),
            "cancelled": ended(Err(Stop::Cancelled)),
            "failed": ended(Err(internal().into())),
        },
    });
    let problems = crate::ui_text::unregistered(&value);
    assert!(problems.is_empty(), "{problems:?}");
    assert_golden("tune_up", &value);
}
