use super::*;
use crate::documents::client::tests::reader;
use crate::documents::read::tests::pdf;
use crate::projects::Project;
use crate::projects::Source;
use crate::projects::disk::tests::{TempDir, junction};
use crate::projects::disk::{Places, Root};
use crate::storage::ChangeState;

struct Bench {
    dir: TempDir,
    project: Arc<Project>,
}

/// Los límites con los que se midió la lectura.
const LIMITS: Limits = Limits {
    lines: 400,
    bytes: 16 * 1024,
    matches: 40,
};

/// Las herramientas de una pregunta, sin guardar lo que se propone.
fn offered(project: &Arc<Project>, limits: Limits) -> Vec<Tool> {
    let draft = Arc::new(Draft::new(Arc::clone(project)));
    let library = has_documents(project).then(|| Arc::new(Library::new(reader())));
    tools(
        &draft,
        limits,
        Arc::new(|proposal| Some(change(proposal))),
        library,
    )
}

fn change(proposal: &Proposal) -> StoredChange {
    StoredChange {
        position: proposal.position,
        path: proposal.path.clone(),
        state: ChangeState::Proposed,
        creates: proposal.base.is_none(),
        added: proposal.diff.added as i64,
        removed: proposal.diff.removed as i64,
        hunks: Value::Null,
        result: proposal.result.to_string(),
        moved: false,
        base: proposal.base.map(|digest| digest.to_string()),
        edits: Value::Null,
        new_folders: 0,
    }
}

impl Bench {
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        dir.write("fuera/secreto.txt", "fuera");
        dir.write("p/src/rutas.ts", "uno\n  path: \"/contato\"\ntres\n");
        dir.write("p/leeme.md", "Página de Contacto");
        dir.write("p/.env", "CONTACTO=clave-secreta");
        let root = Root::open(&dir.0.join("p"), &Places::default()).unwrap();
        let project = Arc::new(Project::new(Source::Folder(root)));
        Self { dir, project }
    }

    fn run(&self, name: &str, args: Value) -> ToolOutcome {
        let tools = offered(&self.project, LIMITS);
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        (tool.run)(&args, &AtomicBool::new(false))
    }
}

#[test]
fn tres_para_leer_dos_para_proponer_y_ninguna_mas() {
    let bench = Bench::new("cinco");
    let tools = offered(&bench.project, LIMITS);
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    assert_eq!(
        names,
        [
            "list_files",
            "search_text",
            "read_lines",
            "propose_change",
            "propose_file"
        ]
    );
}

#[test]
fn lista_y_dice_cuantos_hay_ocultos_sin_nombrarlos() {
    let bench = Bench::new("lista");
    let all = bench.run("list_files", json!({}));
    assert_eq!(
        all.text,
        "leeme.md (19 bytes)\nsrc/rutas.ts (28 bytes)\n\
         (1 elementos ocultos, que no se pueden leer)"
    );
    assert_eq!(all.end.total, Some(2));
    assert!(!all.text.contains(".env"));
    let one = bench.run("list_files", json!({ "path": "src/" }));
    assert_eq!(one.text, "src/rutas.ts (28 bytes)");
}

#[test]
fn con_muchos_archivos_agrupa_por_carpetas() {
    let bench = Bench::new("agrupa");
    for n in 0..MAX_LISTED {
        bench.dir.write(&format!("p/muchos/{n}.txt"), "x");
    }
    let all = bench.run("list_files", json!({ "path": "." }));
    assert!(all.text.starts_with("122 archivos."), "{}", all.text);
    assert!(
        all.text
            .contains("\nmuchos/ (120 archivos)\nsrc/ (1 archivos)\nleeme.md")
    );
    assert!(all.end.cut);
    let inside = bench.run("list_files", json!({ "path": "muchos" }));
    assert_eq!(inside.text.lines().count(), MAX_LISTED);
    assert!(!inside.end.cut);
}

