//! Las bibliotecas son copias de un programa de Windows con otra versión escrita: así se leen como
//! las de verdad y se puede pedir la que haga falta.

use std::cell::RefCell;

use super::*;
use crate::engines::dependencies::{DependencyStatus, check_batch, usable_libraries};
use crate::engines::system_facts::SystemFacts;
use crate::projects::disk::tests::TempDir;

thread_local! {
    /// Las carpetas que mira esta prueba en vez de las de verdad.
    pub(super) static PRETENDED: RefCell<Option<(Option<PathBuf>, PathBuf)>> =
        const { RefCell::new(None) };
}

const OURS: Version = [14, 44, 35211, 0];

fn put_one(folder: &Path, name: &str, [major, minor, build, revision]: Version) {
    let windows = std::env::var("SystemRoot").unwrap();
    let mut bytes = std::fs::read(Path::new(&windows).join(r"System32\curl.exe")).unwrap();
    let mark = [0xBD, 0x04, 0xEF, 0xFE];
    let at = bytes.windows(4).position(|four| four == mark).unwrap() + 8;
    for (word, value) in [minor, major, revision, build].into_iter().enumerate() {
        bytes[at + word * 2..at + word * 2 + 2].copy_from_slice(&value.to_le_bytes());
    }
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join(name), bytes).unwrap();
}

