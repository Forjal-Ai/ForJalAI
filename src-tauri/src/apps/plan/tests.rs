use std::sync::atomic::AtomicBool;

use super::*;

/// Con solo mirar si existe un archivo de otro equipo, Windows se presenta allí con la
/// cuenta del usuario.
#[test]
fn de_un_texto_pegado_no_se_mira_nada_de_la_red() {
    for local in [r"C:\a\b.js", "C:/a/b.js", r"\\?\C:\a"] {
        assert!(is_local(Path::new(local)), "{local}");
    }
    for other in [
        r"\\servidor\compartida\b.js",
        "//servidor/compartida/b.js",
        r"\\?\UNC\servidor\compartida",
        r"\\.\pipe\algo",
        r"\a\b.js",
        r"C:b.js",
        "b.js",
        "",
    ] {
        assert!(!is_local(Path::new(other)), "{other}");
    }
    // Esta existe, y aun así no cuenta como su guion.
    let dir = TempDir::new("red");
    let own = dir.write("guion.js", "");
    let text = own.to_string_lossy().into_owned();
    let shared = format!(r"\\localhost\{}", text.replacen(':', "$", 1));
    // Todos los guiones cuentan, también detrás de «=»; un archivo cualquiera, no.
    let other = dir.write("otro.mjs", "");
    let data = dir.write("datos.json", "").to_string_lossy().into_owned();
    let args = [shared, data, text, format!("--import={}", other.display())];
    assert_eq!(scripts(&args), [own, other]);
}
use crate::apps::cards::{Origin, Which};
use crate::apps::fake::{ENTRY, Fake};
use crate::apps::keeper::Keeper;
use crate::apps::testing::copy_of_this_program;
use crate::projects::disk::tests::TempDir;

fn homes(dir: &TempDir) -> Homes {
    Homes {
        programs: dir.0.join("programas"),
        program_files: None,
        places: Places::default(),
        private: Vec::new(),
    }
}

/// Una que no se instaló aquí: el propio binario de pruebas haciendo de aplicación.
fn card(dir: &TempDir, fake: &Fake) -> Card {
    dir.write("suya/leeme.txt", "");
    let program = copy_of_this_program(&dir.0.join("suya"));
    let mut card = Card::new("falsa".into(), "Falsa".into(), Origin::Here, 0);
    card.start = Some(Start::Program {
        path: program.to_string_lossy().into_owned(),
    });
    let what = serde_json::to_string(fake).unwrap();
    card.args = ["--ignored", "--exact", "--nocapture", ENTRY, &what]
        .map(str::to_string)
        .to_vec();
    card
}

fn folder(dir: &TempDir, name: &str, access: Access) -> Folder {
    Folder {
        path: dir.0.join(name).to_string_lossy().into_owned(),
        access,
    }
}

#[test]
fn la_huella_de_la_orden_cambia_con_todo_lo_que_se_confirma() {
    let dir = TempDir::new("orden");
    dir.write("a/x.txt", "");
    let homes = homes(&dir);
    let base = card(&dir, &Fake::default());
    let print = |card: &Card| order(&homes, card, None, &digest_of).unwrap().fingerprint;
    let first = print(&base);
    assert_eq!(print(&base), first);
    let with = |change: &dyn Fn(&mut Card)| {
        let mut card = base.clone();
        change(&mut card);
        print(&card)
    };
    let changes: [&dyn Fn(&mut Card); 6] = [
        &|card| card.args.push("--otra".into()),
        &|card| card.variables.push("CLAVE".into()),
        &|card| card.internet = true,
        &|card| card.caged = false,
        &|card| card.folders.push(folder(&dir, "a", Access::Read)),
        &|card| card.folders.push(folder(&dir, "a", Access::Change)),
    ];
    let mut all: Vec<String> = changes.iter().map(|change| with(change)).collect();
    all.push(first.clone());
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 7, "dos cambios dan la misma huella");
    // Lo que no cambia qué se arranca no obliga a confirmar otra vez.
    assert_eq!(with(&|card| card.name = "Otro nombre".into()), first);

    // Y si alguien cambia el programa por otro, tampoco es la misma.
    let Some(Start::Program { path }) = &base.start else {
        panic!("es un programa");
    };
    let mut bytes = std::fs::read(path).unwrap();
    bytes.push(0);
    std::fs::write(path, bytes).unwrap();
    assert_ne!(print(&base), first);
    std::fs::remove_file(path).unwrap();
    assert_eq!(
        order(&homes, &base, None, &digest_of).unwrap_err().code,
        "app.error.programGone"
    );
}

