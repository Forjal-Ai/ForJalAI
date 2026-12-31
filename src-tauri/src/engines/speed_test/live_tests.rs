//! Prueba de velocidad REAL, a mano, con un motor y un modelo que ya estén en
//! el equipo: no descarga nada. `cargo test` la salta.
//!
//! ```text
//! LAWA_LIVE_SPEED_PROFILE=<copia de un perfil de llama.cpp> cargo test --lib prueba_real_de_velocidad -- --ignored --nocapture
//! ```
//!
//! Arranca el motor cinco veces: dos pruebas seguidas del mismo perfil, una
//! que se cancela a mitad y una comparación (la mitad de las capas en la
//! tarjeta contra el reparto automático). Los resultados van a una carpeta
//! temporal, no a los datos de la app.

use std::time::Instant;

use super::*;
use crate::engines::gguf::GgufInfo;
use crate::processes::native_tests::TestDir;
use crate::processes::supervisor::SupervisorConfig;
use crate::processes::tcp_listen_pids;
use crate::system::probe::SystemProbe as _;

fn show(test: &SpeedTestDto) {
    let line = |name: &str, figures: &FiguresDto, measured: &Measurement| {
        println!(
            "{name}: escribe {:?}; lee {:?}; caché {:?}; contexto {:?}; libre {:?} / {:?}",
            figures.write,
            figures.read,
            measured.cache,
            measured.context_tokens,
            measured.free_vram_bytes,
            measured.free_ram_bytes
        );
        println!("   {:?}", measured.rounds);
        println!("   {:?}", measured.args);
    };
    println!("{:?} {:?}", test.test.engine, test.test.model);
    println!("{:?}", test.test.system);
    line("A", &test.figures_a, &test.test.a);
    if let Some((figures, measured)) = test.figures_b.as_ref().zip(test.test.b.as_ref()) {
        line("B", figures, measured);
        println!("veredicto: {:?}", test.verdict);
    }
}

#[test]
#[ignore = "manual: arranca llama.cpp con un modelo del equipo; puede llenar la memoria"]
fn prueba_real_de_velocidad() {
    let path = std::env::var("LAWA_LIVE_SPEED_PROFILE").expect("LAWA_LIVE_SPEED_PROFILE");
    let stored: Value =
        serde_json::from_slice(&std::fs::read(path).expect("perfil")).expect("perfil");
    let profile: LlamaProfile =
        serde_json::from_value(stored["profile"].clone()).expect("perfil de llama.cpp");
    let GgufInfo { block_count, .. } = gguf::read(Path::new(&profile.model_path)).expect("modelo");
    let halves = block_count.expect("capas") / 2;

    let supervisor = Supervisor::new(SupervisorConfig::default());
    let cancel = AtomicBool::new(false);
    let cancel_at = Mutex::new(None::<(Step, usize)>);
    let clock = Mutex::new(Instant::now());
    let pids = Mutex::new(Vec::new());
    let runner = Runner {
        supervisor: &supervisor,
        cancel: &cancel,
        facts: &|| crate::system::real::RealSystemProbe.probe(None),
        plan: &|profile| llama::plan_for(profile.clone(), true),
        progress: &|side, step, round| {
            println!(
                "  {side:?} {step:?} {round} a los {:?}",
                clock.lock().unwrap().elapsed()
            );
            pids.lock().unwrap().extend(supervisor.status().pid);
            if *cancel_at.lock().unwrap() == Some((step, round)) {
                *clock.lock().unwrap() = Instant::now();
                cancel.store(true, Ordering::Relaxed);
            }
        },
        client: Arc::new(ChatHttpClient::with_timeouts(
            CHAT_CONNECT_TIMEOUT,
            ANSWER_TIMEOUT,
        )),
        settle: SETTLE,
        until: std::cell::Cell::new(None),
    };
    let order = |a: &LlamaProfile, b: Option<LlamaProfile>| Order {
        a: a.clone(),
        b,
        reuse: false,
        engine_version: None,
    };
    let assert_clean = || {
        assert_eq!(supervisor.status().state, SupervisorState::Stopped);
        assert!(tcp_listen_pids(profile.port).expect("puertos").is_empty());
        println!("  parado y puerto {} libre", profile.port);
    };
    let dir = TestDir::new("velocidad-real");
    let store = SpeedTestStore::new(dir.path().join("speed-tests.json"));
    let complete = |order: &Order| {
        *clock.lock().unwrap() = Instant::now();
        let last = finished(run(&runner, order), "real".to_string(), &store);
        assert_clean();
        println!(
            "{:?} guardada: {} {:?}",
            last.outcome, last.saved, last.message
        );
        let result = last.result.expect("resultado");
        show(&result);
        result
    };

    println!("== primera");
    let first = complete(&order(&profile, None));
    println!("== segunda, igual");
    let second = complete(&order(&profile, None));

    println!("== cancelada en la segunda vuelta");
    *cancel_at.lock().unwrap() = Some((Step::Measuring, 2));
    assert_eq!(run(&runner, &order(&profile, None)), Err(Stop::Cancelled));
    println!("  tardó {:?} en parar", clock.lock().unwrap().elapsed());
    assert_clean();
    *cancel_at.lock().unwrap() = None;
    cancel.store(false, Ordering::Relaxed);

    println!("== {halves} capas en la tarjeta contra automático");
    let mut half = profile.clone();
    half.tuning.insert("gpuLayers".to_string(), json!(halves));
    complete(&order(&half, Some(profile.clone())));

    let mut started = pids.into_inner().unwrap();
    started.dedup();
    println!("procesos arrancados: {started:?}");
    let apart = (first.figures_a.write.median / second.figures_a.write.median - 1.0).abs();
    println!("las dos seguidas se diferencian un {:.1} %", apart * 100.0);
    assert_eq!(store.list().expect("almacén").len(), 3);
    assert!(apart < 0.10, "dos pruebas seguidas no se parecen");
}

