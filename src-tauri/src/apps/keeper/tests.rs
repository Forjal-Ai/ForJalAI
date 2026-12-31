//! Pruebas de quien arranca y cierra las aplicaciones, con procesos de verdad: el propio
//! binario de pruebas haciendo de aplicación (`apps::fake`).

use serde_json::json;

use super::*;
use crate::apps::cage::Access;
use crate::apps::fake::{ENTRY, Fake, Talks};
use crate::apps::testing::{TestCage, caged, copy_of_this_program, minimal_env};
use crate::processes::native_tests::{tree_guard, wait_pid_gone};
use crate::projects::disk::tests::TempDir;

const NEVER: AtomicBool = AtomicBool::new(false);

fn keeper() -> Keeper {
    Keeper::with_limits(Limits {
        start: Duration::from_secs(20),
        list: Duration::from_secs(5),
        call: Duration::from_millis(900),
        idle: Duration::from_secs(60),
        look: Duration::from_secs(60),
        look_soon: Duration::from_millis(600),
    })
}

fn plan(id: &str, fake: &Fake) -> Plan {
    let program = std::env::current_exe().expect("current_exe");
    let what = serde_json::to_string(fake).expect("encargo");
    Plan {
        id: id.to_string(),
        folder: program.parent().expect("carpeta").to_path_buf(),
        program,
        args: ["--ignored", "--exact", "--nocapture", ENTRY, &what]
            .map(str::to_string)
            .to_vec(),
        env: minimal_env(),
        confinement: Confinement::default(),
        era: None,
        secrets: Vec::new(),
        still: Arc::new(|| true),
    }
}

/// Lo que miró el usuario de esa herramienta.
fn seen(keeper: &Keeper, plan: &Plan, tool: &str) -> String {
    let (tools, _) = keeper.look(plan, &NEVER).expect("arranca");
    let tool = tools.iter().find(|known| known.name == tool);
    tool.expect("la herramienta").fingerprint()
}

fn call(keeper: &Keeper, plan: &Plan, tool: &str) -> Result<String, Trouble> {
    let seen = seen(keeper, plan, tool);
    keeper
        .call(plan, tool, &seen, &json!({ "texto": "hola" }), &NEVER)
        .map(|answer| answer.text)
}

/// Los procesos de la que está en marcha.
fn pids(keeper: &Keeper, id: &str) -> Vec<u32> {
    let live = Arc::clone(&locked(&keeper.0.state).open[id].live);
    live.process.job_process_ids().expect("procesos")
}

fn is_open(keeper: &Keeper, id: &str) -> bool {
    keeper.open().iter().any(|open| open.id == id)
}

