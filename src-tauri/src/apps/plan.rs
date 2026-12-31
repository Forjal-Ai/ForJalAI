//! De la ficha de una aplicación a su arranque (T9, fase 2b): la orden entera, que es lo
//! que el usuario confirma en la ventana de Windows, y los permisos con los que nace.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use sha2::{Digest as _, Sha256};

use super::cage::{Access, Cage, CageProblem, Unseen};
use super::cards::{Card, Folder, Start};
use super::keeper::{Plan, Still};
use super::ready::FOLDER;
use super::secrets::{in_args, to_hide};
use crate::processes::Confinement;
use crate::projects::disk::{Places, Root, RootProblem};
use crate::projects::open::root_problem;
use crate::projects::write::Digest;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// La que más ha pedido de las 24 probadas, 160 MB.
const MEMORY: usize = 512 * 1024 * 1024;
/// Sin encerrar puede abrir otros programas, como un navegador, y cuentan todos juntos.
const MEMORY_LOOSE: usize = 2 * 1024 * 1024 * 1024;
/// Lo que se mira antes de cada llamada por si se ha traído algo a sus carpetas.
const MEND: Duration = Duration::from_millis(700);
/// Carpetas hacia arriba en las que se busca el proyecto de un guion.
const UP: usize = 4;
/// Lo que se añade para que Node funcione encerrado ([`BOOT_FILE`]).
pub(crate) const BOOT: &str = include_str!("arranque.cjs");
pub(crate) const BOOT_FILE: &str = "arranque.cjs";
/// Y para que Python tenga carpetas temporales. Lo carga él al empezar, por su nombre.
const HELP: &str = include_str!("ayuda.py");
const HELP_FILE: &str = "sitecustomize.py";
/// Lo que ve de lo del equipo una que va sin encerrar.
const LOOSE_VARIABLES: [&str; 20] = [
    "SystemRoot",
    "windir",
    "ComSpec",
    "PATHEXT",
    "PATH",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "OS",
    "USERNAME",
    "PUBLIC",
];

/// Dónde está cada cosa.
#[derive(Debug, Clone)]
pub(crate) struct Homes {
    /// Los programas instalados: `…\AppData\Local\<ForJalAI>\apps`.
    pub programs: PathBuf,
    /// `Archivos de programa`: ahí puede haber ya un Node.
    pub program_files: Option<PathBuf>,
    /// Lo que no se puede dar como carpeta.
    pub places: Places,
    /// Las carpetas de datos de ForJalAI: su base, sus fichas y sus claves.
    pub private: Vec<PathBuf>,
}

impl Homes {
    /// Todo lo de una aplicación.
    pub(crate) fn own(&self, id: &str) -> PathBuf {
        self.programs.join(id)
    }

    /// Donde puede guardar lo que quiera.
    pub(crate) fn data(&self, id: &str) -> PathBuf {
        self.own(id).join("datos")
    }

    /// Node y Python, que comparten todas. Un identificador no empieza por `_`.
    pub(crate) fn common(&self) -> PathBuf {
        self.programs.join("_comun")
    }

    /// El nombre de su contenedor. Los contenedores son del usuario de Windows y no de
    /// ForJalAI: sin la huella de su carpeta, dos copias de ForJalAI compartirían el permiso.
    pub(crate) fn container(&self, id: &str) -> String {
        let place = self.programs.to_string_lossy().to_lowercase();
        let mark = Digest::of(place.as_bytes()).to_string();
        format!("Forjal.{}.{id}", &mark[..8])
    }
}

/// La orden de arranque, entera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Order {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub variables: Vec<String>,
    pub caged: bool,
    pub internet: bool,
    pub folders: Vec<Folder>,
    /// Carpetas del equipo en las que está el propio programa. Encerrada, también las lee.
    pub reads: Vec<String>,
    /// Cambia si cambia algo de lo anterior, o el programa.
    pub fingerprint: String,
}

fn gone(path: &Path) -> UiText {
    UiText::new("app.error.programGone").text("path", path.to_string_lossy().into_owned())
}

/// Las huellas de los programas ya mirados. Leer uno entero lleva hasta una décima de
/// segundo, y la lista de aplicaciones se pide a menudo.
#[derive(Default)]
pub(crate) struct Digests(Mutex<HashMap<PathBuf, (u64, Option<SystemTime>, String)>>);

