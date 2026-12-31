//! Pruebas de qué versión usa cada modelo. Ninguna arranca un motor: lo imita [`Script`].

use std::cell::RefCell;
use std::collections::VecDeque;

use super::*;
use crate::engines::golden::assert_golden;
use crate::engines::install::{RECEIPT_FILE_NAME, StoredReceipt};
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, current};
use crate::engines::tuning::Tuning;
use crate::processes::native_tests::TestDir;

struct Desk {
    dir: TestDir,
    store: LlamaProfileStore,
    versions: Versions,
}

impl Desk {
    fn new(tag: &str) -> Self {
        let dir = TestDir::new(tag);
        Self {
            store: LlamaProfileStore::new(dir.path().join("llama-profiles")),
            versions: Versions::new(dir.path().join(FILE_NAME)),
            dir,
        }
    }

    /// Instala esa versión, con el motor para esas tarjetas.
    fn install(&self, version: &str, library: &str) -> PathBuf {
        let dir = self.dir.path().join("engines/llama-cpp").join(version);
        std::fs::create_dir_all(&dir).expect("crear");
        for file in ["llama-server.exe", "ggml-base.dll", library] {
            std::fs::write(dir.join(file), b"123").expect("escribir");
        }
        let receipt = StoredReceipt {
            schema_version: 1,
            engine_id: ENGINE_ID.into(),
            version: version.into(),
            installation_id: format!("app-llama-cpp-{}", version.replace('.', "-")),
            install_dir: dir.to_string_lossy().into_owned(),
            entrypoint: "llama-server.exe".into(),
            source_owner: "ggml-org".into(),
            source_repo: "llama.cpp".into(),
            release_id: 1,
            release_tag: "b1".into(),
            asset_id: 1,
            asset_name: "llama-b1-bin-win-cpu-x64.zip".into(),
            digest: format!("sha256:{}", "0".repeat(64)),
            size_bytes: 1,
            companions: Vec::new(),
            installed_at_ms: 1,
        };
        let bytes = serde_json::to_vec(&receipt).expect("recibo");
        std::fs::write(dir.join(RECEIPT_FILE_NAME), bytes).expect("escribir");
        dir.join("llama-server.exe")
    }

    fn installed(&self) -> Vec<Installed> {
        installed(&self.dir.path().join("engines"))
    }

    fn save(&self, id: &str, name: &str, exe: &Path) -> LlamaProfile {
        let profile = LlamaProfile {
            id: id.to_string(),
            name: name.to_string(),
            exe_path: exe.to_string_lossy().into_owned(),
            model_path: "D:\\modelos\\a.gguf".to_string(),
            port: 8097,
            tuning: Tuning::new(),
        };
        self.store.create(&profile).expect("guardar").profile
    }

    fn saved(&self, id: &str) -> LlamaProfile {
        self.store.get(id).expect("leer").profile
    }

    fn to_try(&self, profile: &LlamaProfile, facts: Option<&SystemFacts>) -> Option<String> {
        let installed = self.installed();
        let stays = self.versions.all();
        to_try(profile, &installed, &stays, facts).map(|one| one.version.clone())
    }

    fn describe(&self) -> LlamaVersionsDto {
        let profiles = self.store.list().expect("listar");
        describe(&self.installed(), &profiles, &self.versions.all(), None)
    }

    /// Lo que se dice de ese modelo: su versión, qué pasa con la más nueva y si es noticia.
    fn told(&self, id: &str) -> (String, Option<NewerState>, bool) {
        let all = self.describe().models;
        let one = all.into_iter().find(|model| model.profile_id == id);
        let one = one.expect("está");
        (one.version, one.newer, one.news)
    }
}

const CPU: &str = "ggml-cpu.dll";

/// Dos versiones instaladas y un modelo con la vieja.
fn two_versions(tag: &str) -> (Desk, LlamaProfile, Installed) {
    let desk = Desk::new(tag);
    let old = desk.install("1.2.0", CPU);
    desk.install("1.3.0", CPU);
    let profile = desk.save("llama_a", "llama.cpp 1.2.0 · Gemma 4", &old);
    let newest = desk.installed().remove(0);
    (desk, profile, newest)
}

