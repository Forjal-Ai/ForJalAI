//! Pruebas de la prueba de velocidad. Ninguna usa el motor real: sobre el
//! supervisor de verdad corre el auxiliar (`zlisten llama`), que contesta con
//! tiempos inventados. El recorrido real es `prueba_real_de_velocidad`.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;

use super::*;
use crate::engines::gguf::fixture;
use crate::engines::golden::assert_golden;
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor};
use crate::processes::native_tests as wtests;
use crate::processes::supervisor::{SupervisorConfig, Turn};
use crate::processes::{SpawnOptions, tcp_listen_pids};

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("puerto efímero");
    listener.local_addr().expect("dirección").port()
}

fn supervisor() -> Supervisor {
    Supervisor::new(SupervisorConfig {
        ready_timeout: Duration::from_secs(20),
        poll_interval: Duration::from_millis(100),
        monitor_interval: Duration::from_millis(80),
        stop_timeout: Duration::from_millis(500),
    })
}

pub(super) fn facts(free_vram_gb: u64) -> SystemFacts {
    SystemFacts {
        cpu_model: Some("Procesador de prueba".to_string()),
        ram_total_bytes: Some(17_000_000_000),
        ram_available_bytes: Some(9_000_000_000),
        gpus: vec![GpuFacts {
            index: 0,
            vendor: GpuVendor::Nvidia,
            name: Some("Tarjeta de prueba".to_string()),
            memory_kind: GpuMemoryKind::Vram,
            memory_total_bytes: Some(12_000_000_000),
            memory_free_bytes: Some(free_vram_gb * 1_000_000_000),
            compute_capability: None,
            architecture: None,
            driver_version: Some("999.99".to_string()),
            cuda_driver_api: None,
            pci_bus: None,
            unknown_reason: None,
        }],
        nvidia_detection_conclusive: true,
        ..crate::engines::system_facts::current()
    }
}

pub(super) fn tuning(value: Value) -> Tuning {
    serde_json::from_value(value).expect("ajustes")
}

/// Un perfil cuyo motor es el auxiliar.
pub(super) struct Bench {
    pub(super) dir: wtests::TestDir,
    port: u16,
    supervisor: Supervisor,
    pub(super) cancel: AtomicBool,
    steps: Mutex<Vec<(Side, Step, usize)>>,
    probes: AtomicUsize,
}

impl Bench {
    pub(super) fn new(tag: &str) -> Self {
        let dir = wtests::TestDir::new(tag);
        std::fs::write(dir.path().join("llama-server.exe"), b"nunca se ejecuta").expect("exe");
        std::fs::write(dir.path().join("Modelo-Q4.gguf"), fixture::model(true)).expect("gguf");
        Self {
            dir,
            port: free_port(),
            supervisor: supervisor(),
            cancel: AtomicBool::new(false),
            steps: Mutex::default(),
            probes: AtomicUsize::new(0),
        }
    }

    pub(super) fn profile(&self, chosen: Value) -> LlamaProfile {
        let path = |name: &str| self.dir.path().join(name).to_string_lossy().into_owned();
        LlamaProfile {
            id: "llama_mio".to_string(),
            name: "Mi modelo".to_string(),
            exe_path: path("llama-server.exe"),
            model_path: path("Modelo-Q4.gguf"),
            port: self.port,
            tuning: tuning(chosen),
        }
    }

    /// El motor que corre en lugar de `llama-server`. Escribe a 80 tokens por
    /// segundo si los expertos van en la RAM y a 50 si no.
    fn engine(&self, behavior: &str, plan: &LlamaLaunchPlan) -> SpawnOptions {
        let fast = plan.options.args.iter().any(|arg| arg == "--cpu-moe");
        self.engine_at(behavior, if fast { "80" } else { "50" })
    }

    /// Uno que va a esas velocidades (`escribe,lee,reescribe`).
    fn engine_at(&self, behavior: &str, speeds: &str) -> SpawnOptions {
        wtests::helper_options(
            wtests::MODE_LISTEN,
            &[
                &self.dir.path().join("puerto.txt").to_string_lossy(),
                behavior,
                &self.port.to_string(),
                speeds,
            ],
        )
    }