impl Digests {
    /// La de un archivo. Con `fresh` se lee siempre: es lo que se hace antes de
    /// arrancarlo. Si no, vale la de antes mientras no cambie de tamaño ni de fecha.
    pub(crate) fn of(&self, path: &Path, fresh: bool) -> Result<String, UiText> {
        let info = std::fs::metadata(path).map_err(|_| gone(path))?;
        let now = (info.len(), info.modified().ok());
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !fresh
            && let Some((size, date, digest)) = known.get(path)
            && (*size, *date) == now
        {
            return Ok(digest.clone());
        }
        let digest = digest_of(path)?;
        known.insert(path.to_path_buf(), (now.0, now.1, digest.clone()));
        Ok(digest)
    }
}

/// El SHA-256 de un archivo, sin cargarlo entero.
fn digest_of(path: &Path) -> Result<String, UiText> {
    let mut file = std::fs::File::open(path).map_err(|_| gone(path))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut chunk).map_err(|_| gone(path))?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(crate::engines::download::to_hex(&hasher.finalize()))
}

/// ¿Es una ruta de un disco de este equipo? Con solo mirar si existe una de la red
/// (`\\servidor\…`), Windows se presenta allí con la cuenta del usuario: de un texto pegado
/// no se mira ninguna.
pub(crate) fn is_local(path: &Path) -> bool {
    let first = path.components().next();
    path.is_absolute()
        && matches!(first, Some(Component::Prefix(start))
            if matches!(start.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

/// Los guiones que nombra la orden de una que no se instaló aquí. Solo los que lo son por
/// su nombre: de otro archivo no se da su carpeta, ni se pregunta cada vez que cambia.
fn scripts(args: &[String]) -> Vec<PathBuf> {
    const CODE: [&str; 9] = ["js", "mjs", "cjs", "ts", "mts", "cts", "py", "pyw", "pyz"];
    args.iter()
        .map(|arg| {
            let value = arg.split_once('=').map(|(_, value)| value);
            PathBuf::from(value.filter(|_| arg.starts_with('-')).unwrap_or(arg))
        })
        .filter(|path| {
            let end = path.extension().unwrap_or_default().to_ascii_lowercase();
            CODE.iter().any(|code| end == *code) && is_local(path) && path.is_file()
        })
        .collect()
}

/// Dónde está el código de una que ya estaba en el equipo: quien pueda cambiar algo ahí
/// decide qué hace.
pub(crate) fn code_of(card: &Card) -> Vec<PathBuf> {
    if card.origin != super::cards::Origin::Here {
        return Vec::new();
    }
    let program = match &card.start {
        Some(Start::Program { path }) => Path::new(path).parent().map(Path::to_path_buf),
        _ => None,
    };
    let projects = scripts(&card.args)
        .into_iter()
        .filter_map(|script| project_of(&script));
    projects
        .chain(program)
        .map(|folder| real(&folder))
        .collect()
}

/// La ruta de verdad de una carpeta: la misma se puede escribir de muchas formas.
fn real(folder: &Path) -> PathBuf {
    Root::own(folder).map_or_else(|_| folder.to_path_buf(), |root| PathBuf::from(root.path()))
}

/// ¿Es la misma carpeta, o una está dentro de la otra?
pub(crate) fn overlaps(one: &str, other: &str) -> bool {
    let fold = |path: &str| format!("{}\\", path.trim_end_matches('\\').to_lowercase());
    let (one, other) = (fold(one), fold(other));
    one.starts_with(&other) || other.starts_with(&one)
}

/// La carpeta del proyecto de un guion: la que tiene su `package.json` o parecido. Sus
/// bibliotecas suelen estar ahí, y no junto a él.
fn project_of(script: &Path) -> Option<PathBuf> {
    let marks = [
        "package.json",
        "pyproject.toml",
        "requirements.txt",
        ".venv",
        "node_modules",
    ];
    script
        .ancestors()
        .skip(1)
        .take(UP)
        .find(|folder| marks.iter().any(|mark| folder.join(mark).exists()))
        .or_else(|| script.parent())
        .map(Path::to_path_buf)
}

/// Una carpeta del equipo en la que hay un programa. Como la de un proyecto, salvo que
/// puede estar en AppData, que es donde se instalan muchos; nunca AppData entera ni la
/// raíz de una de sus partes, ni nada de ForJalAI: ahí están las conversaciones.
fn program_folder(folder: &Path, homes: &Homes) -> Result<Root, RootProblem> {
    let text = real(folder).to_string_lossy().into_owned();
    if homes
        .private
        .iter()
        .any(|own| overlaps(&real(own).to_string_lossy(), &text))
    {
        return Err(RootProblem::AppData);
    }
    match Root::open(folder, &homes.places) {
        Err(RootProblem::AppData) => {
            let root = Root::own(folder)?;
            let path = root.path().to_lowercase();
            let inside = path.split("\\appdata\\").nth(1).unwrap_or_default();
            if inside.split('\\').count() >= 2 && !inside.contains("credential") {
                Ok(root)
            } else {
                Err(RootProblem::AppData)
            }
        }
        root => root,
    }
}

/// ¿Está en un sitio que cualquier programa encerrado ya puede leer?
fn is_open_to_all(path: &Path) -> bool {
    ["ProgramFiles", "ProgramFiles(x86)", "SystemRoot"]
        .iter()
        .filter_map(std::env::var_os)
        .any(|place| path.starts_with(place))
}

/// La orden de una aplicación. `node`, el Node que se usaría; `digest`, quién da la
/// huella de un archivo.
pub(crate) fn order(
    homes: &Homes,
    card: &Card,
    node: Option<&Path>,
    digest: &dyn Fn(&Path) -> Result<String, UiText>,
) -> Result<Order, UiText> {
    let start = card
        .start
        .as_ref()
        .ok_or_else(|| UiText::new("app.error.notInstalled"))?;
    let own = homes.own(&card.id);
    let mut args: Vec<String> = card
        .args
        .iter()
        .flat_map(|arg| {
            if card.ready.is_some() && arg.contains(FOLDER) {
                let paths = card.folders.iter().map(|folder| folder.path.as_str());
                paths.map(|path| arg.replace(FOLDER, path)).collect()
            } else {
                vec![arg.clone()]
            }
        })
        .collect();
    // Lo que se comprueba para saber si el programa es otro.
    let mut watched: Vec<PathBuf> = scripts(&args);
    let mut reads: Vec<PathBuf> = Vec::new();
    let here = matches!(card.origin, super::cards::Origin::Here);
    if here {
        reads.extend(watched.first().and_then(|script| project_of(script)));
    }
    let program = match start {
        Start::Program { path } => {
            let path = PathBuf::from(path);
            watched.push(path.clone());
            if here {
                reads.extend(path.parent().map(Path::to_path_buf));
                reads.extend(base_python(&path));
            }
            path
        }
        Start::Node { entry } => {
            let node = node.ok_or_else(|| UiText::new("app.error.noNode"))?;
            if let Some(entry) = entry {
                watched.push(PathBuf::from(entry));
                watched.push(own.join("package-lock.json"));
                args.insert(0, entry.clone());
            }
            if card.caged {
                args.splice(0..0, boot_options(&own.join(BOOT_FILE)));
            }
            node.to_path_buf()
        }
    };
    if !program.is_file() {
        return Err(gone(&program));
    }
    reads.retain(|folder| !is_open_to_all(folder));
    reads.sort();
    reads.dedup();
    let reads: Vec<String> = if card.caged {
        reads
            .iter()
            .map(|folder| program_folder(folder, homes).map(|root| root.path()))
            .collect::<Result<_, _>>()
            .map_err(|problem| {
                UiText::new("app.error.programFolder").ui("reason", root_problem(problem))
            })?
    } else {
        Vec::new()
    };
    let digests = watched
        .iter()
        .map(|path| digest(path))
        .collect::<Result<Vec<_>, _>>()?;
    let folders = if card.caged {
        card.folders.clone()
    } else {
        Vec::new()
    };
    let internet = card.can_send();
    let all = serde_json::json!([
        program,
        args,
        card.variables,
        card.caged,
        internet,
        folders,
        reads,
        digests,
    ]);
    Ok(Order {
        program,
        args,
        variables: card.variables.clone(),
        caged: card.caged,
        internet,
        folders,
        reads,
        fingerprint: Digest::of(all.to_string().as_bytes()).to_string(),
    })
}

/// Lo que necesita Node para funcionar encerrado, con [`BOOT`] guardado en `boot`.
pub(crate) fn boot_options(boot: &Path) -> [String; 4] {
    [
        "--preserve-symlinks".to_string(),
        "--preserve-symlinks-main".to_string(),
        "--require".to_string(),
        boot.to_string_lossy().into_owned(),
    ]
}

/// La carpeta con lo que necesita Python para funcionar encerrado, que va en `PYTHONPATH`. La
/// comparten todos.
pub(crate) fn python_help(homes: &Homes) -> Result<PathBuf, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = homes.common().join("ayuda");
    let file = folder.join(HELP_FILE);
    let text = |error: std::io::Error| error.to_string();
    if !folder.is_dir() {
        std::fs::create_dir_all(&folder).map_err(text)?;
        let root = Root::own(&folder).map_err(|problem| format!("{problem:?}"))?;
        super::cage::share_with_caged(&root).map_err(|problem| format!("{problem:?}"))?;
    }
    if std::fs::read_to_string(&file).ok().as_deref() != Some(HELP) {
        std::fs::write(&file, HELP).map_err(text)?;
    }
    Ok(folder)
}

/// La carpeta del Python del que cuelga un entorno: el `python.exe` de una `.venv` no
/// funciona sin él.
fn base_python(program: &Path) -> Option<PathBuf> {
    let config = program.parent()?.parent()?.join("pyvenv.cfg");
    let text = std::fs::read_to_string(config).ok()?;
    let home = text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim() == "home").then(|| PathBuf::from(value.trim()))
    })?;
    is_local(&home).then_some(home)
}