#[test]
fn las_preparadas_llevan_un_argumento_por_carpeta() {
    let dir = TempDir::new("carpetas");
    let homes = homes(&dir);
    let program = dir.write("programas/docs/programa/x.exe", "x");
    let mut card = Card::new(
        "docs".into(),
        "Docs".into(),
        Origin::Npm {
            package: "a".into(),
            version: "1.0.0".into(),
        },
        0,
    );
    card.start = Some(Start::Program {
        path: program.to_string_lossy().into_owned(),
    });
    card.args = vec!["mcp".into(), "--allow-dir={carpeta}".into()];
    card.folders = vec![
        folder(&dir, "a b", Access::Read),
        folder(&dir, "c", Access::Read),
    ];
    // En una del usuario es un texto como otro.
    assert_eq!(
        order(&homes, &card, None, &digest_of).unwrap().args,
        card.args
    );
    card.ready = Some(Which::Documents);
    let args = order(&homes, &card, None, &digest_of).unwrap().args;
    let expected = format!("--allow-dir={}", card.folders[0].path);
    assert_eq!((args.len(), args[1].as_str()), (3, expected.as_str()));
}

#[test]
fn node_encerrado_lleva_delante_lo_que_necesita_y_suelto_no() {
    let dir = TempDir::new("node");
    let homes = homes(&dir);
    let node = dir.write("node/node.exe", "x");
    let entry = dir.write("programas/a/node_modules/a/index.js", "x");
    dir.write("programas/a/package-lock.json", "{}");
    let origin = Origin::Npm {
        package: "a".into(),
        version: "1.0.0".into(),
    };
    let mut card = Card::new("a".into(), "A".into(), origin, 0);
    let entry = entry.to_string_lossy().replace('/', "\\");
    card.start = Some(Start::Node {
        entry: Some(entry.clone()),
    });
    card.args = vec!["--stdio".into()];
    let args = order(&homes, &card, Some(&node), &digest_of).unwrap().args;
    assert_eq!(args.len(), 6);
    assert!(args[2] == "--require" && args[3].ends_with(BOOT_FILE));
    assert_eq!(args[4..], [entry.clone(), "--stdio".into()]);
    card.caged = false;
    let args = order(&homes, &card, Some(&node), &digest_of).unwrap().args;
    assert_eq!(args, [entry, "--stdio".into()]);
    assert_eq!(
        order(&homes, &card, None, &digest_of).unwrap_err().code,
        "app.error.noNode"
    );
}