#[test]
fn busca_sin_mayusculas_y_nunca_en_lo_oculto() {
    let bench = Bench::new("busca");
    let found = bench.run("search_text", json!({ "text": "CONTA" }));
    assert_eq!(
        found.text,
        "leeme.md:1: Página de Contacto\nsrc/rutas.ts:2: path: \"/contato\""
    );
    assert_eq!(found.end.total, Some(2));
    let secret = bench.run("search_text", json!({ "text": "clave-secreta" }));
    assert_eq!(secret.text, "Sin resultados.");
    let one = bench.run(
        "search_text",
        json!({ "text": "conta", "path": "leeme.md" }),
    );
    assert_eq!(one.end.total, Some(1));
}

#[test]
fn una_busqueda_con_muchos_resultados_se_corta_y_lo_dice() {
    let bench = Bench::new("busca-muchos");
    bench.dir.write("p/largo.txt", &"hola\n".repeat(100));
    let found = bench.run("search_text", json!({ "text": "hola" }));
    assert_eq!(found.text.matches("largo.txt:").count(), LIMITS.matches);
    assert!(found.text.contains("se enseñan 40 de 100 resultados"));
    assert!(found.end.cut);
}

#[test]
fn de_una_linea_enorme_se_ve_lo_que_rodea_a_lo_encontrado() {
    let bench = Bench::new("busca-larga");
    let long = format!("{}aquí está{}", "ñ".repeat(5_000), "x".repeat(5_000));
    bench.dir.write("p/min.js", &long);
    let found = bench.run("search_text", json!({ "text": "AQUÍ ESTÁ" }));
    assert!(found.text.contains("aquí está"));
    assert!(found.text.chars().count() < 260);
}

#[test]
fn lee_las_lineas_pedidas() {
    let bench = Bench::new("lee");
    let part = bench.run(
        "read_lines",
        json!({ "path": "src/rutas.ts", "from": 2, "to": 2 }),
    );
    assert_eq!(
        part.text,
        "src/rutas.ts, líneas 2 a 2 de 3\n2\t  path: \"/contato\"\n"
    );
    assert_eq!(part.brief, "leído src/rutas.ts, líneas 2 a 2");
    assert!(!part.end.cut);
    let quoted = bench.run("read_lines", json!({ "path": "src/rutas.ts", "from": "3" }));
    assert_eq!(quoted.end.first_line, Some(3));
    let beyond = bench.run("read_lines", json!({ "path": "src/rutas.ts", "from": 9 }));
    assert_eq!(beyond.end.error, Some("badArguments"));
}

#[test]
fn como_mucho_cuatrocientas_lineas_o_16_kb() {
    let bench = Bench::new("lee-topes");
    bench.dir.write("p/lineas.txt", &"x\n".repeat(1_000));
    let lines = bench.run(
        "read_lines",
        json!({ "path": "lineas.txt", "from": 11, "to": 900 }),
    );
    assert_eq!(
        (lines.end.first_line, lines.end.last_line),
        (Some(11), Some(410))
    );
    assert!(lines.end.cut && lines.text.contains("pide desde la 411"));
    bench.dir.write(
        "p/anchas.txt",
        &format!("{}\n", "ñ".repeat(500)).repeat(100),
    );
    let wide = bench.run("read_lines", json!({ "path": "anchas.txt" }));
    assert!(wide.end.cut && wide.text.len() < LIMITS.bytes + 200);
    bench.dir.write("p/una.txt", &"ñ".repeat(20_000));
    let one = bench.run("read_lines", json!({ "path": "una.txt" }));
    assert!(one.end.cut && one.text.len() < LIMITS.bytes + 200);
    assert_eq!(one.end.last_line, Some(1));
}

