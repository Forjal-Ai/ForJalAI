//! Lo que borra el desinstalador, en carpetas de usar y tirar. Los contenedores y los permisos,
//! contra Windows de verdad.

use super::*;
use crate::apps::cage::Access;
use crate::apps::cards::{Card, Folder, Origin};
use crate::projects::disk::Root;
use crate::projects::disk::tests::{TempDir, junction};

const ALL: What = What {
    conversations: true,
    models: true,
};
const NOW: Duration = Duration::ZERO;

fn words(all: &[&str]) -> Option<What> {
    asked(all.iter().map(OsString::from))
}

/// Un equipo con ForJalAI usado: las dos carpetas, y al lado las de otro programa.
fn used(temp: &TempDir) -> Folders {
    let (roaming, local) = (temp.0.join("Roaming"), temp.0.join("Local"));
    for file in [
        "Roaming/com.forjal/conversations.sqlite3",
        "Roaming/com.forjal/attachments/a1/foto.bin",
        "Roaming/com.forjal/llama-profiles/uno.json",
        "Local/com.forjal/EBWebView/Default/ajustes",
        "Local/com.forjal/conversation-memory/b.bin",
        "Local/com.forjal/suelto.log",
        "Local/com.forjal/engines/llama-cpp/llama-server.exe",
        "Local/com.forjal/models/gguf/uno/uno.gguf",
        "Roaming/com.forjal.otro/conversations.sqlite3",
        "Local/com.forjal.otro/models/gguf/otro.gguf",
        "Local/Packages/ajeno/AC/algo",
    ] {
        let path = temp.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }
    Folders::of("com.forjal", &roaming, &local).unwrap()
}

/// Los archivos que quedan, con su ruta.
fn left(temp: &TempDir) -> Vec<String> {
    fn walk(folder: &Path, base: &Path, all: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(&path, base, all);
            } else {
                let name = path.strip_prefix(base).unwrap().to_string_lossy();
                all.push(name.replace('\\', "/"));
            }
        }
    }
    let mut all = Vec::new();
    walk(&temp.0, &temp.0, &mut all);
    all.sort();
    all
}

const OTHERS: [&str; 3] = [
    "Local/Packages/ajeno/AC/algo",
    "Local/com.forjal.otro/models/gguf/otro.gguf",
    "Roaming/com.forjal.otro/conversations.sqlite3",
];

#[test]
fn solo_atiende_a_su_orden_y_ante_la_duda_no_borra() {
    assert_eq!(words(&[]), None);
    assert_eq!(words(&["--leer-documento"]), None);
    assert_eq!(words(&["conversaciones", MARK]), None);
    assert_eq!(words(&[MARK]), Some(What::default()));
    let only = |conversations, models| {
        Some(What {
            conversations,
            models,
        })
    };
    assert_eq!(words(&[MARK, "conversaciones"]), only(true, false));
    assert_eq!(words(&[MARK, "modelos"]), only(false, true));
    assert_eq!(words(&[MARK, "modelos", "conversaciones"]), Some(ALL));
    assert_eq!(words(&[MARK, "modelos", "todo"]), only(false, false));
}

#[test]
fn el_identificador_no_puede_salirse_de_su_sitio() {
    let base = Path::new(r"C:\Users\Ana\AppData\Roaming");
    for bad in ["", ".", "..", r"..\Microsoft", r"a\b", "a/b", r"C:\Windows"] {
        assert!(Folders::of(bad, base, base).is_none(), "{bad}");
    }
    let relative = Path::new("AppData");
    assert!(Folders::of("com.forjal", relative, base).is_none());
    assert!(Folders::of("com.forjal", base, relative).is_none());
}

#[test]
fn sin_pedir_nada_no_toca_nada() {
    let temp = TempDir::new("desinstalar");
    let folders = used(&temp);
    let before = left(&temp);
    assert!(clear(&folders, What::default(), NOW));
    assert_eq!(left(&temp), before);
}

#[test]
fn las_conversaciones_se_van_con_los_ajustes_y_los_modelos_se_quedan() {
    let temp = TempDir::new("desinstalar");
    let folders = used(&temp);
    let what = What {
        conversations: true,
        models: false,
    };
    assert!(clear(&folders, what, NOW));
    let mut expected = vec![
        OTHERS[0],
        OTHERS[1],
        "Local/com.forjal/engines/llama-cpp/llama-server.exe",
        "Local/com.forjal/models/gguf/uno/uno.gguf",
        OTHERS[2],
    ];
    expected.sort_unstable();
    assert_eq!(left(&temp), expected);
}

