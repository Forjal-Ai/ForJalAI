//! Pruebas de los ajustes finos: qué se ofrece, qué se rechaza y qué línea
//! de arranque sale.

use super::*;
use crate::engines::golden::assert_golden;

/// Run config como las que escribe Strata 0.2.34 para Inkling.
fn inkling() -> Value {
    let args = json!([
        "--native",
        "C:\\modelos\\Inkling-2-Mini-SQ-10.strata",
        "--max-context",
        "32768",
        "--vram-experts-gb",
        "6.38",
        "--ram-experts-gb",
        "2.50"
    ]);
    json!({
        "exe": "component:strata-inkling", "arch": "inkling2_loop", "args": args,
        "args_written": args, "model_name": "inkling-2-mini-sq-10", "port": 8080,
        "drafting": "auto", "parallel": 1, "gpu": 0, "gpus_asked": true
    })
}

fn flash_next() -> Value {
    json!({
        "exe": "bin/strata.exe", "arch": "qwen4exp",
        "args": ["--native", "C:\\modelos\\m.gguf", "--max-context", "32768", "--resident-experts",
                 "--expert-cache", "auto", "--kv", "int8"],
        "args_written": ["--native", "C:\\modelos\\m.gguf", "--max-context", "32768", "--resident-experts",
                 "--expert-cache", "auto", "--kv", "int8"],
        "user_args": ["--mmap-experts", "--vram-reserve-mib", "700"],
        "gpu": 1, "layer_split": "3,5"
    })
}

fn tuning(value: Value) -> Tuning {
    serde_json::from_value(value).expect("ajustes")
}

fn words(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .expect("lista")
        .iter()
        .map(|word| word.as_str().expect("texto"))
        .collect()
}

fn codes(issues: &[ValidationIssue]) -> Vec<(&str, &str)> {
    issues
        .iter()
        .map(|issue| (issue.field.as_str(), issue.code.as_str()))
        .collect()
}

/// Todo lo que puede llegar a la interfaz: cada motor de Strata y cada
/// familia de Basalt. Lo lee la prueba que exige un texto por ajuste.
#[test]
fn golden_de_lo_que_se_ofrece() {
    let strata: BTreeMap<&str, Vec<KnobDto>> = [
        ("inkling2_loop", inkling()),
        ("hy4flash", json!({"arch": "hy4flash", "args": []})),
        ("qwen4exp", flash_next()),
        ("qwen35moe", json!({"arch": "qwen35moe", "args": []})),
    ]
    .into_iter()
    .map(|(arch, config)| (arch, strata_options(&config)))
    .collect();
    let mut basalt: BTreeMap<&str, BasaltTuningDto> = super::super::model_families::MODEL_FAMILIES
        .iter()
        .map(|family| (family.id, basalt_options(Some(family))))
        .collect();
    basalt.insert("unknown", basalt_options(None));
    let llama = json!({"moe": llama_options(&gguf(true)), "dense": llama_options(&gguf(false))});
    assert_golden(
        "tuning_options",
        &json!({"strata": strata, "basalt": basalt, "llama": llama}),
    );
}

fn gguf(experts: bool) -> GgufInfo {
    GgufInfo {
        architecture: "qwen3moe".into(),
        name: None,
        context_length: Some(40_960),
        block_count: Some(48),
        expert_count: experts.then_some(128),
        size_bytes: 1,
        ..GgufInfo::default()
    }
}

#[test]
fn llama_solo_ofrece_expertos_si_el_modelo_los_tiene_y_no_pasa_de_su_contexto() {
    let experts = tuning(json!({"moeStore": "allRam", "moeCacheMib": 2048}));
    assert_eq!(validate_llama(&gguf(true), &experts), Vec::new());
    assert_eq!(
        codes(&validate_llama(&gguf(false), &experts)),
        [
            ("tuning.moeCacheMib", "tuningNotOffered"),
            ("tuning.moeStore", "tuningNotOffered"),
        ]
    );
    // La caché de expertos solo tiene sentido con expertos en la RAM, y las
    // capas hay que decirlas.
    assert_eq!(
        codes(&validate_llama(
            &gguf(true),
            &tuning(json!({"moeCacheMib": 2048}))
        )),
        [("tuning.moeCacheMib", "tuningNotOffered")]
    );
    assert_eq!(
        codes(&validate_llama(
            &gguf(true),
            &tuning(json!({"moeStore": "layersRam"}))
        )),
        [("tuning.moeLayers", "tuningRequired")]
    );
    assert_eq!(
        codes(&validate_llama(
            &gguf(true),
            &tuning(json!({"maxContext": 65_536}))
        )),
        [("tuning.maxContext", "tuningInvalid")]
    );
    assert!(known_to_llama(&experts));
    assert!(!known_to_llama(&tuning(json!({"drafter": "mtp"}))));
}

