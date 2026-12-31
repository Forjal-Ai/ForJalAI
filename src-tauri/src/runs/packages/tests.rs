use super::*;
use crate::projects::disk::tests::TempDir;
use crate::projects::disk::tests::junction as link;
use crate::runs::testing::{Lab, NEVER, asked, leave_installed};

fn path(text: &str) -> RelPath {
    RelPath::parse(text).expect("ruta")
}

fn write(file: &Path, text: &str) {
    std::fs::create_dir_all(file.parent().expect("carpeta")).expect("crear");
    std::fs::write(file, text).expect("escribir");
}

/// Los archivos de una carpeta, con lo que llevan. No sigue enlaces.
fn files_in(folder: &Path) -> Vec<(String, String)> {
    let tree = look(folder, &|_| false, &NEVER).expect("mirar");
    let mut found: Vec<_> = tree
        .files
        .keys()
        .map(|name| {
            let text = std::fs::read_to_string(folder.join(name)).expect("leer");
            (name.replace('\\', "/"), text)
        })
        .collect();
    found.sort();
    found
}

fn names(files: &[(String, String)]) -> Vec<&str> {
    files.iter().map(|(name, _)| name.as_str()).collect()
}

const FILES: [(&str, &str); 7] = [
    ("package.json", r#"{"dependencies":{"uno":"1"}}"#),
    ("node_modules/uno/index.js", "uno"),
    ("node_modules/uno/lib/otro.js", "otro"),
    ("node_modules/dos/index.js", "dos"),
    ("node_modules/.bin/uno.cmd", "x"),
    ("node_modules/.cache/clave.json", "secreto"),
    ("node_modules/.otra herramienta/a.json", "secreto"),
];

/// El programa ve los paquetes en su sitio, la copia sigue a la del usuario y la suya no
/// cambia.
#[test]
fn un_programa_usa_los_paquetes_y_la_copia_sigue_a_la_del_usuario() {
    let lab = Lab::with("paquetes", &FILES);
    let mine = lab.project().join("node_modules");
    let mut only_read = std::fs::metadata(mine.join("dos/index.js"))
        .unwrap()
        .permissions();
    only_read.set_readonly(true);
    std::fs::set_permissions(mine.join("dos/index.js"), only_read).expect("solo leer");
    let before = files_in(&lab.project());

    let done = lab.run(&asked("lee node_modules/uno/lib/otro.js"));
    assert!(done.text.contains("\notro\n"), "{}", done.text);
    let kept = lab.shelf().modules(&path(""));
    assert_eq!(
        names(&files_in(&kept)),
        [
            ".bin/uno.cmd",
            "dos/index.js",
            "uno/index.js",
            "uno/lib/otro.js"
        ]
    );
    assert_eq!(files_in(&lab.project()), before);
    assert!(lab.is_clean());

    // El usuario pone, cambia y quita.
    lab.write("node_modules/uno/lib/otro.js", "más nuevo");
    lab.write("node_modules/tres/index.js", "tres");
    std::fs::remove_dir_all(mine.join("dos")).expect("quitar");
    let done = lab.run(&asked("lee node_modules/uno/lib/otro.js"));
    assert!(done.text.contains("\nmás nuevo\n"), "{}", done.text);
    assert_eq!(
        names(&files_in(&kept)),
        [
            ".bin/uno.cmd",
            "tres/index.js",
            "uno/index.js",
            "uno/lib/otro.js"
        ]
    );
    // Y si se queda sin ninguno, la copia también.
    std::fs::remove_dir_all(&mine).expect("quitar");
    let done = lab.run(&asked("lee node_modules/uno/index.js"));
    assert!(done.text.contains("no: NotFound"), "{}", done.text);
    assert!(!kept.exists());
}

/// Si pudiera cambiarlos, lo que dejara hoy un programa se ejecutaría mañana.
#[test]
fn un_programa_no_puede_cambiar_los_paquetes() {
    let lab = Lab::with("paquetes-suyos", &FILES);
    for (mode, denied) in [
        ("escribe node_modules/uno/index.js", true),
        ("borra node_modules/uno/index.js", true),
        ("escribe node_modules/uno/nuevo.js", true),
        ("escribe node_modules/.bin/uno.cmd", true),
        // Lo suyo, sí: hay herramientas que guardan ahí sus cosas.
        ("escribe node_modules/suyo.txt", false),
        ("escribe a.txt", false),
    ] {
        let done = lab.run(&asked(mode));
        let expected = if denied {
            "\nno: PermissionDenied\n"
        } else {
            "\nsí\n"
        };
        assert!(done.text.contains(expected), "{mode}: {}", done.text);
        // Y no se queda para la próxima.
        let kept = files_in(&lab.shelf().modules(&path("")));
        assert_eq!(
            names(&kept),
            [
                ".bin/uno.cmd",
                "dos/index.js",
                "uno/index.js",
                "uno/lib/otro.js"
            ],
            "{mode}"
        );
        assert!(kept.iter().all(|(_, text)| text != "del programa"));
    }
}

/// Una parte del proyecto que otra usa como si fuera un paquete: se ve con lo que propone el
/// modelo. Lo que lleva fuera del proyecto no se copia.
#[test]
fn los_enlaces_a_otra_parte_del_proyecto_llevan_a_su_copia() {
    let lab = Lab::with(
        "paquetes-partes",
        &[
            ("package.json", "{}"),
            ("partes/una/package.json", "{}"),
            ("partes/una/index.js", "como estaba"),
            ("partes/una/node_modules/dentro/index.js", "dentro"),
            ("node_modules/uno/index.js", "uno"),
        ],
    );
    let modules = lab.project().join("node_modules");
    let outside = lab.dir.0.join("fuera");
    write(&outside.join("index.js"), "de fuera");
    link(&modules.join("una"), &lab.project().join(r"partes\una"));
    link(&modules.join("fuera"), &outside);
    lab.draft
        .change(
            &path("partes/una/index.js"),
            "como estaba",
            "como queda",
            false,
            &NEVER,
        )
        .expect("proponer");
    for _ in 0..2 {
        let done = lab.run(&asked("lee node_modules/una/index.js"));
        assert!(done.text.contains("\ncomo queda\n"), "{}", done.text);
        let done = lab.run(&asked("lee partes/una/node_modules/dentro/index.js"));
        assert!(done.text.contains("\ndentro\n"), "{}", done.text);
        let done = lab.run(&asked("lee node_modules/fuera/index.js"));
        assert!(done.text.contains("no: NotFound"), "{}", done.text);
        // Con otra letra, los enlaces se rehacen.
        let mut state = lab.shelf().state();
        state.base = Some(r"C:\no existe\proyecto".to_string());
        lab.shelf().save(&state).expect("guardar");
    }
    assert_eq!(
        std::fs::read_to_string(outside.join("index.js")).unwrap(),
        "de fuera"
    );
}

/// Un ForJalAI que se cerró a la fuerza se llevó los paquetes a la copia y no los devolvió.
#[test]
fn si_se_corta_a_medias_la_copia_se_rehace() {
    let lab = Lab::with("paquetes-corte", &FILES);
    lab.run(&asked("nada"));
    let kept = lab.shelf().modules(&path(""));
    std::fs::remove_dir_all(kept.join("uno")).expect("quitar");
    let done = lab.run(&asked("lee node_modules/uno/index.js"));
    assert!(done.text.contains("\nuno\n"), "{}", done.text);
    std::fs::remove_dir_all(&kept).expect("quitar");
    let done = lab.run(&asked("lee node_modules/uno/index.js"));
    assert!(done.text.contains("\nuno\n"), "{}", done.text);
}

fn install(lab: &Lab, manifest: &str) {
    leave_installed(&lab.runner.homes, "p", lab.draft.root(), manifest);
}

const AFTER: &str = r#"{"dependencies":{"uno":"1","nuevo":"^2"}}"#;

fn deliver(lab: &Lab) -> bool {
    lab.shelf()
        .deliver(
            lab.draft.root().expect("carpeta"),
            &Progress::default(),
            &NEVER,
        )
        .expect("poner")
}

/// Lo instalado se usa ya en la copia, y llega a la carpeta del usuario cuando su
/// `package.json` lo pide.
#[test]
fn lo_instalado_llega_al_usuario_cuando_lo_acepta() {
    let lab = Lab::with("paquetes-instalados", &FILES);
    lab.run(&asked("nada"));
    install(&lab, AFTER);
    let done = lab.run(&asked("lee node_modules/nuevo/index.js"));
    assert!(done.text.contains("\nnuevo\n"), "{}", done.text);
    assert_eq!(
        lab.shelf().lock_of(&path("")),
        Some(b"{\"nuevo\":1}".to_vec())
    );
    assert_eq!(lab.shelf().lock_of(&path("partes")), None);

    // Todavía no lo ha aceptado.
    let root = lab.draft.root().expect("carpeta");
    assert!(!lab.shelf().is_wanted(root) && !deliver(&lab));
    assert_eq!(lab.read("node_modules/nuevo/index.js"), None);
    // Que cambie otra cosa del archivo da igual.
    let accepted = AFTER
        .replace('{', "{\n ")
        .replacen('{', r#"{"scripts":{"a":"b"},"#, 1);
    lab.write("package.json", &accepted);
    assert!(lab.shelf().is_wanted(root) && deliver(&lab));
    assert_eq!(
        lab.read("node_modules/nuevo/index.js").as_deref(),
        Some("nuevo")
    );
    assert_eq!(
        lab.read("package-lock.json").as_deref(),
        Some("{\"nuevo\":1}")
    );
    // Lo que no es de los paquetes se queda como estaba.
    assert_eq!(
        lab.read("node_modules/.cache/clave.json").as_deref(),
        Some("secreto")
    );
    assert!(lab.shelf().ahead().is_none() && !deliver(&lab));
    let done = lab.run(&asked("lee node_modules/nuevo/index.js"));
    assert!(done.text.contains("\nnuevo\n"), "{}", done.text);
}

#[test]
fn a_quien_no_tenia_ninguno_se_le_ponen_de_golpe() {
    let lab = Lab::with("paquetes-primeros", &[("package.json", AFTER)]);
    write(&lab.shelf().modules(&path("")).join("nuevo/lib/a.js"), "a");
    install(&lab, AFTER);
    assert!(deliver(&lab));
    let kept = files_in(&lab.project().join("node_modules"));
    assert_eq!(names(&kept), ["nuevo/index.js", "nuevo/lib/a.js"]);
    let left = files_in(&lab.project());
    assert!(
        left.iter().all(|(name, _)| !name.contains("forjal")),
        "{left:?}"
    );
}

/// Si no lo quiere, o ha instalado algo por su cuenta, mandan los suyos.
#[test]
fn si_no_lo_quiere_o_instala_el_mandan_los_suyos() {
    let sees_new = |lab: &Lab| {
        let done = lab.run(&asked("lee node_modules/nuevo/index.js"));
        done.text.contains("\nnuevo\n")
    };
    let lab = Lab::with("paquetes-no", &FILES);
    lab.run(&asked("nada"));
    install(&lab, AFTER);
    // El de otra carpeta no cambia nada.
    lab.shelf().refuse(&path("partes"));
    assert!(sees_new(&lab));
    lab.shelf().refuse(&path(""));
    assert!(!sees_new(&lab));

    install(&lab, AFTER);
    lab.write("package.json", AFTER);
    lab.write("package-lock.json", "la suya");
    lab.write("node_modules/nuevo/index.js", "el que ha puesto él");
    assert!(!deliver(&lab));
    let done = lab.run(&asked("lee node_modules/nuevo/index.js"));
    assert!(
        done.text.contains("\nel que ha puesto él\n"),
        "{}",
        done.text
    );
    assert_eq!(lab.read("package-lock.json").as_deref(), Some("la suya"));
}

/// Su lista de versiones solo se cambia si sigue siendo la que había al instalar.
#[test]
fn la_lista_de_versiones_del_usuario_no_se_pisa() {
    for (before, now, expected) in [
        (None, None, "{\"nuevo\":1}"),
        (Some("vieja"), Some("vieja"), "{\"nuevo\":1}"),
        (Some("vieja"), Some("suya"), "suya"),
        (None, Some("suya"), "suya"),
    ] {
        let lab = Lab::with("paquetes-lista", &FILES);
        lab.run(&asked("nada"));
        if let Some(before) = before {
            lab.write("package-lock.json", before);
        }
        install(&lab, AFTER);
        if let Some(now) = now {
            lab.write("package-lock.json", now);
        }
        lab.write("package.json", AFTER);
        assert!(deliver(&lab));
        assert_eq!(lab.read("package-lock.json").as_deref(), Some(expected));
    }
}

#[test]
fn lo_que_pide_package_json_se_compara_sin_lo_demas() {
    let one = asks(r#"{"name":"a","dependencies":{"b":"1"},"devDependencies":{}}"#);
    assert_eq!(
        one,
        asks("\u{FEFF}{\"scripts\":{\"x\":\"y\"},\n\"dependencies\": {\"b\": \"1\"}}")
    );
    assert_ne!(one, asks(r#"{"dependencies":{"b":"2"}}"#));
    assert_ne!(one, asks(r#"{"devDependencies":{"b":"1"}}"#));
    assert_ne!(
        one,
        asks(r#"{"dependencies":{"b":"1"},"overrides":{"c":"1"}}"#)
    );
    assert_eq!(asks("{"), asks("{}"));
}

/// El programa de un paquete, por la orden que dejó npm o por lo que dice él mismo.
#[test]
fn encuentra_el_programa_de_un_paquete() {
    let dir = TempDir::new("paquetes-programa");
    let modules = &dir.0;
    let npm = "@ECHO off\r\n\"%_prog%\"  \"%dp0%\\..\\vitest\\vitest.mjs\" %*\r\n";
    let pnpm = "@IF EXIST x (\r\n  node  \"%~dp0\\..\\@scope\\uno\\bin\\uno.js\" %*\r\n)";
    for (name, text) in [
        (".bin/vitest.cmd", npm),
        ("vitest/vitest.mjs", "x"),
        (".bin/uno.cmd", pnpm),
        ("@scope/uno/bin/uno.js", "x"),
        // Sin orden de Windows.
        ("solo/package.json", r#"{"bin":"./bin/solo.js"}"#),
        ("solo/bin/solo.js", "x"),
        ("varios/package.json", r#"{"bin":{"varios":"a.cjs"}}"#),
        ("varios/a.cjs", "x"),
        // No son de Node, o no están, o llevan fuera.
        (".bin/esbuild.cmd", "\"%dp0%\\..\\esbuild\\esbuild.exe\" %*"),
        ("esbuild/esbuild.exe", "x"),
        (".bin/nada.cmd", "\"%dp0%\\..\\nada\\nada.js\" %*"),
        (".bin/fuera.cmd", "\"%dp0%\\..\\..\\..\\fuera.js\" %*"),
    ] {
        write(&modules.join(name), text);
    }
    let found = |name: &str| program_in(modules, name).map(|path| path.to_string());
    assert_eq!(found("vitest").as_deref(), Some("vitest/vitest.mjs"));
    assert_eq!(found("uno").as_deref(), Some("@scope/uno/bin/uno.js"));
    assert_eq!(found("solo").as_deref(), Some("solo/bin/solo.js"));
    assert_eq!(found("varios").as_deref(), Some("varios/a.cjs"));
    for name in [
        "esbuild", "nada", "fuera", "otro", "", "../uno", r"a\b", "CON",
    ] {
        assert_eq!(found(name), None, "{name}");
    }
}

#[test]
fn se_guardan_los_de_los_ultimos_proyectos() {
    let dir = TempDir::new("paquetes-guardados");
    let put = |key: &str, used_ms, bytes| {
        let shelf = Shelf::of(&dir.0, key);
        std::fs::create_dir_all(&shelf.folder).expect("crear");
        let state = State {
            used_ms,
            bytes,
            ..State::default()
        };
        shelf.save(&state).expect("guardar");
    };
    let left = || {
        let mut left: Vec<String> = names_in(&dir.0.join(PLACE))
            .into_iter()
            .map(|name| name.into_string().expect("nombre"))
            .collect();
        left.sort();
        left
    };
    for (key, used) in [("a", 1), ("b", 5), ("c", 3), ("d", 4)] {
        put(key, used, 10);
    }
    // El que se acaba de usar, aunque sea el más antiguo.
    tidy(&dir.0, "a");
    assert_eq!(left(), ["a", "b", "d"]);
    // Y sin pasar de lo que pueden ocupar.
    put("d", 4, KEPT_BYTES);
    tidy(&dir.0, "a");
    assert_eq!(left(), ["a", "b"]);
}

#[test]
fn solo_se_hace_lo_que_cambia() {
    let tree = |files: &[(&str, u64)], folders: &[&str]| Tree {
        files: files
            .iter()
            .map(|(name, size)| (name.to_string(), (*size, 7)))
            .collect(),
        folders: folders.iter().map(ToString::to_string).collect(),
        links: HashMap::new(),
    };
    let theirs = tree(&[(r"a\1", 1), (r"a\2", 2), (r"c\3", 3)], &["a", "c"]);
    let mine = tree(
        &[(r"a\1", 1), (r"a\2", 9), (r"b\x\4", 4)],
        &["a", "b", r"b\x"],
    );
    let links = HashMap::from([("e".to_string(), PathBuf::from(r"V:\proyecto\e"))]);
    let mut changes = Changes::between(&theirs, &links, &mine);
    changes.files.sort();
    // Con la carpeta se va lo de dentro.
    assert_eq!(changes.remove, ["b"]);
    assert_eq!(changes.folders, ["c"]);
    assert_eq!(changes.files, [r"a\2", r"c\3"]);
    assert_eq!(changes.links.len(), 1);
    assert!(Changes::between(&theirs, &HashMap::new(), &theirs).is_empty());
}

#[test]
fn detener_corta_la_copia_y_un_problema_tambien() {
    let stop = AtomicBool::new(true);
    let done = spread(vec![1, 2, 3], &stop, |_, _| Ok(()));
    assert_eq!(done, Err(BenchProblem::Stopped));
    let count = std::sync::atomic::AtomicUsize::new(0);
    let done = spread(vec![3], &NEVER, |one: u32, more| {
        count.fetch_add(1, Ordering::Relaxed);
        more.extend(vec![one.saturating_sub(1); one as usize]);
        Ok(())
    });
    // 1 + 3 + 6 + 6
    assert_eq!((done, count.into_inner()), (Ok(()), 16));
    let done = spread(vec![1, 2, 3], &NEVER, |_, _| {
        Err(std::io::ErrorKind::StorageFull.into())
    });
    assert_eq!(done, Err(BenchProblem::NoSpace));
}