/// Arranca lo que se le dice, y apunta lo que se le pide.
#[derive(Default)]
struct Script {
    /// Para cada arranque, en qué queda, o el código con que se rechaza.
    plan: RefCell<VecDeque<Result<Started, &'static str>>>,
    asked: RefCell<Vec<(String, Turn)>>,
    outcomes: RefCell<Vec<Started>>,
    let_go: RefCell<Vec<u64>>,
}

impl Script {
    fn of(plan: &[Result<Started, &'static str>]) -> Self {
        Self {
            plan: RefCell::new(plan.iter().copied().collect()),
            ..Self::default()
        }
    }

    /// Qué versiones se han arrancado, y en qué turno.
    fn asked(&self) -> Vec<(String, Turn)> {
        self.asked.borrow().clone()
    }
}

impl Starter for Script {
    fn start(&self, profile: &LlamaProfile, turn: Turn) -> Result<u64, SupervisorCommandError> {
        let exe = Path::new(&profile.exe_path);
        let version = exe.parent().and_then(Path::file_name).expect("carpeta");
        let version = version.to_string_lossy().into_owned();
        self.asked.borrow_mut().push((version, turn));
        let next = self.plan.borrow_mut().pop_front();
        let outcome = next.expect("no se esperaba otro arranque");
        let outcome = outcome.map_err(|code| cannot(code, UiText::literal(code)))?;
        self.outcomes.borrow_mut().push(outcome);
        Ok(self.outcomes.borrow().len() as u64)
    }

    fn started(&self, generation: u64) -> Started {
        self.outcomes.borrow()[generation as usize - 1]
    }

