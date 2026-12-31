//! Pruebas de llama.cpp. Ninguna usa el motor real: el servicio lo imita el
//! auxiliar de pruebas (`zlisten llama`) con las formas que documenta.

use std::net::TcpListener;
use std::time::{Duration, Instant};

use super::*;
use crate::engines::chat::Thinking;
use crate::engines::chat_ipc::{query_target_models, resolve_managed_engines, resolve_model};
use crate::engines::gguf::fixture;
use crate::engines::golden::assert_golden;
use crate::engines::http::test_server;
use crate::engines::store::ProfileStore;
use crate::engines::strata_service::StrataProfileStore;
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor};
use crate::processes::ipc::query_managed_service;
use crate::processes::native_tests as wtests;
use crate::processes::supervisor::SupervisorConfig;

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("puerto efímero");
    listener.local_addr().expect("dirección").port()
}

/// Un `llama-server.exe` que nunca se ejecuta y un GGUF con solo la cabecera.
fn files(dir: &wtests::TestDir) -> (String, String) {
    let exe = dir.path().join("llama-server.exe");
    let model = dir.path().join("Modelo-Q4_K_M.gguf");
    std::fs::write(&exe, b"nunca se ejecuta").expect("escribir");
    std::fs::write(&model, fixture::model(true)).expect("escribir");
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    (text(exe), text(model))
}

fn profile((exe_path, model_path): (String, String), port: u16) -> LlamaProfile {
    LlamaProfile {
        id: String::new(),
        name: "Mi modelo".to_string(),
        exe_path,
        model_path,
        port,
        tuning: Tuning::new(),
    }
}

fn store(dir: &wtests::TestDir) -> LlamaProfileStore {
    LlamaProfileStore::new(dir.path().join("llama-profiles"))
}

fn text_codes(issues: &[UiText]) -> Vec<&str> {
    issues.iter().map(|issue| issue.code).collect()
}

#[test]
fn el_identificador_que_asigna_la_app_dice_de_que_motor_es() {
    let dir = wtests::TestDir::new("llama-id");
    let store = store(&dir);
    let draft = profile(files(&dir), 8300);
    let first = create_unique(&store, &draft, ID_PREFIX).expect("crear");
    let second = create_unique(&store, &draft, ID_PREFIX).expect("crear otro igual");
    assert_eq!(first.profile.id, "llama_mi-modelo");
    assert_eq!(second.profile.id, "llama_mi-modelo-2");
    assert!(owns(&first.profile.id));
    // El que se asigna a los otros motores nunca lo parece.
    assert!(!owns(&crate::engines::ipc::slugify("llama_mi modelo")));
    // Y uno sin la marca no se guarda.
    let foreign = LlamaProfile {
        id: "mi-modelo".to_string(),
        ..draft
    };
    assert!(store.create(&foreign).is_err());
    assert_eq!(store.list().expect("listar").len(), 2);
}

#[test]
fn un_perfil_mal_escrito_no_se_guarda() {
    let good = LlamaProfile {
        id: "llama_a".to_string(),
        name: "A".to_string(),
        exe_path: "C:\\llama\\LLAMA-SERVER.EXE".to_string(),
        model_path: "D:\\modelos\\a.gguf".to_string(),
        port: 8080,
        tuning: Tuning::new(),
    };
    assert!(good.problems().is_empty());
    let bad = LlamaProfile {
        id: "llama_a".to_string(),
        name: " ".to_string(),
        exe_path: "C:\\llama\\..\\cmd.exe".to_string(),
        model_path: "a.gguf".to_string(),
        port: 80,
        tuning: serde_json::from_value(json!({ "--api-key": "x" })).expect("ajustes"),
    };
    assert_eq!(
        text_codes(&bad.problems()),
        [
            "strataProfile.issue.nameEmpty",
            "strataProfile.issue.traversal",
            "strataProfile.issue.notAbsolute",
            "llamaProfile.issue.notLlamaServer",
            "llamaProfile.issue.port",
            "strataProfile.issue.unknownTuning",
        ]
    );
}