/// Las tres, con esa versión.
fn put_all(folder: &Path, version: Version) {
    for name in LIBRARIES {
        put_one(folder, name, version);
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

/// Un motor, lo que trae ForJalAI y lo que tiene Windows. Mientras dura, ForJalAI mira ahí.
pub(crate) struct Bench {
    _temp: TempDir,
    engine: PathBuf,
    own: PathBuf,
    windows: PathBuf,
}

impl Bench {
    /// `None`: Windows no las tiene.
    pub(crate) fn new(windows: Option<Version>) -> Self {
        let temp = TempDir::new("visual-cpp");
        let [engine, own, system] = ["motor", "ForJalAI", "System32"].map(|name| temp.0.join(name));
        for folder in [&engine, &own, &system] {
            std::fs::create_dir_all(folder).unwrap();
        }
        put_all(&own, OURS);
        if let Some(version) = windows {
            put_all(&system, version);
        }
        PRETENDED.set(Some((Some(own.clone()), system.clone())));
        Self {
            _temp: temp,
            engine,
            own,
            windows: system,
        }
    }

    fn lend(&self) -> Vec<String> {
        lend(&self.engine.join("llama-server.exe"));
        names(&self.engine)
    }

    /// Lo que queda de buscar en esas carpetas, y las que no valen.
    fn review(&self, own: bool, folders: &[&Path]) -> (Vec<PathBuf>, Vec<(PathBuf, Version)>) {
        let patterns = LIBRARIES.map(str::to_string);
        let found = folders.iter().flat_map(|folder| {
            names(folder).into_iter().map(|name| LibraryHit {
                pattern: name.clone(),
                file_name: name,
                directory: folder.to_string_lossy().into_owned(),
            })
        });
        let mut hits = found.collect();
        let old = review(&patterns, own, &mut hits);
        let kept = hits
            .iter()
            .map(|hit| Path::new(&hit.directory).join(&hit.file_name));
        (kept.collect(), old)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        PRETENDED.set(None);
    }
}

fn all_in(folder: &Path) -> Vec<PathBuf> {
    LIBRARIES.map(|name| folder.join(name)).to_vec()
}

#[test]
fn si_windows_no_las_tiene_o_son_mas_viejas_van_junto_al_motor() {
    for windows in [None, Some([14, 27, 29114, 0]), Some([14, 44, 35210, 9])] {
        let bench = Bench::new(windows);
        assert_eq!(bench.lend(), LIBRARIES, "{windows:?}");
        assert_eq!(version_in(&bench.engine), Some(OURS));
    }
}

#[test]
fn si_a_windows_le_falta_una_no_valen_las_otras() {
    let bench = Bench::new(Some([14, 52, 0, 0]));
    std::fs::remove_file(bench.windows.join("vcruntime140_1.dll")).unwrap();
    assert_eq!(bench.lend(), LIBRARIES);
}

#[test]
fn con_unas_de_windows_iguales_o_mas_nuevas_no_se_pone_nada() {
    for windows in [OURS, [14, 52, 37025, 0], [15, 0, 0, 0]] {
        let bench = Bench::new(Some(windows));
        assert_eq!(bench.lend(), Vec::<String>::new(), "{windows:?}");
    }
}

/// Se instaló un juego o una actualización: las de al lado ganarían y se quedarían viejas.
#[test]
fn cuando_windows_ya_tiene_unas_mejores_se_quitan_las_que_se_dejaron() {
    let bench = Bench::new(None);
    assert_eq!(bench.lend(), LIBRARIES);
    put_all(&bench.windows, [14, 52, 37025, 0]);
    // Una más nueva que las de Windows no la dejó ForJalAI: la necesitará el motor.
    put_one(&bench.engine, "msvcp140.dll", [14, 60, 0, 0]);
    assert_eq!(bench.lend(), ["msvcp140.dll"]);
    assert_eq!(names(&bench.own), LIBRARIES);
}

#[test]
fn las_que_ya_tiene_el_motor_no_se_tocan() {
    let bench = Bench::new(None);
    put_one(&bench.engine, "msvcp140.dll", [14, 43, 1, 0]);
    // Lo que dejó un corte de luz a mitad de copiar no estorba.
    std::fs::write(bench.engine.join("vcruntime140.dll.nueva"), "a medias").unwrap();
    assert_eq!(bench.lend(), LIBRARIES);
    let versions = LIBRARIES.map(|name| version(&bench.engine.join(name)).unwrap());
    assert_eq!(versions, [[14, 43, 1, 0], OURS, OURS]);
}

#[test]
fn si_las_de_forjal_no_estan_enteras_o_no_valen_no_se_pone_nada() {
    let bench = Bench::new(None);
    std::fs::remove_file(bench.own.join("msvcp140.dll")).unwrap();
    assert_eq!(bench.lend(), Vec::<String>::new());
    // Compilado con una herramienta vieja.
    put_all(&bench.own, [14, 39, 33519, 0]);
    assert_eq!(bench.lend(), Vec::<String>::new());
    assert_eq!(bench.review(true, &[]), (vec![], vec![]));
}

#[test]
fn unas_demasiado_viejas_no_cuentan_y_se_dice_cuales() {
    for (windows, good) in [
        ([14, 30, 30626, 0], false),
        ([14, 39, 65535, 65535], false),
        ([14, 40, 0, 0], true),
        ([14, 52, 37025, 0], true),
    ] {
        let bench = Bench::new(Some(windows));
        let all = all_in(&bench.windows);
        let old = all.iter().map(|file| (file.clone(), windows)).collect();
        let expected = if good { (all, vec![]) } else { (vec![], old) };
        assert_eq!(
            bench.review(false, &[&bench.windows]),
            expected,
            "{windows:?}"
        );
    }
}

/// Java y otros dejan las suyas en el PATH, pero Windows mira antes en System32.
#[test]
fn cuentan_las_que_cargaria_windows() {
    let java = |bench: &Bench, version| {
        let folder = bench.engine.with_file_name("java");
        put_all(&folder, version);
        folder
    };
    let bench = Bench::new(Some([14, 27, 0, 0]));
    let newer = java(&bench, [14, 44, 0, 0]);
    let (kept, old) = bench.review(false, &[&newer, &bench.windows]);
    assert_eq!((kept, old.len()), (vec![], 3));

    let bench = Bench::new(Some([14, 52, 0, 0]));
    let older = java(&bench, [14, 27, 0, 0]);
    let (kept, old) = bench.review(false, &[&older, &bench.windows]);
    assert_eq!((kept.len(), old), (6, vec![]));

    // Si Windows no las tiene, la primera del PATH.
    let bench = Bench::new(None);
    let older = java(&bench, [14, 27, 0, 0]);
    let (kept, old) = bench.review(false, &[&older, &bench.own]);
    assert_eq!((kept, old.len()), (vec![], 3));
    let (kept, old) = bench.review(false, &[&bench.own, &older]);
    assert_eq!((kept.len(), old), (6, vec![]));
}

#[test]
fn las_que_trae_forjal_cuentan_aunque_las_de_windows_no_valgan() {
    for windows in [None, Some([14, 27, 0, 0])] {
        let bench = Bench::new(windows);
        let expected = (all_in(&bench.own), vec![]);
        assert_eq!(
            bench.review(true, &[&bench.windows]),
            expected,
            "{windows:?}"
        );
    }
}

#[test]
fn de_las_bibliotecas_de_otros_motores_no_dice_nada() {
    let bench = Bench::new(Some([14, 27, 0, 0]));
    let cuda = vec![LibraryHit {
        pattern: "cudart64_13*.dll".to_string(),
        file_name: "cudart64_13.dll".to_string(),
        directory: bench.windows.to_string_lossy().into_owned(),
    }];
    let mut hits = cuda.clone();
    let old = review(&["cudart64_13*.dll".to_string()], true, &mut hits);
    assert_eq!((hits, old), (cuda, vec![]));
}

/// En la carpeta de un motor que no instaló él, ForJalAI no pone nada: con unas de Windows
/// demasiado viejas no va a arrancar, y hay que decirlo.
#[test]
fn a_un_motor_ajeno_no_le_valen_las_de_forjal() {
    let bench = Bench::new(Some([14, 27, 0, 0]));
    let exe = bench.engine.join("llama-server.exe");
    std::fs::write(&exe, "").unwrap();
    let facts = SystemFacts {
        library_search_directories: vec![bench.windows.to_string_lossy().into_owned()],
        ..crate::engines::system_facts::current()
    };
    let check = || {
        let found = check_batch(&facts, vec![exe.to_string_lossy().into_owned()]);
        let report = &found.reports[0];
        let one = report
            .checks
            .iter()
            .find(|one| one.requirement_id == "visual-cpp-runtime-windows")
            .unwrap();
        let notes: Vec<&str> = report.notes.iter().map(|note| note.code).collect();
        let guidance = one.guidance.as_ref().map(|text| text.code);
        (
            one.status,
            guidance,
            notes
                .iter()
                .filter(|code| **code == "dependency.note.tooOld")
                .count(),
        )
    };
    assert_eq!(
        check(),
        (
            DependencyStatus::Missing,
            Some("dependency.guidance.visualCpp"),
            3
        )
    );
    let receipt = crate::engines::install::RECEIPT_FILE_NAME;
    std::fs::write(bench.engine.join(receipt), "{}").unwrap();
    assert_eq!(check(), (DependencyStatus::Satisfied, None, 0));
}

#[test]
fn el_aviso_dice_que_version_es_y_cual_hace_falta() {
    let bench = Bench::new(Some([14, 27, 29114, 0]));
    let mut notes = Vec::new();
    let kept = usable_libraries(&["msvcp140.dll".to_string()], false, vec![], &mut notes);
    assert_eq!(kept, vec![]);
    let path = bench.windows.join("msvcp140.dll");
    let expected = crate::ui_text::UiText::new("dependency.note.tooOld")
        .text("path", path.to_string_lossy().into_owned())
        .text("version", "14.27")
        .text("minimum", "14.40");
    assert_eq!(notes, vec![expected]);
}

/// Si el guion que hace el instalador y esto no dicen lo mismo, no serviría de nada llevarlas.
#[test]
fn el_instalador_las_deja_donde_forjal_las_busca() {
    let script = include_str!("../../../../scripts/installer.mjs");
    let names = LIBRARIES.map(|name| format!("\"{name}\"")).join(", ");
    let [major, minor, ..] = OLDEST;
    for same in [
        format!("[{names}]"),
        format!("`{FOLDER}/${{name}}`"),
        format!("major !== {major} || minor < {minor}"),
    ] {
        assert!(script.contains(&same), "{same}");
    }
}

/// Con el motor de verdad, sin tocar Windows: `LAWA_VC_ENGINE` es una copia de llama.cpp y
/// `LAWA_VC_RUNTIME` la carpeta de Microsoft con las de su herramienta (`…\Microsoft.VC143.CRT`).
/// Hay que pasarla al cambiar de versión de llama.cpp: si se compila con una herramienta más nueva,
/// las que lleva el instalador pueden no bastar.
#[test]
#[ignore = "manual: arranca una copia de llama.cpp"]
fn con_las_de_forjal_el_motor_arranca() {
    let folder = |name: &str| PathBuf::from(std::env::var(name).expect(name));
    let (engine, own) = (folder("LAWA_VC_ENGINE"), folder("LAWA_VC_RUNTIME"));
    let bench = Bench::new(Some([14, 27, 0, 0]));
    PRETENDED.set(Some((Some(own), bench.windows.clone())));
    let program = engine.join("llama-server.exe");
    let version_of = || {
        let output = std::process::Command::new(&program)
            .arg("--version")
            .output();
        output.expect("arranca").status
    };
    lend(&program);
    let lent = version_in(&engine);
    let status = version_of();
    for name in LIBRARIES {
        std::fs::remove_file(engine.join(name)).unwrap();
    }
    println!("con las {lent:?}: {status}");
    assert!(lent >= Some(OLDEST) && status.success());
}
