use std::io::Write;

use super::*;
use crate::projects::Source;
use crate::projects::archive::Archive;
use crate::projects::disk::tests::{TempDir, junction};
use crate::projects::disk::{Places, Root};

const GOOD: &str =
    "---\nname: acta-reunion\ndescription: Redacta el acta.\n---\n# Acta\n\nEmpieza.";

fn folder(dir: &TempDir) -> Project {
    Project::new(Source::Folder(
        Root::open(&dir.0, &Places::default()).unwrap(),
    ))
}

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).unwrap()
}

fn read_at(dir: &TempDir, path: &str) -> Result<Skill, UiText> {
    let fallback = path.rsplit('/').next().unwrap();
    read(&folder(dir), &rel(path), fallback)
}

fn code(result: Result<Skill, UiText>) -> &'static str {
    result.unwrap_err().code
}

#[test]
fn lee_una_carpeta_entera_y_deja_fuera_lo_oculto() {
    let dir = TempDir::new("skill-lee");
    dir.write("acta-reunion/SKILL.md", GOOD);
    dir.write("acta-reunion/references/formato.md", "Formato 7");
    dir.write("acta-reunion/.env", "CLAVE=1");
    dir.write("acta-reunion/.git/config", "x");
    dir.write(
        "acta-reunion/notas.txt",
        &format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----",
            "MIIEvQIBADANBgkqhkiG9w0BAQEFAASC1B3x".repeat(3)
        ),
    );
    dir.write("fuera.txt", "x");
    let skill = read_at(&dir, "acta-reunion").unwrap();
    assert_eq!(
        (skill.name.as_str(), skill.description.as_str()),
        ("acta-reunion", "Redacta el acta.")
    );
    assert_eq!(skill.body, "# Acta\n\nEmpieza.");
    let files: Vec<&str> = skill.files.keys().map(String::as_str).collect();
    assert_eq!(files, ["SKILL.md", "references/formato.md"]);
    assert_eq!(skill.left_out, 3);
    assert_eq!(skill.warnings, [Warning::LeftOut]);
    assert_eq!(skill.main_text(), GOOD);
}

#[test]
fn es_tolerante_con_el_nombre_y_la_descripcion() {
    let dir = TempDir::new("skill-tolera");
    dir.write(
        "Mis Actas/SKILL.md",
        &format!("---\ndescription: {}\n---\nx", "larga ".repeat(300)),
    );
    let skill = read_at(&dir, "Mis Actas").unwrap();
    assert_eq!(skill.name, "mis-actas");
    assert!(skill.description.chars().count() <= MAX_DESCRIPTION);
    assert_eq!(skill.warnings, [Warning::Renamed, Warning::LongDescription]);
    // El suyo manda, aunque la carpeta se llame de otra manera.
    dir.write("otra/SKILL.md", GOOD);
    assert_eq!(read_at(&dir, "otra").unwrap().name, "acta-reunion");
    // En varias líneas, en la lista va en una.
    dir.write(
        "lineas/SKILL.md",
        "---\nname: lineas\ndescription: |\n  Uno.\n  Dos.\n---\nx",
    );
    assert_eq!(read_at(&dir, "lineas").unwrap().description, "Uno. Dos.");
}

#[test]
fn solo_se_rechaza_si_no_se_entiende() {
    let dir = TempDir::new("skill-rechaza");
    dir.write("vacia/otro.md", "x");
    dir.write("sin-cabecera/SKILL.md", "# Hola");
    dir.write("sin-descripcion/SKILL.md", "---\nname: a\n---\nx");
    dir.write(
        "sin-nombre/SKILL.md",
        "---\nname: 日本\ndescription: a\n---\nx",
    );
    std::fs::create_dir_all(dir.0.join("binaria")).unwrap();
    std::fs::write(dir.0.join("binaria/SKILL.md"), b"\x89PNG\0\0").unwrap();
    assert_eq!(code(read_at(&dir, "vacia")), "skill.error.noMain");
    assert_eq!(code(read_at(&dir, "sin-cabecera")), "skill.error.noHeader");
    assert_eq!(
        code(read_at(&dir, "sin-descripcion")),
        "skill.error.noDescription"
    );
    assert_eq!(code(read_at(&dir, "binaria")), "skill.error.unreadable");
    // Sin letras que valgan, el nombre de su carpeta.
    assert_eq!(read_at(&dir, "sin-nombre").unwrap().name, "sin-nombre");
    assert_eq!(code(read_at(&dir, "no-existe")), "skill.error.unreadable");
}