    /// Hace `work` con un motor que va a lo que diga `speeds` de cada arranque.
    pub(super) fn with<T>(
        &self,
        speeds: impl Fn(&LlamaLaunchPlan) -> &'static str,
        work: impl FnOnce(&Runner<'_>) -> T,
    ) -> T {
        self.with_behavior("llama", speeds, work)
    }

    pub(super) fn with_behavior<T>(
        &self,
        behavior: &str,
        speeds: impl Fn(&LlamaLaunchPlan) -> &'static str,
        work: impl FnOnce(&Runner<'_>) -> T,
    ) -> T {
        work(&Runner {
            supervisor: &self.supervisor,
            cancel: &self.cancel,
            facts: &|| facts(11),
            plan: &|profile| {
                let mut plan = llama::plan_for(profile.clone(), false)?;
                plan.options = self.engine_at(behavior, speeds(&plan));
                Ok(plan)
            },
            progress: &|_, _, _| {},
            client: Arc::new(ChatHttpClient::with_timeouts(
                Duration::from_secs(2),
                Duration::from_secs(60),
            )),
            settle: Duration::from_secs(3),
            until: std::cell::Cell::new(None),
        })
    }

    fn run(
        &self,
        behavior: &str,
        order: &Order,
        facts: &dyn Fn(usize) -> SystemFacts,
        on_step: &dyn Fn(Side, Step, usize),
    ) -> Result<SpeedTest, Stop> {
        run(
            &Runner {
                supervisor: &self.supervisor,
                cancel: &self.cancel,
                facts: &|| facts(self.probes.fetch_add(1, Ordering::Relaxed)),
                plan: &|profile| {
                    let mut plan = llama::plan_for(profile.clone(), false)?;
                    plan.options = SpawnOptions {
                        args: plan.options.args.clone(),
                        ..plan.options
                    };
                    let engine = self.engine(behavior, &plan);
                    plan.options = engine;
                    Ok(plan)
                },
                progress: &|side, step, round| {
                    self.steps.lock().unwrap().push((side, step, round));
                    on_step(side, step, round);
                },
                client: Arc::new(ChatHttpClient::with_timeouts(
                    Duration::from_secs(2),
                    Duration::from_secs(60),
                )),
                settle: Duration::from_secs(3),
                until: std::cell::Cell::new(None),
            },
            order,
        )
    }

    fn order(&self, a: Value, b: Option<Value>, reuse: bool) -> Order {
        Order {
            a: self.profile(a),
            b: b.map(|b| self.profile(b)),
            reuse,
            engine_version: Some("1.2.0".to_string()),
        }
    }

    /// Ni motor en marcha ni puerto ocupado.
    pub(super) fn assert_clean(&self) {
        assert_eq!(self.supervisor.status().state, SupervisorState::Stopped);
        assert_eq!(self.supervisor.status().pid, None);
        assert!(tcp_listen_pids(self.port).expect("tabla TCP").is_empty());
    }
}

fn failed(result: Result<SpeedTest, Stop>) -> SpeedTestError {
    match result {
        Err(Stop::Failed(error)) => error,
        other => panic!("se esperaba un fallo: {other:?}"),
    }
}

/// La plantilla de algún modelo no admite que le digan cuánto pensar: se le pide lo mismo, y que
/// piense lo que quiera.
#[test]
fn un_modelo_que_no_deja_elegir_cuanto_piensa_se_mide_igual() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad-sin-elegir");
    let order = bench.order(json!({}), None, false);
    let test = bench
        .run("llama-strict", &order, &|_| facts(11), &|_, _, _| {})
        .expect("termina");
    bench.assert_clean();
    assert_eq!(test.a.rewrites.len(), ROUNDS);
}

#[test]
fn mide_cinco_veces_sin_contar_el_calentamiento_y_no_deja_nada_en_marcha() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad");
    let order = bench.order(json!({"maxContext": 8192}), None, false);
    let test = bench
        .run("llama", &order, &|_| facts(11), &|_, _, _| {})
        .expect("termina");
    bench.assert_clean();

    assert_eq!(test.a.rounds.len(), ROUNDS);
    assert_eq!(test.a.rewrites.len(), ROUNDS);
    let asked = |rounds: &[Round]| {
        rounds
            .iter()
            .map(|it| it.written_tokens)
            .collect::<Vec<_>>()
    };
    assert_eq!(asked(&test.a.rounds), [200; ROUNDS]);
    assert_eq!(asked(&test.a.rewrites), [256; ROUNDS]);
    assert_eq!(test.a.cache, CacheState::Cold);
    assert_eq!(test.a.context_tokens, Some(8192));
    assert_eq!(test.a.tuning, order.a.tuning);
    assert_eq!(test.a.free_vram_bytes, Some(11_000_000_000));
    assert_eq!(test.engine.version.as_deref(), Some("1.2.0"));
    assert_eq!(test.engine.build.as_deref(), Some("b13368-0abc123"));
    assert_eq!(test.system.cards[0].driver.as_deref(), Some("999.99"));
    assert_eq!(test.model.file, "Modelo-Q4.gguf");
    assert!(test.b.is_none());

