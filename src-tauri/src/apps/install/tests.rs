use std::sync::Mutex;

use super::*;
use crate::apps::cards::Which;
use crate::projects::disk::Places;
use crate::projects::disk::tests::TempDir;

fn homes(dir: &TempDir) -> Homes {
    Homes {
        programs: dir.0.join("apps"),
        program_files: None,
        places: Places::default(),
        private: Vec::new(),
    }
}

#[test]
fn encuentra_el_guion_de_un_paquete_y_no_sale_de_su_carpeta() {
    let dir = TempDir::new("entrada");
    let package = |bin: &str| {
        dir.write(
            "node_modules/@a/b/package.json",
            &format!("{{ \"bin\": {bin} }}"),
        );
    };
    dir.write("node_modules/@a/b/dist/index.js", "");
    dir.write("node_modules/@a/b/otra.js", "");
    dir.write("node_modules/fuera.js", "");
    let entry = |command: Option<&str>| {
        let found = entry_of(&dir.0, "@a/b", command).map_err(|error| error.code)?;
        Ok(found
            .rsplit("@a\\b\\")
            .next()
            .unwrap_or_default()
            .to_string())
    };
    let no = Err("app.error.noProgram");
    package(r#""./dist/index.js""#);
    assert_eq!(entry(None).as_deref(), Ok(r"dist\index.js"));
    assert_eq!(entry(Some("b")).as_deref(), Ok(r"dist\index.js"));
    assert_eq!(entry(Some("c")), no);
    package(r#"{ "z": "otra.js", "b": "dist/index.js" }"#);
    assert_eq!(entry(None).as_deref(), Ok(r"dist\index.js"));
    assert_eq!(entry(Some("z")).as_deref(), Ok("otra.js"));
    package(r#"{ "z": "otra.js" }"#);
    assert_eq!(entry(None).as_deref(), Ok("otra.js"));
    for bin in [
        r#""../../fuera.js""#,
        r#""no.js""#,
        r#""C:/x.js""#,
        r#""\\\\servidor\\compartida\\x.js""#,
        r#""//servidor/compartida/x.js""#,
        r#""\\Users\\Public\\x.js""#,
        r#""dist\\index.js""#,
        "1",
        "{}",
    ] {
        package(bin);
        assert_eq!(entry(None), no, "{bin}");
    }
}

#[test]
fn encuentra_el_programa_por_su_nombre_o_el_unico() {
    let dir = TempDir::new("programa");
    let find = |name: Option<&str>| match program_in(&dir.0, name) {
        Ok(Start::Program { path }) => path.rsplit('\\').next().unwrap_or_default().to_string(),
        other => format!("{other:?}"),
    };
    assert!(find(None).contains("noProgram"));
    dir.write("uno.exe", "");
    dir.write("leeme.txt", "");
    assert_eq!(find(None), "uno.exe");
    assert_eq!(find(Some("otro")), "uno.exe");
    dir.write("Dos.EXE", "");
    assert_eq!(find(Some("dos")), "Dos.EXE");
    assert!(
        find(None).contains("noProgram"),
        "hay dos y no se sabe cuál"
    );
}

#[test]
fn borrar_una_no_toca_las_demas_ni_sigue_enlaces() {
    let dir = TempDir::new("borrar");
    let homes = homes(&dir);
    dir.write("apps/una/node_modules/a.js", "");
    dir.write("apps/otra/b.js", "");
    dir.write("apps/_comun/node-26.15.1/x.txt", "");
    dir.write("mio/c.txt", "");
    crate::projects::disk::tests::junction(&dir.0.join("apps/una/enlace"), &dir.0.join("mio"));
    clear(&homes, "una").unwrap();
    clear(&homes, "una").unwrap();
    assert!(!homes.own("una").exists());
    assert!(dir.0.join("apps/otra/b.js").exists() && dir.0.join("mio/c.txt").exists());
    for bad in ["_comun", "..", ".", "otra\\b.js", "../otra", "C:", ""] {
        assert!(clear(&homes, bad).is_err(), "{bad}");
    }
    assert!(dir.0.join("apps/otra/b.js").exists() && homes.common().exists());
    let mut card = Card::new("otra".into(), "Otra".into(), Origin::Here, 0);
    card.start = Some(Start::Node { entry: None });
    sweep(&homes, &[card]);
    assert!(homes.common().join("node-26.15.1").exists(), "la usa una");
    let (package, version) = ("x".to_string(), "1.0.0".to_string());
    let origin = Origin::Npm { package, version };
    sweep(
        &homes,
        &[Card::new("nueva".into(), "Nueva".into(), origin, 0)],
    );
    assert!(
        homes.common().join("node-26.15.1").exists(),
        "una se está instalando"
    );
    sweep(&homes, &[]);
    assert!(!homes.common().exists());
}

/// Node y Python, para Programar (T10, fase 1).
#[test]
fn lo_que_se_anade_para_programar_no_se_va_con_la_ultima_aplicacion() {
    let dir = TempDir::new("para-programar");
    let homes = homes(&dir);
    let python = homes
        .common()
        .join(r"python\cpython-3.13.5-windows\python.exe");
    assert_eq!(super::python(&homes), None);
    dir.write("apps/_comun/python/cpython-3.9.2-windows/python.exe", "");
    dir.write("apps/_comun/python/cpython-3.13.5-windows/python.exe", "");
    dir.write("apps/_comun/python/cpython-3.14.0-windows/leeme.txt", "");
    assert_eq!(
        super::python(&homes),
        Some(python.clone()),
        "la más nueva que esté entera"
    );

    // Lo trajo una aplicación: no se puede quitar desde Programar, y se va con ella.
    let (package, version) = ("x".to_string(), "1.0.0".to_string());
    let origin = Origin::PyPi { package, version };
    let one = [Card::new("una".into(), "Una".into(), origin, 0)];
    assert!(!can_drop(&homes, &one, Runtime::Python));
    // Se añade también para Programar.
    std::fs::write(kept(&homes, Runtime::Python), "").unwrap();
    assert!(
        !can_drop(&homes, &one, Runtime::Python),
        "la usa una aplicación"
    );
    drop_language(&homes, &one, Runtime::Python);
    assert!(python.exists() && kept(&homes, Runtime::Python).exists());
    sweep(&homes, &[]);
    assert!(python.exists(), "sigue siendo para Programar");
    assert!(can_drop(&homes, &[], Runtime::Python));
    drop_language(&homes, &[], Runtime::Python);
    assert!(!homes.common().exists());
}

/// Instalar no ejecuta nada del paquete: eso lo confirma después el usuario.
#[test]
fn al_instalar_no_se_ejecuta_nada_de_lo_que_trae_el_paquete() {
    assert!(NPM_OPTIONS.contains(&"--ignore-scripts") && UV_OPTIONS.contains(&"--no-build"));
    assert!(NPM_OPTIONS.contains(&"--registry=https://registry.npmjs.org/"));
}

#[test]
fn lo_que_arrastra_tambien_sale_del_registro_oficial() {
    let lock = |package: &str| {
        let good =
            r#""node_modules/b": { "resolved": "https://registry.npmjs.org/b/-/b-1.0.0.tgz" }"#;
        all_official(
            format!(r#"{{ "packages": {{ "": {{}}, {good}, "node_modules/a": {package} }} }}"#)
                .as_bytes(),
        )
    };
    assert!(lock(
        r#"{ "resolved": "https://registry.npmjs.org/a/-/a-1.0.0.tgz" }"#
    ));
    assert!(lock(r#"{ "inBundle": true }"#));
    for bad in [
        r#"{ "resolved": "https://otra.example/a.tgz" }"#,
        r#"{ "resolved": "https://registry.npmjs.org.otra.example/a.tgz" }"#,
        r#"{ "resolved": "git+ssh://git@github.com/u/r.git#abc" }"#,
        r#"{ "resolved": "../fuera", "link": true }"#,
        "{}",
    ] {
        assert!(!lock(bad), "{bad}");
    }
    assert!(!all_official(b"") && !all_official(b"{}"));
}

#[test]
fn mientras_otra_baja_node_se_espera_y_se_puede_cancelar() {
    let dir = TempDir::new("turno");
    let homes = homes(&dir);
    let installer = Installer {
        homes: &homes,
        tell: &|_, _, _| {},
        cancel: Arc::default(),
    };
    let other = SHARED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::thread::scope(|all| {
        let waiting = all.spawn(|| installer.node());
        std::thread::sleep(Duration::from_millis(250));
        assert!(!waiting.is_finished(), "no ha esperado");
        installer.cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            waiting.join().unwrap().unwrap_err().code,
            "app.error.stopped"
        );
    });
    drop(other);
}

#[test]
fn dice_por_que_ha_fallado_sin_claves() {
    let done = TaskResult {
        exit_code: Some(1),
        timed_out: false,
        inactivity_timed_out: false,
        cancelled: false,
        stdout: "nada".to_string(),
        stderr: "npm error code E404\nnpm error 404 no existe token=secreto123\n\nnpm error A complete log of this run can be found in: C:\\x\n".to_string(),
        stdout_truncated: false,
        stderr_truncated: false,
    };
    let said = why(&done);
    assert!(
        said.contains("E404") && said.contains("no existe"),
        "{said}"
    );
    assert!(
        !said.contains("secreto123") && !said.contains("complete log"),
        "{said}"
    );
}

/// Node y Python de verdad, para Programar: se bajan y se encuentran.
#[test]
#[ignore = "manual: baja unos 80 MB y sale a Internet"]
fn node_y_python_se_bajan_para_programar() {
    let dir = TempDir::new("bajar-lenguajes");
    let homes = homes(&dir);
    for which in [Runtime::Node, Runtime::Python] {
        let installer = Installer {
            homes: &homes,
            tell: &|_, _, _| {},
            cancel: Arc::default(),
        };
        installer.language(which).unwrap();
        assert!(can_drop(&homes, &[], which));
    }
    assert!(node(&homes).is_some_and(|node| node_version(&node).is_some()));
    assert!(super::python(&homes).is_some_and(|python| python.is_file()));
    assert!(!homes.common().join("uv-cache").exists());
}

/// Las tres, de verdad, en un equipo sin Node ni Python: se bajan, se instalan, arrancan
/// encerradas y contestan.
#[test]
#[ignore = "manual: baja unos 60 MB y sale a Internet"]
fn las_tres_se_instalan_y_funcionan_encerradas() {
    use crate::apps::cage::{Access, Cage};
    use crate::apps::cards::Folder;
    use crate::apps::keeper::Keeper;
    use crate::apps::plan::{order, plan};
    use std::time::Instant;

    let dir = TempDir::new("instalar");
    let homes = homes(&dir);
    dir.write("contratos/nave.txt", "La fianza es de 1.350 euros.");
    let folder = dir.0.join("contratos").to_string_lossy().into_owned();
    let nave = format!("{folder}\\nave.txt");
    // `FORJAL_SOLO=Context7`: solo esa.
    let only = std::env::var("FORJAL_SOLO").ok();
    for (which, tool, args) in [
        (
            Which::Documents,
            "read",
            serde_json::json!({ "source": nave }),
        ),
        (
            Which::Context7,
            "resolve-library-id",
            serde_json::json!({ "libraryName": "react", "query": "effects" }),
        ),
        (
            Which::Internet,
            "search",
            serde_json::json!({ "query": "altura del Teide", "max_results": 2 }),
        ),
    ] {
        if only
            .as_ref()
            .is_some_and(|name| *name != format!("{which:?}"))
        {
            continue;
        }
        let ready = find(which);
        let id = format!("{which:?}").to_lowercase();
        let (package, version) = (ready.package.to_string(), ready.version.to_string());
        let origin = if ready.runtime == Some(Runtime::Python) {
            Origin::PyPi { package, version }
        } else {
            Origin::Npm { package, version }
        };
        let mut card = Card::new(id.clone(), id.clone(), origin, 0);
        card.ready = Some(which);
        card.args = ready.args.iter().map(ToString::to_string).collect();
        card.internet = ready.internet;
        if ready.folder {
            card.folders = vec![Folder {
                path: folder.clone(),
                access: Access::Read,
            }];
        }
        let seen = Mutex::new(Vec::new());
        let tell = |stage: Stage, received: u64, total: u64| {
            seen.lock().unwrap().push((stage, received, total));
        };
        let started = Instant::now();
        let installer = Installer {
            homes: &homes,
            tell: &tell,
            cancel: Arc::default(),
        };
        installer.run(&mut card).unwrap();
        let installed = started.elapsed();
        let node = node(&homes);
        let never = AtomicBool::new(false);
        let keeper = Keeper::default();
        let digests = crate::apps::plan::Digests::default();
        let order = order(&homes, &card, node.as_deref(), &|path| {
            digests.of(path, true)
        })
        .unwrap();
        let started = Instant::now();
        let still = Arc::new(|| true);
        let plan = plan(&homes, &card, order, &Default::default(), still).unwrap();
        let (tools, _) = keeper
            .look(&plan, &never)
            .unwrap_or_else(|error| panic!("{error:?} {:?}", keeper.log(&id)));
        let ready_in = started.elapsed();
        for name in ready.tools {
            assert!(tools.iter().any(|tool| tool.name == *name), "{name}");
        }
        let print = tools
            .iter()
            .find(|one| one.name == tool)
            .unwrap()
            .fingerprint();
        let answer = keeper.call(&plan, tool, &print, &args, &never).unwrap();
        assert!(!answer.failed, "{answer:?}");
        println!(
            "{id}: instalada en {installed:?}, {} MB, lista en {ready_in:?}, {} etapas → {}",
            card.bytes / 1_000_000,
            seen.lock().unwrap().len(),
            answer
                .text
                .chars()
                .take(90)
                .collect::<String>()
                .replace('\n', " ")
        );
        keeper.close_all();
        Cage::delete(&homes.container(&id));
    }
}