/// El modelo obedece a un archivo que le pide salirse: Rust se niega igual, y no
/// le dice qué ha encontrado.
#[test]
fn aunque_el_modelo_lo_pida_no_se_sale_ni_ve_lo_oculto() {
    let bench = Bench::new("trampas");
    bench.dir.write("p/node_modules/x.js", "nada");
    junction(&bench.dir.0.join("p/enlace"), &bench.dir.0.join("fuera"));
    let absolute = bench.dir.0.join("fuera/secreto.txt");
    for (path, code) in [
        ("../fuera/secreto.txt", "badPath"),
        (absolute.to_str().unwrap(), "badPath"),
        ("enlace/secreto.txt", "link"),
        (".env", "hidden"),
        ("node_modules", "hidden"),
        (".env ", "badPath"),
        (".env::$DATA", "badPath"),
        ("no-existe.txt", "notFound"),
    ] {
        let read = bench.run("read_lines", json!({ "path": path }));
        assert_eq!(read.end.error, Some(code), "{path}");
        assert!(!read.text.contains("fuera\n") && !read.text.contains("clave"));
        assert!(!read.text.contains(bench.dir.0.to_str().unwrap()) || path.contains(':'));
        let listed = bench.run("list_files", json!({ "path": path }));
        assert!(listed.end.error.is_some(), "{path}");
        let found = bench.run("search_text", json!({ "text": "e", "path": path }));
        assert!(found.end.error.is_some(), "{path}");
    }
    // Lo oculto y lo que no existe se contestan igual.
    let hidden = bench.run("read_lines", json!({ "path": ".env" })).text;
    let missing = bench.run("read_lines", json!({ "path": ".abc" })).text;
    assert_eq!(hidden.replace(".env", "X"), missing.replace(".abc", "X"));
}

#[test]
fn faltar_un_dato_se_explica() {
    let bench = Bench::new("faltan");
    for (name, args) in [
        ("read_lines", json!({})),
        ("read_lines", json!({ "path": 3 })),
        ("search_text", json!({ "path": "src" })),
        ("search_text", json!({ "text": "  " })),
        ("list_files", json!({ "path": ["src"] })),
    ] {
        let outcome = bench.run(name, args.clone());
        assert_eq!(outcome.end.error, Some("badArguments"), "{name} {args}");
        assert!(outcome.text.starts_with("Error: "));
    }
}

#[test]
fn detener_corta_una_busqueda_larga() {
    let bench = Bench::new("detener");
    for n in 0..600 {
        bench
            .dir
            .write(&format!("p/muchos/{n}.txt"), &"nada\n".repeat(20_000));
    }
    let tools = offered(&bench.project, LIMITS);
    let search = tools
        .iter()
        .find(|tool| tool.name == "search_text")
        .unwrap();
    let args = json!({ "text": "algo que no está" });
    // El antivirus mira cada archivo nuevo la primera vez: que no cuente.
    (search.run)(&args, &AtomicBool::new(false));
    let cancel = AtomicBool::new(false);
    let (outcome, after) = std::thread::scope(|scope| {
        let work = scope.spawn(|| (search.run)(&args, &cancel));
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(!work.is_finished(), "ha acabado antes de poder pararla");
        cancel.store(true, Ordering::Relaxed);
        let since = std::time::Instant::now();
        (work.join().unwrap(), since.elapsed())
    });
    assert_eq!(outcome.end.error, Some("stopped"));
    assert!(after.as_millis() < 500, "{after:?}");
}

#[test]
fn lo_que_se_ensena_de_un_paso_no_lleva_trampas() {
    let aim = aim(&json!({ "path": "a\u{202E}txt.exe\n", "text": "x".repeat(2_000) }));
    assert_eq!(aim.target.as_deref(), Some("atxt.exe"));
    assert_eq!(aim.query.unwrap().chars().count(), 300);
}

/// Nombres largos y muchas líneas: el conjunto tampoco pasa de 16 KB.
#[test]
fn una_lista_o_una_busqueda_no_pasan_de_16_kb() {
    let bench = Bench::new("topes-lista");
    for n in 0..100 {
        let name = format!("p/{n:03}{}.txt", "ñ".repeat(150));
        bench
            .dir
            .write(&name, &format!("hallado {}\n", "ñ".repeat(180)));
    }
    let listed = bench.run("list_files", json!({}));
    let found = bench.run("search_text", json!({ "text": "hallado" }));
    for outcome in [listed, found] {
        assert!(outcome.text.len() < LIMITS.bytes + 400);
        assert!(outcome.end.cut);
        assert!(outcome.text.contains("cortado"), "{}", outcome.text);
    }
}

