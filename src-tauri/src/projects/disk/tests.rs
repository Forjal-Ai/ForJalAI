use std::io::Read;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows_sys::Win32::Storage::FileSystem::{GetShortPathNameW, SetFileAttributesW};

use super::*;

/// Una carpeta de usar y tirar. Al borrarla no se entra en las uniones.
pub(crate) struct TempDir(pub PathBuf);

impl TempDir {
    pub(crate) fn new(tag: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("forjal-{tag}-{:x}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(crate) fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn junction(link: &Path, target: &Path) {
    // `mklink` toma las barras normales por opciones.
    let own = |path: &Path| path.to_string_lossy().replace('/', "\\");
    let done = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(own(link))
        .arg(own(target))
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

/// Un proyecto con un secreto fuera, al lado.
fn project(tag: &str) -> (TempDir, Root) {
    let dir = TempDir::new(tag);
    dir.write("fuera/secreto.txt", "fuera");
    dir.write("proyecto/src/a.txt", "dentro");
    dir.write("proyecto/.env", "CLAVE=1");
    let root = Root::open(&dir.0.join("proyecto"), &Places::default()).unwrap();
    (dir, root)
}

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).unwrap()
}

fn read(root: &Root, path: &str) -> Result<String, Refusal> {
    let mut opened = root.file(&rel(path))?;
    let mut text = String::new();
    opened.file.read_to_string(&mut text).unwrap();
    Ok(text)
}

#[test]
fn lee_lo_que_esta_dentro_sin_mirar_mayusculas() {
    let (_dir, root) = project("lee");
    assert_eq!(read(&root, "src/a.txt").unwrap(), "dentro");
    assert_eq!(read(&root, "SRC\\A.TXT").unwrap(), "dentro");
    assert_eq!(read(&root, "src/no.txt"), Err(Refusal::NotFound));
    assert_eq!(read(&root, "no/a.txt"), Err(Refusal::NotFound));
    assert_eq!(read(&root, "src"), Err(Refusal::WrongKind));
    assert_eq!(root.entries(&rel("src/a.txt")), Err(Refusal::WrongKind));
}

#[test]
fn una_union_hacia_fuera_no_se_sigue() {
    let (dir, root) = project("union");
    // Creada con la carpeta ya abierta. Se para en ella, sin abrir lo que hay
    // detrás: podría ser otro equipo.
    junction(&dir.0.join("proyecto/enlace"), &dir.0.join("fuera"));
    assert_eq!(read(&root, "enlace/secreto.txt"), Err(Refusal::Link));
    assert_eq!(read(&root, "enlace/no-existe.txt"), Err(Refusal::Link));
    assert_eq!(root.entries(&rel("enlace")), Err(Refusal::Link));
    let entries = root.entries(&RelPath::default()).unwrap();
    assert!(
        entries
            .iter()
            .any(|entry| entry.name == "enlace" && entry.link)
    );
}

#[test]
fn una_union_hacia_dentro_tampoco() {
    let (dir, root) = project("union-dentro");
    junction(&dir.0.join("proyecto/otra"), &dir.0.join("proyecto/src"));
    assert_eq!(read(&root, "otra/a.txt"), Err(Refusal::Link));
}

#[test]
fn una_carpeta_cambiada_por_una_union_despues_de_abrir_no_cuela() {
    let (dir, root) = project("cambio");
    dir.write("proyecto/sub/secreto.txt", "dentro");
    assert_eq!(read(&root, "sub/secreto.txt").unwrap(), "dentro");
    std::fs::remove_dir_all(dir.0.join("proyecto/sub")).unwrap();
    junction(&dir.0.join("proyecto/sub"), &dir.0.join("fuera"));
    assert_eq!(read(&root, "sub/secreto.txt"), Err(Refusal::Link));
}

/// Otro programa cambia la carpeta por una unión, y al revés, sin parar.
#[test]
fn ni_cambiandola_mientras_se_lee() {
    let (dir, root) = project("carrera");
    let sub = dir.0.join("proyecto/sub");
    let (real, link) = (dir.0.join("real"), dir.0.join("falsa"));
    dir.write("real/secreto.txt", "dentro");
    junction(&link, &dir.0.join("fuera"));
    std::fs::rename(&real, &sub).unwrap();
    let stop = AtomicBool::new(false);
    let (mut inside, mut refused) = (0, 0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                let _ = std::fs::rename(&sub, &real);
                let _ = std::fs::rename(&link, &sub);
                let _ = std::fs::rename(&sub, &link);
                let _ = std::fs::rename(&real, &sub);
            }
        });
        for _ in 0..4_000 {
            match read(&root, "sub/secreto.txt") {
                Ok(text) => {
                    assert_eq!(text, "dentro");
                    inside += 1;
                }
                Err(_) => refused += 1,
            }
        }
        stop.store(true, Ordering::Relaxed);
    });
    assert!(inside > 0 && refused > 0, "{inside} dentro, {refused} no");
}