#[test]
fn los_modelos_se_van_y_las_conversaciones_se_quedan() {
    let temp = TempDir::new("desinstalar");
    let folders = used(&temp);
    let what = What {
        conversations: false,
        models: true,
    };
    assert!(clear(&folders, what, NOW));
    let left = left(&temp);
    assert!(!left.iter().any(|file| file.contains("com.forjal/engines")));
    assert!(!left.iter().any(|file| file.contains("com.forjal/models")));
    assert_eq!(left.len(), 11 - 2);
}

#[test]
fn con_todo_no_queda_nada_suyo_ni_falta_nada_ajeno() {
    let temp = TempDir::new("desinstalar");
    let folders = used(&temp);
    assert!(clear(&folders, ALL, NOW));
    assert_eq!(left(&temp), OTHERS);
    assert!(!folders.roaming.exists() && !folders.local.exists());
    // Y otra vez, sin nada que borrar, tampoco falla.
    assert!(clear(&folders, ALL, NOW));
}

#[test]
fn de_un_enlace_borra_el_enlace_y_no_lo_que_hay_al_otro_lado() {
    let temp = TempDir::new("desinstalar");
    let folders = used(&temp);
    let away = temp.0.join("OtroDisco");
    std::fs::rename(folders.local.join("models"), &away).unwrap();
    junction(&folders.local.join("models"), &away);
    junction(&folders.roaming.join("atajo"), &away);
    assert!(clear(&folders, ALL, NOW));
    assert!(!folders.local.exists() && !folders.roaming.exists());
    assert!(away.join("gguf/uno/uno.gguf").exists());
}

#[test]
fn si_algo_no_se_puede_borrar_lo_dice() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let temp = TempDir::new("desinstalar");
    let folders = used(&temp);
    let busy = folders.local.join("models/gguf/uno/uno.gguf");
    // Abierto sin dejar borrarlo, como lo tendría un motor en marcha.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&busy)
        .unwrap();
    assert!(!clear(&folders, ALL, Duration::from_millis(300)));
    assert!(busy.exists());
    drop(held);
    assert!(clear(&folders, ALL, NOW));
}

/// Una aplicación conectada con una carpeta del usuario: al irse ForJalAI, ni contenedor ni permiso.
#[test]
fn las_aplicaciones_pierden_su_contenedor_y_su_permiso() {
    let temp = TempDir::new("desinstalar");
    let folders = used(&temp);
    let homes = Homes {
        programs: folders.local.join("apps"),
        program_files: None,
        places: Places::default(),
        private: Vec::new(),
    };
    let notes = temp.0.join("Notas");
    std::fs::create_dir(&notes).unwrap();
    std::fs::write(notes.join("a.txt"), "mío").unwrap();
    let rights = |folder: &Path| {
        let out = std::process::Command::new("icacls").arg(folder).output();
        String::from_utf8_lossy(&out.unwrap().stdout).into_owned()
    };
    let before = rights(&notes);

    let cards = Cards::new(folders.roaming.join("apps"));
    let mut card = Card::new("notas".to_string(), "Notas".to_string(), Origin::Here, 1);
    let folder = notes.to_string_lossy().into_owned();
    card.folders = vec![Folder {
        path: folder,
        access: Access::Change,
    }];
    cards.save(&card).unwrap();
    let cage = Cage::open(&homes.container("notas")).unwrap();
    cage.allow(&Root::own(&notes).unwrap(), Access::Change)
        .unwrap();
    assert_ne!(rights(&notes), before);

    // La de verdad de Windows: ahí nacen los contenedores, y hay que verla vaciarse.
    let packages = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Packages");
    let own = packages.join(homes.container("notas"));
    assert!(own.exists());
    let folders = Folders {
        packages,
        ..folders
    };
    assert!(clear(&folders, ALL, NOW));
    assert!(!own.exists());
    assert_eq!(rights(&notes), before);
    assert_eq!(std::fs::read_to_string(notes.join("a.txt")).unwrap(), "mío");
}