    fn no_spare(&self, generation: u64) {
        self.let_go.borrow_mut().push(generation);
    }
}

/// El arranque entero, como lo hace la orden: aceptarlo y ver en qué queda.
fn run(
    desk: &Desk,
    profile: &LlamaProfile,
    newer: &Installed,
    script: &Script,
) -> Result<(), String> {
    let after = begin(script, profile, Some(newer)).map_err(|error| error.code)?;
    follow(script, &desk.versions, &desk.store, profile, newer, after);
    Ok(())
}

fn text(version: &str) -> String {
    version.to_string()
}

#[test]
fn las_instaladas_van_de_la_mas_nueva_a_la_mas_antigua() {
    let desk = Desk::new("versiones-orden");
    for version in ["1.9.0", "1.10.0", "1.2.0"] {
        desk.install(version, CPU);
    }
    let versions = || -> Vec<String> {
        let all = desk.installed().into_iter();
        all.map(|one| one.version).collect()
    };
    assert_eq!(versions(), ["1.10.0", "1.9.0", "1.2.0"]);
    // Una sin su programa no cuenta.
    let broken = desk.dir.path().join("engines/llama-cpp/1.10.0");
    std::fs::remove_file(broken.join("llama-server.exe")).expect("borrar");
    assert_eq!(versions(), ["1.9.0", "1.2.0"]);
}

#[test]
fn se_prueba_con_la_mas_nueva_solo_si_no_es_la_suya() {
    let (desk, old, newest) = two_versions("versiones-probar");
    assert_eq!(desk.to_try(&old, None), Some(text("1.3.0")));
    let new = desk.save("llama_b", "B", &newest.exe);
    assert_eq!(desk.to_try(&new, None), None);
    // Un motor que no ha puesto ForJalAI no se toca.
    let foreign = desk.save("llama_c", "C", Path::new("D:\\llama\\llama-server.exe"));
    assert_eq!(desk.to_try(&foreign, None), None);
}

#[test]
fn no_se_prueba_con_una_que_es_para_otra_tarjeta() {
    let radeon = SystemFacts {
        gpus: vec![GpuFacts {
            index: 0,
            vendor: GpuVendor::Amd,
            name: None,
            memory_kind: GpuMemoryKind::Vram,
            memory_total_bytes: None,
            memory_free_bytes: None,
            compute_capability: None,
            architecture: None,
            driver_version: None,
            cuda_driver_api: None,
            pci_bus: None,
            unknown_reason: None,
        }],
        ..current()
    };
    let with = |old: &str, new: &str| {
        let desk = Desk::new("versiones-tarjeta");
        let exe = desk.install("1.2.0", old);
        desk.install("1.3.0", new);
        let profile = desk.save("llama_a", "A", &exe);
        desk.to_try(&profile, Some(&radeon))
    };
    let (amd, nvidia) = ("ggml-hip.dll", "ggml-cuda.dll");
    assert_eq!(with(amd, nvidia), None);
    assert_eq!(with(nvidia, amd), Some(text("1.3.0")));
    // Si ninguna de las dos la usa, da igual.
    assert_eq!(with(nvidia, nvidia), Some(text("1.3.0")));
}

#[test]
fn si_arranca_con_la_nueva_se_queda_con_ella() {
    let (desk, profile, newest) = two_versions("versiones-pasa");
    let script = Script::of(&[Ok(Started::Ready)]);
    run(&desk, &profile, &newest, &script).expect("aceptado");
    assert_eq!(script.asked(), [(text("1.3.0"), Turn::WithSpare)]);
    let now = desk.saved("llama_a");
    assert_eq!(Path::new(&now.exe_path), newest.exe);
    // El nombre que le puso ForJalAI decía la versión.
    assert_eq!(now.name, "llama.cpp 1.3.0 · Gemma 4");
    assert_eq!(desk.told("llama_a"), (text("1.3.0"), None, false));
    assert_eq!(desk.to_try(&now, None), None);
}

/// Lo que pidió el usuario: que se pasen solos, salvo que alguno choque.
#[test]
fn si_no_arranca_con_la_nueva_sigue_con_la_suya_y_se_apunta() {
    let (desk, profile, newest) = two_versions("versiones-choca");
    let script = Script::of(&[Ok(Started::Failed), Ok(Started::Ready)]);
    run(&desk, &profile, &newest, &script).expect("aceptado");
    let expected = [
        (text("1.3.0"), Turn::WithSpare),
        (text("1.2.0"), Turn::Instead(1)),
    ];
    assert_eq!(script.asked(), expected);
    assert_eq!(desk.saved("llama_a"), profile);
    let failed = Some(NewerState::Failed);
    assert_eq!(desk.told("llama_a"), (text("1.2.0"), failed, true));
    // No se vuelve a probar, y al decirlo una vez basta.
    assert_eq!(desk.to_try(&profile, None), None);
    desk.versions.seen("llama_a");
    assert_eq!(desk.told("llama_a"), (text("1.2.0"), failed, false));

    // Con la siguiente, sí.
    desk.install("1.4.0", CPU);
    assert_eq!(desk.to_try(&profile, None), Some(text("1.4.0")));
    let next = Some(NewerState::Next);
    assert_eq!(desk.told("llama_a"), (text("1.2.0"), next, false));
}

/// Falta memoria, se ha roto el modelo… Con la suya tampoco: no es cosa de la versión.
#[test]
fn si_no_arranca_con_ninguna_no_se_culpa_a_la_nueva() {
    let (desk, profile, newest) = two_versions("versiones-ninguna");
    let script = Script::of(&[Ok(Started::Failed), Ok(Started::Failed)]);
    run(&desk, &profile, &newest, &script).expect("aceptado");
    assert_eq!(desk.saved("llama_a"), profile);
    assert_eq!(desk.to_try(&profile, None), Some(text("1.3.0")));
    assert!(script.let_go.borrow().is_empty());
}

/// El fallo de la nueva no se ve hasta que se decide: si la suya no se puede ni intentar, que se vea.
#[test]
fn si_la_suya_no_se_puede_intentar_se_ve_el_fallo_de_la_nueva() {
    let (desk, profile, newest) = two_versions("versiones-sin-suya");
    let script = Script::of(&[Ok(Started::Failed), Err("insufficientMemory")]);
    run(&desk, &profile, &newest, &script).expect("aceptado");
    assert_eq!(*script.let_go.borrow(), [1]);
    assert_eq!(desk.to_try(&profile, None), Some(text("1.3.0")));
}

/// El usuario lo para, o carga otro modelo, mientras se prueba.
#[test]
fn si_se_para_a_mitad_no_se_decide_nada() {
    let (desk, profile, newest) = two_versions("versiones-parado");
    let script = Script::of(&[Ok(Started::Gone)]);
    run(&desk, &profile, &newest, &script).expect("aceptado");
    assert_eq!(script.asked().len(), 1);
    assert_eq!(desk.saved("llama_a"), profile);
    assert_eq!(desk.to_try(&profile, None), Some(text("1.3.0")));
}

#[test]
fn si_la_nueva_no_se_puede_ni_intentar_arranca_la_suya() {
    for code in ["spawnFailed", "pathsInvalid", "invalidProfile"] {
        let (desk, profile, newest) = two_versions("versiones-rota");
        let script = Script::of(&[Err(code), Ok(Started::Ready)]);
        run(&desk, &profile, &newest, &script).expect("aceptado");
        assert_eq!(script.asked()[1], (text("1.2.0"), Turn::Only), "{code}");
        let failed = Some(NewerState::Failed);
        assert_eq!(desk.told("llama_a"), (text("1.2.0"), failed, true));
    }
    // Lo que no es del motor se dice como siempre, sin intentarlo dos veces.
    for code in ["insufficientMemory", "portOccupied", "alreadyActive"] {
        let (desk, profile, newest) = two_versions("versiones-otra-cosa");
        let script = Script::of(&[Err(code)]);
        assert_eq!(run(&desk, &profile, &newest, &script), Err(text(code)));
        assert_eq!(script.asked().len(), 1);
        assert_eq!(desk.to_try(&profile, None), Some(text("1.3.0")));
    }
}

#[test]
fn sin_version_mas_nueva_arranca_como_siempre() {
    let (_desk, profile, _) = two_versions("versiones-una");
    let script = Script::of(&[Ok(Started::Pending)]);
    let after = begin(&script, &profile, None).expect("aceptado");
    assert_eq!(after, After::Nothing);
    assert_eq!(script.asked(), [(text("1.2.0"), Turn::Only)]);
}

/// Mientras carga, el usuario puede cambiar el perfil, o borrarlo.
#[test]
fn lo_que_cambie_el_usuario_mientras_carga_no_se_pisa() {
    let (desk, profile, newest) = two_versions("versiones-cambia");
    let ready = || Script::of(&[Ok(Started::Ready)]);
    let renamed = LlamaProfile {
        name: "El de casa".to_string(),
        port: 9000,
        ..profile.clone()
    };
    desk.store.update(&renamed).expect("guardar");
    run(&desk, &profile, &newest, &ready()).expect("aceptado");
    let now = desk.saved("llama_a");
    assert_eq!((now.name.as_str(), now.port), ("El de casa", 9000));
    assert_eq!(Path::new(&now.exe_path), newest.exe);

    let mine = LlamaProfile {
        exe_path: "D:\\llama\\llama-server.exe".to_string(),
        ..profile.clone()
    };
    desk.store.update(&mine).expect("guardar");
    run(&desk, &profile, &newest, &ready()).expect("aceptado");
    assert_eq!(desk.saved("llama_a").exe_path, mine.exe_path);

    desk.store.delete("llama_a").expect("borrar");
    run(&desk, &profile, &newest, &ready()).expect("aceptado");
    assert!(desk.store.get("llama_a").is_err());
}

#[test]
fn solo_cambia_el_nombre_que_puso_la_app() {
    let (desk, profile, newest) = two_versions("versiones-nombre");
    let named = |name: &str| {
        let profile = LlamaProfile {
            name: name.to_string(),
            ..profile.clone()
        };
        with_version(profile, &newest).name
    };
    assert_eq!(
        named("llama.cpp 1.2.0 · Qwen · 27B"),
        "llama.cpp 1.3.0 · Qwen · 27B"
    );
    for own in ["Gemma", "llama.cpp · Gemma", "llama.cpp rápido · Gemma"] {
        assert_eq!(named(own), own);
    }
    drop(desk);
}

#[test]
fn el_usuario_elige_y_se_le_hace_caso() {
    let (desk, profile, newest) = two_versions("versiones-elige");
    let choose = |version: &str| {
        let installed = desk.installed();
        choose(&desk.versions, &desk.store, &installed, "llama_a", version)
            .map_err(|error| error.code)
    };
    let chosen = Some(NewerState::Chosen);

    // Que se quede donde está, sin probar la nueva. Ya lo sabe: no es noticia.
    choose("1.2.0").expect("elegir");
    assert_eq!(desk.told("llama_a"), (text("1.2.0"), chosen, false));
    assert_eq!(desk.to_try(&profile, None), None);
    // Que se pruebe otra vez: hasta que arranque, sigue con la suya.
    choose("1.3.0").expect("elegir");
    let next = Some(NewerState::Next);
    assert_eq!(desk.told("llama_a"), (text("1.2.0"), next, false));

    // Volver a la de antes cuando ya ha pasado a la nueva.
    run(&desk, &profile, &newest, &Script::of(&[Ok(Started::Ready)])).expect("aceptado");
    choose("1.2.0").expect("elegir");
    assert_eq!(desk.saved("llama_a"), profile);
    assert_eq!(desk.told("llama_a"), (text("1.2.0"), chosen, false));

    assert_eq!(choose("9.9.9"), Err(text("versionGone")));
}

/// En Avanzado se puede escribir a mano el programa de un perfil.
#[test]
fn una_version_puesta_a_mano_tambien_es_una_eleccion() {
    let (desk, old, newest) = two_versions("versiones-mano");
    let installed = desk.installed();
    desk.versions.picked(&old, &installed);
    assert_eq!(desk.to_try(&old, None), None);
    let new = LlamaProfile {
        exe_path: newest.exe.to_string_lossy().into_owned(),
        ..old.clone()
    };
    desk.versions.picked(&new, &installed);
    assert!(desk.versions.all().is_empty());
    // Al borrar un perfil se olvida: otro puede llamarse igual.
    desk.versions.picked(&old, &installed);
    desk.versions.forget("llama_a");
    assert_eq!(desk.to_try(&old, None), Some(text("1.3.0")));
}

#[test]
fn si_se_estropea_lo_apuntado_se_empieza_otra_vez() {
    let (desk, profile, _) = two_versions("versiones-roto");
    let file = desk.dir.path().join(FILE_NAME);
    std::fs::write(&file, b"{ roto").expect("escribir");
    assert_eq!(desk.to_try(&profile, None), Some(text("1.3.0")));
    desk.versions.stay("llama_a", "1.3.0", Why::Failed);
    assert_eq!(desk.to_try(&profile, None), None);
    // Uno por perfil: el último.
    desk.versions.stay("llama_a", "1.4.0", Why::Chosen);
    assert_eq!(desk.versions.all().len(), 1);
}

/// La interfaz pregunta en cuanto ve el modelo listo, y puede llegar antes que lo apuntado.
#[test]
fn quien_pregunta_espera_a_que_quede_apuntado_y_no_a_que_cargue() {
    let desk = Desk::new("versiones-carrera");
    let versions = &desk.versions;
    let asked = |starting: bool| {
        let since = Instant::now();
        versions.wait_noted(|| starting);
        since.elapsed()
    };
    let soon = Duration::from_millis(150);
    assert!(asked(false) < soon, "no se sigue ninguno");
    versions.following.store(true, Ordering::SeqCst);
    assert!(asked(true) < soon, "todavía está cargando");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(soon * 2);
            versions.following.store(false, Ordering::SeqCst);
        });
        let waited = asked(false);
        assert!(waited >= soon * 2 && waited < NOTING, "{waited:?}");
    });
}

/// Lo lee `llamaVersions.golden.test.ts`.
#[test]
fn golden_de_las_versiones() {
    let (desk, _, newest) = two_versions("versiones-golden");
    let old = &desk.installed()[1].exe;
    desk.save("llama_b", "B", &newest.exe);
    desk.save("llama_c", "C", old);
    desk.save("llama_d", "D", old);
    desk.save("llama_e", "E", Path::new("D:\\llama\\llama-server.exe"));
    desk.versions.stay("llama_c", "1.3.0", Why::Failed);
    desk.versions.stay("llama_d", "1.3.0", Why::Chosen);
    let mut told = desk.describe();
    // Lo que ocupan de verdad cambia con el recibo.
    for one in &mut told.installed {
        assert!(one.bytes > 9);
        one.bytes = 2_233_000_000;
    }
    assert_golden(
        "llama_versions",
        &serde_json::to_value(&told).expect("serializa"),
    );
}
