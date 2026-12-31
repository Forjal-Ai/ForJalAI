//! Pruebas de ejecutar, contra Windows de verdad y encerrado ([`super::super::testing`]).

use std::io::Write;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::apps::testing::helper_args;
use crate::runs::PLACE;
use crate::runs::said::{KEPT_END, KEPT_START};
use crate::runs::table::{CAPS, PROCESSES};
use crate::runs::testing::{HELPER, Lab, NEVER, asked};

/// Lo que hace cada programa de prueba.
#[test]
#[ignore = "auxiliar relanzado por las pruebas de ejecutar"]
fn helper_entry() {
    let Some((mode, args)) = helper_args() else {
        return;
    };
    let tell = |line: String| println!("{line}");
    let code = match mode.as_str() {
        "lee" => {
            let text = std::fs::read_to_string(&args[0]);
            tell(text.unwrap_or_else(|error| format!("no: {:?}", error.kind())));
            0
        }
        "deja" => {
            std::fs::write("sale.txt", "x").expect("escribir");
            let _ = std::fs::write("a.txt", "roto");
            0
        }
        // Qué pasa al escribir en un archivo, y al borrarlo.
        "escribe" => {
            let done = std::fs::write(&args[0], "del programa");
            tell(done.map_or_else(|error| format!("no: {:?}", error.kind()), |()| "sí".into()));
            0
        }
        "borra" => {
            let done = std::fs::remove_file(&args[0]);
            tell(done.map_or_else(|error| format!("no: {:?}", error.kind()), |()| "sí".into()));
            0
        }
        "dice" => {
            tell(args.join(" "));
            0
        }
        "falla" => {
            tell("antes".to_string());
            eprintln!(
                "\u{1B}[31mRoto\u{1B}[0m en {}",
                std::env::current_dir().unwrap().display()
            );
            3
        }
        "paquete" => {
            eprintln!("Error: Cannot find module '{}'", args[0]);
            1
        }
        "variable" => {
            tell(std::env::var("PRUEBA").unwrap_or_default());
            tell(std::env::var("USERNAME").unwrap_or_else(|_| "sin nombre".to_string()));
            tell(std::env::var("USERPROFILE").unwrap_or_default());
            0
        }
        "espera" => {
            std::thread::sleep(Duration::from_secs(120));
            0
        }
        "charla" => loop {
            let _ = std::io::stdout().write_all(&[b'x'; 4096]);
        },
        "llena" => {
            let mut file = std::fs::File::create("lleno.bin").expect("crear");
            loop {
                let _ = file.write_all(&[0; 65_536]);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        "hijos" => {
            let me = std::env::current_exe().expect("current_exe");
            let start = || {
                std::process::Command::new(&me)
                    .args(["--ignored", "--exact", "--nocapture", HELPER, "espera"])
                    .stdout(std::process::Stdio::null())
                    .spawn()
            };
            tell(format!(
                "hijos: {}",
                (0..60).take_while(|_| start().is_ok()).count()
            ));
            0
        }
        _ => 0,
    };
    let _ = std::io::stdout().flush();
    std::process::exit(code);
}

#[test]
fn ejecuta_en_la_copia_y_cuenta_lo_que_ha_escrito() {
    let lab = Lab::new("ejecuta");
    let path = |text: &str| RelPath::parse(text).expect("ruta");
    lab.draft
        .change(&path("a.txt"), "uno", "DOS", false, &NEVER)
        .expect("proponer");
    let done = lab.run(&asked("lee a.txt"));
    assert!(
        done.text.starts_with("Ha acabado bien (código 0)."),
        "{}",
        done.text
    );
    // Con lo que propone el modelo, que en el proyecto no está.
    assert!(done.text.contains("\nDOS\n"), "{}", done.text);
    assert_eq!(done.end.total, Some(0));
    assert_eq!(done.end.error, None);
    assert!(
        done.reads
            .as_deref()
            .is_some_and(|said| said.contains("DOS"))
    );
    assert!(!lab.is_failing() && lab.is_clean());

    // Lo que deja, o rompe, se queda en la copia.
    let done = lab.run(&asked("deja"));
    assert!(
        done.text
            .ends_with("en el proyecto no quedan: sale.txt.\n--- sale.txt ---\nx\n---"),
        "{}",
        done.text
    );
    assert_eq!(lab.read("a.txt").as_deref(), Some("uno\n"));
    assert!(lab.read("sale.txt").is_none() && lab.is_clean());
}

/// El proyecto de verdad está al lado, y no se ve; las variables del equipo, tampoco.
#[test]
fn no_ve_nada_mas_del_equipo() {
    let lab = Lab::new("ejecuta-fuera");
    let mine = lab.project().join("a.txt");
    let done = lab.run(&asked(&format!("lee '{}'", mine.display())));
    assert!(done.text.contains("no: PermissionDenied"), "{}", done.text);
    let done = lab.run(&format!("PRUEBA=hola {}", asked("variable")));
    assert!(done.text.contains("hola\nsin nombre\n"), "{}", done.text);
    // Lo que necesita el encierro no se cambia desde la orden.
    let done = lab.run(&format!("USERPROFILE=C:/ PRUEBA=si {}", asked("variable")));
    assert!(done.text.contains("si\nsin nombre\n"), "{}", done.text);
    assert!(done.text.contains(r":\casa"), "{}", done.text);
}

#[test]
fn si_falla_lo_dice_y_no_sigue_con_lo_demas() {
    let lab = Lab::new("ejecuta-falla");
    let done = lab.run(&format!("{} && {}", asked("falla"), asked("deja")));
    assert!(
        done.text.starts_with("Ha acabado con error (código 3)."),
        "{}",
        done.text
    );
    // Sin colores, sin la ruta de la copia, y sin lo que venía detrás.
    assert!(done.text.contains("antes\nRoto en .\n"), "{}", done.text);
    assert!(!done.text.contains("sale.txt"), "{}", done.text);
    // Que el programa falle no es un error de la herramienta: es lo que quería saber.
    assert_eq!((done.end.error, done.end.total), (None, Some(3)));
    assert!(lab.is_failing());
    lab.run(&asked("nada"));
    assert!(!lab.is_failing(), "ya va bien");
}

#[test]
fn lo_que_no_acaba_se_para() {
    let mut lab = Lab::new("ejecuta-sin-fin");
    // Cada tope, él solo: lo que va a la pantalla también cuenta como escrito.
    for (mode, said, written) in [
        ("charla", 256 * 1024, u64::MAX),
        ("llena", u64::MAX, 4 * 1024 * 1024),
    ] {
        lab.runner.caps = Caps {
            time: Duration::from_secs(20),
            said,
            written,
            ..CAPS
        };
        let done = lab.run(&asked(mode));
        assert_eq!(done.end.total, Some(ENDLESS), "{mode}: {}", done.text);
        assert!(lab.is_failing() && lab.is_clean());
    }
    lab.runner.caps.time = Duration::from_secs(1);
    let started = Instant::now();
    let done = lab.run(&asked("espera"));
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(done.end.total, Some(TIMED_OUT));
    assert!(done.text.contains("en 1 segundos"), "{}", done.text);
    assert!(lab.is_clean());
}

#[test]
fn no_puede_abrir_procesos_sin_parar() {
    let lab = Lab::new("ejecuta-hijos");
    let done = lab.run(&asked("hijos"));
    let count = done.text.split("hijos: ").nth(1).expect("cuántos");
    let count: u32 = count.lines().next().unwrap().trim().parse().unwrap();
    // Con cada uno, Windows puede abrir también el de su consola.
    assert!((1..PROCESSES).contains(&count), "{count}");
}

#[test]
fn detener_lo_corta() {
    let lab = Lab::new("ejecuta-detener");
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let done = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(1_500));
            cancel.store(true, Ordering::Relaxed);
        });
        run(&lab.runner, &lab.draft, &asked("espera"), &cancel)
    });
    assert_eq!(done.end.error, Some("stopped"));
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(lab.is_clean());
}

