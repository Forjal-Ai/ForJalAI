use std::io::Write;

use zip::write::SimpleFileOptions;

use super::*;
use crate::projects::disk::tests::TempDir;

fn build(dir: &TempDir, entries: &[(&str, &[u8])]) -> std::path::PathBuf {
    let path = dir.0.join("proyecto.zip");
    let mut writer = zip::ZipWriter::new(File::create(&path).unwrap());
    for (name, content) in entries {
        if name.ends_with('/') {
            writer
                .add_directory(*name, SimpleFileOptions::default())
                .unwrap();
        } else {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(content).unwrap();
        }
    }
    writer.finish().unwrap();
    path
}

fn open(path: &Path) -> Result<Archive, ExtractError> {
    Archive::open(path, &limits(), &AtomicBool::new(false))
}

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).unwrap()
}

fn reason(error: &ExtractError) -> String {
    error.to_string()
}

#[test]
fn se_lee_sin_descomprimirlo() {
    let dir = TempDir::new("zip");
    let path = build(
        &dir,
        &[
            ("web-main/", b""),
            ("web-main/src/App.tsx", b"hola"),
            ("web-main/leeme.md", b"x"),
        ],
    );
    let archive = open(&path).unwrap();
    let names = |path: &str| -> Vec<(String, bool)> {
        archive
            .entries(&rel(path))
            .unwrap()
            .into_iter()
            .map(|entry| (entry.name, entry.folder))
            .collect()
    };
    assert_eq!(names(""), [("web-main".to_string(), true)]);
    assert_eq!(
        names("web-main"),
        [("leeme.md".to_string(), false), ("src".to_string(), true)]
    );
    let read = |path: &str, max| archive.read(&rel(path), max, &AtomicBool::new(false));
    assert_eq!(read("WEB-MAIN/src/app.tsx", 4).unwrap(), b"hola");
    assert_eq!(read("web-main/src/App.tsx", 3), Err(Refusal::TooBig));
    assert_eq!(read("web-main/src", 9), Err(Refusal::WrongKind));
    assert_eq!(read("web-main/no", 9), Err(Refusal::NotFound));
    assert_eq!(archive.entries(&rel("no")), Err(Refusal::NotFound));
    // En la carpeta solo sigue el .zip.
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn una_ruta_que_se_sale_se_rechaza() {
    for name in [
        "../fuera.txt",
        "a/../../fuera.txt",
        "/raiz.txt",
        "C:/x.txt",
        "a\\..\\b",
    ] {
        let dir = TempDir::new("zip-ruta");
        let path = build(&dir, &[("bien.txt", b"x"), (name, b"x")]);
        let error = open(&path).expect_err(name);
        assert_eq!(error.code(), "unsafeEntryPath", "{name}");
    }
}

#[test]
fn un_enlace_dentro_se_rechaza() {
    let dir = TempDir::new("zip-enlace");
    let path = dir.0.join("proyecto.zip");
    let mut writer = zip::ZipWriter::new(File::create(&path).unwrap());
    writer
        .start_file(
            "enlace",
            SimpleFileOptions::default()
                .system(zip::System::Unix)
                .external_attributes(0o120_777u32 << 16),
        )
        .unwrap();
    writer.write_all(b"/etc/passwd").unwrap();
    writer.finish().unwrap();
    assert_eq!(open(&path).unwrap_err().code(), "symlinkEntry");
}

#[test]
fn uno_cifrado_se_rechaza() {
    let dir = TempDir::new("zip-cifrado");
    let path = build(&dir, &[("a.txt", b"x")]);
    // La marca de «cifrado», en la cabecera del archivo y en el índice.
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[6] |= 1;
    let index = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    bytes[index + 8] |= 1;
    std::fs::write(&path, bytes).unwrap();
    let error = open(&path).unwrap_err();
    assert!(
        matches!(error.code(), "encryptedEntry" | "invalidArchive"),
        "{error}"
    );
}

/// Muchísimo en muy poco: se para en el tope, por lo que ocupa de verdad.
#[test]
fn una_bomba_se_rechaza() {
    let dir = TempDir::new("zip-bomba");
    let zeros = vec![0u8; 3_000_000];
    let path = build(&dir, &[("a", &zeros), ("b", &zeros), ("c", &zeros)]);
    assert!(std::fs::metadata(&path).unwrap().len() < 20_000);
    let small = ExtractLimits {
        max_total_bytes: 8_000_000,
        ..limits()
    };
    let error = Archive::open(&path, &small, &AtomicBool::new(false)).unwrap_err();
    assert!(
        reason(&error).contains("extract.reason.totalSize"),
        "{error}"
    );
}

/// Declara 10 bytes y trae tres millones.
#[test]
fn lo_que_declara_no_se_cree() {
    let dir = TempDir::new("zip-miente");
    let path = build(&dir, &[("a", &vec![0u8; 3_000_000])]);
    let mut bytes = std::fs::read(&path).unwrap();
    let index = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    for at in [22, index + 24] {
        bytes[at..at + 4].copy_from_slice(&10u32.to_le_bytes());
    }
    std::fs::write(&path, bytes).unwrap();
    let small = ExtractLimits {
        max_file_bytes: 1_000_000,
        ..limits()
    };
    assert!(Archive::open(&path, &small, &AtomicBool::new(false)).is_err());
}

#[test]
fn demasiadas_entradas_se_rechazan() {
    let dir = TempDir::new("zip-entradas");
    let path = build(&dir, &[("a", b""), ("b", b""), ("c", b"")]);
    let small = ExtractLimits {
        max_entries: 2,
        ..limits()
    };
    let error = Archive::open(&path, &small, &AtomicBool::new(false)).unwrap_err();
    assert!(reason(&error).contains("extract.reason.entryCount"));
}

#[test]
fn dos_archivos_con_el_mismo_nombre_se_rechazan() {
    for (one, other) in [("a.txt", "A.TXT"), ("a", "a/b.txt"), ("a/b.txt", "a")] {
        let dir = TempDir::new("zip-repetido");
        let path = build(&dir, &[(one, b"x"), (other, b"y")]);
        let error = open(&path).expect_err(one);
        assert!(
            reason(&error).contains("extract.reason.repeated"),
            "{error}"
        );
    }
}

#[test]
fn lo_que_no_es_un_zip_se_dice() {
    let dir = TempDir::new("zip-falso");
    let path = dir.write("proyecto.zip", "esto no es un zip");
    assert_eq!(open(&path).unwrap_err().code(), "invalidArchive");
}

/// Un proyecto de Linux puede traer `aux.c`: se abre igual, sin ese archivo.
#[test]
fn un_nombre_que_windows_no_admite_no_estorba() {
    let dir = TempDir::new("zip-nombres");
    let path = build(&dir, &[("src/aux.c", b"x"), ("src/main.c", b"x")]);
    let archive = open(&path).unwrap();
    assert_eq!(archive.unusable, 1);
    assert_eq!(archive.entries(&rel("src")).unwrap().len(), 1);
}

#[test]
fn mientras_esta_abierto_nadie_lo_cambia() {
    let dir = TempDir::new("zip-abierto");
    let path = build(&dir, &[("a.txt", b"x")]);
    let archive = open(&path).unwrap();
    assert!(std::fs::write(&path, b"otro").is_err());
    drop(archive);
    assert!(std::fs::write(&path, b"otro").is_ok());
}

#[test]
fn abrirlo_se_puede_cancelar() {
    let dir = TempDir::new("zip-cancelar");
    let path = build(&dir, &[("a.txt", b"x")]);
    let error = Archive::open(&path, &limits(), &AtomicBool::new(true)).unwrap_err();
    assert_eq!(error, ExtractError::Cancelled);
}

fn patch(path: &Path, change: impl FnOnce(&mut Vec<u8>)) {
    let mut bytes = std::fs::read(path).unwrap();
    change(&mut bytes);
    std::fs::write(path, bytes).unwrap();
}

/// Dónde empieza cada entrada del índice.
fn index_entries(bytes: &[u8]) -> Vec<usize> {
    (0..bytes.len().saturating_sub(4))
        .filter(|&at| &bytes[at..at + 4] == b"PK\x01\x02")
        .collect()
}

/// Dos nombres para los mismos bytes: así se hacen las bombas que no lo parecen.
#[test]
fn dos_entradas_que_comparten_bytes_se_rechazan() {
    let dir = TempDir::new("zip-solapado");
    let path = build(&dir, &[("a.txt", b"hola"), ("b.txt", b"hola")]);
    patch(&path, |bytes| {
        let second = index_entries(bytes)[1];
        bytes[second + 42..second + 46].fill(0);
    });
    let error = open(&path).unwrap_err();
    assert!(reason(&error).contains("overlap"), "{error}");
}

/// Con el nombre idéntico, quien lee el índice se queda con uno y no lo dice.
#[test]
fn el_mismo_nombre_dos_veces_se_rechaza() {
    let dir = TempDir::new("zip-gemelo");
    let path = build(&dir, &[("a.txt", b"uno"), ("b.txt", b"dos")]);
    patch(&path, |bytes| {
        while let Some(at) = bytes.windows(5).position(|w| w == b"b.txt") {
            bytes[at] = b'a';
        }
    });
    let error = open(&path).unwrap_err();
    assert!(
        reason(&error).contains("extract.reason.repeated"),
        "{error}"
    );
}

/// Pocas entradas con muchas carpetas dentro de otras también cuentan.
#[test]
fn las_carpetas_que_se_dan_por_hechas_cuentan() {
    let dir = TempDir::new("zip-carpetas");
    let path = build(&dir, &[("a/b/c/d/e/f.txt", b"x")]);
    let small = ExtractLimits {
        max_entries: 5,
        ..limits()
    };
    let error = Archive::open(&path, &small, &AtomicBool::new(false)).unwrap_err();
    assert!(reason(&error).contains("extract.reason.entryCount"));
}

/// Una ruta que después no se podría pedir.
#[test]
fn una_ruta_larguisima_no_estorba() {
    let dir = TempDir::new("zip-larga");
    let long = vec!["n".repeat(200); 6].join("/");
    let path = build(&dir, &[(&long, b"x"), ("bien.txt", b"x")]);
    let archive = open(&path).unwrap();
    assert_eq!(archive.unusable, 1);
    assert_eq!(archive.entries(&RelPath::default()).unwrap().len(), 1);
}

#[test]
fn uno_enorme_no_se_mira_por_dentro() {
    let dir = TempDir::new("zip-enorme");
    let path = dir.0.join("proyecto.zip");
    let file = File::create(&path).unwrap();
    file.set_len(MAX_ARCHIVE_BYTES + 1).unwrap();
    drop(file);
    assert_eq!(open(&path).unwrap_err().code(), "tooLarge");
}

/// La biblioteca ya corta en lo que declara cada archivo. Por si dejara de
/// hacerlo, lo que se lee se cuenta aquí también.
#[test]
fn lo_que_se_lee_se_cuenta_archivo_a_archivo() {
    let small = ExtractLimits {
        max_file_bytes: 100_000,
        ..limits()
    };
    let go = |size: usize| {
        let bytes = vec![0u8; size];
        measure(
            &mut bytes.as_slice(),
            &mut 0,
            &small,
            &AtomicBool::new(false),
        )
    };
    assert_eq!(go(100_000).unwrap(), 100_000);
    assert!(reason(&go(100_001).unwrap_err()).contains("extract.reason.fileSize"));
}