    // El calentamiento va a 5 tokens por segundo: contarlo movería el mínimo.
    let shown = dto(test).expect("cifras");
    assert_eq!(shown.figures_a.write.median, 51.0);
    assert_eq!(
        (shown.figures_a.write.min, shown.figures_a.write.max),
        (50.0, 52.0)
    );
    assert_eq!(shown.figures_a.write.variation_percent, 2.0);
    assert_eq!(shown.figures_a.read.expect("lectura").median, 1_020.0);
    assert_eq!(shown.figures_a.rewrite.expect("reescribir").median, 51.0);
    assert!(shown.current_method);
    assert!(shown.verdict.is_none());

    let steps = bench.steps.lock().unwrap();
    assert_eq!(steps[0], (Side::A, Step::Starting, 0));
    assert_eq!(steps[1], (Side::A, Step::Warmup, 0));
    assert_eq!(steps[2], (Side::A, Step::Measuring, 1));
    assert_eq!(steps.last(), Some(&(Side::A, Step::Stopping, ROUNDS)));
}

#[test]
fn con_el_texto_ya_leido_lo_dice_y_no_inventa_una_velocidad_de_lectura() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad-caliente");
    let order = bench.order(json!({}), None, true);
    let test = bench
        .run("llama", &order, &|_| facts(11), &|_, _, _| {})
        .expect("termina");
    assert_eq!(test.a.cache, CacheState::Warm);
    assert_eq!(dto(test).expect("cifras").figures_a.read, None);
    bench.assert_clean();
}

#[test]
fn compara_dos_repartos_uno_detras_de_otro_y_dice_cual_gana() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad-ab");
    let order = bench.order(json!({}), Some(json!({"moeStore": "allRam"})), false);
    // La tarjeta tarda en soltar la memoria del primero: tras medir A quedan
    // 2 GB libres y a la siguiente lectura ya están todos.
    let test = bench
        .run(
            "llama",
            &order,
            &|probe| facts(if probe == 1 { 2 } else { 11 }),
            &|_, _, _| {},
        )
        .expect("termina");
    bench.assert_clean();
    let b = test.b.as_ref().expect("los dos");
    assert_eq!(b.tuning, tuning(json!({"moeStore": "allRam"})));
    assert_eq!(
        b.free_vram_bytes,
        Some(11_000_000_000),
        "esperó a la tarjeta"
    );
    let verdict = dto(test).expect("cifras").verdict.expect("comparados");
    assert_eq!(verdict.winner, Some(Side::B));
    assert_eq!(verdict.by, Some(Measure::Write));
    assert_eq!(verdict.gain_percent, Some(60.0));
    assert!(verdict.slower.is_empty());
}

#[test]
fn cancelar_a_mitad_para_el_motor_enseguida() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad-cancelar");
    let order = bench.order(json!({}), Some(json!({"moeStore": "allRam"})), false);
    // El motor no contesta nunca: solo lo saca de ahí la cancelación.
    let asked = Mutex::new(None);
    let result = std::thread::scope(|scope| {
        bench.run("llama-slow", &order, &|_| facts(11), &|_, step, _| {
            if step == Step::Warmup {
                *asked.lock().unwrap() = Some(Instant::now());
                scope.spawn(|| {
                    std::thread::sleep(Duration::from_millis(400));
                    bench.cancel.store(true, Ordering::Relaxed);
                });
            }
        })
    });
    let elapsed = asked.lock().unwrap().expect("llegó a preguntar").elapsed();
    assert_eq!(result, Err(Stop::Cancelled));
    assert!(elapsed < Duration::from_secs(8), "tardó {elapsed:?}");
    bench.assert_clean();
    // Y no empezó con el segundo.
    let steps = bench.steps.lock().unwrap();
    assert!(steps.iter().all(|(side, _, _)| *side == Side::A));
}

