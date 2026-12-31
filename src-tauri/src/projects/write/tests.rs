use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;

use super::*;
use crate::projects::diff::tests::Dice;
use crate::projects::disk::Places;
use crate::projects::disk::tests::{TempDir, junction};

fn project(tag: &str) -> (TempDir, Root) {
    let dir = TempDir::new(tag);
    dir.write("p/src/a.txt", "viejo");
    let root = Root::open(&dir.0.join("p"), &Places::default()).unwrap();
    (dir, root)
}

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).unwrap()
}

fn old() -> Digest {
    Digest::of(b"viejo")
}

/// Lo que hay en una carpeta, sin orden: para ver que no queda ningún resto.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn sustituye_lo_que_habia_y_no_deja_restos() {
    let (dir, root) = project("sustituye");
    let path = dir.0.join("p/src/a.txt");
    let created = std::fs::metadata(&path).unwrap().created().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    root.replace_file(&rel("SRC/A.txt"), old(), b"nuevo")
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"nuevo");
    assert_eq!(names(&dir.0.join("p/src")), ["a.txt"]);
    // Es el mismo archivo para Windows, no otro con su nombre.
    assert_eq!(
        std::fs::metadata(&path).unwrap().created().unwrap(),
        created
    );
}

#[test]
fn si_ha_cambiado_no_se_toca() {
    let (dir, root) = project("cambiado");
    dir.write("p/src/a.txt", "otro");
    let path = rel("src/a.txt");
    assert_eq!(
        root.replace_file(&path, old(), b"nuevo"),
        Err(WriteProblem::Changed)
    );
    assert_eq!(
        root.remove_file(&path, old(), 0),
        Err(WriteProblem::Changed)
    );
    assert_eq!(std::fs::read(dir.0.join("p/src/a.txt")).unwrap(), b"otro");
    assert_eq!(names(&dir.0.join("p/src")), ["a.txt"]);
    std::fs::remove_file(dir.0.join("p/src/a.txt")).unwrap();
    assert_eq!(
        root.replace_file(&path, old(), b"nuevo"),
        Err(WriteProblem::Refused(Refusal::NotFound))
    );
}

#[test]
fn crea_el_archivo_y_sus_carpetas_y_los_quita() {
    let (dir, root) = project("crea");
    let path = rel("src/nueva/otra/b.txt");
    assert_eq!(root.create_file(&path, b"hola"), Ok(2));
    let real = dir.0.join("p/src/nueva/otra");
    assert_eq!(std::fs::read(real.join("b.txt")).unwrap(), b"hola");
    assert_eq!(names(&real), ["b.txt"]);
    // El que ya existe no se pisa.
    assert_eq!(root.create_file(&path, b"x"), Err(WriteProblem::Exists));
    assert_eq!(
        root.create_file(&rel("src"), b"x"),
        Err(WriteProblem::Exists)
    );
    assert_eq!(
        root.create_file(&rel("src/a.txt/b.txt"), b"x"),
        Err(WriteProblem::Refused(Refusal::WrongKind))
    );
    // Al deshacer se van las carpetas que creó, y solo esas.
    root.remove_file(&path, Digest::of(b"hola"), 2).unwrap();
    assert_eq!(names(&dir.0.join("p/src")), ["a.txt"]);
}

#[test]
fn al_quitarlo_no_se_lleva_una_carpeta_con_algo_dentro() {
    let (dir, root) = project("quita");
    let path = rel("x/y/b.txt");
    assert_eq!(root.create_file(&path, b"hola"), Ok(2));
    dir.write("p/x/mio.txt", "mio");
    root.remove_file(&path, Digest::of(b"hola"), 2).unwrap();
    assert_eq!(names(&dir.0.join("p/x")), ["mio.txt"]);
}

#[test]
fn si_no_se_puede_crear_no_deja_carpetas_a_medias() {
    let (dir, root) = project("medias");
    // Un nombre que la ruta admite y el disco, con su camino, no.
    let long = "n".repeat(250);
    let deep = format!("nueva/{}", vec![long.as_str(); 3].join("/"));
    let before = names(&dir.0.join("p"));
    // Con `\\?\` Windows admite rutas largas: se crea de verdad y se quita.
    if let Ok(made) = root.create_file(&rel(&deep), b"x") {
        root.remove_file(&rel(&deep), Digest::of(b"x"), made)
            .unwrap();
    }
    assert_eq!(names(&dir.0.join("p")), before);
}

#[test]
fn si_lo_de_dentro_falla_las_carpetas_nuevas_tampoco_quedan() {
    let (dir, root) = project("medias-falla");
    let folder = rel("src/nueva/otra");
    let failed = root.with_folders(&folder, || {
        assert!(dir.0.join("p/src/nueva/otra").is_dir());
        Err(WriteProblem::NoSpace)
    });
    assert_eq!(failed, Err(WriteProblem::NoSpace));
    assert_eq!(names(&dir.0.join("p/src")), ["a.txt"]);
    // Las que ya estaban no son suyas.
    assert_eq!(
        root.with_folders(&rel("src"), || Err(WriteProblem::NoSpace)),
        Err(WriteProblem::NoSpace)
    );
    assert_eq!(names(&dir.0.join("p/src")), ["a.txt"]);
}

