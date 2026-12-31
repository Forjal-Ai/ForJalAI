use super::*;
use crate::projects::disk::tests::TempDir;
use crate::runs::run::Programs;
use crate::runs::testing::{Lab, NEVER};

#[test]
fn solo_vale_lo_que_viene_del_registro() {
    let dir = TempDir::new("instala-registro");
    let check = |packages: Value| {
        let listed = serde_json::json!({ "packages": packages }).to_string();
        from_the_registry(&listed, &dir.0)
    };
    let from = |url: &str| serde_json::json!({ "node_modules/a": { "resolved": url } });
    assert!(check(from("https://registry.npmjs.org/a/-/a-1.0.0.tgz")));
    for url in [
        "https://registry.npmjs.org.ejemplo.com/a.tgz",
        "https://ejemplo.com/a.tgz",
        "git+ssh://git@github.com/a/b.git#1",
        "file:../fuera",
    ] {
        assert!(!check(from(url)), "{url}");
    }
    assert!(!check(serde_json::json!({ "node_modules/a": {} })));
    // Lo que viene dentro de otro, y las partes del propio proyecto.
    assert!(check(serde_json::json!({
        "node_modules/a/node_modules/b": { "inBundle": true },
        "partes/una": { "version": "1.0.0" },
        "node_modules/una": { "resolved": "partes/una", "link": true },
    })));
    assert!(!check(
        serde_json::json!({ "node_modules/x": { "resolved": "../fuera", "link": true } })
    ));
    // Sin apuntar nada, solo si no hay nada.
    assert!(from_the_registry("", &dir.0));
    assert!(from_the_registry("", &dir.0.join("no está")));
    std::fs::create_dir(dir.0.join("a")).expect("crear");
    assert!(!from_the_registry("", &dir.0) && !from_the_registry("{", &dir.0));
}

#[test]
fn dice_los_que_no_van_a_funcionar_sin_su_instalador() {
    let listed = serde_json::json!({ "packages": {
        "node_modules/better-sqlite3": { "hasInstallScript": true },
        "node_modules/x/node_modules/@scope/uno": { "hasInstallScript": true },
        "node_modules/esbuild": { "hasInstallScript": true },
        "node_modules/ms": {},
    }});
    assert_eq!(
        with_scripts(&listed.to_string()),
        ["@scope/uno", "better-sqlite3"]
    );
    assert_eq!(with_scripts(""), Vec::<String>::new());
}

#[test]
fn avisa_de_los_que_van_muy_atras() {
    let said = r#"npm warn algo
        {"chalk":{"current":"4.1.2","latest":"5.6.0"},"ms":{"current":"2.1.3","latest":"2.2.0"},
        "a":[{"current":"1.0.0","latest":"3.0.0"}],"b":{"latest":"9.0.0"}}"#;
    let mut found = far_behind(said);
    found.sort();
    let one = |name: &str, now: &str, last: &str| (name.into(), now.into(), last.into());
    assert_eq!(
        found,
        [one("a", "1.0.0", "3.0.0"), one("chalk", "4.1.2", "5.6.0")]
    );
    assert_eq!(far_behind("{}"), []);
    assert_eq!(far_behind("nada"), []);
}

#[test]
fn explica_por_que_no_ha_podido() {
    let said = |code: &str| {
        format!(
            "npm error code {code}\nnpm error algo de verdad\nnpm error\n\
             npm error A complete log of this run can be found in: .\n"
        )
    };
    for (code, words) in [
        ("E404", "no existe en el registro"),
        ("ETARGET", "tres días"),
        ("ERESOLVE", "no se llevan bien"),
        ("EPERM", "npm no ha podido"),
    ] {
        let why = why(&said(code));
        assert!(
            why.contains(words) && why.ends_with("\nalgo de verdad"),
            "{why}"
        );
        assert!(why.contains("No se ha instalado nada"), "{why}");
    }
    let why = why(&said("ENOTFOUND"));
    assert!(
        why.starts_with("no hay conexión") && !why.contains("algo"),
        "{why}"
    );
    assert_eq!(said_text(&said("EAI_AGAIN")).code, "packages.error.offline");
    assert_eq!(said_text(&said("E404")).code, "packages.error.failed");
}

#[test]
fn las_fechas_son_las_del_calendario() {
    for (day, date) in [
        (0, "1970-01-01"),
        (59, "1970-03-01"),
        (11_016, "2000-02-29"),
        (11_017, "2000-03-01"),
        (19_782, "2024-02-29"),
        (20_808, "2026-12-21"),
        (20_818, "2026-12-31"),
        (20_819, "2027-01-01"),
    ] {
        assert_eq!(date_of(day), date);
    }
}

#[test]
fn a_npm_se_le_pide_lo_justo() {
    let packages = vec!["react".to_string(), "@types/node@24".to_string()];
    let words = |what: What| {
        let mut words = words_for(&what);
        let last = words.pop().expect("la fecha");
        assert!(last.starts_with("--before=20"), "{last}");
        words.join(" ")
    };
    let dev = |dev| What::Add {
        packages: packages.clone(),
        dev,
    };
    assert_eq!(words(What::Declared), "install");
    assert_eq!(words(dev(false)), "install react @types/node@24");
    assert_eq!(words(dev(true)), "install react @types/node@24 --save-dev");
    let remove = What::Remove {
        packages: packages.clone(),
    };
    assert_eq!(words(remove), "uninstall react @types/node");
}