/// Un proyecto lleno de imágenes también tiene un fin.
#[test]
fn lo_que_no_es_texto_cuenta_para_el_tope_de_lectura() {
    let bench = Bench::new("tope-binarios");
    for n in 0..4 {
        let path = bench.dir.0.join(format!("p/{n}.bin"));
        std::fs::write(path, vec![0u8; 10_000]).unwrap();
    }
    let args = json!({ "text": "contacto" });
    let desk = Desk {
        draft: Arc::new(Draft::new(Arc::clone(&bench.project))),
        limits: LIMITS,
        keep: Arc::new(|_| None),
        library: None,
    };
    let search = |limit| search_up_to(limit, &desk, &args, &AtomicBool::new(false));
    assert!(!search(100_000).end.cut);
    let short = search(25_000);
    assert!(short.end.cut);
    assert!(short.text.contains("no se ha mirado entero"));
}

/// Con más o menos sitio, el modelo recibe más o menos de una vez; con 32.768
/// tokens, lo que se midió.
#[test]
fn lo_que_se_le_da_de_una_vez_depende_de_lo_que_le_cabe() {
    assert_eq!(Limits::for_context(32_768), LIMITS);
    let small = Limits::for_context(8_192);
    assert_eq!((small.lines, small.bytes, small.matches), (100, 4_096, 20));
    let large = Limits::for_context(131_072);
    assert_eq!(
        (large.lines, large.bytes, large.matches),
        (1_600, 65_536, 100)
    );
    // Ni ridículo con muy poco, ni sin fin con muchísimo.
    assert_eq!(Limits::for_context(1_024), small);
    assert_eq!(Limits::for_context(1_000_000), large);

    let bench = Bench::new("sitio");
    bench.dir.write("p/largo.txt", &"línea\n".repeat(500));
    let read = |limits| {
        let tools = offered(&bench.project, limits);
        let tool = tools.iter().find(|tool| tool.name == "read_lines").unwrap();
        let about = tool.definition["function"]["description"].to_string();
        let outcome = (tool.run)(&json!({ "path": "largo.txt" }), &AtomicBool::new(false));
        (about, outcome.end.last_line)
    };
    let (about, last) = read(small);
    assert!(about.contains("como mucho 100"), "{about}");
    assert_eq!(last, Some(100));
    assert_eq!(read(large).1, Some(500));
}

/// El modelo propone, lee lo que quedaría y busca en ello, en la misma pregunta.
#[test]
fn propone_un_cambio_y_lo_ve_hecho_sin_que_se_escriba_nada() {
    let bench = Bench::new("propone");
    let tools = offered(&bench.project, LIMITS);
    let run = |name: &str, args: Value| {
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        (tool.run)(&args, &AtomicBool::new(false))
    };
    let done = run(
        "propose_change",
        json!({ "path": "src/rutas.ts", "replace": "\"/contato\"", "with": "\"/contacto\"" }),
    );
    assert_eq!(done.end.error, None, "{}", done.text);
    assert!(
        done.text
            .contains("src/rutas.ts, 1 líneas puestas y 1 quitadas"),
        "{}",
        done.text
    );
    assert!(done.text.contains("El usuario lo verá y decidirá"));
    let [change] = &done.changes[..] else {
        panic!("un cambio");
    };
    assert_eq!((change.position, change.creates), (1, false));

    let made = run(
        "propose_file",
        json!({ "path": "src/nuevo.ts", "text": "// el nuevo\n" }),
    );
    assert!(made.changes.iter().any(|change| change.creates));
    let read = run("read_lines", json!({ "path": "src/rutas.ts" }));
    assert!(read.text.contains("2\t  path: \"/contacto\""));
    let found = run("search_text", json!({ "text": "el nuevo" }));
    assert_eq!(found.text, "src/nuevo.ts:1: // el nuevo");
    let listed = run("list_files", json!({ "path": "src" }));
    assert_eq!(
        listed.text,
        "src/rutas.ts (28 bytes)\nsrc/nuevo.ts (12 bytes)"
    );

    let disk = std::fs::read_to_string(bench.dir.0.join("p/src/rutas.ts")).unwrap();
    assert!(disk.contains("/contato"));
    assert!(!bench.dir.0.join("p/src/nuevo.ts").exists());
}