#[test]
fn el_acelerador_se_ofrece_si_el_modelo_lo_trae_y_se_enciende_solo_donde_se_midio() {
    let drafts = |architecture: &str| GgufInfo {
        architecture: architecture.into(),
        own_draft: true,
        ..gguf(false)
    };
    let on = tuning(json!({"drafting": "mtp"}));
    let off = tuning(json!({"drafting": "off"}));
    assert_eq!(
        codes(&validate_llama(&gguf(false), &on)),
        [("tuning.drafting", "tuningNotOffered")]
    );
    assert_eq!(validate_llama(&drafts("otra"), &on), Vec::new());
    assert!(known_to_llama(&on));
    assert_eq!(
        llama_args(&drafts("otra"), &on, false),
        ["--spec-type", "draft-mtp"]
    );
    assert_eq!(
        llama_args(&drafts("qwen35"), &off, false),
        Vec::<String>::new()
    );

    let automatic = |model: &GgufInfo, tuning: &Tuning| {
        llama_args(model, tuning, true)
            .iter()
            .any(|arg| arg.contains("draft-mtp"))
    };
    assert!(automatic(&drafts("qwen35"), &Tuning::new()));
    assert!(!automatic(&drafts("otra"), &Tuning::new()));
    // Lo elegido a mano manda, en cualquier sentido.
    assert!(automatic(&drafts("otra"), &on));
    assert!(!automatic(&drafts("qwen35"), &off));
    let without = GgufInfo {
        own_draft: false,
        ..drafts("qwen35")
    };
    assert!(!automatic(&without, &Tuning::new()));
    // Con un motor que no instaló ForJalAI, nada se enciende solo.
    assert_eq!(
        llama_args(&drafts("qwen35"), &Tuning::new(), false),
        Vec::<String>::new()
    );

    // T11: Inkling piensa lo mismo que con Strata, no mucho por su cuenta.
    for architecture in ["inkling2", "inkling2_loop"] {
        let inkling = GgufInfo {
            own_draft: false,
            ..drafts(architecture)
        };
        let args = llama_args(&inkling, &tuning(json!({"repeats": "off"})), true);
        assert_eq!(args, ["--reasoning-effort", "low"]);
    }
}

/// T12: el acelerador que va en un archivo aparte, como el de Gemma 4.
#[test]
fn el_acelerador_de_otro_archivo_se_ofrece_y_se_enciende_si_esta() {
    let file = PathBuf::from("C:\\m\\mtp-gemma.gguf");
    let gemma = GgufInfo {
        architecture: "gemma4".into(),
        draft_file: Some(file.clone()),
        ..gguf(false)
    };
    let args = |model: &GgufInfo, chosen: Value, own| llama_args(model, &tuning(chosen), own);
    let with_file = ["--spec-draft-model", "C:\\m\\mtp-gemma.gguf"];
    let off = json!({"drafting": "off", "repeats": "off"});
    let only_mine = json!({"drafting": "mtp", "repeats": "off"});
    assert_eq!(
        validate_llama(&gemma, &tuning(only_mine.clone())),
        Vec::new()
    );
    assert_eq!(
        args(&gemma, only_mine, false),
        [&["--spec-type", "draft-mtp"][..], &with_file[..]].concat()
    );
    assert_eq!(args(&gemma, off, true), Vec::<String>::new());
    // Apagado, su archivo no se abre aunque se adelante lo que se repite: ocuparía memoria para nada.
    let only_repeats = args(&gemma, json!({"drafting": "off"}), true);
    assert_eq!(only_repeats[..2], ["--spec-type", "ngram-mod"]);
    assert!(!only_repeats.contains(&"--spec-draft-model".to_string()));
    let alone = args(&gemma, json!({"repeats": "off"}), true);
    assert_eq!(
        alone,
        [&["--spec-type", "draft-mtp"][..], &with_file[..]].concat()
    );
    // Sin el archivo no se ofrece ni se pide.
    let without = GgufInfo {
        draft_file: None,
        ..gemma
    };
    assert_eq!(
        args(&without, json!({"repeats": "off"}), true),
        Vec::<String>::new()
    );
    assert_eq!(
        codes(&validate_llama(
            &without,
            &tuning(json!({"drafting": "mtp"}))
        )),
        [("tuning.drafting", "tuningNotOffered")]
    );
}