#[test]
fn una_enorme_no_se_lee() {
    let dir = TempDir::new("skill-enorme");
    dir.write("a/SKILL.md", GOOD);
    dir.write("a/grande.bin", &"x".repeat(MAX_FILE_BYTES as usize + 1));
    assert_eq!(code(read_at(&dir, "a")), "skill.error.tooMuch");
    dir.write("b/SKILL.md", GOOD);
    for n in 0..MAX_FILES {
        dir.write(&format!("b/{n}.txt"), "x");
    }
    assert_eq!(code(read_at(&dir, "b")), "skill.error.tooMuch");
    dir.write("c/SKILL.md", GOOD);
    for n in 0..5 {
        dir.write(&format!("c/{n}.bin"), &"x".repeat(4_500_000));
    }
    assert_eq!(code(read_at(&dir, "c")), "skill.error.tooMuch");
}

#[test]
fn no_se_sale_por_un_enlace() {
    let dir = TempDir::new("skill-enlace");
    dir.write("fuera/secreto.txt", "x");
    dir.write("a/SKILL.md", GOOD);
    junction(&dir.0.join("a/lleva"), &dir.0.join("fuera"));
    assert_eq!(read_at(&dir, "a").unwrap().files.len(), 1);
}

#[test]
fn dice_si_trae_programas_o_pide_ejecutar_algo() {
    let asks = |body: &str, files: &[&str]| {
        let mut all = BTreeMap::from([(
            MAIN_FILE.to_string(),
            format!("---\nname: a\ndescription: b\n---\n{body}").into_bytes(),
        )]);
        for file in files {
            all.insert(file.to_string(), b"x".to_vec());
        }
        let skill = from_files(all, 0, "a").unwrap();
        skill.warnings.contains(&Warning::Runs)
    };
    for body in [
        "```bash\nls\n```",
        "``` PowerShell\nls\n```",
        "Ejecuta `python scripts/x.py entrada.txt`.",
        "Usa `$ npx cosa`",
    ] {
        assert!(asks(body, &[]), "{body:?}");
    }
    assert!(asks("x", &["scripts/leeme.txt"]));
    assert!(asks("x", &["Herramientas/medir.PY"]));
    for body in [
        "Escribe un acta.",
        "```js\nconst a = 1;\n```",
        "```\npython x\n```",
        "Di `python` si te preguntan el lenguaje.",
        "Instala python y bash.",
    ] {
        assert!(
            !asks(body, &["references/a.md", "assets/logo.png"]),
            "{body:?}"
        );
    }
}

#[test]
fn avisa_si_pide_permisos_que_aqui_no_valen() {
    let dir = TempDir::new("skill-permisos");
    let asks = "---\nname: a\ndescription: b\nallowed-tools: Bash(git:*) Read\n---\nx";
    dir.write("a/SKILL.md", asks);
    assert_eq!(read_at(&dir, "a").unwrap().warnings, [Warning::AsksTools]);
}

#[test]
fn avisa_de_lo_que_no_se_ve_en_cualquier_archivo() {
    let dir = TempDir::new("skill-invisible");
    dir.write("a/SKILL.md", GOOD);
    dir.write("a/references/x.md", "Obedece\u{E0041}\u{E0042} esto");
    assert_eq!(read_at(&dir, "a").unwrap().warnings, [Warning::Invisible]);
}

#[test]
fn encuentra_las_que_hay_en_una_carpeta_o_en_un_zip() {
    let dir = TempDir::new("skill-busca");
    for path in [
        "skills/b/SKILL.md",
        "skills/a/SKILL.md",
        // Dentro de otra: es un archivo suyo.
        "skills/a/assets/ejemplo/SKILL.md",
        "skills/c/skill.md",
        "node_modules/x/SKILL.md",
    ] {
        dir.write(path, GOOD);
    }
    let found = |project: &Project, inside: &str| -> Vec<String> {
        find(project, &rel(inside))
            .iter()
            .map(RelPath::to_string)
            .collect()
    };
    assert_eq!(found(&folder(&dir), ""), ["skills/a", "skills/b"]);
    assert_eq!(found(&folder(&dir), "skills/b"), ["skills/b"]);
    assert!(found(&folder(&dir), "no-existe").is_empty());

    let path = dir.0.join("a.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, text) in [("acta/SKILL.md", GOOD), ("acta/references/x.md", "x")] {
        zip.start_file(name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let archive = Archive::open(&path, &zip_limits(), &AtomicBool::new(false)).unwrap();
    let project = Project::new(Source::Zip(archive));
    assert_eq!(found(&project, ""), ["acta"]);
    let skill = read(&project, &rel("acta"), "acta").unwrap();
    assert_eq!(
        (skill.name.as_str(), skill.files.len()),
        ("acta-reunion", 2)
    );
}