/// Lo lee `llamaProfileCheck.golden.test.ts`.
#[test]
fn golden_de_la_comprobacion_de_archivos() {
    let dir = wtests::TestDir::new("llama-check");
    let (exe, model) = files(&dir);
    let write = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).expect("escribir");
        path.to_string_lossy().into_owned()
    };
    let none = Tuning::new();
    let ok = check_files(&exe, &model, &none);
    assert!(ok.issues.is_empty() && ok.model.is_some());
    let nothing = check_files("", " ", &none);
    assert!(nothing.issues.is_empty() && nothing.model.is_none());

    let dense = write("denso.gguf", &fixture::model(false));
    let experts = serde_json::from_value(json!({ "moeStore": "allRam" })).expect("ajustes");
    let wrong_tuning = check_files(&exe, &dense, &experts);
    let other = write("otro.exe", b"");
    let not_gguf = write("suelto.gguf", b"no es un modelo");
    let wrong_files = check_files(&other, &not_gguf, &none);
    let missing = check_files(
        &dir.path().join("no").join(SERVER_EXE).to_string_lossy(),
        &write("m-00001-of-00002.gguf", &fixture::model(false)),
        &none,
    );
    let codes = |check: &LlamaProfileCheck| -> Vec<(String, String)> {
        check
            .issues
            .iter()
            .map(|issue| (issue.field.clone(), issue.code.clone()))
            .collect()
    };
    let pair = |field: &str, code: &str| (field.to_string(), code.to_string());
    assert_eq!(
        codes(&wrong_files),
        [
            pair("exePath", "notLlamaServer"),
            pair("modelPath", "notGguf")
        ]
    );
    assert_eq!(
        codes(&missing),
        [
            pair("exePath", "exeMissing"),
            pair("modelPath", "missingShard")
        ]
    );
    assert_eq!(wrong_tuning.issues.len(), 1);
    // Lo mismo que «ok», en un equipo donde ese reparto llena la RAM.
    let idle = LlamaProfileCheck {
        notice: Some(
            UiText::new("llamaProfile.notice.idleCard")
                .num("cardGb", 0.6)
                .num("cardTotalGb", 12.9)
                .num("ramGb", 11.9)
                .num("ramTotalGb", 17.0),
        ),
        ..check_files(&exe, &model, &none)
    };
    assert_golden(
        "llama_profile_check",
        &json!({
            "ok": ok,
            "nothing": nothing,
            "idleCard": idle,
            "wrongTuning": wrong_tuning,
            "wrongFiles": wrong_files,
            "missing": missing,
        }),
    );
}

#[test]
fn el_arranque_sale_del_perfil_y_nada_mas() {
    let dir = wtests::TestDir::new("llama-plan");
    let store = store(&dir);
    let port = free_port();
    let mut draft = profile(files(&dir), port);
    draft.tuning =
        serde_json::from_value(json!({ "maxContext": 8192, "moeStore": "allRam" })).expect("ok");
    let id = create_unique(&store, &draft, ID_PREFIX)
        .expect("crear")
        .profile
        .id;
    let plan = build_launch_plan(&store, &id, &|_| false).expect("plan");
    assert_eq!(plan.options.program, PathBuf::from(&draft.exe_path));
    assert_eq!(plan.options.working_dir.as_deref(), Some(dir.path()));
    assert!(plan.options.hide_window);
    assert_eq!(
        plan.options.args,
        [
            "--model",
            &draft.model_path,
            "--alias",
            "Modelo-Q4_K_M",
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "--offline",
            "--no-ui",
            "--ctx-size",
            "8192",
            "--cpu-moe",
        ]
    );
    let env = plan.options.env.expect("entorno propio");
    assert!(env.iter().all(|(name, _)| !name.starts_with("LLAMA_")));
    assert!(plan.weights_bytes.is_some_and(|bytes| bytes > 0));

    // Leer el modelo del disco a propósito: no hace falta que quepa.
    draft.id = id.clone();
    draft.tuning = serde_json::from_value(json!({ "loadMode": "mmap" })).expect("ok");
    store.update(&draft).expect("guardar");
    let plan = build_launch_plan(&store, &id, &|_| false).expect("plan");
    assert_eq!(plan.weights_bytes, None);

    // El puerto lo tiene otro programa.
    let _busy = TcpListener::bind(("127.0.0.1", port)).expect("ocupar");
    let error = build_launch_plan(&store, &id, &|_| false).expect_err("ocupado");
    assert_eq!(error.code, "portOccupied");
}

/// En la carpeta de un motor ajeno no se escribe (T16).
#[test]
#[cfg(windows)]
fn antes_de_arrancar_un_motor_de_forjal_se_le_dejan_sus_bibliotecas() {
    let _bench = crate::engines::vc_runtime::tests::Bench::new(None);
    for own in [false, true] {
        let dir = wtests::TestDir::new("plan-bibliotecas");
        let mut draft = profile(files(&dir), free_port());
        draft.id = "llama_a".to_string();
        plan_for(draft, own).expect("plan");
        assert_eq!(dir.path().join("msvcp140.dll").is_file(), own);
    }
}

/// Cómo se lee un modelo de 10 GB con esa memoria libre (GB en la RAM y en la
/// tarjeta). `own` = el motor lo instaló ForJalAI.
fn load_mode(own: bool, chosen: Value, ram_gb: u64, card_gb: u64) -> Option<String> {
    let dir = wtests::TestDir::new("llama-lectura");
    let mut draft = profile(files(&dir), free_port());
    draft.id = "llama_a".to_string();
    draft.tuning = serde_json::from_value(chosen).expect("ajustes");
    let mut plan = plan_for(draft, own).expect("plan");
    plan.weights_bytes = plan.weights_bytes.map(|_| 10_000_000_000);
    let facts = SystemFacts {
        ram_available_bytes: Some(ram_gb * 1_000_000_000),
        gpus: vec![card(GpuVendor::Nvidia, card_gb)],
        nvidia_detection_conclusive: true,
        ..crate::engines::system_facts::current()
    };
    plan.fit(&facts).expect("cabe");
    let args = plan.options.args;
    assert!(args.iter().filter(|arg| *arg == "--load-mode").count() <= 1);
    let at = args.iter().position(|arg| arg == "--load-mode")?;
    Some(args[at + 1].clone())
}