#[test]
fn si_el_motor_se_cae_se_dice_y_no_queda_nada() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad-cae");
    let order = bench.order(json!({}), None, false);
    let error = failed(bench.run("llama-dies", &order, &|_| facts(11), &|_, _, _| {}));
    assert_eq!(error.code, "engineFailed");
    assert!(error.message.has("speedTest.error.engineFailedBecause"));
    bench.assert_clean();
}

#[test]
fn si_lo_paran_desde_otra_pantalla_se_dice() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad-parado");
    let order = bench.order(json!({}), None, false);
    let result = std::thread::scope(|scope| {
        bench.run("llama-slow", &order, &|_| facts(11), &|_, step, _| {
            if step == Step::Warmup {
                scope.spawn(|| {
                    std::thread::sleep(Duration::from_millis(400));
                    bench.supervisor.stop();
                });
            }
        })
    });
    assert_eq!(failed(result).code, "engineStopped");
    bench.assert_clean();
}

#[test]
fn un_panico_tambien_para_el_motor() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad-panico");
    let order = bench.order(json!({}), None, false);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        bench.run("llama", &order, &|_| facts(11), &|_, step, _| {
            assert_ne!(step, Step::Measuring, "pánico a propósito");
        })
    }));
    assert!(outcome.is_err());
    bench.assert_clean();
}

#[test]
fn si_no_cabe_no_arranca_y_se_comprueba_tambien_en_el_segundo() {
    let _guard = wtests::tree_guard();
    // La cabecera del modelo de prueba pesa unos cientos de bytes: para que no
    // quepa, no puede quedar nada libre.
    let nothing = || SystemFacts {
        ram_available_bytes: Some(0),
        ..facts(0)
    };
    let bench = Bench::new("velocidad-memoria");
    let single = bench.order(json!({}), None, false);
    let error = failed(bench.run("llama", &single, &|_| nothing(), &|_, _, _| {}));
    assert_eq!(error.code, "insufficientMemory");
    assert_eq!(bench.supervisor.status().start_requests, 0);

    let both = bench.order(json!({}), Some(json!({"moeStore": "allRam"})), false);
    bench.probes.store(0, Ordering::Relaxed);
    let error = failed(bench.run(
        "llama",
        &both,
        &|probe| if probe == 0 { facts(11) } else { nothing() },
        &|_, _, _| {},
    ));
    assert_eq!(error.code, "insufficientMemory");
    assert_eq!(bench.supervisor.status().start_requests, 1);
    bench.assert_clean();
}

#[test]
fn la_prueba_solo_para_su_propio_motor() {
    let _guard = wtests::tree_guard();
    let bench = Bench::new("velocidad-ajeno");
    let mut plan = llama::plan_for(bench.profile(json!({})), false).expect("plan");
    plan.options = bench.engine("llama", &plan);
    llama::launch(&bench.supervisor, &plan, Turn::Only).expect("el del usuario");
    drop(EngineGuard(&bench.supervisor));
    assert!(bench.supervisor.service_binding().is_some(), "sigue vivo");
    let order = bench.order(json!({}), None, false);
    // El puerto está ocupado: la prueba falla sin tocar el motor del usuario.
    failed(bench.run("llama", &order, &|_| facts(11), &|_, _, _| {}));
    assert!(bench.supervisor.service_binding().is_some(), "sigue vivo");
    bench.supervisor.stop();
    bench.assert_clean();
}

#[test]
fn ningun_perfil_puede_llamarse_como_el_motor_de_la_prueba() {
    assert!(!crate::engines::store::is_valid_id(RUN_ID));
    // Y no parece uno de llama.cpp: la interfaz no lo toma por el último usado.
    assert!(!llama::owns(RUN_ID));
}

// ---------------------------------------------------------------------------
// Cuentas
// ---------------------------------------------------------------------------

/// Repeticiones a esas velocidades de escritura, leyendo a `read`. Los
/// milisegundos llevan tres decimales, como los que da llama.cpp.
pub(super) fn rounds(read: f64, write: &[f64]) -> Vec<Round> {
    let ms = |tokens: f64, speed: f64| (tokens / speed * 1e6).round() / 1e3;
    write
        .iter()
        .map(|speed| Round {
            prompt_tokens: 1_200,
            cached_tokens: 0,
            prompt_ms: ms(1_200.0, read),
            written_tokens: 200,
            written_ms: ms(200.0, *speed),
        })
        .collect()
}

