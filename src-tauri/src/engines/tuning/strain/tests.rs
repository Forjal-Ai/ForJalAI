//! Con las run config que escribió Strata 0.2.47 en el equipo donde se vio: una Radeon de 8 GB y
//! 16 GB de RAM.

use serde_json::json;

use super::super::derive_run_config;
use super::*;
use crate::engines::gguf::fixture::{Pair, gguf_with};
use crate::projects::disk::tests::TempDir;

/// La de Inkling GSQ-RCO-IQ3_S: Strata cuenta con 5,81 GiB de RAM y, aun así, pone `--ssd-experts`.
fn radeon(model: &str) -> Value {
    let args = json!([
        "--native",
        model,
        "--max-context",
        "32768",
        "--vram-experts-gb",
        "2.31",
        "--ram-experts-gb",
        "5.81",
        "--ssd-experts"
    ]);
    json!({
        "exe": "component:strata-inkling", "arch": "inkling2_loop", "args": args, "args_written": args,
        "backend": "hip", "drafting": "auto", "state_epoch": 2
    })
}

fn pack() -> Value {
    radeon(r"C:\modelos\Inkling-2-Mini-SQ-10.strata")
}

fn chosen(value: Value) -> Tuning {
    serde_json::from_value(value).expect("ajustes")
}

fn derived(config: &Value, tuning: &Tuning) -> Value {
    derive_run_config(config, tuning, Path::new("mapa.bin"))
}

fn has(config: &Value, list: &str, word: &str) -> bool {
    config[list]
        .as_array()
        .is_some_and(|all| all.iter().any(|it| it == word))
}

/// Sin ella, el mismo modelo pasó de 1,2 a 6,5 tokens por segundo (2026-12-31).
#[test]
fn en_una_amd_se_quita_la_opcion_que_deja_la_ram_sin_usar() {
    let config = pack();
    assert!(leaves_ram_unused(&config));
    let ours = derived(&config, &Tuning::new());
    for list in ["args", "args_written", "user_args"] {
        assert!(!has(&ours, list, "--ssd-experts"), "{list}");
    }
    // Lo demás, tal como lo decidió Strata, y las dos listas iguales: si no, creería que alguien la tocó.
    let rest: Vec<&Value> = config["args"].as_array().unwrap().iter().take(8).collect();
    assert_eq!(
        ours["args"].as_array().unwrap().iter().collect::<Vec<_>>(),
        rest
    );
    assert_eq!(ours["args"], ours["args_written"]);
    for key in ["exe", "backend", "drafting", "state_epoch"] {
        assert_eq!(ours[key], config[key], "{key}");
    }
}

/// Solo se ha medido en AMD y con Inkling. Y sin RAM que usar, la opción es lo que toca.
#[test]
fn en_otra_tarjeta_o_sin_ram_que_usar_no_se_toca() {
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut config = pack();
        change(&mut config);
        config
    };
    let no_ram = json!([
        "--native",
        "m.strata",
        "--vram-experts-gb",
        "2.31",
        "--ram-experts-gb",
        "0",
        "--ssd-experts"
    ]);
    for (what, config) in [
        (
            "NVIDIA lo dice",
            changed(&|it| it["backend"] = json!("cuda")),
        ),
        (
            "NVIDIA, sin decirlo",
            changed(&|it| {
                it.as_object_mut().unwrap().remove("backend");
            }),
        ),
        ("otro motor", changed(&|it| it["arch"] = json!("hy4flash"))),
        (
            "nada para la RAM",
            changed(&|it| {
                it["args"] = no_ram.clone();
                it["args_written"] = no_ram.clone();
            }),
        ),
    ] {
        assert!(!leaves_ram_unused(&config), "{what}");
        let ours = derived(&config, &Tuning::new());
        assert!(has(&ours, "args", "--ssd-experts"), "{what}");
    }
}

#[test]
fn lo_que_elige_quien_lo_usa_manda() {
    // «Solo tarjeta y disco» es justo eso.
    let ours = derived(&pack(), &chosen(json!({"expertStore": "gpuSsd"})));
    assert!(has(&ours, "user_args", "--ssd-experts"));
    // «RAM y, lo que no quepa, disco»: en una AMD, eso se consigue sin la opción.
    let ours = derived(
        &pack(),
        &chosen(json!({"expertStore": "ramSsd", "expertRamGb": 4})),
    );
    assert!(!has(&ours, "args", "--ssd-experts") && !has(&ours, "user_args", "--ssd-experts"));
    assert!(has(&ours, "user_args", "--ram-experts-gb") && has(&ours, "user_args", "4"));
    // También si la puso la persona en el archivo de Strata.
    let mut by_hand = pack();
    by_hand["user_args"] = json!(["--ssd-experts", "--ram-experts-gb", "0"]);
    assert!(has(
        &derived(&by_hand, &Tuning::new()),
        "user_args",
        "--ssd-experts"
    ));
}