#[test]
fn el_modelo_se_lee_directamente_del_disco_si_sobra_memoria() {
    let dio = Some("dio".to_string());
    assert_eq!(load_mode(true, json!({}), 8, 8), dio);
    // Con menos de 4 GB de sobra lo lee el motor a su manera, que se puede
    // soltar de la RAM.
    assert_eq!(load_mode(true, json!({}), 8, 5), None);
    // Repartiendo a mano no se sabe cuánto va a la tarjeta: cuenta la RAM.
    let by_hand = json!({ "gpuLayers": 10 });
    assert_eq!(load_mode(true, by_hand.clone(), 8, 8), None);
    assert_eq!(load_mode(true, by_hand, 14, 8), dio);
    // Lo que dice el perfil manda.
    let none = Some("none".to_string());
    assert_eq!(load_mode(true, json!({ "loadMode": "none" }), 8, 8), none);
    // Un motor ajeno puede no conocer la opción, y no arrancaría.
    assert_eq!(load_mode(false, json!({}), 8, 8), None);
}

/// El `--cache-ram` con el que arranca un modelo de `model_gb`, con esa memoria
/// libre (GB en la RAM y en la tarjeta). `own` = el motor lo instaló ForJalAI.
fn copies(own: bool, chosen: Value, model_gb: u64, ram_gb: u64, card_gb: u64) -> Option<String> {
    let dir = wtests::TestDir::new("llama-copias");
    let mut draft = profile(files(&dir), free_port());
    draft.id = "llama_a".to_string();
    draft.tuning = serde_json::from_value(chosen).expect("ajustes");
    let mut plan = plan_for(draft, own).expect("plan");
    plan.weights_bytes = plan.weights_bytes.map(|_| model_gb * 1_000_000_000);
    let facts = SystemFacts {
        ram_available_bytes: Some(ram_gb * 1_000_000_000),
        gpus: vec![card(GpuVendor::Nvidia, card_gb)],
        nvidia_detection_conclusive: true,
        ..crate::engines::system_facts::current()
    };
    plan.fit(&facts).expect("cabe");
    let args = plan.options.args;
    let at = args.iter().position(|arg| arg == "--cache-ram")?;
    Some(args[at + 1].clone())
}

/// Medido el 2026-12-22: sin tope, cuatro conversaciones largas con Qwen3.8 27B
/// dejaban el equipo con 0,0 GB libres.
#[test]
fn las_copias_de_conversaciones_solo_usan_la_memoria_que_sobra() {
    // Como Qwen3.8 27B en el equipo de pruebas (GB): no sobra nada.
    assert_eq!(copies(true, json!({}), 17, 11, 12).as_deref(), Some("0"));
    // Como gpt-oss 20B: 4 GB, que son 3814 MiB.
    assert_eq!(copies(true, json!({}), 12, 11, 12).as_deref(), Some("3814"));
    // Con memoria de sobra, lo que haga el motor por su cuenta.
    assert_eq!(copies(true, json!({}), 12, 26, 12), None);
    // Repartiendo a mano no se sabe cuánto va a la tarjeta: cuenta la RAM.
    let by_hand = json!({ "gpuLayers": 10 });
    assert_eq!(copies(true, by_hand, 12, 21, 12).as_deref(), Some("1907"));
    // Si el perfil lee los pesos del disco, no se sabe cuánta queda.
    assert_eq!(
        copies(true, json!({ "loadMode": "mmap" }), 17, 11, 12),
        None
    );
    // Un motor ajeno puede no conocer la opción, y no arrancaría.
    assert_eq!(copies(false, json!({}), 17, 11, 12), None);
}

#[test]
fn el_acelerador_del_modelo_solo_se_enciende_con_un_motor_de_forjal() {
    let dir = wtests::TestDir::new("llama-acelerador");
    let (exe, model) = files(&dir);
    let bytes = fixture::gguf_with(
        &[
            fixture::Pair::Text("general.architecture", "qwen35"),
            fixture::Pair::Number("qwen35.nextn_predict_layers", 1),
        ],
        &[("blk.0.nextn.eh_proj.weight", 0)],
    );
    std::fs::write(&model, bytes).expect("escribir");
    let mut draft = profile((exe, model), free_port());
    draft.id = "llama_a".to_string();
    let args = |own| plan_for(draft.clone(), own).expect("plan").options.args;
    let mut expected = args(false);
    assert!(!expected.iter().any(|arg| arg == "--spec-type"));
    let drafts = "--spec-type draft-mtp,ngram-mod --spec-ngram-mod-n-match 48";
    expected.extend(drafts.split(' ').map(str::to_string));
    assert_eq!(args(true), expected);
}