fn measurement(read: f64, write: &[f64]) -> Measurement {
    Measurement {
        tuning: Tuning::new(),
        args: vec!["--model".to_string(), "D:\\modelos\\m.gguf".to_string()],
        context_tokens: Some(32_768),
        free_ram_bytes: Some(9_000_000_000),
        free_vram_bytes: Some(11_500_000_000),
        cache: CacheState::Cold,
        rounds: rounds(read, write),
        rewrites: Vec::new(),
    }
}

/// Con el método 1: el de las pruebas guardadas antes de T12, que no cambian de ganador.
fn verdict_of(a: (f64, &[f64]), b: (f64, &[f64])) -> VerdictDto {
    let side = |(read, write)| measurement(read, write);
    verdict(1, &side(a), &side(b))
}

/// Con el de ahora: lo que se escribe y se reescribe en cada vuelta.
fn paired(a: [&[f64]; 2], b: [&[f64]; 2]) -> VerdictDto {
    let side = |[write, rewrite]: [&[f64]; 2]| Measurement {
        rewrites: rounds(900.0, rewrite),
        ..measurement(900.0, write)
    };
    verdict(METHOD, &side(a), &side(b))
}

#[test]
fn cada_vuelta_se_compara_con_la_misma_del_otro() {
    let same: &[f64] = &[50.0, 60.0, 70.0];
    // Las vueltas se solapan porque sus textos son distintos, y B gana en todas.
    let wins = paired([same, same], [&[55.0, 66.0, 77.0], same]);
    assert_eq!(
        (wins.winner, wins.by),
        (Some(Side::B), Some(Measure::Write))
    );
    assert_eq!(wins.gain_percent, Some(10.0));
    // Gana de media, pero no en todas; o en todas, por muy poco.
    let uneven = paired([same, same], [&[49.0, 72.0, 84.0], same]);
    assert_eq!(uneven.winner, None);
    let close = paired([same, same], [&[51.0, 61.2, 71.4], same]);
    assert_eq!(close.winner, None);
    // Escribiendo empatan: decide reescribir, y se dice en qué va peor.
    let rewrites = paired([same, same], [same, &[150.0, 180.0, 210.0]]);
    assert_eq!(rewrites.winner, Some(Side::B));
    assert_eq!(rewrites.by, Some(Measure::Rewrite));
    assert_eq!(rewrites.gain_percent, Some(200.0));
    let mixed = paired([same, &[150.0, 180.0, 210.0]], [&[55.0, 66.0, 77.0], same]);
    assert_eq!(mixed.by, Some(Measure::Write));
    assert_eq!(mixed.slower, [Measure::Rewrite]);
}

/// Con la misma pregunta dos veces, un motor que adelanta lo que se repite daría por
/// escrita la respuesta anterior (T12).
#[test]
fn cada_vuelta_pide_otra_cosa_y_siempre_la_misma() {
    let laps = 0..=ROUNDS;
    let questions: Vec<String> = laps.clone().map(|lap| question(lap, usize::MAX)).collect();
    let files: Vec<String> = laps.map(|lap| rewriting(lap, false)).collect();
    for list in [&questions, &files] {
        for (at, one) in list.iter().enumerate() {
            assert!(!list[at + 1..].contains(one), "la vuelta {at} se repite");
            assert!(!one.contains('\r') && !one.contains("{n}"));
        }
    }
    assert_eq!(question(1, usize::MAX), questions[1]);
    // El principio es el mismo texto: lo que se compara al leer es lo mismo.
    let text = TEXT.replace("\r\n", "\n");
    assert!(questions.iter().all(|it| it.starts_with(text.trim())));
    assert!(question(1, 2).len() < questions[1].len() / 2);
    // El archivo va entero, y el corto conserva lo que hay que cambiar.
    let short = rewriting(1, true);
    for (file, whole) in files.iter().map(|it| (it, true)).chain([(&short, false)]) {
        assert_eq!(file.matches("export interface Reserva").count(), 1);
        assert_eq!(file.matches("export function porPedir").count(), 1);
        assert_eq!(
            file.matches("export function reservar").count(),
            usize::from(whole)
        );
    }
    assert!(short.len() < files[1].len() * 3 / 4);
    // El cambio llega después de lo que da tiempo a escribir (unas 3,5 letras por token).
    let code = &files[1][files[1].find("```ts").unwrap()..];
    let change = code.find("const faltan").unwrap();
    assert!(change > FULL_LOAD.rewrite as usize * 7 / 2, "{change}");
}

