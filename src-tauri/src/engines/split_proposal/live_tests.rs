//! Pruebas REALES, a mano, con el motor y el modelo de un perfil del equipo.
//! `cargo test` las salta y no descargan nada.
//!
//! ```text
//! LAWA_LIVE_SPEED_PROFILE=<copia de un perfil de llama.cpp> cargo test --lib reparto_real -- --ignored --nocapture
//! ```
//!
//! No carga el modelo: ejecuta `llama-fit-params.exe`. Con
//! `LAWA_LIVE_TUNING='{"gpuLayers":12}'` se cambian los ajustes del perfil.

use super::*;
use crate::engines::llama::LlamaProfile;
use crate::system::probe::SystemProbe as _;

#[test]
#[ignore = "manual: ejecuta la herramienta de reparto de llama.cpp"]
fn reparto_real() {
    let path = std::env::var("LAWA_LIVE_SPEED_PROFILE").expect("LAWA_LIVE_SPEED_PROFILE");
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).expect("perfil")).expect("perfil");
    let mut profile: LlamaProfile =
        serde_json::from_value(stored["profile"].clone()).expect("perfil de llama.cpp");
    if let Ok(tuning) = std::env::var("LAWA_LIVE_TUNING") {
        profile.tuning = serde_json::from_str(&tuning).expect("ajustes");
    }
    let (tool, model) = preflight(
        &profile.exe_path,
        &profile.model_path,
        &profile.tuning,
        true,
    )
    .expect("archivos");
    let facts = crate::system::real::RealSystemProbe.probe(None);
    let started = std::time::Instant::now();
    let machine = Machine {
        backend: Backend::of(&tool),
        own: true,
        facts: &facts,
    };
    let answer = propose(
        &model,
        &profile.model_path,
        &profile.tuning,
        machine,
        &|args| {
            let output = run_tool(&tool, args.clone());
            println!("{args:?}\n  → {output:?}");
            output
        },
    )
    .expect("propuesta");
    println!("{:#?}\nen {:?}", answer, started.elapsed());
}