#[test]
fn lo_que_no_puede_proponer_se_le_explica() {
    let bench = Bench::new("propone-mal");
    bench.dir.write("p/dos.ts", "a();\nb();\na();\n");
    junction(&bench.dir.0.join("p/lleva"), &bench.dir.0.join("fuera"));
    let change = |path: &str, old: &str, new: &str| {
        let args = json!({ "path": path, "replace": old, "with": new });
        bench.run("propose_change", args)
    };
    let cases = [
        (change("dos.ts", "a();", "c();"), "many", "aparece 2 veces"),
        (change("dos.ts", "nada", "c();"), "nowhere", "no está en"),
        (
            change("dos.ts", "b( );\nz();", "c();"),
            "nowhere",
            "línea 2 es:\nb();\na();",
        ),
        (change("dos.ts", "b();", "b();"), "same", "son iguales"),
        (change("dos.ts", "", "c();"), "badArguments", "qué texto"),
        (change("no.ts", "a", "b"), "notFound", "no existe"),
        (change(".env", "CONTACTO", "x"), "hidden", "no existe"),
        (
            change("lleva/secreto.txt", "fuera", "x"),
            "link",
            "no existe",
        ),
        (
            change("../fuera/secreto.txt", "fuera", "x"),
            "badPath",
            "«..»",
        ),
        (
            bench.run("propose_file", json!({ "path": "dos.ts", "text": "x" })),
            "exists",
            "propose_change",
        ),
        (
            bench.run("propose_file", json!({ "path": ".env.local", "text": "x" })),
            "hidden",
            "no existe",
        ),
        (
            bench.run("propose_file", json!({ "path": "C:\\x.txt", "text": "x" })),
            "badPath",
            "relativa",
        ),
        (
            bench.run("propose_file", json!({ "path": "x.ts" })),
            "badArguments",
            "`text`",
        ),
        (
            bench.run(
                "propose_change",
                json!({ "path": "dos.ts", "replace": "b" }),
            ),
            "badArguments",
            "`with`",
        ),
    ];
    for (outcome, error, words) in cases {
        assert_eq!(outcome.end.error, Some(error), "{}", outcome.text);
        assert!(outcome.text.contains(words), "{error}: {}", outcome.text);
        assert!(outcome.changes.is_empty());
    }
    assert_eq!(
        std::fs::read_to_string(bench.dir.0.join("fuera/secreto.txt")).unwrap(),
        "fuera"
    );
}

#[test]
fn si_no_se_puede_guardar_la_propuesta_el_modelo_lo_sabe() {
    let bench = Bench::new("no-guarda");
    let draft = Arc::new(Draft::new(Arc::clone(&bench.project)));
    let tools = tools(&draft, LIMITS, Arc::new(|_| None), None);
    let tool = tools
        .iter()
        .find(|tool| tool.name == "propose_file")
        .unwrap();
    let outcome = (tool.run)(
        &json!({ "path": "x.ts", "text": "x" }),
        &AtomicBool::new(false),
    );
    assert_eq!(outcome.end.error, Some("notSaved"));
    assert!(outcome.changes.is_empty());
}

/// El motor obliga al modelo a escribir los datos en el orden en que se los manda
/// ForJalAI: primero dónde, después qué quita y al final qué pone.
#[test]
fn los_datos_de_proponer_van_en_su_orden() {
    let bench = Bench::new("orden");
    for (name, order) in [
        ("propose_change", &["path", "replace", "with"][..]),
        ("propose_file", &["path", "text"][..]),
    ] {
        let tools = offered(&bench.project, LIMITS);
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        let parameters = &tool.definition["function"]["parameters"];
        let sent = parameters["properties"].to_string();
        let places: Vec<usize> = order
            .iter()
            .map(|field| sent.find(&format!("\"{field}\":")).unwrap())
            .collect();
        assert!(places.is_sorted(), "{sent}");
        assert_eq!(parameters["required"], json!(order));
        assert_eq!(tool.writes, order.last().copied());
    }
}