#[test]
fn encerrada_arranca_con_su_carpeta_y_sin_nada_del_usuario() {
    let dir = TempDir::new("arranque");
    dir.write("a/x.txt", "");
    let homes = homes(&dir);
    let mut card = card(&dir, &Fake::default());
    card.folders = vec![folder(&dir, "a", Access::Read)];
    card.variables = vec!["CLAVE".into(), "SIN_PONER".into()];
    let values = BTreeMap::from([("CLAVE".to_string(), "muy-secreta".to_string())]);
    let order = order(&homes, &card, None, &digest_of).unwrap();
    assert_eq!(order.reads.len(), 1, "la carpeta en la que está: {order:?}");
    let plan = plan(&homes, &card, order, &values, Arc::new(|| true)).unwrap();
    let value = |name: &str| {
        let found = plan.env.iter().filter(|(known, _)| known == name);
        found.map(|(_, value)| value.clone()).collect::<Vec<_>>()
    };
    let data = homes.data("falsa").to_string_lossy().into_owned();
    assert_eq!(value("USERPROFILE"), [data.clone()]);
    assert_eq!(value("CLAVE"), ["muy-secreta"]);
    assert!(value("SIN_PONER").is_empty() && value("USERNAME").is_empty());
    assert_eq!(plan.folder.to_string_lossy(), data);
    assert!(plan.secrets.contains(&"muy-secreta".to_string()));

    let (keeper, never) = (Keeper::default(), AtomicBool::new(false));
    let (tools, _) = keeper
        .look(&plan, &never)
        .unwrap_or_else(|error| panic!("{error:?} {:?}", keeper.log("falsa")));
    let find = |name: &str| tools.iter().find(|tool| tool.name == name).unwrap();
    let nothing = serde_json::json!({});
    let said = keeper
        .call(
            &plan,
            "clave",
            &find("clave").fingerprint(),
            &nothing,
            &never,
        )
        .unwrap();
    assert_eq!(said.text, "La clave es muy-secreta.");
    keeper.close_all();
    withdraw(&homes, "falsa", &card.folders[0].path).unwrap();
    withdraw(&homes, "falsa", "C:\\no-existe\\nada").unwrap();
    Cage::delete(&homes.container("falsa"));
}

#[test]
fn el_contenedor_de_otra_copia_de_forjal_es_otro() {
    let one = Homes {
        programs: PathBuf::from(r"C:\Users\a\AppData\Local\uno\apps"),
        program_files: None,
        places: Places::default(),
        private: Vec::new(),
    };
    let other = Homes {
        programs: PathBuf::from(r"C:\Users\a\AppData\Local\otro\apps"),
        program_files: None,
        places: Places::default(),
        private: Vec::new(),
    };
    assert_ne!(one.container("docs"), other.container("docs"));
    let long = one.container(&"x".repeat(35));
    assert!(long.len() <= 64, "{long}");
}

#[test]
fn encuentra_el_proyecto_de_un_guion_y_el_python_de_un_entorno() {
    let dir = TempDir::new("guion");
    dir.write("web/package.json", "{}");
    let script = dir.write("web/dist/src/index.js", "");
    assert_eq!(project_of(&script), Some(dir.0.join("web")));
    let alone = dir.write("suelto/a.py", "");
    assert_eq!(project_of(&alone), Some(dir.0.join("suelto")));
    dir.write(
        "web/.venv/pyvenv.cfg",
        "home = C:\\Python\nversion = 3.13\n",
    );
    let python = dir.write("web/.venv/Scripts/python.exe", "");
    assert_eq!(base_python(&python), Some(PathBuf::from(r"C:\Python")));
    assert_eq!(base_python(&script), None);
}

#[test]
fn la_huella_ya_sabida_vale_hasta_que_el_archivo_cambia() {
    let dir = TempDir::new("huellas");
    let path = dir.write("a.exe", "uno");
    let digests = Digests::default();
    let first = digests.of(&path, false).unwrap();
    let date = std::fs::metadata(&path).unwrap().modified().unwrap();
    // Mismo tamaño y misma fecha: sin leerlo no se nota, y al arrancar se lee siempre.
    std::fs::write(&path, "dos").unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(date).unwrap();
    drop(file);
    assert_eq!(digests.of(&path, false).unwrap(), first);
    let now = digests.of(&path, true).unwrap();
    assert_ne!(now, first);
    assert_eq!(digests.of(&path, false).unwrap(), now);
    std::fs::write(&path, "tres!").unwrap();
    assert_ne!(digests.of(&path, false).unwrap(), now);
    std::fs::remove_file(&path).unwrap();
    assert!(digests.of(&path, false).is_err());
}