/// Un perfil contra los mismos ajustes con otros encima, como la comparación
/// de la app:
///
/// ```text
/// LAWA_LIVE_SPEED_OTHER='{"vramReserveMib":512}' cargo test --lib comparacion_real -- --ignored --nocapture
/// ```
#[test]
#[ignore = "manual: arranca llama.cpp dos veces con un modelo del equipo; puede llenar la memoria"]
fn comparacion_real() {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("falta {name}"));
    let stored: Value =
        serde_json::from_slice(&std::fs::read(var("LAWA_LIVE_SPEED_PROFILE")).expect("perfil"))
            .expect("perfil");
    let a: LlamaProfile =
        serde_json::from_value(stored["profile"].clone()).expect("perfil de llama.cpp");
    let other: Tuning = serde_json::from_str(&var("LAWA_LIVE_SPEED_OTHER")).expect("ajustes");
    let mut b = a.clone();
    b.tuning.extend(other);

    let supervisor = Supervisor::new(SupervisorConfig::default());
    let cancel = AtomicBool::new(false);
    let runner = Runner {
        supervisor: &supervisor,
        cancel: &cancel,
        facts: &|| crate::system::real::RealSystemProbe.probe(None),
        plan: &|profile| llama::plan_for(profile.clone(), true),
        progress: &|side, step, round| {
            let facts = crate::system::real::RealSystemProbe.probe(None);
            println!(
                "  {side:?} {step:?} {round}: libre {:?} en la tarjeta y {:?} de RAM",
                free_vram(&facts),
                facts.ram_available_bytes
            );
        },
        client: Arc::new(ChatHttpClient::with_timeouts(
            CHAT_CONNECT_TIMEOUT,
            ANSWER_TIMEOUT,
        )),
        settle: SETTLE,
        until: std::cell::Cell::new(None),
    };
    let order = Order {
        a: a.clone(),
        b: Some(b),
        reuse: false,
        engine_version: None,
    };
    let dir = TestDir::new("comparacion-real");
    let store = SpeedTestStore::new(dir.path().join("speed-tests.json"));
    let last = finished(run(&runner, &order), a.name.clone(), &store);
    println!("{:?} {:?}", last.outcome, last.message);
    assert_eq!(supervisor.status().state, SupervisorState::Stopped);
    assert!(tcp_listen_pids(a.port).expect("puertos").is_empty());
    show(&last.result.expect("resultado"));
}