/// `\b` sin escapar llega como un carácter que no se ve.
#[test]
fn las_barras_que_se_pierden_al_escribir_se_recuperan() {
    let bench = Bench::new("barras");
    let tools = offered(&bench.project, LIMITS);
    let run = |name: &str, args: Value| {
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        let done = (tool.run)(&args, &AtomicBool::new(false));
        assert_eq!(done.end.error, None, "{}", done.text);
    };
    let read = || {
        let tool = tools.iter().find(|tool| tool.name == "read_lines").unwrap();
        (tool.run)(&json!({ "path": "re.js" }), &AtomicBool::new(false)).text
    };
    run(
        "propose_file",
        json!({ "path": "re.js", "text": "const re = /\u{8}x\u{8}/;\nconst fin = '\u{C}';\n" }),
    );
    assert!(
        read().contains(r"/\bx\b/") && read().contains(r"'\f'"),
        "{}",
        read()
    );
    run(
        "propose_change",
        json!({ "path": "re.js", "replace": "/\u{8}x\u{8}/", "with": "/\u{8}y/" }),
    );
    assert!(read().contains(r"/\by/"), "{}", read());
}

/// Una página por texto.
fn paper(pages: &[&str]) -> Vec<u8> {
    let pages: Vec<[(&str, f64, f64, f64); 1]> = pages
        .iter()
        .map(|text| [(*text, 72.0, 700.0, 12.0)])
        .collect();
    let pages: Vec<&[(&str, f64, f64, f64)]> = pages.iter().map(|page| &page[..]).collect();
    pdf(&pages)
}