/// T12: a un motor ajeno no se le dice que guarde lo leído, porque puede no conocer la opción. Y el que
/// puede escribir en el disco no atiende a las páginas web.
#[test]
fn solo_un_motor_de_forjal_puede_guardar_lo_que_lee() {
    let dir = wtests::TestDir::new("llama-memoria");
    let mut draft = profile(files(&dir), free_port());
    draft.id = "llama_a".to_string();
    let args = |own| {
        let mut plan = plan_for(draft.clone(), own).expect("plan");
        let before = plan.options.args.clone();
        plan.remember_in(Path::new(r"C:\una carpeta"));
        plan.options.args.split_off(before.len())
    };
    let folder = r"C:\una carpeta";
    assert_eq!(
        args(true),
        ["--slot-save-path", folder, "--cors-origins", "localhost"]
    );
    assert!(args(false).is_empty());
}

/// El `--threads-batch` con el que arranca. `library` = la que dice para qué tarjeta es
/// el motor.
fn read_threads(own: bool, chosen: Value, library: &str, gpus: Vec<GpuFacts>) -> Option<String> {
    let dir = wtests::TestDir::new("llama-hilos");
    let mut draft = profile(files(&dir), free_port());
    std::fs::write(dir.path().join(library), b"").expect("biblioteca");
    draft.id = "llama_a".to_string();
    draft.tuning = serde_json::from_value(chosen).expect("ajustes");
    let mut plan = plan_for(draft, own).expect("plan");
    let facts = SystemFacts {
        ram_available_bytes: Some(20_000_000_000),
        gpus,
        nvidia_detection_conclusive: true,
        physical_cores: Some(6),
        logical_cores: Some(12),
        ..crate::engines::system_facts::current()
    };
    plan.fit(&facts).expect("cabe");
    let args = plan.options.args;
    assert!(args.iter().filter(|arg| *arg == "--threads-batch").count() <= 1);
    let at = args.iter().position(|arg| arg == "--threads-batch")?;
    Some(args[at + 1].clone())
}

/// T12, medido: sin tarjeta, gpt-oss 20B lee a 64 en vez de a 48.
#[test]
fn se_lee_con_todos_los_hilos_solo_si_trabaja_el_procesador() {
    let all = Some("12".to_string());
    let radeon = || vec![card(GpuVendor::Amd, 8)];
    let automatic = || json!({});
    assert_eq!(
        read_threads(true, automatic(), "ggml-base.dll", vec![]),
        all
    );
    assert_eq!(
        read_threads(true, automatic(), "ggml-vulkan.dll", vec![]),
        all
    );
    // El motor de NVIDIA que traía el disco, en un equipo con una Radeon.
    assert_eq!(
        read_threads(true, automatic(), "ggml-cuda.dll", radeon()),
        all
    );
    // Con la suya, lee ella.
    assert_eq!(
        read_threads(true, automatic(), "ggml-hip.dll", radeon()),
        None
    );
    // Lo elegido a mano manda, también si solo se ha dicho con cuántos se escribe.
    let mine = json!({ "readThreads": 8 });
    assert_eq!(
        read_threads(true, mine, "ggml-base.dll", vec![]),
        Some("8".to_string())
    );
    let few = json!({ "cpuThreads": 2 });
    assert_eq!(read_threads(true, few, "ggml-base.dll", vec![]), None);
    // De un motor ajeno no se toca nada.
    assert_eq!(
        read_threads(false, automatic(), "ggml-base.dll", vec![]),
        None
    );
}

#[test]
fn sin_el_modelo_o_con_un_ajuste_que_ya_no_vale_no_se_arranca() {
    let dir = wtests::TestDir::new("llama-plan-malo");
    let store = store(&dir);
    let mut draft = profile(files(&dir), free_port());
    draft.tuning = serde_json::from_value(json!({ "moeStore": "allRam" })).expect("ok");
    let id = create_unique(&store, &draft, ID_PREFIX)
        .expect("crear")
        .profile
        .id;
    // Han cambiado el archivo por el de un modelo sin expertos.
    std::fs::write(&draft.model_path, fixture::model(false)).expect("cambiar");
    let error = build_launch_plan(&store, &id, &|_| false).expect_err("ajuste");
    assert_eq!(error.code, "invalidProfile");
    std::fs::remove_file(&draft.model_path).expect("borrar");
    let error = build_launch_plan(&store, &id, &|_| false).expect_err("sin modelo");
    assert_eq!(error.code, "pathsInvalid");
    assert_eq!(error.issues[0].field, "modelPath");
    let error = build_launch_plan(&store, "llama_otro", &|_| false).expect_err("sin perfil");
    assert_eq!(error.code, "profileNotFound");
}

#[test]
fn el_modelo_se_llama_como_su_archivo() {
    for (path, name) in [
        ("D:\\m\\Qwen3-30B.gguf", "Qwen3-30B"),
        ("D:\\m\\Qwen3-00001-of-00004.gguf", "Qwen3"),
        // La coma separaría dos nombres.
        ("D:\\m\\a,b.gguf", "a b"),
    ] {
        assert_eq!(alias(Path::new(path)), name);
    }
}