#[test]
fn un_enlace_simbolico_no_se_sigue() {
    let (dir, root) = project("simbolico");
    let link = dir.0.join("proyecto/enlace.txt");
    let made = std::os::windows::fs::symlink_file(dir.0.join("fuera/secreto.txt"), &link);
    if made.is_err() {
        // Windows pide permiso de administrador o el modo de desarrollador.
        eprintln!("SIN PROBAR: este equipo no deja crear enlaces simbólicos");
        return;
    }
    assert_eq!(read(&root, "enlace.txt"), Err(Refusal::Link));
}

#[test]
fn un_enlace_fisico_dice_todos_sus_nombres() {
    let (dir, root) = project("fisico");
    let inside = dir.0.join("proyecto");
    std::fs::hard_link(inside.join(".env"), inside.join("notas.txt")).unwrap();
    let opened = root.file(&rel("notas.txt")).unwrap();
    assert_eq!(opened.aliases, [rel(".env")]);
    assert!(root.file(&rel("src/a.txt")).unwrap().aliases.is_empty());
}

#[test]
fn un_enlace_fisico_a_algo_de_fuera_no_se_lee() {
    let (dir, root) = project("fisico-fuera");
    std::fs::hard_link(
        dir.0.join("fuera/secreto.txt"),
        dir.0.join("proyecto/notas.txt"),
    )
    .unwrap();
    assert_eq!(read(&root, "notas.txt"), Err(Refusal::Outside));
}

#[test]
fn un_nombre_corto_no_abre_el_largo() {
    let (dir, root) = project("corto");
    let long: Vec<u16> = dir
        .0
        .join("proyecto\\.env")
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut short = vec![0u16; 1_024];
    // SAFETY: memoria propia y su tamaño.
    let length =
        unsafe { GetShortPathNameW(long.as_ptr(), short.as_mut_ptr(), short.len() as u32) };
    let short = String::from_utf16_lossy(&short[..length as usize]);
    let name = short.rsplit('\\').next().unwrap();
    if !name.contains('~') {
        eprintln!("SIN PROBAR: este disco no da nombres cortos");
        return;
    }
    assert_eq!(read(&root, name), Err(Refusal::Link), "{name}");
}

/// OneDrive no está configurado en el equipo de pruebas: se imita con el
/// atributo que Windows pone a lo que no está en el disco.
#[test]
fn lo_que_solo_esta_en_la_nube_no_se_descarga() {
    let (dir, root) = project("nube");
    let path = dir.write("proyecto/nube.txt", "x");
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: la cadena acaba en NUL y vive durante la llamada.
    assert_ne!(
        unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_OFFLINE) },
        0
    );
    assert_eq!(read(&root, "nube.txt"), Err(Refusal::Cloud));
    let entries = root.entries(&RelPath::default()).unwrap();
    assert!(
        entries
            .iter()
            .any(|entry| entry.name == "nube.txt" && entry.cloud)
    );
}

#[test]
fn lista_una_carpeta_grande_entera() {
    let (dir, root) = project("lista");
    for n in 0..700 {
        dir.write(
            &format!("proyecto/muchos/un-nombre-largo-de-verdad-{n:04}.txt"),
            "abc",
        );
    }
    let entries = root.entries(&rel("muchos")).unwrap();
    assert_eq!(entries.len(), 700);
    assert!(entries.iter().all(|entry| entry.size == 3 && !entry.folder));
}