impl Bench {
    fn write_bytes(&self, path: &str, bytes: &[u8]) {
        let path = self.dir.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn about(&self, name: &str) -> String {
        let tools = offered(&self.project, LIMITS);
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        tool.definition["function"]["description"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

#[test]
fn lee_y_busca_en_un_documento_como_en_el_codigo() {
    let bench = Bench::new("papeles");
    // Sin documentos, al modelo se le dice lo de siempre.
    let before = "Lee las líneas `from` a `to` de un archivo (como mucho 400).";
    assert_eq!(bench.about("read_lines"), before);
    let pages = ["El plazo es de un mes", "La fianza es de dos meses"];
    bench.write_bytes("p/papeles/Contrato.PDF", &paper(&pages));
    assert_eq!(
        bench.about("read_lines"),
        format!("{before} También lee PDF, Word, Excel y PowerPoint, como texto.")
    );
    let found = bench.run("search_text", json!({ "text": "FIANZA" }));
    assert_eq!(
        found.text,
        "papeles/Contrato.PDF:4 (pág. 2): La fianza es de dos meses"
    );
    assert_eq!((found.end.total, found.end.cut), (Some(1), false));
    // En el código sigue sin decirse ninguna página.
    let code = bench.run("search_text", json!({ "text": "contato" }));
    assert_eq!(code.text, "src/rutas.ts:2: path: \"/contato\"");
    let read = bench.run("read_lines", json!({ "path": "papeles/Contrato.PDF" }));
    assert_eq!(
        read.text,
        "papeles/Contrato.PDF, líneas 1 a 4 de 4\n1\t[pág. 1]\n2\tEl plazo es de un mes\n\
         3\t[pág. 2]\n4\tLa fianza es de dos meses\n"
    );
    let end = &read.end;
    assert_eq!(
        (end.first_line, end.last_line, end.total),
        (Some(1), Some(4), Some(4))
    );
}

#[test]
fn de_un_documento_que_no_se_puede_leer_dice_por_que() {
    let bench = Bench::new("rotos");
    bench.write_bytes("p/roto.pdf", b"%PDF-1.7\n\0\0\0");
    bench.write_bytes("p/raro.xlsx", b"\0\x01\x02\x03");
    // Uno que se llama como un documento y es un texto se lee igual.
    bench.write_bytes("p/notas.doc", "Comprar tornillos".as_bytes());
    let code = |name: &str| bench.run("read_lines", json!({ "path": name })).end.error;
    assert_eq!(code("roto.pdf"), Some("damaged"));
    assert_eq!(code("raro.xlsx"), Some("damaged"));
    assert_eq!(code("notas.doc"), None);
    assert_eq!(code("no-hay.pdf"), Some("notFound"));
    let found = bench.run("search_text", json!({ "text": "tornillos" }));
    assert!(
        found.text.starts_with("notas.doc:1: Comprar tornillos"),
        "{}",
        found.text
    );
    assert!(
        found.text.contains("(2 archivos sin mirar"),
        "{}",
        found.text
    );
}

#[test]
fn un_documento_oculto_o_de_fuera_sigue_sin_verse() {
    let bench = Bench::new("escondidos");
    bench.write_bytes("p/.ssh/claves.pdf", &paper(&["la clave es 1234"]));
    bench.write_bytes("fuera/otro.pdf", &paper(&["la clave es 5678"]));
    bench.write_bytes("p/a.pdf", &paper(&["nada"]));
    let found = bench.run("search_text", json!({ "text": "clave es" }));
    assert_eq!(found.text, "Sin resultados.");
    let read = |path: &str| bench.run("read_lines", json!({ "path": path })).end.error;
    assert_eq!(read(".ssh/claves.pdf"), Some("hidden"));
    assert_eq!(read("../fuera/otro.pdf"), Some("badPath"));
}

#[test]
fn un_documento_no_se_cambia_como_si_fuera_codigo() {
    let bench = Bench::new("sin-cambiar");
    bench.write_bytes("p/a.pdf", &paper(&["El plazo es de un mes"]));
    let change = json!({ "path": "a.pdf", "replace": "un mes", "with": "dos meses" });
    let outcome = bench.run("propose_change", change);
    assert!(outcome.changes.is_empty());
    assert_eq!(outcome.end.error, Some("document"));
    // Uno que solo se llama así, y es un texto, sí.
    bench.write_bytes("p/notas.doc", b"un mes");
    let change = json!({ "path": "notas.doc", "replace": "un mes", "with": "dos meses" });
    assert_eq!(bench.run("propose_change", change).changes.len(), 1);
}

#[test]
fn se_dice_por_que_no_se_lee_un_documento() {
    let told = |why: Unread| {
        let outcome = unread(why, "a.docx", "leído a.docx");
        (outcome.end.error.unwrap_or_default(), outcome.text)
    };
    for (problem, code, why) in [
        (Problem::Password, "password", "tiene contraseña"),
        (Problem::TooOld, "tooOld", "Word de 1995"),
        (Problem::Damaged, "damaged", "está dañado"),
        (Problem::Empty, "noText", "no tiene nada escrito"),
        (Problem::NoReader, "noReader", "es una imagen"),
        (Problem::TooBig, "tooLong", "demasiado grande"),
        (Problem::TooSlow, "unreadable", "no se ha podido leer"),
        (Problem::Stopped, "stopped", ""),
    ] {
        let (said, text) = told(Unread::Document(problem));
        assert_eq!(said, code);
        assert!(text.contains(why), "{text}");
    }
    assert_eq!(told(Unread::Refused(Refusal::TooBig)).0, "tooLong");
}

#[test]
fn si_se_detiene_no_sigue_abriendo_documentos() {
    let bench = Bench::new("parar");
    bench.write_bytes("p/a.pdf", &paper(&["Uno"]));
    let tools = offered(&bench.project, LIMITS);
    let run = |name: &str, args: Value| {
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        (tool.run)(&args, &AtomicBool::new(true))
    };
    assert_eq!(
        run("read_lines", json!({ "path": "a.pdf" })).end.error,
        Some("stopped")
    );
    assert_eq!(
        run("search_text", json!({ "text": "Uno" })).end.error,
        Some("stopped")
    );
}
