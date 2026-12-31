use super::disk::Places;
use super::disk::tests::TempDir;
use super::*;

const KEY: &str = "-----BEGIN PRIVATE KEY-----\n\
    MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj\n";

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).unwrap()
}

fn open(dir: &TempDir) -> Project {
    Project::new(Source::Folder(
        Root::open(&dir.0, &Places::default()).unwrap(),
    ))
}

fn text(project: &Project, path: &str) -> Result<String, Refusal> {
    project.text(&rel(path), &AtomicBool::new(false))
}

fn seen(project: &Project, path: &str) -> (Vec<String>, Walked) {
    let mut files = Vec::new();
    let walked = project
        .walk(&rel(path), &AtomicBool::new(false), &mut |file, _| {
            files.push(file.to_string());
            true
        })
        .unwrap();
    (files, walked)
}

fn sample(tag: &str) -> TempDir {
    let dir = TempDir::new(tag);
    dir.write("src/b.ts", "b");
    dir.write("src/A.ts", "a");
    dir.write("leeme.md", "hola");
    dir.write(".env", "CLAVE=1");
    dir.write("node_modules/x/index.js", "x");
    dir.write("node_modules/y.js", "y");
    dir
}

#[test]
fn el_arbol_ensena_lo_oculto_con_candado() {
    let dir = sample("arbol");
    let project = open(&dir);
    let items: Vec<(String, bool, Option<Lock>)> = project
        .tree(&RelPath::default())
        .unwrap()
        .into_iter()
        .map(|item| (item.name, item.folder, item.lock))
        .collect();
    assert_eq!(
        items,
        [
            ("node_modules".to_string(), true, Some(Lock::Hidden)),
            ("src".to_string(), true, None),
            (".env".to_string(), false, Some(Lock::Hidden)),
            ("leeme.md".to_string(), false, None),
        ]
    );
}

#[test]
fn el_recorrido_cuenta_lo_oculto_y_no_entra() {
    let dir = sample("recorrido");
    let (files, walked) = seen(&open(&dir), "");
    assert_eq!(files, ["leeme.md", "src/A.ts", "src/b.ts"]);
    // `.env` y `node_modules`, que cuenta una vez.
    assert_eq!(walked.hidden, 2);
}

#[test]
fn lo_oculto_no_se_lee_hasta_que_se_ensena() {
    let dir = sample("ensenar");
    let project = open(&dir);
    assert_eq!(text(&project, ".env"), Err(Refusal::Hidden));
    assert_eq!(text(&project, ".ENV"), Err(Refusal::Hidden));
    project.show(&rel(".env")).unwrap();
    assert_eq!(text(&project, ".env").unwrap(), "CLAVE=1");
    assert_eq!(seen(&project, "").1.hidden, 1);
    // Solo ese, y solo hasta cerrar el proyecto.
    dir.write(".env.local", "OTRA=1");
    assert_eq!(text(&project, ".env.local"), Err(Refusal::Hidden));
    assert_eq!(text(&open(&dir), ".env"), Err(Refusal::Hidden));
}

#[test]
fn se_puede_ensenar_uno_de_una_carpeta_oculta() {
    let dir = sample("ensenar-dentro");
    let project = open(&dir);
    project.show(&rel("node_modules/x/index.js")).unwrap();
    assert_eq!(text(&project, "node_modules/x/index.js").unwrap(), "x");
    assert_eq!(text(&project, "node_modules/y.js"), Err(Refusal::Hidden));
    let (files, _) = seen(&project, "");
    assert!(files.contains(&"node_modules/x/index.js".to_string()));
    assert!(!files.contains(&"node_modules/y.js".to_string()));
    assert_eq!(
        seen(&project, "node_modules").0,
        ["node_modules/x/index.js"]
    );
}

#[test]
fn una_carpeta_oculta_no_se_ensena_entera() {
    let project_dir = sample("ensenar-carpeta");
    let project = open(&project_dir);
    assert_eq!(project.show(&rel("node_modules")), Err(Refusal::WrongKind));
    assert_eq!(project.show(&rel("")), Err(Refusal::WrongKind));
    assert_eq!(project.show(&rel("no.txt")), Err(Refusal::NotFound));
}