/// Los programas que traen algunos paquetes para instalarse son por donde entra casi todo lo
/// malicioso: no se ejecutan. Y solo del registro oficial, sin los ajustes del usuario.
#[test]
fn a_npm_no_se_le_deja_ejecutar_nada_ni_salirse_del_registro() {
    let words = words_for(&What::Add {
        packages: vec!["dayjs".into()],
        dev: false,
    });
    let args = arguments(
        Path::new("npm-cli.js"),
        words,
        Path::new("cache"),
        Path::new("casa"),
    );
    let place = |word: &str| args.iter().position(|arg| arg == word);
    let package = place("dayjs").expect("el paquete");
    for rule in [
        "--ignore-scripts",
        "--allow-git=none",
        "--allow-remote=none",
        "--allow-file=none",
        "--allow-directory=none",
        "--registry=https://registry.npmjs.org/",
    ] {
        // Detrás: si algo dijera lo contrario antes, manda lo último.
        assert!(place(rule).is_some_and(|at| at > package), "{rule}");
    }
    for settings in ["--userconfig=casa", "--globalconfig=casa"] {
        assert!(args.iter().any(|arg| arg.starts_with(settings)));
    }
}

#[test]
fn sabe_los_que_le_faltan_al_usuario() {
    let package = r#"{"dependencies":{"uno":"1","@s/dos":"2"},"devDependencies":{"tres":"3"}}"#;
    let lab = Lab::with(
        "instala-faltan",
        &[
            ("package.json", package),
            ("node_modules/@s/dos/index.js", "x"),
        ],
    );
    let missing = vec!["uno".to_string(), "tres".to_string()];
    assert_eq!(asked(&lab.draft), Asked { asked: 3, missing });
    assert_eq!(asked(&Lab::new("instala-nada").draft), Asked::default());
    let none = Lab::with("instala-ninguno", &[("package.json", "{}")]);
    assert_eq!(asked(&none.draft), Asked::default());
}

/// Con el Node de este equipo y el registro de verdad: pide permiso aparte, instala en la
/// copia, se usa ahí y llega a la carpeta cuando el usuario acepta el cambio.
#[test]
#[ignore = "manual: necesita Node instalado e Internet"]
fn con_npm_de_verdad() {
    let mut lab = Lab::with(
        "instala-npm",
        &[("package.json", "{\n  \"name\": \"x\"\n}\n")],
    );
    lab.runner.homes.program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    lab.runner.programs = Programs::find(&lab.runner.homes, None);
    let install = |lab: &Lab, command: &str| {
        let done = lab.run(command);
        eprintln!("{command}\n{}\n", done.text);
        done
    };
    let done = install(&lab, "npm install is-odd chalk@4");
    assert!(
        done.text.starts_with("Instalado: is-odd 3."),
        "{}",
        done.text
    );
    assert!(
        done.text
            .contains("De chalk hay una versión mucho más nueva"),
        "{}",
        done.text
    );
    assert_eq!(done.end.total, Some(crate::runs::run::INSTALLED));
    assert_eq!(done.changes.len(), 1);
    assert_eq!(done.changes[0].path, "package.json");
    assert_eq!(lab.read("node_modules/is-odd/index.js"), None);
    // Se usa en la copia, también lo que trae consigo.
    let use_it = "node -e \"console.log(require('is-odd')(3), require('is-number')('a'))\"";
    let done = install(&lab, use_it);
    assert!(done.text.contains("\ntrue false\n"), "{}", done.text);
    // El usuario lo acepta.
    let accepted = lab
        .draft
        .text(&RelPath::parse("package.json").unwrap(), &NEVER)
        .unwrap();
    assert!(accepted.contains("\"is-odd\": \"^3."), "{accepted}");
    lab.write("package.json", &accepted);
    let project = lab.draft.root().unwrap();
    let progress = Progress::default();
    let done = deliver(&lab.runner.homes, "p", project, &progress, &NEVER);
    assert_eq!(done, Ok(true));
    assert!(lab.read("node_modules/is-odd/index.js").is_some());
    assert!(
        lab.read("package-lock.json")
            .is_some_and(|lock| lock.contains("is-number"))
    );
    // Lo que no existe, y lo que ya está.
    let done = install(&lab, "npm install forjal-este-paquete-no-existe-1225");
    assert!(
        done.text.contains("no existe en el registro"),
        "{}",
        done.text
    );
    assert_eq!(done.end.error, Some("notInstalled"));
    let done = install(&lab, "npm install");
    assert!(
        done.changes.is_empty() && done.text.contains("is-odd 3."),
        "{}",
        done.text
    );
    let done = install(&lab, "npm uninstall chalk");
    assert_eq!(done.changes.len(), 1, "{}", done.text);
    // Y con el botón, sin ninguna propuesta por medio.
    lab.open(&lab.project());
    std::fs::remove_dir_all(lab.project().join("node_modules")).expect("quitar");
    assert_eq!(by_hand(&lab.runner, &lab.draft, &NEVER), Ok(()));
    assert!(lab.read("node_modules/is-odd/index.js").is_some());
    assert!(lab.is_clean());
}