#[test]
fn se_sabe_si_va_a_leer_del_disco() {
    // Sin abrir el modelo se sabe lo mismo.
    let both = |config: &Value, tuning: &Tuning| {
        let seen = on_disk(config, tuning);
        assert_eq!(seen, strain(config, tuning));
        seen
    };
    let none = Tuning::new();
    // En una AMD, con la RAM ya en uso, del disco solo lo que no quepa.
    assert_eq!(both(&pack(), &none), Some(Strain::SomeOnDisk));
    let mut nvidia = pack();
    nvidia["backend"] = json!("cuda");
    assert_eq!(both(&nvidia, &none), Some(Strain::SomeOnDisk));
    let mut no_ram = pack();
    no_ram["args"] = json!([
        "--native",
        "m.strata",
        "--ram-experts-gb",
        "0",
        "--ssd-experts"
    ]);
    assert_eq!(both(&no_ram, &none), Some(Strain::AllOnDisk));
    // Flash-Next no tiene parte para la RAM: con la opción, todo.
    let flash = json!({"arch": "qwen4exp", "args": ["--native", "m.gguf", "--ssd-experts"]});
    assert_eq!(both(&flash, &none), Some(Strain::AllOnDisk));

    // Quien lo ha elegido en los ajustes ya lo sabe.
    for store in ["ramSsd", "gpuSsd"] {
        assert_eq!(
            both(&pack(), &chosen(json!({"expertStore": store}))),
            None,
            "{store}"
        );
    }
    // Si cabe, nada que decir. Tampoco de lo que no se entiende.
    let mut fits = pack();
    fits["args"] = json!([
        "--native",
        "m.strata",
        "--vram-experts-gb",
        "2.85",
        "--ram-experts-gb",
        "5.77"
    ]);
    assert_eq!(both(&fits, &none), None);
    assert_eq!(both(&json!({}), &none), None);
}

/// De un GGUF, el motor de AMD no lee nada del disco: lo que no va a la tarjeta se queda en la RAM,
/// aunque Strata le ponga menos.
#[test]
fn de_un_gguf_se_sabe_cuanta_ram_va_a_ocupar() {
    const MIB: u64 = 1 << 20;
    let temp = TempDir::new("strata-strain");
    let file = temp.0.join("Inkling.gguf");
    let pairs = [
        Pair::Text("general.architecture", "inkling2_loop"),
        Pair::Number("inkling2_loop.block_count", 2),
    ];
    let tensors = [
        ("token_embd.weight", 900),
        ("blk.0.ffn_down_exps.weight", 64 * MIB),
        ("blk.1.ffn_down_exps.weight", 32 * MIB),
        ("output.weight", 700),
    ];
    let head = gguf_with(&pairs, &tensors);
    let whole = head.len() as u64 + tensors.iter().map(|(_, size)| size).sum::<u64>();
    std::fs::write(&file, &head).unwrap();
    let handle = std::fs::OpenOptions::new().write(true).open(&file);
    handle.unwrap().set_len(whole).unwrap();

    let model = file.to_string_lossy();
    // Un treintaidosavo de GiB, 32 MiB, para la tarjeta.
    let args = |more: &[&str]| {
        let mut all = vec!["--native", &model, "--vram-experts-gb", "0.03125"];
        all.extend(more);
        json!(all)
    };
    let with = |args: Value| {
        let mut config = radeon(&model);
        config["args_written"] = args.clone();
        config["args"] = args;
        config
    };
    let short = with(args(&["--ram-experts-gb", "0.01", "--ssd-experts"]));
    assert_eq!(
        strain(&short, &Tuning::new()),
        Some(Strain::InRam(64 * MIB))
    );
    assert_eq!(on_disk(&short, &Tuning::new()), None);
    // Lo mismo si Strata no puso la opción, y cuenta lo que se elija para la tarjeta.
    let fits = with(args(&[]));
    assert_eq!(strain(&fits, &Tuning::new()), Some(Strain::InRam(64 * MIB)));
    let more = chosen(json!({"expertVramGb": 0.0625}));
    assert_eq!(strain(&short, &more), Some(Strain::InRam(32 * MIB)));
    // Aunque se haya elegido «RAM y disco»: del disco no va a leer.
    let both = chosen(json!({"expertStore": "ramSsd"}));
    assert_eq!(strain(&short, &both), Some(Strain::InRam(64 * MIB)));
    // Todo en la tarjeta: nada en la RAM.
    let all = chosen(json!({"expertVramGb": 12}));
    assert_eq!(strain(&short, &all), None);
    // Solo se sabe de AMD, y sin poder leerlo no se dice nada: lo dirá el arranque.
    let mut nvidia = fits.clone();
    nvidia["backend"] = json!("cuda");
    assert_eq!(strain(&nvidia, &Tuning::new()), None);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(strain(&short, &Tuning::new()), None);
}