#[test]
fn solo_gana_quien_es_claramente_mas_rapido() {
    // Se solapan: la peor del rápido no llega a la mejor del lento.
    let overlap = verdict_of((900.0, &[50.0, 60.0, 70.0]), (900.0, &[40.0, 45.0, 55.0]));
    assert_eq!((overlap.winner, overlap.by), (None, None));
    // Sin solaparse, pero por muy poco.
    let close = verdict_of((900.0, &[50.0, 50.1, 50.2]), (900.0, &[52.0, 52.1, 52.2]));
    assert_eq!(close.winner, None);
    // Escribiendo empatan; leyendo, no.
    let reads = verdict_of((900.0, &[50.0]), (1_800.0, &[50.0]));
    assert_eq!(reads.winner, Some(Side::B));
    assert_eq!(reads.by, Some(Measure::Read));
    assert_eq!(reads.gain_percent, Some(100.0));
    // Gana escribiendo aunque lea más despacio, y se dice.
    let mixed = verdict_of((1_800.0, &[25.0]), (900.0, &[50.0]));
    assert_eq!(mixed.winner, Some(Side::B));
    assert_eq!(mixed.by, Some(Measure::Write));
    assert_eq!(mixed.slower, [Measure::Read]);
}

#[test]
fn sin_tiempos_del_motor_no_hay_cifras() {
    let good = json!({"timings": {"prompt_n": 10, "cache_n": 0, "prompt_ms": 5.0,
        "predicted_n": 200, "predicted_ms": 4000.0}});
    assert!(round_of(&good).is_some());
    for (key, value) in [
        ("prompt_ms", json!(0)),
        ("predicted_ms", Value::Null),
        ("cache_n", Value::Null),
    ] {
        let mut bad = good.clone();
        bad["timings"][key] = value;
        assert_eq!(round_of(&bad), None, "{key}");
    }
    assert_eq!(round_of(&json!({"choices": []})), None);
}

#[test]
fn la_cache_se_dice_segun_lo_que_cuenta_el_motor() {
    let round = |read, cached| Round {
        prompt_tokens: read,
        cached_tokens: cached,
        ..rounds(900.0, &[50.0])[0]
    };
    assert_eq!(cache_state(&[round(1_200, 0); 3]), CacheState::Cold);
    assert_eq!(cache_state(&[round(1, 1_199); 3]), CacheState::Warm);
    assert_eq!(
        cache_state(&[round(1, 1_199), round(1_200, 0)]),
        CacheState::Mixed
    );
    // Aprovechar solo el principio del texto no es tenerlo leído.
    assert_eq!(cache_state(&[round(1_190, 10); 3]), CacheState::Mixed);
}

// ---------------------------------------------------------------------------
// Almacén y contrato
// ---------------------------------------------------------------------------

fn sample(id: &str, b: Option<Measurement>) -> SpeedTest {
    SpeedTest {
        id: id.to_string(),
        finished_at_ms: 1_798_000_000_000,
        method: METHOD,
        profile: ProfileRecord {
            id: "llama_mio".to_string(),
            name: "gpt-oss con una capa".to_string(),
        },
        engine: EngineRecord {
            id: llama::ENGINE_ID.to_string(),
            version: Some("1.2.0".to_string()),
            build: Some("b13368-0abc123".to_string()),
        },
        system: SystemRecord {
            cpu: Some("Procesador de prueba".to_string()),
            ram_total_bytes: Some(17_000_000_000),
            cards: vec![CardRecord {
                name: Some("NVIDIA GeForce RTX 3060".to_string()),
                driver: Some("999.99".to_string()),
                memory_total_bytes: Some(12_884_901_888),
            }],
        },
        model: ModelRecord {
            file: "gpt-oss-20b-MXFP4.gguf".to_string(),
            name: Some("Gpt Oss 20b".to_string()),
            architecture: "gpt-oss".to_string(),
            quantization: Some("MXFP4".to_string()),
            size_bytes: 12_100_000_000,
        },
        a: Measurement {
            tuning: tuning(json!({"gpuLayers": 1, "moeStore": "allRam"})),
            rewrites: rounds(300.0, &[20.0, 20.4, 20.8, 20.2, 20.6]),
            ..measurement(300.0, &[20.0, 20.4, 20.8, 20.2, 20.6])
        },
        b,
    }
}

fn store(dir: &wtests::TestDir) -> (SpeedTestStore, PathBuf) {
    let path = dir.path().join("datos").join("speed-tests.json");
    (SpeedTestStore::new(path.clone()), path)
}