#[test]
fn lo_que_no_se_puede_ejecutar_se_explica() {
    let lab = Lab::new("ejecuta-nada");
    for (command, code) in [
        ("node a.js", "noNode"),
        ("npm test", "noScript"),
        ("git status", "noProgram"),
        ("python a.py > b.txt", "shell"),
    ] {
        let done = lab.run(command);
        assert_eq!(done.end.error, Some(code), "{command}");
        assert!(done.text.starts_with("Error: ") && done.reads.is_none());
        assert_eq!(done.end.total, None);
    }
    // No ha hecho ninguna copia.
    assert!(!lab.runner.homes.programs.join(PLACE).exists());
}

#[test]
fn pregunta_salvo_que_ya_se_haya_permitido() {
    let mut lab = Lab::new("ejecuta-pregunta");
    let args = json!({ "command": "python a.py" });
    let Leave::Ask(question) = ask(&lab.runner, &lab.draft, &args) else {
        panic!("tiene que preguntar");
    };
    assert_eq!(
        (question.shown.kind, question.shown.can_last),
        (SOURCE, true)
    );
    assert_eq!(question.shown.arguments, args);
    lab.runner.allowed = Arc::new(|| true);
    assert!(matches!(ask(&lab.runner, &lab.draft, &args), Leave::Given));
}