#[test]
fn otro_nombre_de_un_archivo_oculto_tambien_lo_esta() {
    let dir = sample("fisico");
    std::fs::hard_link(dir.0.join(".env"), dir.0.join("notas.txt")).unwrap();
    let project = open(&dir);
    assert_eq!(text(&project, "notas.txt"), Err(Refusal::Hidden));
    project.show(&rel(".env")).unwrap();
    assert_eq!(text(&project, "notas.txt").unwrap(), "CLAVE=1");
}

#[test]
fn una_clave_privada_esta_oculta_se_llame_como_se_llame() {
    let dir = sample("clave");
    dir.write("src/notas.txt", KEY);
    let project = open(&dir);
    assert_eq!(text(&project, "src/notas.txt"), Err(Refusal::Hidden));
    // Desde entonces cuenta como oculta, también en el árbol.
    assert_eq!(seen(&project, "").1.hidden, 3);
    let locked = project.tree(&rel("src")).unwrap();
    assert!(
        locked
            .iter()
            .any(|item| item.name == "notas.txt" && item.lock == Some(Lock::Hidden))
    );
    project.show(&rel("src/notas.txt")).unwrap();
    assert_eq!(text(&project, "src/notas.txt").unwrap(), KEY);
}

#[test]
fn lo_que_no_es_texto_o_es_enorme_no_se_lee() {
    let dir = sample("grande");
    std::fs::write(dir.0.join("foto.png"), b"\x89PNG\0\0").unwrap();
    dir.write("grande.log", &"a".repeat(MAX_FILE_BYTES as usize + 1));
    dir.write("justo.log", &"a".repeat(MAX_FILE_BYTES as usize));
    let project = open(&dir);
    assert_eq!(text(&project, "foto.png"), Err(Refusal::NotText));
    assert_eq!(text(&project, "grande.log"), Err(Refusal::TooBig));
    assert!(text(&project, "justo.log").is_ok());
}

#[test]
fn el_recorrido_se_puede_parar() {
    let dir = sample("parar");
    let project = open(&dir);
    let cancel = AtomicBool::new(false);
    let mut files = 0;
    let walked = project
        .walk(&RelPath::default(), &cancel, &mut |_, _| {
            files += 1;
            cancel.store(true, Ordering::Relaxed);
            true
        })
        .unwrap();
    assert!(walked.stopped);
    assert_eq!(files, 1);
}

/// Que exista tampoco se dice: una carpeta oculta y un archivo oculto se
/// contestan como lo que no está.
#[test]
fn de_lo_oculto_no_se_dice_ni_que_es() {
    let dir = sample("oculto-clase");
    let project = open(&dir);
    assert_eq!(text(&project, "node_modules"), Err(Refusal::Hidden));
    assert_eq!(text(&project, "src"), Err(Refusal::WrongKind));
    let walk = |path: &str| {
        project
            .walk(&rel(path), &AtomicBool::new(false), &mut |_, _| true)
            .map(|_| ())
    };
    // Uno que no existe tampoco se distingue.
    for path in ["node_modules", "dist", ".env", ".env.no"] {
        assert_eq!(walk(path), Err(Refusal::Hidden), "{path}");
    }
}

/// Las carpetas también cuentan, y las de más de [`names::MAX_DEPTH`] no se
/// podrían pedir después.
#[test]
fn el_recorrido_tiene_fondo() {
    let dir = sample("fondo");
    let deep = vec!["d"; names::MAX_DEPTH].join("/");
    dir.write(&format!("{deep}/no.txt"), "x");
    dir.write(&format!("{}/si.txt", &deep[..deep.len() - 2]), "x");
    let (files, walked) = seen(&open(&dir), "");
    assert!(walked.cut);
    assert!(files.iter().any(|file| file.ends_with("/si.txt")));
    assert!(!files.iter().any(|file| file.ends_with("/no.txt")));
}

#[test]
fn el_recorrido_tiene_un_tope_y_lo_dice() {
    let dir = sample("tope");
    dir.write("a/b/c/d.txt", "x");
    let project = open(&dir);
    let go = |limit| {
        project
            .walk_up_to(
                limit,
                &RelPath::default(),
                &AtomicBool::new(false),
                &mut |_, _| true,
            )
            .unwrap()
            .cut
    };
    // Siete elementos a la vista: a, b, c, d.txt, leeme.md, src y sus dos… y
    // uno más que ya no cabe.
    assert!(!go(8));
    assert!(go(7));
}