#[test]
fn uno_de_solo_lectura_no_se_cambia_ni_se_borra() {
    let (dir, root) = project("solo-lectura");
    let real = dir.0.join("p/src/a.txt");
    let set = |only: bool| {
        let mut permissions = std::fs::metadata(&real).unwrap().permissions();
        permissions.set_readonly(only);
        std::fs::set_permissions(&real, permissions).unwrap();
    };
    set(true);
    let path = rel("src/a.txt");
    assert_eq!(
        root.replace_file(&path, old(), b"nuevo"),
        Err(WriteProblem::ReadOnly)
    );
    assert_eq!(
        root.remove_file(&path, old(), 0),
        Err(WriteProblem::ReadOnly)
    );
    assert_eq!(std::fs::read(&real).unwrap(), b"viejo");
    set(false);
}

#[test]
fn si_otro_programa_lo_tiene_abierto_se_dice() {
    let (dir, root) = project("abierto-por-otro");
    let real = dir.0.join("p/src/a.txt");
    let path = rel("src/a.txt");
    // Escribiendo en él, o sin dejar que nadie lo lea.
    for share in [
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        0,
        FILE_SHARE_READ,
    ] {
        let other = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(share)
            .open(&real)
            .unwrap();
        assert_eq!(
            root.replace_file(&path, old(), b"nuevo"),
            Err(WriteProblem::Refused(Refusal::InUse)),
            "{share}"
        );
        drop(other);
        assert_eq!(std::fs::read(&real).unwrap(), b"viejo");
        assert_eq!(names(&dir.0.join("p/src")), ["a.txt"]);
    }
    // Leyéndolo y dejando hacer, como un editor: no estorba.
    let reader = File::open(&real).unwrap();
    root.replace_file(&path, old(), b"nuevo").unwrap();
    drop(reader);
    assert_eq!(std::fs::read(&real).unwrap(), b"nuevo");
}

#[test]
fn no_se_escribe_por_un_enlace_ni_con_varios_nombres() {
    let (dir, root) = project("enlaces");
    dir.write("fuera/a.txt", "viejo");
    junction(&dir.0.join("p/lleva-fuera"), &dir.0.join("fuera"));
    for path in ["lleva-fuera/a.txt", "lleva-fuera/nueva/b.txt"] {
        assert_eq!(
            root.replace_file(&rel(path), old(), b"nuevo"),
            Err(WriteProblem::Refused(Refusal::Link)),
            "{path}"
        );
        assert_eq!(
            root.create_file(&rel(path), b"nuevo"),
            Err(WriteProblem::Refused(Refusal::Link)),
            "{path}"
        );
    }
    assert_eq!(names(&dir.0.join("fuera")), ["a.txt"]);
    assert_eq!(std::fs::read(dir.0.join("fuera/a.txt")).unwrap(), b"viejo");

    std::fs::hard_link(dir.0.join("p/src/a.txt"), dir.0.join("p/src/b.txt")).unwrap();
    assert_eq!(
        root.replace_file(&rel("src/a.txt"), old(), b"nuevo"),
        Err(WriteProblem::Linked)
    );
}

#[test]
fn una_carpeta_cambiada_por_un_enlace_antes_del_clic_no_engana() {
    let (dir, root) = project("cambiazo");
    dir.write("fuera/a.txt", "viejo");
    std::fs::rename(dir.0.join("p/src"), dir.0.join("p/apartada")).unwrap();
    junction(&dir.0.join("p/src"), &dir.0.join("fuera"));
    assert_eq!(
        root.replace_file(&rel("src/a.txt"), old(), b"nuevo"),
        Err(WriteProblem::Refused(Refusal::Link))
    );
    assert_eq!(std::fs::read(dir.0.join("fuera/a.txt")).unwrap(), b"viejo");
}

#[test]
fn mientras_se_escribe_nadie_mueve_la_carpeta_ni_las_de_encima() {
    let (dir, root) = project("sujeta");
    dir.write("p/a/b/c.txt", "x");
    let held = root.hold(&rel("a/b")).unwrap();
    for (from, to) in [("p/a/b", "p/a/z"), ("p/a", "p/z")] {
        assert!(
            std::fs::rename(dir.0.join(from), dir.0.join(to)).is_err(),
            "{from}"
        );
    }
    drop(held);
    std::fs::rename(dir.0.join("p/a"), dir.0.join("p/z")).unwrap();
}