fn card(vendor: GpuVendor, free_gb: u64) -> GpuFacts {
    GpuFacts {
        index: 0,
        vendor,
        name: None,
        memory_kind: GpuMemoryKind::Vram,
        memory_total_bytes: None,
        memory_free_bytes: Some(free_gb * 1_000_000_000),
        compute_capability: None,
        architecture: None,
        driver_version: None,
        cuda_driver_api: None,
        pci_bus: None,
        unknown_reason: None,
    }
}

#[test]
fn solo_se_rechaza_por_memoria_cuando_se_sabe_que_no_cabe() {
    let facts = |gpus: Vec<GpuFacts>| SystemFacts {
        ram_available_bytes: Some(10_000_000_000),
        gpus,
        nvidia_detection_conclusive: true,
        ..crate::engines::system_facts::current()
    };
    let check = |gb: u64, backend, gpus: &[GpuFacts]| {
        check_free_memory(Some(gb * 1_000_000_000), backend, &facts(gpus.to_vec()))
    };
    let nvidia = [card(GpuVendor::Nvidia, 10)];
    let amd = [card(GpuVendor::Amd, 10)];
    for (backend, cards) in [
        (Backend::Cuda, &nvidia),
        // De una AMD ya se sabe leer la memoria (T11).
        (Backend::Rocm, &amd),
        (Backend::Vulkan, &amd),
    ] {
        assert!(check(19, backend, cards).is_ok());
        let error = check(21, backend, cards).expect_err("no cabe");
        assert_eq!(error.code, "insufficientMemory");
        // Leyéndolo del disco a propósito.
        assert!(check_free_memory(None, backend, &facts(cards.to_vec())).is_ok());
    }
    // Si el motor no es para esa tarjeta, su memoria no cuenta: va todo a la RAM.
    assert!(check(9, Backend::Cuda, &amd).is_ok());
    assert!(check(11, Backend::Cuda, &amd).is_err());
    // Sin ver ninguna, o si de alguna no se lee, no se sabe cuánta memoria hay.
    assert!(check(21, Backend::Cuda, &[]).is_ok());
    let unread = GpuFacts {
        memory_free_bytes: None,
        ..card(GpuVendor::Amd, 10)
    };
    assert!(check(21, Backend::Vulkan, &[unread]).is_ok());
}

/// Un motor con la biblioteca de esa tarjeta al lado, y el plan para arrancarlo.
fn plan_with(library: &str, own: bool, chosen: Value) -> (wtests::TestDir, LlamaLaunchPlan) {
    let dir = wtests::TestDir::new("llama-tarjeta");
    std::fs::write(dir.path().join(library), b"").expect("escribir");
    let mut draft = profile(files(&dir), free_port());
    draft.id = "llama_a".to_string();
    draft.tuning = serde_json::from_value(chosen).expect("ajustes");
    let plan = plan_for(draft, own).expect("plan");
    (dir, plan)
}

/// La RX 6650 XT con 700 MiB ocupados.
fn radeon_machine() -> SystemFacts {
    SystemFacts {
        ram_available_bytes: Some(25_000_000_000),
        gpus: vec![GpuFacts {
            memory_total_bytes: Some(8_176 << 20),
            memory_free_bytes: Some(7_476 << 20),
            ..card(GpuVendor::Amd, 0)
        }],
        nvidia_detection_conclusive: true,
        ..crate::engines::system_facts::current()
    }
}

#[test]
fn el_motor_de_amd_arranca_preparado_para_la_tarjeta() {
    let args = |library: &str, own: bool| {
        // El perfil de otro equipo, con una NVIDIA.
        let (_dir, mut plan) = plan_with(library, own, json!({ "vramReserveMib": 512 }));
        plan.fit(&radeon_machine()).expect("cabe");
        plan.options.args.join(" ")
    };
    let rocm = args("ggml-hip.dll", true);
    assert!(rocm.contains("--fit-target 1500"), "{rocm}");
    assert!(rocm.contains("--ubatch-size 1024"), "{rocm}");
    // Uno que no ha instalado ForJalAI, o el de NVIDIA, con lo que dice el perfil.
    for other in [args("ggml-hip.dll", false), args("ggml-cuda.dll", true)] {
        assert!(other.contains("--fit-target 512"), "{other}");
        assert!(!other.contains("--ubatch-size"), "{other}");
    }
}

#[test]
fn forjal_no_arranca_solo_un_motor_que_no_es_para_la_tarjeta() {
    let check = |library: &str, facts: &SystemFacts| {
        plan_with(library, true, json!({}))
            .1
            .check_card(facts)
            .map_err(|error| error.code)
    };
    let radeon = radeon_machine();
    assert_eq!(
        check("ggml-cuda.dll", &radeon),
        Err("wrongCard".to_string())
    );
    assert_eq!(check("ggml-hip.dll", &radeon), Ok(()));
    // Sin tarjeta no hay otra cosa que arrancar, y de uno ajeno no se sabe.
    let none = SystemFacts {
        gpus: Vec::new(),
        ..radeon_machine()
    };
    assert_eq!(check("ggml-cuda.dll", &none), Ok(()));
    assert_eq!(check("otra.dll", &radeon), Ok(()));
}