/// T12: adelantar los trozos que ya han salido.
#[test]
fn adelantar_lo_que_se_repite_se_enciende_solo_y_se_suma_al_acelerador() {
    let own_draft = GgufInfo {
        architecture: "qwen35".into(),
        own_draft: true,
        ..gguf(false)
    };
    let types = |model: &GgufInfo, chosen: Value, own| {
        let args = llama_args(model, &tuning(chosen), own);
        // Una sola vez: repetir la opción depende de cómo la lea cada versión.
        assert!(args.iter().filter(|arg| *arg == "--spec-type").count() <= 1);
        let at = args.iter().position(|arg| arg == "--spec-type")?;
        Some(args[at + 1].clone())
    };
    let some = |types: &str| Some(types.to_string());
    for (model, alone, both) in [
        (gguf(true), "ngram-mod", "ngram-mod"),
        (own_draft, "ngram-mod", "draft-mtp,ngram-mod"),
    ] {
        assert_eq!(types(&model, json!({}), true), some(both));
        assert_eq!(types(&model, json!({"repeats": "on"}), false), some(alone));
        // Un motor ajeno puede no conocerlo, y no arrancaría.
        assert_eq!(types(&model, json!({}), false), None);
        let off = types(&model, json!({"repeats": "off"}), true);
        assert_eq!(off, (both != alone).then(|| "draft-mtp".to_string()));
    }
    // Con cuánto que coincida, medido por ForJalAI; otro motor puede tener otro nombre para eso.
    let after = |own| {
        let args = llama_args(&gguf(true), &tuning(json!({"repeats": "on"})), own);
        args.join(" ")
    };
    assert_eq!(
        after(true),
        "--spec-type ngram-mod --spec-ngram-mod-n-match 48"
    );
    assert_eq!(after(false), "--spec-type ngram-mod");
    assert!(known_to_llama(&tuning(json!({"repeats": "off"}))));
    let wrong = tuning(json!({"repeats": true}));
    assert_eq!(
        codes(&validate_llama(&gguf(true), &wrong)),
        [("tuning.repeats", "tuningInvalid")]
    );
}

#[test]
fn los_ajustes_de_llama_salen_con_sus_flags() {
    let model = gguf(true);
    let llama_args = |model: &GgufInfo, tuning: &Tuning| super::llama_args(model, tuning, false);
    assert_eq!(llama_args(&model, &Tuning::new()), Vec::<String>::new());
    let chosen = tuning(json!({
        "maxContext": 16_384, "kv": "q8_0", "kvOffload": "off", "moeStore": "layersRam",
        "moeLayers": 20, "moeCacheMib": 2048, "vramReserveMib": 512, "parallel": 2,
        "idleUnloadS": 0
    }));
    assert_eq!(validate_llama(&model, &chosen), Vec::new());
    assert_eq!(
        llama_args(&model, &chosen).join(" "),
        "--ctx-size 16384 --n-cpu-moe 20 --moe-cache-mib 2048 \
         --cache-type-k q8_0 --cache-type-v q8_0 --no-kv-offload \
         --fit-target 512 --parallel 2 --kv-unified"
    );
    assert_eq!(
        llama_args(&model, &tuning(json!({"idleUnloadS": 300}))),
        ["--sleep-idle-seconds", "300"]
    );
    // Leer y escribir, cada uno con sus hilos (T12).
    assert_eq!(
        llama_args(&model, &tuning(json!({"cpuThreads": 6, "readThreads": 12}))),
        ["--threads", "6", "--threads-batch", "12"]
    );
}