#[test]
fn quita_los_restos_de_una_escritura_cortada_y_nada_mas() {
    let (dir, root) = project("restos");
    dir.write("p/src/~forjal-0123456789abcdef.tmp", "a medias");
    dir.write(
        "p/src/~forjal-0123456789abcdef.old~RF1924e6a.TMP",
        "a medias",
    );
    // Otro nombre del mismo archivo: se quita el nombre, no lo que hay.
    std::fs::hard_link(
        dir.0.join("p/src/a.txt"),
        dir.0.join("p/src/~forjal-0123456789abcdef.old"),
    )
    .unwrap();
    dir.write("p/src/~forjal-notas.tmp", "mío");
    // Dieciséis letras, como los nuestros, pero no son cifras.
    dir.write("p/src/~forjal-mis-apuntes-2026.tmp", "mío");
    dir.write("p/src/~forjal-0123456789abcdef.txt", "mío");
    root.replace_file(&rel("src/a.txt"), old(), b"nuevo")
        .unwrap();
    assert_eq!(
        names(&dir.0.join("p/src")),
        [
            "a.txt",
            "~forjal-0123456789abcdef.txt",
            "~forjal-mis-apuntes-2026.tmp",
            "~forjal-notas.tmp"
        ]
    );
}

#[test]
fn conserva_los_permisos_del_archivo() {
    let (dir, root) = project("permisos");
    let real = dir.0.join("p/src/a.txt");
    let icacls = |args: &[&str]| {
        let done = Command::new("icacls")
            .arg(&real)
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        String::from_utf8_lossy(&done.stdout).into_owned()
    };
    // «Todos», por su identificador: el nombre cambia con el idioma.
    icacls(&["/grant", "*S-1-1-0:(R)"]);
    let before = icacls(&[]);
    root.replace_file(&rel("src/a.txt"), old(), b"nuevo")
        .unwrap();
    assert_eq!(icacls(&[]), before);
}

/// La otra mitad de la prueba siguiente: escribe sin parar hasta que la matan.
#[test]
#[ignore = "la lanza `si_lo_matan_a_mitad_el_archivo_queda_entero`"]
fn escribe_sin_parar() {
    let Ok(folder) = std::env::var("FORJAL_ESCRIBE_EN") else {
        return;
    };
    let root = Root::open(Path::new(&folder), &Places::default()).unwrap();
    let path = rel("a.txt");
    let (one, two) = (vec![b'1'; 200_000], vec![b'2'; 200_000]);
    println!("empieza");
    loop {
        root.replace_file(&path, Digest::of(&one), &two).unwrap();
        root.replace_file(&path, Digest::of(&two), &one).unwrap();
    }
}

#[test]
fn si_lo_matan_a_mitad_el_archivo_queda_entero() {
    use std::io::{BufRead, BufReader};
    let dir = TempDir::new("matado");
    let real = dir.write("p/a.txt", &"1".repeat(200_000));
    let folder = dir.0.join("p");
    let mut dice = Dice(20_261_223);
    let mut torn = 0;
    // Con más vueltas, a mano: FORJAL_VUELTAS=600.
    let rounds = std::env::var("FORJAL_VUELTAS").map_or(40, |n| n.parse().unwrap());
    for round in 0..rounds {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "projects::write::tests::escribe_sin_parar",
                "--ignored",
                "--nocapture",
            ])
            .env("FORJAL_ESCRIBE_EN", &folder)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        while !lines.next().unwrap().unwrap().contains("empieza") {}
        std::thread::sleep(std::time::Duration::from_micros(
            2_000 + dice.below(25_000) as u64,
        ));
        child.kill().unwrap();
        child.wait().unwrap();
        let bytes = std::fs::read(&real).unwrap_or_default();
        let whole = bytes.len() == 200_000 && bytes.iter().all(|byte| *byte == bytes[0]);
        if !whole {
            torn += 1;
            eprintln!(
                "vuelta {round}: {} bytes, {:?}",
                bytes.len(),
                names(&folder)
            );
            std::fs::write(&real, "1".repeat(200_000)).unwrap();
        }
        if bytes.first() == Some(&b'2') {
            std::fs::write(&real, "1".repeat(200_000)).unwrap();
        }
    }
    assert_eq!(torn, 0);
    // Y los restos se quitan en la escritura siguiente.
    let root = Root::open(&folder, &Places::default()).unwrap();
    root.replace_file(&rel("a.txt"), Digest::of(&vec![b'1'; 200_000]), b"fin")
        .unwrap();
    assert_eq!(names(&folder), ["a.txt"]);
}

#[test]
fn la_huella_se_guarda_y_se_lee() {
    let digest = Digest::of(b"viejo");
    let text = digest.to_string();
    assert_eq!(text.len(), 64);
    assert_eq!(Digest::parse(&text), Some(digest));
    for wrong in ["", "abc", &"g".repeat(64), &"ñ".repeat(32)] {
        assert_eq!(Digest::parse(wrong), None);
    }
}