/// Lo que ofrece «Piensa» con un motor que escribe así la petición. `written`
/// recibe el nivel pedido; `None` = lo rechaza.
async fn offered(
    template: &str,
    written: fn(Option<&str>) -> Option<&'static str>,
) -> Vec<Thinking> {
    let props = json!({ "chat_template": template }).to_string();
    let (port, _) = test_server::spawn_capturing(move |_, path, body| {
        let json = |status: &str, text: &str| {
            test_server::full_response(status, "application/json", text.as_bytes())
        };
        match path {
            "/props" => json("200 OK", &props),
            "/apply-template" => {
                let body: Value = serde_json::from_str(body).expect("JSON");
                match written(body["reasoning_effort"].as_str()) {
                    Some(prompt) => json("200 OK", &json!({ "prompt": prompt }).to_string()),
                    None => json("400 Bad Request", "{}"),
                }
            }
            _ => json("200 OK", r#"{"data":[{"id":"x","owned_by":"llamacpp"}]}"#),
        }
    });
    let result = check(port).await;
    assert_eq!(result.identity, ServerIdentity::Verified);
    result.models[0].thinking.clone()
}

/// Las formas reales, preguntadas a cada modelo el 2026-12-22.
#[tokio::test]
async fn piensa_solo_ofrece_lo_que_cambia_la_peticion() {
    // Qwen3.8 27B: sabe apagarlo, y a fondo es lo que ya hace.
    let qwen = |level: Option<&str>| match level {
        Some("none") => Some("sin pensar"),
        _ => Some("máximo"),
    };
    assert_eq!(
        offered("{% if enable_thinking %}", qwen).await,
        [Thinking::Off]
    );
    // gpt-oss 20B: escribe «none» en la petición, pero su plantilla no sabe
    // apagarlo y sigue pensando.
    let gpt = |level: Option<&str>| match level {
        None => Some("medium"),
        Some("none") => Some("none"),
        Some(_) => Some("high"),
    };
    assert_eq!(
        offered("{{ reasoning_effort }}", gpt).await,
        [Thinking::Deep]
    );
    // Uno que no piensa: escribe siempre lo mismo.
    assert!(
        offered("{{ messages }}", |_| Some("igual"))
            .await
            .is_empty()
    );
    // Un nivel que la plantilla rechaza no se ofrece.
    let picky = |level: Option<&str>| match level {
        Some("high") => None,
        Some(_) => Some("sin pensar"),
        None => Some("normal"),
    };
    assert_eq!(offered("enable_thinking", picky).await, [Thinking::Off]);
    // Y si el motor no enseña la petición, no se adivina.
    assert!(offered("enable_thinking", |_| None).await.is_empty());
}

#[tokio::test]
async fn otro_servicio_en_ese_puerto_no_pasa_por_llama() {
    let port = test_server::spawn(|_| {
        test_server::full_response(
            "200 OK",
            "application/json",
            br#"{"data":[{"id":"x","owned_by":"otro"}]}"#,
        )
    });
    let result = check(port).await;
    assert!(result.reachable && result.error_code.is_none());
    assert_eq!(result.identity, ServerIdentity::Mismatch);

    // Cargando: contesta, pero aún no hay modelos.
    let port = test_server::spawn(|_| {
        test_server::full_response("503 Service Unavailable", "application/json", b"{}")
    });
    let result = check(port).await;
    assert_eq!(result.identity, ServerIdentity::NotChecked);
    assert_eq!(result.http_status, Some(503));
}

/// El recorrido completo sobre el supervisor real, con el auxiliar en el lugar
/// del motor: carga, listo, chat y parada sin dejar nada en el puerto.
#[tokio::test]
async fn arranca_contesta_quien_es_y_se_para() {
    let _guard = wtests::tree_guard();
    let dir = wtests::TestDir::new("llama-recorrido");
    let llama = store(&dir);
    let basalt = ProfileStore::new(dir.path().join("profiles"));
    let strata = StrataProfileStore::new(dir.path().join("strata-profiles"));
    let port = free_port();
    let id = create_unique(&llama, &profile(files(&dir), port), ID_PREFIX)
        .expect("crear")
        .profile
        .id;
    let mut plan = build_launch_plan(&llama, &id, &|_| false).expect("plan");
    plan.options = wtests::helper_options(
        wtests::MODE_LISTEN,
        &[
            &dir.path().join("puerto.txt").to_string_lossy(),
            "llama",
            &port.to_string(),
        ],
    );

    let supervisor = Supervisor::new(SupervisorConfig {
        ready_timeout: Duration::from_secs(20),
        poll_interval: Duration::from_millis(100),
        monitor_interval: Duration::from_millis(80),
        stop_timeout: Duration::from_millis(500),
    });
    launch(&supervisor, &plan, Turn::Only).expect("arranca");
    let limit = Instant::now() + Duration::from_secs(20);
    while supervisor.status().state == SupervisorState::Starting && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(supervisor.status().state, SupervisorState::Ready);

    let status = query_managed_service(&supervisor, Some((&basalt, &strata))).await;
    assert_eq!(status.engine.as_deref(), Some("llama-cpp"));
    assert!(status.service_verified, "{:?}", status.error_code);
    assert_eq!(status.models.len(), 1);
    assert_eq!(status.models[0].context_tokens, Some(8192));

    let target =
        resolve_managed_engines(&supervisor, &basalt, &strata, &llama, &id).expect("destino");
    let models = query_target_models(&target).await.expect("modelos");
    assert_eq!(
        resolve_model(&models, None).expect("modelo"),
        "modelo-llama"
    );

    supervisor.stop();
    assert_eq!(supervisor.status().state, SupervisorState::Stopped);
    assert!(tcp_listen_pids(port).expect("tabla TCP").is_empty());
}

/// Un modelo como gpt-oss 20B: 24 capas y casi todo el peso en los expertos.
fn mostly_experts() -> GgufInfo {
    use crate::engines::gguf::{GgufWeights, LayerWeights};
    GgufInfo {
        architecture: "gpt-oss".to_string(),
        context_length: Some(131_072),
        block_count: Some(24),
        expert_count: Some(32),
        size_bytes: 12_100_000_000,
        weights: Some(GgufWeights {
            layers: vec![
                LayerWeights {
                    experts: 423_000_000,
                    rest: 33_000_000,
                };
                24
            ],
            output: 600_000_000,
            input: 600_000_000,
            draft: false,
        }),
        conversation_bytes: Some(2_048),
        ..GgufInfo::default()
    }
}

#[test]
fn avisa_si_la_tarjeta_queda_casi_vacia_y_la_ram_casi_llena() {
    let machine = |ram_gb: u64, gpus: Vec<GpuFacts>| SystemFacts {
        ram_total_bytes: Some(ram_gb * 1_000_000_000),
        gpus,
        nvidia_detection_conclusive: true,
        ..crate::engines::system_facts::current()
    };
    let with_total = |vendor| GpuFacts {
        memory_total_bytes: Some(12_884_901_888),
        ..card(vendor, 11)
    };
    let small = machine(17, vec![with_total(GpuVendor::Nvidia)]);
    let model = mostly_experts();
    let notice = |tuning: Value, facts: &SystemFacts| {
        idle_card_notice(
            &model,
            &serde_json::from_value(tuning).expect("ajustes"),
            Backend::Cuda,
            facts,
        )
    };
    // Lo observado el 2026-12-22 (T7, §3): una capa en la tarjeta y todos los
    // expertos en la RAM.
    let observed = json!({"gpuLayers": 1, "moeStore": "allRam", "maxContext": 8192});
    let text = notice(observed.clone(), &small).expect("avisa");
    assert_eq!(text.code, "llamaProfile.notice.idleCard");
    let problems = crate::ui_text::unregistered(&serde_json::to_value(&text).unwrap());
    assert!(problems.is_empty(), "{problems:?}");
    let number = |name: &str| match text.params[name] {
        crate::ui_text::UiParam::Number(value) => value,
        _ => panic!("{name}"),
    };
    // En la tarjeta solo va la salida; lo demás, con la conversación, a la RAM.
    assert!((number("cardGb") - 0.6).abs() < 0.01);
    assert!((number("ramGb") - (0.6 + 24.0 * 0.456 + 24.0 * 2_048.0 * 8_192.0 / 1e9)).abs() < 0.01);

    for (why, tuning) in [
        ("automático", json!({})),
        ("solo el contexto", json!({"maxContext": 8192})),
        ("todo en la tarjeta", json!({"gpuLayers": 99})),
        (
            "la mitad de los expertos",
            json!({"moeStore": "layersRam", "moeLayers": 12}),
        ),
        (
            "la copia de expertos llena la tarjeta",
            json!({"gpuLayers": 1, "moeStore": "allRam", "moeCacheMib": 8192}),
        ),
    ] {
        assert_eq!(notice(tuning, &small), None, "{why}");
    }
    // Con RAM de sobra es una elección razonable.
    let big = machine(64, vec![with_total(GpuVendor::Nvidia)]);
    assert_eq!(notice(observed.clone(), &big), None);
    // Sin conocer la memoria de las tarjetas que usa el motor no se dice nada; y la de
    // otro fabricante no la usa.
    for gpus in [
        vec![],
        vec![with_total(GpuVendor::Amd)],
        vec![card(GpuVendor::Nvidia, 11)],
    ] {
        assert_eq!(notice(observed.clone(), &machine(17, gpus)), None);
    }
    // Ni sin saber cuánto pesa cada capa.
    let unknown = GgufInfo {
        weights: None,
        ..mostly_experts()
    };
    let chosen = serde_json::from_value(observed).expect("ajustes");
    assert_eq!(
        idle_card_notice(&unknown, &chosen, Backend::Cuda, &small),
        None
    );
}

// ---------------------------------------------------------------------------
// Ver imágenes (T13)
// ---------------------------------------------------------------------------

/// Un modelo de la tabla con lo que le hace ver a su lado. Los archivos miden lo publicado, sin
/// escribirlo.
struct Seeing {
    dir: wtests::TestDir,
    exe: String,
    model: PathBuf,
}

impl Seeing {
    fn new(tag: &str, stem: &str) -> Self {
        let dir = wtests::TestDir::new(tag);
        let (exe, sample) = files(&dir);
        let pack = crate::engines::model_knowledge::gguf_pack(stem).expect("en la tabla");
        let vision = pack.vision.expect("ve");
        let model = dir.path().join(pack.file);
        std::fs::copy(sample, &model).expect("copiar");
        for (path, size) in [
            (model.clone(), pack.size_bytes),
            (model.with_file_name(vision.file), vision.size_bytes),
        ] {
            let mut file = std::fs::OpenOptions::new();
            let file = file.create(true).truncate(false).write(true).open(path);
            file.expect("abrir").set_len(size).expect("medir");
        }
        Self { dir, exe, model }
    }

    /// Lo que se le dice al motor de las imágenes. `free_gb`: lo que queda en la tarjeta.
    fn told(&self, own: bool, chosen: Value, free_gb: f64, wanted: bool) -> Vec<String> {
        let model = self.model.to_string_lossy().into_owned();
        let mut draft = profile((self.exe.clone(), model), free_port());
        draft.id = "llama_a".to_string();
        draft.tuning = serde_json::from_value(chosen).expect("ajustes");
        let mut plan = plan_for(draft, own).expect("plan");
        plan.look_with(None, wanted);
        let facts = SystemFacts {
            ram_available_bytes: Some(20_000_000_000),
            gpus: vec![GpuFacts {
                memory_free_bytes: Some((free_gb * 1e9) as u64),
                ..card(GpuVendor::Nvidia, 0)
            }],
            nvidia_detection_conclusive: true,
            ..crate::engines::system_facts::current()
        };
        plan.fit(&facts).expect("cabe");
        let before = plan.options.args.len();
        assert!(!plan.options.args.iter().any(|arg| arg == VISION_OPTION));
        plan.open_eyes();
        plan.options.args.split_off(before)
    }
}

#[test]
fn carga_lo_que_le_hace_ver_si_cabe_con_el_modelo_o_si_hay_una_imagen_esperando() {
    let own = Seeing::new("llama-ver", "Ornith-1.5-9B-Q4_K_M");
    let file = own.model.with_file_name("mmproj-Ornith-1.5-9B-BF16.gguf");
    let sight = vec![
        VISION_OPTION.to_string(),
        file.to_string_lossy().into_owned(),
    ];
    let context = json!({ "maxContext": 32_768 });
    // Una tarjeta de 12 GB, y una de 8.
    assert_eq!(own.told(true, context.clone(), 11.5, false), sight);
    assert!(own.told(true, context.clone(), 7.5, false).is_empty());
    assert_eq!(own.told(true, context.clone(), 7.5, true), sight);
    // Con el contexto que decida el motor, o repartido a mano, no se sabe si cabe.
    assert!(own.told(true, json!({}), 11.5, false).is_empty());
    let split = json!({ "maxContext": 32_768, "gpuLayers": 20 });
    assert!(own.told(true, split.clone(), 11.5, false).is_empty());
    assert_eq!(own.told(true, split, 11.5, true), sight);
    // Un motor ajeno puede no conocer la opción.
    assert!(own.told(false, context.clone(), 11.5, true).is_empty());
    // A medias, no.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .and_then(|file| file.set_len(1_000))
        .expect("cortar");
    assert!(own.told(true, context, 11.5, true).is_empty());
    drop(own.dir);
}

#[test]
fn se_sabe_que_modelos_ven_y_a_cual_le_falta_el_archivo() {
    let own = Seeing::new("llama-ven", "Ornith-1.5-9B-Q4_K_M");
    let model = own.model.to_string_lossy().into_owned();
    let mut draft = profile((own.exe.clone(), model), free_port());
    draft.id = "llama_ornith".to_string();
    let seen = |own| vision::of_profile(&draft, own, None);
    let ready = seen(true).expect("ve");
    // Con otro motor no se sabe si puede.
    assert_eq!(seen(false), None);
    std::fs::remove_file(own.model.with_file_name("mmproj-Ornith-1.5-9B-BF16.gguf"))
        .expect("quitar");
    let missing = seen(true).expect("ve, si se baja");
    assert!(ready.ready && !missing.ready);
    assert_eq!(
        (ready.model_name.as_str(), ready.small_print),
        ("Ornith 1.5 9B", true)
    );
    crate::engines::golden::assert_golden("llama_vision_profiles", &[ready, missing]);
    // El de las pruebas de siempre no está en la tabla.
    let mut other = profile(files(&own.dir), free_port());
    other.id = "llama_otro".to_string();
    assert_eq!(vision::of_profile(&other, true, None), None);
}

#[test]
fn a_gemma_se_le_pide_que_mire_con_mas_detalle() {
    let own = Seeing::new("llama-ver-gemma", "gemma-4-E4B-it-Q4_0");
    let told = own.told(true, json!({ "maxContext": 32_768 }), 7.5, false);
    assert_eq!(told[0], VISION_OPTION);
    let detail = ["--image-min-tokens", "1120", "--image-max-tokens", "1120"];
    assert_eq!(told[2..], detail);
    drop(own.dir);
}