#[test]
fn cada_ajuste_tiene_un_id_unico_y_sus_condiciones_existen() {
    let mut tables: Vec<Vec<Knob>> = [STRATA_INKLING, STRATA_HY4, STRATA_FLASH_NEXT, STRATA_QWEN36]
        .iter()
        .map(|knobs| knobs.to_vec())
        .collect();
    tables.extend(
        super::super::model_families::MODEL_FAMILIES
            .iter()
            .map(|family| basalt_knobs(Some(family))),
    );
    for knobs in tables {
        for (index, knob) in knobs.iter().enumerate() {
            assert!(
                !knobs[..index].iter().any(|other| other.id == knob.id),
                "{} repetido",
                knob.id
            );
            if let Some((id, options)) = knob.only_with {
                let other = knobs.iter().find(|knob| knob.id == id).expect("existe");
                let Control::Choice { options: offered } = other.control else {
                    panic!("{id} no es una elección");
                };
                assert!(
                    options
                        .iter()
                        .all(|option| option.is_empty() || offered.contains(option))
                );
            }
            // Cada opción que va como argumentos tiene los suyos.
            if let (Control::Choice { options }, To::Args(args)) = (knob.control, knob.to) {
                let translated: Vec<&str> = args.iter().map(|(id, _)| *id).collect();
                assert_eq!(translated, options);
            }
        }
    }
}

#[test]
fn se_lee_lo_que_usa_hoy_la_configuracion() {
    let current = |config: &Value, id: &str| {
        strata_options(config)
            .into_iter()
            .find(|knob| knob.id == id)
            .expect("ajuste")
            .current
    };
    let config = inkling();
    assert_eq!(current(&config, "maxContext"), Some(json!(32768)));
    assert_eq!(current(&config, "expertVramGb"), Some(json!(6.38)));
    assert_eq!(current(&config, "cards"), Some(json!([0])));
    assert_eq!(current(&config, "expertStore"), None);
    assert_eq!(current(&config, "kv"), None);
    let mut disk = inkling();
    disk["user_args"] = json!(["--ssd-experts", "--ram-experts-gb", "0.00"]);
    assert_eq!(current(&disk, "expertStore"), Some(json!("gpuSsd")));
    disk["gpu"] = json!([1, 2, 0]);
    assert_eq!(current(&disk, "cards"), Some(json!([0, 1, 2])));
    // Sin arquitectura conocida no se ofrece nada.
    assert!(strata_options(&json!({"arch": "otra", "args": []})).is_empty());
    assert!(strata_options(&json!({})).is_empty());
}

#[test]
fn strata_recibe_los_ajustes_como_opciones_de_la_persona() {
    let chosen = tuning(json!({
        "maxContext": 65536, "kv": "k8v4", "expertStore": "ramSsd", "expertVramGb": 4.5,
        "expertRamGb": 6, "vramReserveMib": 1024, "cpuThreads": 6, "drafting": "off",
        "parallel": 2, "idleUnloadS": 600, "cards": [0]
    }));
    let config = inkling();
    assert!(validate_strata(&config, &chosen).is_empty());
    let derived = derive_run_config(&config, &chosen, Path::new("mapa.bin"));
    assert_eq!(
        words(&derived["user_args"]),
        [
            "--max-context",
            "65536",
            "--kv",
            "k8v4",
            "--ssd-experts",
            "--vram-experts-gb",
            "4.5",
            "--ram-experts-gb",
            "6",
            "--vram-reserve-mib",
            "1024",
            "--pool-workers",
            "6",
        ]
    );
    // Los valores de Strata siguen en `args`: si faltaran, creería que la
    // persona los quitó y descartaría los nuestros.
    assert_eq!(derived["args"], config["args"]);
    assert_eq!(derived["args_written"], derived["args"]);
    assert_eq!(derived["drafting"], "off");
    assert_eq!(derived["parallel"], 2);
    assert_eq!(derived["idle_unload_s"], 600);
    assert_eq!(derived["gpu"], 0);
    assert_eq!(derived["model_name"], config["model_name"]);
}

#[test]
fn otro_reparto_retira_el_que_habia() {
    let chosen = tuning(json!({"expertStore": "ramSsd", "expertRamGb": 8}));
    let derived = derive_run_config(&flash_next(), &chosen, Path::new("mapa.bin"));
    let everything = [words(&derived["args"]), words(&derived["user_args"])].concat();
    assert!(!everything.contains(&"--resident-experts"));
    assert!(!everything.contains(&"--mmap-experts"));
    assert!(!words(&derived["args_written"]).contains(&"--resident-experts"));
    // Lo que la persona ya había puesto y no choca, se conserva.
    assert_eq!(
        words(&derived["user_args"]),
        ["--vram-reserve-mib", "700", "--resident-budget-gib", "8"]
    );
}