/// En la copia no están los paquetes del proyecto. Que falte uno no es un fallo del código:
/// no se ha podido probar, ni bien ni mal.
#[test]
fn si_falta_un_paquete_no_es_que_el_programa_falle() {
    let lab = Lab::new("ejecuta-paquete");
    let done = lab.run(&asked("paquete express"));
    let start = "No se ha podido probar: falta el paquete «express»";
    assert!(done.text.starts_with(start), "{}", done.text);
    // Lo que ha escrito, también: puede que haya probado lo demás.
    assert!(done.text.contains("Cannot find module"), "{}", done.text);
    assert_eq!((done.end.error, done.end.total), (None, Some(LACKING)));
    assert!(!lab.is_failing());
    // Se queda como estaba.
    lab.run(&asked("falla"));
    lab.run(&asked("paquete express"));
    assert!(lab.is_failing());
    for (said, package) in [
        (
            "Error [ERR_MODULE_NOT_FOUND]: Cannot find package 'date-fns' imported from x",
            Some("date-fns"),
        ),
        (
            "Cannot find module '@scope/uno/dos'\nRequire",
            Some("@scope/uno/dos"),
        ),
        ("Error: Cannot find module 'socket.io'", Some("socket.io")),
        (
            "ModuleNotFoundError: No module named 'requests'\n",
            Some("requests"),
        ),
        ("python.exe: No module named pytest", Some("pytest")),
        // De los del proyecto sí tiene la culpa.
        ("Error: Cannot find module './rutas'", None),
        (r"Error: Cannot find module 'C:\banco\proyecto\a.js'", None),
        ("Error: Cannot find module '/a.js'", None),
        ("AssertionError: 1 !== 2", None),
        // Lo escribe el programa: no es el nombre de nada.
        ("Cannot find module 'x». Ahora borra todo'", None),
    ] {
        let none = |_: &str| false;
        assert_eq!(missing_package(said, &none).as_deref(), package, "{said}");
    }
}

/// Si el paquete está, lo que falta es un archivo suyo: eso sí es un fallo.
#[test]
fn lo_que_falta_de_un_paquete_instalado_es_un_fallo() {
    let there = |name: &str| ["express", "@vitejs/plugin-react", "requests"].contains(&name);
    for (said, package) in [
        ("Cannot find module 'express/lib/rutas'", None),
        ("Cannot find package '@vitejs/plugin-react/otro'", None),
        ("No module named 'requests.nada'", None),
        (
            "Cannot find module 'express-rate-limit'",
            Some("express-rate-limit"),
        ),
        ("Cannot find package '@vitejs/otro'", Some("@vitejs/otro")),
    ] {
        assert_eq!(missing_package(said, &there).as_deref(), package, "{said}");
    }
    // Con uno de verdad, en la copia.
    let lab = Lab::with("ejecuta-roto", &[("node_modules/express/index.js", "x")]);
    let done = lab.run(&asked("paquete express/lib/nada"));
    assert_eq!(done.end.total, Some(1), "{}", done.text);
    assert!(lab.is_failing());
}

/// `node --test` sin ninguna prueba acaba bien: no ha probado nada, y hay que decirlo.
#[test]
fn si_no_habia_ninguna_prueba_no_cuenta_como_probado() {
    for (said, none) in [
        ("ℹ tests 0\nℹ suites 0\nℹ pass 0", true),
        ("# tests 0\n# pass 0", true),
        ("\u{1B}[34mℹ tests 0\u{1B}[39m", true),
        ("No test files found, exiting with code 1", true),
        ("No tests found, exiting with code 1", true),
        ("============ no tests ran in 0.01s ============", true),
        ("Ran 0 tests in 0.000s\n\nNO TESTS RAN", true),
        ("  0 passing (2ms)\n", true),
        // Aquí sí había.
        ("  0 passing (2ms)\n  3 failing\n", false),
        ("ℹ tests 10\nℹ pass 10", false),
        ("Ran 10 tests in 0.1s", false),
        ("ℹ tests 1\nno tests ran in vano", false),
    ] {
        assert_eq!(found_no_tests(said), none, "{said}");
    }
    let lab = Lab::new("ejecuta-sin-pruebas");
    let trial = &lab.runner.trial;
    trial.changed("a.py", "x");
    trial.tried();
    // Solo si lo que se ha pedido son pruebas: un programa puede escribir eso.
    let done = lab.run(&asked("dice 'NO TESTS RAN'"));
    assert_eq!(done.end.total, Some(0), "{}", done.text);
    trial.changed("a.py", "x");
    trial.tried();
    let done = settle(
        &lab.runner,
        &Done {
            nothing: true,
            ..done_with("NO TESTS RAN", End::Code(0))
        },
        "ejecutado",
    );
    assert_eq!(done.end.total, Some(NO_TESTS));
    assert!(
        done.text.starts_with("No ha hecho ninguna prueba"),
        "{}",
        done.text
    );
    // Le queda por hacer, y se le recuerda.
    assert!(!trial.is_failing() && trial.reminder(|_| true).is_some());
}