/// Espera a que pase algo, con un máximo.
fn soon(what: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        if what() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

#[test]
fn arranca_con_la_primera_llamada_y_no_deja_procesos_al_cerrar() {
    let _guard = tree_guard();
    let keeper = keeper();
    let plan = plan("eco", &Fake::default());
    assert!(keeper.open().is_empty());
    assert_eq!(call(&keeper, &plan, "eco").unwrap(), "eco: hola");
    let first = pids(&keeper, "eco");
    assert_eq!(call(&keeper, &plan, "eco").unwrap(), "eco: hola");
    assert_eq!(pids(&keeper, "eco"), first, "es la misma");
    let open = keeper.open();
    assert!(
        open.len() == 1 && open[0].ram_bytes > 1024 * 1024,
        "{open:?}"
    );

    let started = Instant::now();
    keeper.close("eco");
    assert!(started.elapsed() < GOODBYE, "acaba por las buenas");
    assert!(keeper.open().is_empty());
    for pid in first {
        assert!(wait_pid_gone(pid, Duration::from_secs(5)));
    }
}

#[test]
fn una_herramienta_que_ha_cambiado_no_se_llama() {
    let keeper = keeper();
    let before = plan("eco", &Fake::default());
    let seen = seen(&keeper, &before, "eco");
    keeper.close("eco");
    let after = plan(
        "eco",
        &Fake {
            changed: true,
            ..Fake::default()
        },
    );
    let call = |tool: &str| keeper.call(&after, tool, &seen, &json!({}), &NEVER);
    assert_eq!(call("eco"), Err(Trouble::Changed));
    // Y una que ya no está, tampoco.
    assert_eq!(call("otra"), Err(Trouble::Changed));
}

#[test]
fn la_que_calla_se_cierra_y_la_siguiente_llamada_la_arranca() {
    let keeper = keeper();
    let plan = plan("eco", &Fake::default());
    for (tool, fault) in [
        ("silencio", Fault::Silent),
        ("gasta", Fault::Silent),
        ("sinfin", Fault::TooLong),
        ("muere", Fault::Died),
    ] {
        assert_eq!(
            call(&keeper, &plan, tool),
            Err(Trouble::Fault(fault)),
            "{tool}"
        );
        assert!(!is_open(&keeper, "eco"), "{tool}");
        assert_eq!(call(&keeper, &plan, "eco").unwrap(), "eco: hola", "{tool}");
    }
}

#[test]
fn si_no_hace_caso_a_detener_se_cierra_y_si_lo_hace_no() {
    let keeper = Arc::new(keeper());
    let stopped = |tool: &'static str, id: &str| {
        let plan = plan(id, &Fake::default());
        let seen = seen(&keeper, &plan, tool);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            stop.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let answer = keeper.call(&plan, tool, &seen, &json!({}), &cancel);
        assert_eq!(answer, Err(Trouble::Fault(Fault::Cancelled)));
        assert!(started.elapsed() < Duration::from_millis(800));
        plan
    };
    let busy = stopped("gasta", "gasta");
    let good = stopped("lento", "lento");
    assert!(soon(|| !is_open(&keeper, "gasta")), "sigue gastando");
    assert!(
        keeper
            .log("gasta")
            .iter()
            .any(|line| line.contains("gastaba procesador")),
        "{:?}",
        keeper.log("gasta")
    );
    assert!(is_open(&keeper, "lento"));
    assert_eq!(call(&keeper, &good, "eco").unwrap(), "eco: hola");
    assert_eq!(call(&keeper, &busy, "eco").unwrap(), "eco: hola");
}

#[test]
fn se_cierra_sola_si_no_se_usa_y_entonces_no_queda_nada_mirando() {
    let keeper = Keeper::with_limits(Limits {
        idle: Duration::from_millis(500),
        ..Limits::default()
    });
    let plan = plan("eco", &Fake::default());
    call(&keeper, &plan, "eco").unwrap();
    assert!(is_open(&keeper, "eco"));
    assert!(soon(|| !is_open(&keeper, "eco")));
    assert!(soon(|| !locked(&keeper.0.state).watching));
    // Y vuelve a arrancar, y a cerrarse.
    call(&keeper, &plan, "eco").unwrap();
    assert!(soon(|| !is_open(&keeper, "eco")));
}

#[test]
fn con_el_interruptor_apagado_no_arranca_ninguna() {
    let keeper = Arc::new(keeper());
    let plan = plan("eco", &Fake::default());
    call(&keeper, &plan, "eco").unwrap();
    keeper.switch(false);
    assert!(keeper.open().is_empty());
    assert_eq!(keeper.look(&plan, &NEVER), Err(Trouble::Off));
    // Ni se intenta: con una que no existe se dice lo mismo.
    let missing = Plan {
        program: plan.folder.join("no-existe.exe"),
        ..plan.clone()
    };
    assert_eq!(keeper.look(&missing, &NEVER), Err(Trouble::Off));
    keeper.switch(true);
    assert_eq!(call(&keeper, &plan, "eco").unwrap(), "eco: hola");

    // Apagarlo a mitad de una llamada la corta en el acto.
    let seen = seen(&keeper, &plan, "gasta");
    let off = Arc::clone(&keeper);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        off.switch(false);
    });
    let started = Instant::now();
    let answer = keeper.call(&plan, "gasta", &seen, &json!({}), &NEVER);
    assert_eq!(answer, Err(Trouble::Off));
    assert!(started.elapsed() < Duration::from_millis(800));
}