#[test]
fn la_tarjeta_principal_va_la_ultima_en_strata() {
    let cards = |config: &Value, chosen: Value| {
        derive_run_config(config, &tuning(json!({"cards": chosen})), Path::new("m"))
    };
    let several = cards(&flash_next(), json!([2, 0, 1]));
    assert_eq!(several["gpu"], json!([0, 1, 2]));
    assert_eq!(several["layer_split"], "auto");
    assert_eq!(several["gpus_asked"], true);
    let one = cards(&flash_next(), json!([2]));
    assert_eq!(one["gpu"], 2);
    assert_eq!(one.get("layer_split"), None);
    assert_eq!(cards(&inkling(), json!([1, 0])).get("layer_split"), None);
}

#[test]
fn el_mapa_aprendido_va_a_su_archivo() {
    let chosen = tuning(json!({"learnExperts": true}));
    assert!(learns_experts(&chosen));
    let derived = derive_run_config(&flash_next(), &chosen, Path::new("mapa.bin"));
    assert_eq!(derived["expert_profile_save"], "mapa.bin");
    assert_eq!(derived["expert_profile_save_every"], 1);
    assert_ne!(
        learned_map(Path::new("p"), Path::new("a.basalt")),
        learned_map(Path::new("p"), Path::new("b.basalt"))
    );
}

#[test]
fn se_rechaza_lo_que_el_motor_no_admite() {
    let check = |value: Value| validate_strata(&inkling(), &tuning(value));
    assert!(check(json!({})).is_empty());
    for (chosen, field, code) in [
        // Existe en otro motor, no en este: arrancar con él fallaría.
        (json!({"pleIo": "ram"}), "tuning.pleIo", "tuningNotOffered"),
        (json!({"kv": "int4"}), "tuning.kv", "tuningInvalid"),
        (
            json!({"maxContext": 1024}),
            "tuning.maxContext",
            "tuningInvalid",
        ),
        (
            json!({"maxContext": 32768.5}),
            "tuning.maxContext",
            "tuningInvalid",
        ),
        (
            json!({"maxContext": "32768"}),
            "tuning.maxContext",
            "tuningInvalid",
        ),
        (json!({"cards": []}), "tuning.cards", "tuningInvalid"),
        (json!({"cards": [0, 0]}), "tuning.cards", "tuningInvalid"),
        (
            json!({"cards": [0, 1, 2, 3, 4]}),
            "tuning.cards",
            "tuningInvalid",
        ),
        // RAM para expertos cuando se ha pedido no usar RAM.
        (
            json!({"expertStore": "gpuSsd", "expertRamGb": 4}),
            "tuning.expertRamGb",
            "tuningNotOffered",
        ),
    ] {
        assert_eq!(codes(&check(chosen)), [(field, code)]);
    }
    assert_eq!(
        codes(&validate_strata(
            &flash_next(),
            &tuning(json!({"expertStore": "ramSsd"}))
        )),
        [("tuning.expertRamGb", "tuningRequired")]
    );
    // Un motor sin tabla no admite ninguno.
    assert_eq!(
        codes(&validate_strata(
            &json!({"arch": "otra"}),
            &tuning(json!({"maxContext": 32768}))
        )),
        [("tuning.maxContext", "tuningNotOffered")]
    );
    assert!(known_to_strata(&tuning(json!({"pleIo": "ram"}))));
    assert!(!known_to_strata(&tuning(json!({"--api-key": "x"}))));
}

#[test]
fn basalt_solo_ofrece_lo_que_admite_cada_modelo() {
    let flash = Path::new("C:\\m\\Qwen3.8-FN-NVFP4-DQ6_K.basalt");
    assert_eq!(
        basalt_family(flash).map(|family| family.id),
        Some("qwen38-flash-next")
    );
    let chosen = tuning(json!({
        "expertStore": "mapped", "prefill": "auto:16384", "spec": 4, "learnExperts": true
    }));
    assert!(validate_basalt(flash, &chosen).is_empty());
    assert_eq!(
        basalt_args(flash, &chosen),
        ["--mmap-experts", "--prefill", "auto:16384", "--spec", "4"]
    );
    let unknown = Path::new("C:\\m\\otro.basalt");
    assert_eq!(
        codes(&validate_basalt(unknown, &chosen)),
        [
            ("tuning.expertStore", "tuningNotOffered"),
            ("tuning.learnExperts", "tuningNotOffered"),
            ("tuning.prefill", "tuningNotOffered"),
        ]
    );
    assert_eq!(basalt_options(basalt_family(unknown)).kv, None);
}