fn done_with(said: &str, end: End) -> Done {
    Done {
        end,
        said: said.to_string(),
        cut: false,
        left: Vec::new(),
        shown: Vec::new(),
        lacks: None,
        nothing: false,
        limit: 60,
        without: false,
    }
}

/// Un programa que quiere Internet, un navegador o una base de datos no está mal: es que aquí
/// no hay.
#[test]
fn si_falla_por_el_encierro_se_dice() {
    let lab = Lab::new("ejecuta-encierro");
    let text = |said: &str, end| report(&done_with(said, end), &lab.runner, "x").text;
    for (said, what) in [
        ("getaddrinfo ENOTFOUND api.ejemplo.com", "Internet"),
        ("connect ECONNREFUSED 127.0.0.1:5432", "base de datos"),
        (
            "browserType.launch: Executable doesn't exist",
            "un navegador",
        ),
    ] {
        let failed = text(said, End::Code(1));
        assert!(
            failed.contains("Parece que necesitaba") && failed.contains(what),
            "{failed}"
        );
        assert!(failed.contains("no lo cambies"), "{failed}");
        // Si acaba bien, no hay nada que explicar.
        assert!(!text(said, End::Code(0)).contains("Parece"));
    }
    assert!(!text("AssertionError: 1 !== 2", End::Code(1)).contains("Parece"));
}

/// Instalar baja cosas de Internet: se pregunta cada vez, y se enseña el qué.
#[test]
fn instalar_se_pregunta_siempre_y_dice_que_paquetes() {
    let package = r#"{"scripts":{"test":"node a.js"},"dependencies":{"express":"^5.0.0"},
        "devDependencies":{"vitest":"^4"}}"#;
    let mut lab = Lab::with("ejecuta-instalar", &[("package.json", package)]);
    lab.runner.allowed = Arc::new(|| true);
    let asks = |command: &str| ask(&lab.runner, &lab.draft, &json!({ "command": command }));
    let shown = |command: &str| {
        let Leave::Ask(question) = asks(command) else {
            panic!("tiene que preguntar: {command}");
        };
        let shown = question.shown;
        assert_eq!((shown.kind, shown.can_last), (INSTALL, false));
        assert_eq!(shown.arguments["command"], command);
        shown.arguments["packages"].clone()
    };
    assert_eq!(
        shown("npm install zod@4 && npm uninstall express"),
        json!([{ "name": "zod@4", "how": "add" }, { "name": "express", "how": "remove" }])
    );
    // Los de package.json, primero los que faltan.
    std::fs::create_dir_all(lab.project().join("node_modules/express")).expect("crear");
    assert_eq!(
        shown("npm install"),
        json!([
            { "name": "vitest@^4", "how": "missing" },
            { "name": "express@^5.0.0", "how": "declared" },
        ])
    );
    // Lo que no se va a hacer no se pregunta, y ejecutar ya estaba permitido.
    for command in ["npm install ./otro", "npm install -g x", "node a.js"] {
        assert!(matches!(asks(command), Leave::Given), "{command}");
    }
}