pub(crate) fn cage_problem(problem: CageProblem, folder: &str) -> UiText {
    match problem {
        CageProblem::Container(code) => {
            UiText::new("app.cage.container").text("code", format!("{code:#010X}"))
        }
        CageProblem::Gone => UiText::new("app.cage.gone").text("folder", folder),
        CageProblem::NotYours => UiText::new("app.cage.notYours").text("folder", folder),
        CageProblem::NoPermissions => UiText::new("app.cage.noPermissions").text("folder", folder),
        CageProblem::Failed(code) => UiText::new("app.cage.failed")
            .text("folder", folder)
            .int("code", code),
    }
}

fn give(cage: &Cage, root: &Root, access: Access) -> Result<(), UiText> {
    // Volver a darla recorre todo lo que hay dentro: solo si le falta.
    if cage.has(root, access) {
        return Ok(());
    }
    cage.allow(root, access)
        .map_err(|problem| cage_problem(problem, &root.path()))
}

fn at(folder: &str) -> Result<Root, UiText> {
    Root::own(Path::new(folder)).map_err(|_| cage_problem(CageProblem::Gone, folder))
}

/// Su contenedor, con todo lo que se le ha dado. Lo que ya tenía no se toca.
pub(crate) fn cage(homes: &Homes, card: &Card, order: &Order) -> Result<Cage, UiText> {
    let cage =
        Cage::open(&homes.container(&card.id)).map_err(|problem| cage_problem(problem, ""))?;
    let own = |path: PathBuf| at(&path.to_string_lossy());
    give(&cage, &own(homes.own(&card.id))?, Access::Read)?;
    give(&cage, &own(homes.data(&card.id))?, Access::Change)?;
    for folder in &order.reads {
        give(&cage, &at(folder)?, Access::Read)?;
    }
    for folder in &order.folders {
        // Se comprueba otra vez: podría ser ya otra cosa que cuando se eligió.
        let root = Root::open(Path::new(&folder.path), &homes.places).map_err(root_problem)?;
        give(&cage, &root, folder.access)?;
    }
    Ok(cage)
}

