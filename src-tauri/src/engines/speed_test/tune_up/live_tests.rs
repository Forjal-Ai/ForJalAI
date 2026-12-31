//! «Afinar» DE VERDAD, a mano, con un motor y un modelo que ya estén en el equipo. No descarga
//! nada y no toca ningún perfil: `cargo test` la salta.
//!
//! ```text
//! LAWA_LIVE_SPEED_PROFILE=<copia de un perfil de llama.cpp> cargo test --lib afinar_de_verdad -- --ignored --nocapture
//! ```
//!
//! Con `LAWA_LIVE_CANCEL=<segundos>` se cancela a esa hora, y dice lo que tarda en parar.

use super::*;
use crate::processes::supervisor::SupervisorConfig;
use crate::processes::tcp_listen_pids;
use crate::system::probe::SystemProbe as _;

fn brief(name: &str, measured: &Measurement) {
    let figures = figures(measured).expect("cifras");
    let read = figures.read.map_or(0.0, |it| it.median);
    let rewrite = figures.rewrite.map_or(0.0, |it| it.median);
    println!(
        "  {name}: lee {read}, escribe {}, reescribe {rewrite} · {} · {}",
        figures.write.median,
        serde_json::to_string(&measured.tuning).unwrap(),
        measured.args.join(" ")
    );
}

#[test]
#[ignore = "manual: arranca llama.cpp varias veces con un modelo del equipo; puede llenar la memoria"]
fn afinar_de_verdad() {
    let path = std::env::var("LAWA_LIVE_SPEED_PROFILE").expect("LAWA_LIVE_SPEED_PROFILE");
    let stored: Value =
        serde_json::from_slice(&std::fs::read(path).expect("perfil")).expect("perfil");
    let profile: LlamaProfile =
        serde_json::from_value(stored["profile"].clone()).expect("perfil de llama.cpp");
    let port = profile.port;
    let cancel_after = std::env::var("LAWA_LIVE_CANCEL")
        .ok()
        .map(|seconds| Duration::from_secs_f64(seconds.parse().expect("segundos")));

    let supervisor = Supervisor::new(SupervisorConfig::default());
    let cancel = AtomicBool::new(false);
    let pids = Mutex::new(Vec::new());
    let started = Instant::now();
    let cancelled = Mutex::new(None::<Instant>);
    let runner = Runner {
        supervisor: &supervisor,
        cancel: &cancel,
        facts: &|| crate::system::real::RealSystemProbe.probe(None),
        plan: &|profile| llama::plan_for(profile.clone(), true),
        progress: &|_, _, _| pids.lock().unwrap().extend(supervisor.status().pid),
        client: Arc::new(ChatHttpClient::with_timeouts(
            CHAT_CONNECT_TIMEOUT,
            ANSWER_TIMEOUT,
        )),
        settle: SETTLE,
        until: std::cell::Cell::new(None),
    };
    let order = Order {
        profile,
        own: true,
        engine_version: None,
    };
    let result = std::thread::scope(|scope| {
        if let Some(after) = cancel_after {
            let (cancel, cancelled) = (&cancel, &cancelled);
            scope.spawn(move || {
                std::thread::sleep(after);
                *cancelled.lock().unwrap() = Some(Instant::now());
                cancel.store(true, Ordering::Relaxed);
            });
        }
        run(&runner, &order, &|stage, limit, most| {
            let at = started.elapsed().as_secs();
            println!(
                "{at:>4} s de {} · {stage:?} (como mucho, {most} intentos)",
                limit.as_secs()
            );
        })
    });
    if let Some(asked) = *cancelled.lock().unwrap() {
        println!("cancelado: ha tardado {:?} en parar", asked.elapsed());
    }
    println!("en total, {:?}", started.elapsed());
    assert_eq!(supervisor.status().state, SupervisorState::Stopped);
    assert!(tcp_listen_pids(port).expect("puertos").is_empty());
    let mut pids = pids.into_inner().unwrap();
    pids.dedup();
    println!("motores arrancados: {}", pids.len());
    let done = match result {
        Ok(done) => done,
        Err(Stop::Cancelled) => return assert!(cancel_after.is_some()),
        Err(stop) => panic!("{stop:?}"),
    };
    let shown = shown(done.clone(), None).expect("cifras");
    brief("antes", &done.before);
    for (attempt, seen) in done.attempts.iter().zip(&shown.attempts) {
        println!(
            "{} = {}: {:?} · {:?}",
            attempt.knob, attempt.value, attempt.outcome, seen.changes
        );
        if let Some(measured) = &attempt.measurement {
            brief("intento", measured);
        }
    }
    if let Some(after) = &done.after {
        brief("propuesto", after);
    }
    println!("sin probar: {:?}", done.skipped);
    println!("gana: {:?}", shown.gains);
}