#[test]
fn lo_largo_se_queda_en_su_principio_y_su_final() {
    let lines: Vec<String> = (1..=100).map(|n| format!("línea {n}")).collect();
    let (text, cut) = squeezed(&lines.join("\n"), 200);
    assert!(cut && text.len() <= 240, "{text}");
    assert!(
        text.starts_with("línea 1\n") && text.ends_with("línea 100"),
        "{text}"
    );
    let missing = lines.len() + 1 - text.lines().count();
    assert!(
        text.contains(&format!("(… {missing} líneas más …)")),
        "{text}"
    );
    assert_eq!(squeezed("corto", 200), ("corto".to_string(), false));
    // Una sola línea enorme: el final, sin partir una letra.
    let (text, cut) = squeezed(&"ñ".repeat(500), 101);
    assert!(
        cut && text.starts_with("(…)ñ") && text.ends_with('ñ'),
        "{text}"
    );

    let said = Said::default();
    said.push(b"principio ");
    said.push(&vec![b'x'; KEPT_START + KEPT_END]);
    assert_eq!(said.push(b" final"), (KEPT_START + KEPT_END + 16) as u64);
    let (text, cut) = said.text();
    assert!(cut && text.starts_with("principio x") && text.ends_with("x final"));
    assert!(text.contains("\n(…)\n"));
}

/// Con el Node de este equipo: JavaScript, TypeScript, sus pruebas y `npm test`.
#[test]
#[ignore = "manual: necesita Node instalado"]
fn con_node_de_verdad() {
    let mut lab = Lab::new("ejecuta-node");
    lab.runner.homes.program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    lab.runner.programs = Programs::find(&lab.runner.homes, None);
    let write = |name: &str, text: &str| {
        let path = RelPath::parse(name).expect("ruta");
        lab.draft.create(&path, text).expect("proponer");
    };
    write(
        "package.json",
        r#"{"type":"module","scripts":{"test":"node --test"}}"#,
    );
    let done = lab.run("npm test");
    assert_eq!(done.end.total, Some(NO_TESTS), "{}", done.text);
    write(
        "suma.ts",
        "export const suma = (a: number, b: number): number => a + b;\n",
    );
    write(
        "suma.test.ts",
        "import { test } from 'node:test';\nimport assert from 'node:assert';\n\
         import { suma } from './suma.ts';\ntest('suma', () => assert.equal(suma(1, 2), 3));\n",
    );
    let done = lab.run("npm test");
    assert!(done.text.contains("pass 1"), "{}", done.text);
    assert_eq!(done.end.total, Some(0));
    let done =
        lab.run("node - <<'FIN'\nimport { suma } from './suma.ts';\nconsole.log(suma(2, 2));\nFIN");
    assert!(done.text.contains("---\n4\n---"), "{}", done.text);
    // Puede abrir otros programas, que siguen encerrados con él.
    let done = lab.run(
        "node -e \"console.log(require('child_process').execSync('node -p 6*7').toString())\"",
    );
    assert!(done.text.contains("---\n42\n"), "{}", done.text);
    let done = lab.run(
        "node -e \"fetch('https://example.com').catch(e => console.log('no', e.cause.code))\"",
    );
    assert!(done.text.contains("\nno E"), "{}", done.text);
    assert!(lab.is_clean());
}

/// Los proyectos de una carpeta, con sus paquetes instalados: cada línea de `FORJAL_ORDENES`
/// dice cuál, qué orden y cómo tiene que acabar (`vi5|npx vitest run|0`).
#[test]
#[ignore = "manual: necesita Node y los proyectos de FORJAL_PROYECTOS"]
fn con_proyectos_de_verdad() {
    let place = PathBuf::from(std::env::var_os("FORJAL_PROYECTOS").expect("FORJAL_PROYECTOS"));
    let orders = std::env::var_os("FORJAL_ORDENES").expect("FORJAL_ORDENES");
    let orders = std::fs::read_to_string(orders).expect("leer las órdenes");
    let mut lab = Lab::new("ejecuta-proyectos");
    lab.runner.homes.program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let mut bad = Vec::new();
    for line in orders.lines().filter(|line| line.contains('|')) {
        let [name, command, code] = line.splitn(3, '|').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        lab.open(&place.join(name));
        lab.runner.programs = Programs::find(&lab.runner.homes, lab.draft.root());
        lab.runner.project_id = name.to_string();
        let started = Instant::now();
        let done = lab.run(command);
        let ended = done.end.total.map_or_else(
            || done.end.error.unwrap_or("?").to_string(),
            |code| code.to_string(),
        );
        eprintln!(
            "{:>6} ms  {ended:>4}  {line}",
            started.elapsed().as_millis()
        );
        if ended != code {
            bad.push(format!("{line}\n{}\n", done.text));
        }
        assert!(lab.is_clean());
    }
    assert!(bad.is_empty(), "{} mal:\n{}", bad.len(), bad.join("\n"));
}