#[test]
fn los_resultados_se_guardan_se_leen_y_se_borran() {
    let dir = wtests::TestDir::new("velocidad-almacen");
    let (results, path) = store(&dir);
    assert_eq!(results.list(), Ok(Vec::new()));
    let both = sample("b", Some(measurement(900.0, &[55.0])));
    results.add(sample("a", None)).expect("guardar");
    results.add(both.clone()).expect("guardar");
    assert_eq!(results.list(), Ok(vec![sample("a", None), both.clone()]));
    results.delete("a").expect("borrar");
    results.delete("no-existe").expect("ya no estaba");
    assert_eq!(results.list(), Ok(vec![both]));
    // No queda ningún temporal al lado.
    let files = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
    assert_eq!(files, 1);
}

#[test]
fn al_llegar_al_tope_se_van_los_mas_antiguos() {
    use crate::engines::speed_test_store::MAX_RESULTS;
    let dir = wtests::TestDir::new("velocidad-tope");
    let (results, path) = store(&dir);
    results.add(sample("0", None)).expect("guardar");
    // El archivo lleno se escribe de una vez.
    let mut file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["results"] = (0..MAX_RESULTS)
        .map(|n| serde_json::to_value(sample(&n.to_string(), None)).unwrap())
        .collect();
    std::fs::write(&path, file.to_string()).unwrap();
    results.add(sample("nuevo", None)).expect("guardar");
    let kept = results.list().expect("leer");
    assert_eq!(kept.len(), MAX_RESULTS);
    assert_eq!(kept[0].id, "1");
    assert_eq!(kept.last().unwrap().id, "nuevo");
}

#[test]
fn un_archivo_danado_o_de_otra_version_no_se_pisa() {
    use crate::engines::speed_test_store::SpeedStoreError;
    let dir = wtests::TestDir::new("velocidad-danado");
    let (results, path) = store(&dir);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    for text in [
        "no es json",
        r#"{"schemaVersion": 3, "results": []}"#,
        r#"{"schemaVersion": 0, "results": []}"#,
        r#"{"schemaVersion": 1, "results": [{"id": "x"}]}"#,
    ] {
        std::fs::write(&path, text).unwrap();
        assert_eq!(results.list(), Err(SpeedStoreError::Unusable));
        assert_eq!(
            results.add(sample("a", None)),
            Err(SpeedStoreError::Unusable)
        );
        assert_eq!(results.delete("x"), Err(SpeedStoreError::Unusable));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
    // La prueba ya hecha no se pierde de vista: se enseña y se dice por qué
    // no se ha guardado.
    let last = finished(Ok(sample("a", None)), "Mi modelo".to_string(), &results);
    assert_eq!(last.outcome, Outcome::Completed);
    assert!(last.result.is_some() && !last.saved);
    assert_eq!(
        last.message.expect("motivo").code,
        "speedTest.error.storeUnusable"
    );
}

/// Las de antes de T12 (esquema 1, método 1) se siguen viendo, y se dice que no son como
/// las de ahora.
#[test]
fn las_pruebas_guardadas_por_la_version_anterior_se_leen() {
    let dir = wtests::TestDir::new("velocidad-anterior");
    let (results, path) = store(&dir);
    let mut old = sample("vieja", Some(measurement(900.0, &[55.0, 55.4])));
    old.method = 1;
    old.a.rewrites.clear();
    let file = json!({"schemaVersion": 1, "results": [old]});
    assert!(
        !file.to_string().contains("rewrites"),
        "como la escribía ella"
    );
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, file.to_string()).unwrap();
    let read = results.list().expect("se lee");
    assert_eq!(read, [old]);
    let shown = dto(read[0].clone()).expect("cifras");
    assert!(!shown.current_method);
    assert_eq!(shown.figures_a.rewrite, None);
    assert_eq!(shown.verdict.expect("comparados").winner, Some(Side::B));
    // Al añadir otra pasa al formato nuevo sin perder nada.
    results.add(sample("nueva", None)).expect("guardar");
    assert_eq!(results.list().expect("las dos").len(), 2);
}

#[test]
fn una_prueba_que_no_termina_no_se_guarda() {
    let dir = wtests::TestDir::new("velocidad-a-medias");
    let (results, _) = store(&dir);
    let cancelled = finished(Err(Stop::Cancelled), "Mi modelo".to_string(), &results);
    assert_eq!(cancelled.outcome, Outcome::Cancelled);
    let failed = finished(Err(internal().into()), "Mi modelo".to_string(), &results);
    assert_eq!(failed.outcome, Outcome::Failed);
    assert!(failed.message.is_some());
    assert_eq!(results.list(), Ok(Vec::new()));
}

