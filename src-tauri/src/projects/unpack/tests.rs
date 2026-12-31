use std::io::Write;

use super::*;
use crate::engines::extract::ExtractLimits;
use crate::projects::disk::Refusal;
use crate::projects::disk::tests::TempDir;

const MAX: u64 = 1024 * 1024;

fn archive(dir: &TempDir, entries: &[(&str, Option<&[u8]>)]) -> Archive {
    let path = dir.0.join("proyecto.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in entries {
        match bytes {
            Some(bytes) => {
                zip.start_file(*name, options).unwrap();
                zip.write_all(bytes).unwrap();
            }
            None => zip.add_directory(*name, options).unwrap(),
        }
    }
    zip.finish().unwrap();
    Archive::open(&path, &ExtractLimits::default(), &AtomicBool::new(false)).unwrap()
}

fn empty(dir: &TempDir, name: &str) -> std::path::PathBuf {
    let path = dir.0.join(name);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn count(folder: &Path) -> usize {
    std::fs::read_dir(folder).unwrap().count()
}

#[test]
fn guarda_el_proyecto_entero_tambien_lo_oculto() {
    let dir = TempDir::new("guarda-zip");
    let every: Vec<u8> = (0..=255).collect();
    let archive = archive(
        &dir,
        &[
            ("src/a.js", Some(b"uno\r\n")),
            ("src/hondo/muy/foto.bin", Some(&every)),
            (".env", Some(b"CLAVE=1")),
            ("vacia/", None),
            ("vacio.txt", Some(b"")),
        ],
    );
    let folder = empty(&dir, "nueva");
    assert_eq!(
        unpack(&archive, &folder, &Places::default(), MAX),
        Ok(Unpacked {
            files: 4,
            left_out: 0
        })
    );
    let read = |name: &str| std::fs::read(folder.join(name)).unwrap();
    assert_eq!(read("src/a.js"), b"uno\r\n");
    assert_eq!(read("src/hondo/muy/foto.bin"), every);
    assert_eq!(read(".env"), b"CLAVE=1");
    assert_eq!(read("vacio.txt"), b"");
    assert!(folder.join("vacia").is_dir());
    assert_eq!(count(&folder), 4);
}

#[test]
fn solo_en_una_carpeta_vacia_que_sirva_para_un_proyecto() {
    let dir = TempDir::new("guarda-donde");
    let archive = archive(&dir, &[("a.txt", Some(b"x"))]);
    let folder = empty(&dir, "con-algo");
    dir.write("con-algo/mio.txt", "mio");
    let into = |path: &Path, places: &Places| unpack(&archive, path, places, MAX);
    assert_eq!(
        into(&folder, &Places::default()),
        Err(UnpackProblem::NotEmpty)
    );
    assert_eq!(count(&folder), 1);
    assert_eq!(
        into(&dir.0.join("no-existe"), &Places::default()),
        Err(UnpackProblem::Folder(RootProblem::Missing))
    );
    let private = empty(&dir, "AppData/dentro");
    let places = Places {
        app_data: Some(dir.0.join("AppData")),
        ..Places::default()
    };
    assert_eq!(
        into(&private, &places),
        Err(UnpackProblem::Folder(RootProblem::AppData))
    );
}

/// Otro programa pone un archivo ahí justo después de mirar que estaba vacía: no se pisa
/// ni se borra. Lo que ya se había guardado, sí.
#[test]
fn lo_que_ponga_otro_mientras_tanto_se_queda() {
    let dir = TempDir::new("guarda-otro");
    let archive = archive(
        &dir,
        &[
            ("a.txt", Some(b"x")),
            ("b/uno.txt", Some(b"x")),
            ("b/z.txt", Some(b"x")),
        ],
    );
    let folder = empty(&dir, "nueva");
    dir.write("nueva/b/z.txt", "de otro");
    let root = Root::open(&folder, &Places::default()).unwrap();
    assert_eq!(put(&archive, &root, MAX), Err(WriteProblem::Exists));
    assert_eq!(
        std::fs::read_to_string(folder.join("b/z.txt")).unwrap(),
        "de otro"
    );
    assert!(!folder.join("a.txt").exists() && !folder.join("b/uno.txt").exists());
}

#[test]
fn si_falla_a_mitad_la_carpeta_queda_vacia() {
    let dir = TempDir::new("guarda-falla");
    let archive = archive(
        &dir,
        &[
            ("a/b/c.txt", Some(b"x")),
            ("vacia/", None),
            ("z/enorme.txt", Some(&[b'x'; 5_000])),
        ],
    );
    let folder = empty(&dir, "nueva");
    assert_eq!(
        unpack(&archive, &folder, &Places::default(), 1_000),
        Err(UnpackProblem::Write(WriteProblem::Refused(Refusal::TooBig)))
    );
    assert_eq!(count(&folder), 0);
}