/// Le quita una carpeta. Si ya no está, no hay nada que quitar.
pub(crate) fn withdraw(homes: &Homes, id: &str, folder: &str) -> Result<(), UiText> {
    let Ok(root) = Root::own(Path::new(folder)) else {
        return Ok(());
    };
    let cage = Cage::open(&homes.container(id)).map_err(|problem| cage_problem(problem, folder))?;
    cage.withdraw(&root)
        .map_err(|problem| cage_problem(problem, folder))
}

/// Deja ver a una aplicación lo que se haya traído a sus carpetas, y dice qué no verá.
pub(crate) fn mend(homes: &Homes, card: &Card, limit: Duration) -> Unseen {
    let mut all = Unseen::default();
    if !card.caged || card.folders.is_empty() {
        return all;
    }
    let Ok(cage) = Cage::open(&homes.container(&card.id)) else {
        return all;
    };
    for folder in &card.folders {
        let Ok(root) = Root::own(Path::new(&folder.path)) else {
            continue;
        };
        let found = cage.mend(&root, folder.access, limit);
        all.count += found.count;
        all.names.extend(found.names);
        all.unfinished |= found.unfinished;
    }
    all
}

/// Lo de cada llamada: rápido, para que no se note.
pub(crate) fn mend_quickly(homes: &Homes, card: &Card) {
    let _ = mend(homes, card, MEND);
}