#[test]
fn solo_una_prueba_a_la_vez_y_se_puede_repetir() {
    let bench = Bench::new("velocidad-una");
    let tests = SpeedTests::default();
    let profile = bench.profile(json!({}));
    // Sin nada en marcha, cancelar no deja cancelada la siguiente.
    tests.request_cancel();
    let single = Kind::Test { comparing: false };
    tests.begin(&profile, single).expect("libre");
    assert!(!tests.cancel.load(Ordering::Relaxed));
    // Afinar usa el mismo motor: tampoco puede empezar a la vez.
    for other in [Kind::Test { comparing: true }, Kind::TuneUp] {
        let error = tests.begin(&profile, other).expect_err("ocupada");
        assert_eq!(error.code, "alreadyRunning");
    }
    tests.request_cancel();
    assert!(tests.status().running.expect("sigue").cancelling);
    let dir = wtests::TestDir::new("velocidad-una-almacen");
    tests.finish(finished(
        Err(Stop::Cancelled),
        "x".to_string(),
        &store(&dir).0,
    ));
    assert!(tests.status().running.is_none());
    tests.begin(&profile, Kind::TuneUp).expect("otra vez");
    assert!(!tests.cancel.load(Ordering::Relaxed));
}

/// Lo leen `speedTest.golden.test.ts` y las pruebas de Rendimiento.
#[test]
fn golden_de_la_prueba_de_velocidad() {
    let faster = Measurement {
        rewrites: rounds(900.0, &[150.0, 151.0, 152.0, 150.5, 151.5]),
        ..measurement(900.0, &[55.0, 55.4, 55.8, 55.2, 55.6])
    };
    // De antes de T12: otro método, y sin reescribir.
    let old = SpeedTest {
        method: 1,
        a: measurement(300.0, &[20.0, 20.4, 20.8, 20.2, 20.6]),
        ..sample(
            "test-4",
            Some(measurement(900.0, &[19.0, 19.1, 19.2, 19.0, 19.1])),
        )
    };
    let warm = SpeedTest {
        a: Measurement {
            cache: CacheState::Warm,
            context_tokens: None,
            free_ram_bytes: None,
            free_vram_bytes: None,
            ..measurement(900.0, &[55.0, 55.4, 55.8])
        },
        engine: EngineRecord {
            id: llama::ENGINE_ID.to_string(),
            version: None,
            build: None,
        },
        ..sample("test-3", None)
    };
    let results: Vec<SpeedTestDto> = [
        sample("test-1", Some(faster.clone())),
        sample(
            "test-2",
            Some(measurement(300.0, &[20.1, 20.4, 20.7, 20.3, 20.5])),
        ),
        warm,
        old,
    ]
    .into_iter()
    .map(|test| dto(test).expect("cifras"))
    .collect();

    let bench = Bench::new("velocidad-golden");
    let tests = SpeedTests::default();
    let idle = tests.status();
    let comparing = Kind::Test { comparing: true };
    tests
        .begin(&bench.profile(json!({})), comparing)
        .expect("libre");
    tests.advance(Side::B, Step::Measuring, 3);
    let mut running = tests.status();
    running.running.as_mut().unwrap().started_at_ms = 1_798_000_000_000;
    let dir = wtests::TestDir::new("velocidad-golden-almacen");
    let (saved, _) = store(&dir);
    let ended = |result| SpeedTestStatusDto {
        running: None,
        last: Some(FinishedTestDto {
            finished_at_ms: 1_798_000_000_000,
            ..finished(result, "Mi modelo".to_string(), &saved)
        }),
    };
    let statuses = json!({
        "idle": idle,
        "running": running,
        "completed": ended(Ok(sample("test-1", Some(faster)))),
        "cancelled": ended(Err(Stop::Cancelled)),
        "failed": ended(Err(SpeedTestError::new(
            "engineStopped",
            UiText::new("speedTest.error.engineStopped"),
        ).into())),
    });
    let value = json!({ "results": results, "status": statuses });
    let problems = crate::ui_text::unregistered(&value);
    assert!(problems.is_empty(), "{problems:?}");
    assert_golden("speed_test", &value);
}