#[test]
fn solo_los_repartos_con_disco_se_saltan_la_regla_de_memoria() {
    let store = |id: &str| streams_from_disk(&tuning(json!({"expertStore": id})));
    assert!(store("ramSsd") && store("gpuSsd"));
    assert!(!store("mapped") && !store("resident") && !streams_from_disk(&Tuning::new()));
    let ram = tuning(json!({"expertStore": "ramSsd", "expertRamGb": 10}));
    assert_eq!(expert_ram_gb(Some(StrataKind::Inkling), &ram), Some(10.0));
    assert!(expert_ram_gb(Some(StrataKind::FlashNext), &ram).is_some_and(|gb| gb > 10.7));
}

#[test]
fn la_configuracion_derivada_conserva_lo_que_strata_anade() {
    let dir = std::env::temp_dir().join(format!("forjal-tuning-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let source = Path::new("C:\\strata\\install\\strata-modelo.json");
    let write = |context: u32| {
        write_run_config(
            &dir,
            source,
            &inkling(),
            &tuning(json!({ "maxContext": context })),
        )
        .expect("escribir")
    };
    let read = |path: &Path| std::fs::read_to_string(path).expect("leer");
    let path = write(65_536);
    assert_eq!(path, dir.join("strata-modelo.json"));
    assert!(read(&path).contains("65536"));
    // Strata completa el archivo: el siguiente arranque igual lo respeta.
    let measured = read(&path).replacen('{', "{\"drafting_probe\":{},", 1);
    std::fs::write(&path, &measured).expect("completar");
    assert_eq!(read(&write(65_536)), measured);
    // Otro ajuste sí lo reescribe.
    assert!(!read(&write(131_072)).contains("drafting_probe"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// La línea de arranque que saca la propia Strata instalada, con `--plan`
/// (no arranca nada). `FORJAL_STRATA` = carpeta de la instalación,
/// `FORJAL_RUN_CONFIG` = una run config de Inkling suya.
#[test]
#[ignore = "manual: necesita Strata y un modelo Inkling instalados"]
fn strata_instalada_acepta_la_configuracion_derivada() {
    let root = PathBuf::from(std::env::var("FORJAL_STRATA").expect("FORJAL_STRATA"));
    let source = PathBuf::from(std::env::var("FORJAL_RUN_CONFIG").expect("FORJAL_RUN_CONFIG"));
    let config: Value =
        serde_json::from_str(&std::fs::read_to_string(&source).expect("leer")).expect("json");
    let dir = std::env::temp_dir().join(format!("forjal-plan-{}", std::process::id()));
    for (chosen, wanted) in [
        (
            json!({
                "maxContext": 65536, "kv": "k8v4", "expertStore": "ramSsd", "expertVramGb": 4,
                "expertRamGb": 6, "vramReserveMib": 1024, "cpuThreads": 6, "drafting": "off"
            }),
            "--max-context 65536|--kv k8v4|--ssd-experts|--vram-experts-gb 4|--ram-experts-gb 6|\
             --vram-reserve-mib 1024|--threads 6|--draft off",
        ),
        (
            json!({"expertStore": "gpuSsd", "drafting": "dflash2", "kvOffload": "off", "parallel": 2}),
            "--ssd-experts|--ram-experts-gb 0|--draft dflash2|--kv-offload off",
        ),
    ] {
        let chosen = tuning(chosen);
        assert!(validate_strata(&config, &chosen).is_empty());
        let path = write_run_config(&dir, &source, &config, &chosen).expect("escribir");
        let output = std::process::Command::new(root.join("python").join("python.exe"))
            .current_dir(&root)
            .env("PYTHONUTF8", "1")
            .env("PYTHONNOUSERSITE", "1")
            .args(["strata.py", "serve", "--config"])
            .arg(&path)
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                "8099",
                "--plan",
                "--output",
                "json",
            ])
            .output()
            .expect("ejecutar");
        let plan: Value = serde_json::from_slice(&output.stdout).expect("plan");
        assert_eq!(plan["ok"], true, "{plan}");
        let line = format!("{} ", words(&plan["plan"]["engine_argv"]).join(" "));
        println!("{line}");
        for flag in wanted.split('|') {
            assert!(line.contains(&format!(" {flag} ")), "falta {flag}: {line}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