fn from_here(names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .filter_map(|name| Some((name.to_string(), std::env::var(name).ok()?)))
        .collect()
}

/// Lo que ve del equipo un programa encerrado, con `home` como carpeta personal.
pub(crate) fn caged_environment(home: &Path) -> Vec<(String, String)> {
    // Sin `LOCALAPPDATA`, Windows no lo arranca; la suya y la de `TEMP` las cambia él por
    // las del contenedor.
    let mut all = from_here(&[
        "SystemRoot",
        "windir",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "PATHEXT",
        "OS",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
    ]);
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    all.push(("PATH".to_string(), format!(r"{system}\System32")));
    let home = home.to_string_lossy().into_owned();
    for name in ["USERPROFILE", "APPDATA", "HOME"] {
        all.push((name.to_string(), home.clone()));
    }
    all.extend(plain_text());
    all
}

/// Que escriban en UTF-8 y sin colores.
fn plain_text() -> [(String, String); 3] {
    ["PYTHONUTF8", "PYTHONDONTWRITEBYTECODE", "NO_COLOR"]
        .map(|name| (name.to_string(), "1".to_string()))
}

fn environment(
    homes: &Homes,
    card: &Card,
    values: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let mut all = if card.caged {
        caged_environment(&homes.data(&card.id))
    } else {
        let mut all = from_here(&LOOSE_VARIABLES);
        all.extend(plain_text());
        all
    };
    for name in &card.variables {
        if let Some(value) = values.get(name) {
            all.retain(|(known, _)| !known.eq_ignore_ascii_case(name));
            all.push((name.clone(), value.clone()));
        }
    }
    all
}

/// Todo lo que hace falta para arrancarla. Le da los permisos que le falten.
pub(crate) fn plan(
    homes: &Homes,
    card: &Card,
    order: Order,
    values: &BTreeMap<String, String>,
    still: Arc<Still>,
) -> Result<Plan, UiText> {
    let data = homes.data(&card.id);
    let failed =
        |error: std::io::Error| UiText::new("app.error.notSaved").text("error", error.to_string());
    std::fs::create_dir_all(&data).map_err(failed)?;
    if matches!(card.start, Some(Start::Node { .. })) {
        let boot = homes.own(&card.id).join(BOOT_FILE);
        if std::fs::read_to_string(&boot).ok().as_deref() != Some(BOOT) {
            std::fs::write(&boot, BOOT).map_err(failed)?;
        }
    }
    let mut env = environment(homes, card, values);
    if card.caged
        && matches!(card.start, Some(Start::Program { .. }))
        && !env.iter().any(|(name, _)| name == "PYTHONPATH")
        // Sin ello funciona casi todo.
        && let Ok(help) = python_help(homes)
    {
        env.push((
            "PYTHONPATH".to_string(),
            help.to_string_lossy().into_owned(),
        ));
    }
    let confinement = if card.caged {
        let cage = cage(homes, card, &order)?;
        Confinement {
            memory_bytes: Some(MEMORY),
            processes: None,
            container: Some(
                cage.container(card.internet)
                    .map_err(|problem| cage_problem(problem, ""))?,
            ),
        }
    } else {
        Confinement {
            memory_bytes: Some(MEMORY_LOOSE),
            processes: None,
            container: None,
        }
    };
    Ok(Plan {
        id: card.id.clone(),
        program: order.program,
        args: order.args,
        env,
        folder: data,
        confinement,
        era: card.era,
        secrets: to_hide(values.values().chain(&in_args(&card.args))),
        still,
    })
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("app.error.programGone", &[("path", ParamKind::Text)]),
    UiCode::new("app.error.programFolder", &[("reason", ParamKind::UiText)]),
    UiCode::new("app.error.notInstalled", &[]),
    UiCode::new("app.error.noNode", &[]),
    UiCode::new("app.cage.container", &[("code", ParamKind::Text)]),
    UiCode::new("app.cage.gone", &[("folder", ParamKind::Text)]),
    UiCode::new("app.cage.notYours", &[("folder", ParamKind::Text)]),
    UiCode::new("app.cage.noPermissions", &[("folder", ParamKind::Text)]),
    UiCode::new(
        "app.cage.failed",
        &[("folder", ParamKind::Text), ("code", ParamKind::Int)],
    ),
];

#[cfg(test)]
mod tests;