#[test]
fn no_se_abre_lo_que_guarda_contrasenas_ni_todo_el_equipo() {
    let dir = TempDir::new("sitios");
    for folder in [
        "windows/system32",
        "usuarios/yo/AppData/Roaming/x",
        "usuarios/yo/proyectos/web",
        "usuarios/yo/.ssh",
        "usuarios/otra/x",
        "usuarios/otra/AppData/Local/x",
        "suelto/repo/.git",
    ] {
        std::fs::create_dir_all(dir.0.join(folder)).unwrap();
    }
    let places = Places {
        windows: Some(dir.0.join("windows")),
        profile: Some(dir.0.join("usuarios/yo")),
        app_data: Some(dir.0.join("usuarios/yo/AppData")),
    };
    let open = |path: &str| Root::open(&dir.0.join(path), &places).map(|_| ());
    assert_eq!(open("windows"), Err(RootProblem::Windows));
    assert_eq!(open("windows/system32"), Err(RootProblem::Windows));
    assert_eq!(open("usuarios/yo"), Err(RootProblem::WholeUser));
    assert_eq!(open("USUARIOS/YO"), Err(RootProblem::WholeUser));
    assert_eq!(open("usuarios"), Err(RootProblem::WholeUser));
    assert_eq!(open("usuarios/otra"), Err(RootProblem::WholeUser));
    assert_eq!(open("usuarios/yo/AppData"), Err(RootProblem::AppData));
    assert_eq!(
        open("usuarios/yo/AppData/Roaming/x"),
        Err(RootProblem::AppData)
    );
    assert_eq!(
        open("usuarios/otra/AppData/Local/x"),
        Err(RootProblem::AppData)
    );
    assert_eq!(open("usuarios/yo/.ssh"), Err(RootProblem::Credentials));
    assert_eq!(open("suelto/repo/.git"), Err(RootProblem::Credentials));
    assert_eq!(open("no-existe"), Err(RootProblem::Missing));
    assert_eq!(open("usuarios/yo/proyectos/web"), Ok(()));
    assert_eq!(open("suelto/repo"), Ok(()));
    // Por una unión se llega al mismo sitio.
    junction(&dir.0.join("atajo"), &dir.0.join("usuarios/yo"));
    assert_eq!(open("atajo"), Err(RootProblem::WholeUser));

    assert_eq!(
        Root::open(Path::new("C:\\"), &Places::default()).map(|_| ()),
        Err(RootProblem::WholeDrive)
    );
    let file = dir.write("suelto/a.txt", "x");
    assert_eq!(
        Root::open(&file, &places).map(|_| ()),
        Err(RootProblem::NotFolder)
    );
}

#[test]
fn la_ruta_que_se_ensena_no_lleva_el_prefijo_interno() {
    let (dir, root) = project("ruta");
    assert!(!root.path().starts_with("\\\\?\\"));
    assert!(root.path().ends_with("\\proyecto"));
    drop(dir);
}

/// Los nombres se piden por la ruta, no por el archivo abierto: si entre una cosa
/// y la otra cambian el archivo, son los de otro.
#[test]
fn los_nombres_de_otro_archivo_no_valen() {
    let (dir, root) = project("fisico-otro");
    let inside = dir.0.join("proyecto");
    std::fs::hard_link(inside.join("src/a.txt"), inside.join("b.txt")).unwrap();
    std::fs::hard_link(inside.join(".env"), inside.join("c.txt")).unwrap();
    let of = |name: &str| {
        let (_file, info) = root.checked(&rel(name)).unwrap();
        identity(&info)
    };
    let (own, other) = (of("b.txt"), of("c.txt"));
    assert_eq!(root.aliases(&rel("b.txt"), 2, own).unwrap().len(), 1);
    assert_eq!(
        root.aliases(&rel("b.txt"), 2, other),
        Err(Refusal::Unreadable)
    );
}

#[test]
fn un_zip_de_la_red_o_de_la_nube_no_se_abre() {
    let dir = TempDir::new("sitio-zip");
    let path = dir.write("a.zip", "x");
    assert_eq!(check_file(&path), Ok(()));
    assert_eq!(
        check_file(Path::new("\\\\servidor\\carpeta\\a.zip")),
        Err(FileProblem::Network)
    );
    assert_eq!(check_file(&dir.0.join("no.zip")), Err(FileProblem::Missing));
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: la cadena acaba en NUL y vive durante la llamada.
    assert_ne!(
        unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_OFFLINE) },
        0
    );
    assert_eq!(check_file(&path), Err(FileProblem::Cloud));
}