/// Una que no contesta al saludo tendría un minuto entero para leer lo que se le ha quitado.
#[test]
fn cerrarla_o_apagarlas_corta_tambien_a_la_que_esta_arrancando() {
    let steps: [fn(&Keeper); 2] = [|keeper| keeper.close("muda"), |keeper| keeper.switch(false)];
    for step in steps {
        let keeper = Arc::new(keeper());
        let same = Arc::new(AtomicBool::new(true));
        let mut plan = plan("muda", &Fake::talking(Talks::Dead));
        let now = Arc::clone(&same);
        plan.still = Arc::new(move || now.load(Ordering::Relaxed));
        let other = Arc::clone(&keeper);
        let started = Instant::now();
        let starting = std::thread::spawn(move || other.look(&plan, &NEVER));
        assert!(soon(|| locked(&keeper.0.state).born.is_some()));
        same.store(false, Ordering::Relaxed);
        step(&keeper);
        let end = starting.join().unwrap();
        assert!(matches!(end, Err(Trouble::Stale | Trouble::Off)), "{end:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}

#[test]
fn si_el_usuario_la_cambia_mientras_arranca_se_cierra() {
    let keeper = keeper();
    let mut plan = plan("eco", &Fake::default());
    let same = Arc::new(AtomicBool::new(false));
    let now = Arc::clone(&same);
    plan.still = Arc::new(move || now.load(Ordering::Relaxed));
    assert_eq!(keeper.look(&plan, &NEVER), Err(Trouble::Stale));
    assert!(keeper.open().is_empty());
    // También la que ya estaba en marcha.
    same.store(true, Ordering::Relaxed);
    let seen = seen(&keeper, &plan, "eco");
    same.store(false, Ordering::Relaxed);
    let answer = keeper.call(&plan, "eco", &seen, &json!({}), &NEVER);
    assert_eq!(answer, Err(Trouble::Stale));
    assert!(keeper.open().is_empty());
}

#[test]
fn a_la_que_se_muere_al_preguntarle_se_le_saluda_a_la_antigua() {
    let keeper = keeper();
    let plan = plan("vieja", &Fake::talking(Talks::OldAndTouchy));
    let (tools, era) = keeper.look(&plan, &NEVER).unwrap();
    assert!(era == Era::Legacy && !tools.is_empty());
}

#[test]
fn si_no_arranca_se_dice_por_que() {
    let keeper = keeper();
    let mut missing = plan("no", &Fake::default());
    missing.program = missing.folder.join("no-existe.exe");
    assert_eq!(
        keeper.look(&missing, &NEVER),
        Err(Trouble::NotStarted(ProcessError::ExecutableNotFound))
    );
    let mut dead = plan("muda", &Fake::talking(Talks::Dead));
    dead.era = Some(Era::Modern);
    let keeper = Keeper::with_limits(Limits {
        start: Duration::from_millis(1_500),
        ..Limits::default()
    });
    assert_eq!(
        keeper.look(&dead, &NEVER),
        Err(Trouble::Fault(Fault::Silent))
    );
    assert!(keeper.open().is_empty());
}

#[test]
fn su_registro_no_lleva_claves() {
    let keeper = keeper();
    let mut plan = plan("eco", &Fake::default());
    plan.secrets = vec!["arrancando".to_string()];
    call(&keeper, &plan, "eco").unwrap();
    assert!(soon(|| !keeper.log("eco").is_empty()));
    let log = keeper.log("eco").join("\n");
    assert!(log.contains("[clave tapada] con token="), "{log}");
    assert!(!log.contains("secreto"), "{log}");
    keeper.forget_log("eco");
    assert!(keeper.log("eco").is_empty());
}

#[test]
fn encerrada_funciona_igual_y_no_ve_nada_mas() {
    let dir = TempDir::new("encerrada");
    dir.write("programa/leeme.txt", "");
    let program = copy_of_this_program(&dir.0.join("programa"));
    let test = TestCage::new("encerrada");
    let mut plan = plan("eco", &Fake::talking(Talks::Old));
    plan.folder = dir.0.join("programa");
    plan.program = program;
    plan.confinement = caged(&test.cage, false, &[(&plan.folder, Access::Read)]);
    plan.confinement.memory_bytes = Some(256 * 1024 * 1024);
    let keeper = keeper();
    assert_eq!(call(&keeper, &plan, "eco").unwrap(), "eco: hola");
    assert_eq!(
        call(&keeper, &plan, "silencio"),
        Err(Trouble::Fault(Fault::Silent))
    );
    keeper.close_all();
}

#[test]
fn las_claves_se_tapan_de_mas_larga_a_mas_corta() {
    let secrets = ["abcdef".to_string(), "abc".to_string(), String::new()];
    assert_eq!(
        hide("x abcdef y abc z", &secrets),
        "x [clave tapada] y [clave tapada] z"
    );
}
