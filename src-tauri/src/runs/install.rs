//! Instalar paquetes de npm, con permiso del usuario (T10, fase 2).
//!
//! npm trabaja en la copia, encerrado como lo demás y con Internet solo para él: no ve nada
//! del equipo, y si un paquete le engañara no tendría a dónde ir. No se ejecuta nada de lo que
//! traen los paquetes. Lo que cambia en `package.json` es una propuesta más, que el usuario
//! aplica o no; y los paquetes llegan a su carpeta cuando su `package.json` los pide
//! ([`super::packages::Shelf::deliver`]).
//!
//! Una versión publicada hace menos de tres días no se instala: las que suben con malas
//! intenciones suelen descubrirse antes. El nombre que propone un modelo puede no existir, y
//! hay quien publica paquetes con los nombres que se inventan.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::bench::BenchProblem;
use super::command::{Install, What, without_version};
use super::packages::{LOCK, MANIFEST, MODULES, New, Shelf, in_project, inside, key_of};
use super::run::{Runner, declared, failed, not_run};
use super::said::{Said, tidy};
use super::table::{Caps, End, Launch, Needs, Table, installer, my_turn};
use crate::apps::cage::{Access, Cage};
use crate::apps::plan::Homes;
use crate::engines::tool_loop::{Progress, ToolOutcome};
use crate::projects::disk::Root;
use crate::projects::draft::{Draft, Refused};
use crate::projects::names::RelPath;
use crate::storage::StoredChange;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Una instalación grande con una conexión lenta.
const TOO_LONG: Duration = Duration::from_secs(10 * 60);
/// Los días que tiene que llevar publicada una versión.
const DAYS: u64 = 3;
/// Lo que puede ocupar lo que instale.
const MAX_WRITTEN: u64 = 4 * 1024 * 1024 * 1024;
/// El `package.json` y su lista de versiones más larga.
const MAX_TEXT: u64 = 16 * 1024 * 1024;
/// Lo que npm apunta de lo que ha puesto en `node_modules`.
const DONE: &str = ".package-lock.json";
const OPTIONS: [&str; 10] = [
    "--ignore-scripts",
    // Solo del registro: ni de una dirección, ni de un repositorio, ni de otra carpeta. Un npm
    // antiguo no las conoce: después se comprueba ([`from_the_registry`]).
    "--allow-git=none",
    "--allow-remote=none",
    "--allow-file=none",
    "--allow-directory=none",
    "--no-audit",
    "--no-fund",
    "--no-update-notifier",
    "--loglevel=error",
    "--registry=https://registry.npmjs.org/",
];

/// Lo que ha salido de instalar.
pub(super) struct Installed {
    pub text: String,
    /// Lo que npm ha cambiado en `package.json`, para que lo decida el usuario.
    pub change: Option<StoredChange>,
}

/// Lo hace en la copia y le cuenta al modelo cómo ha ido.
pub(super) fn install(
    runner: &Runner,
    draft: &Draft,
    install: &Install,
    cancel: &AtomicBool,
) -> Result<Installed, Box<ToolOutcome>> {
    let what = "instalado paquetes".to_string();
    let refused = |text: &str| Err(Box::new(failed("notInstalled", text, &what)));
    let done = match work(runner, draft, install, cancel) {
        Ok(done) => done,
        Err(problem) => return Err(Box::new(not_run(&problem, &what))),
    };
    match done.end {
        End::Code(0) => {}
        End::Stopped => {
            return Err(Box::new(failed(
                "stopped",
                "lo ha detenido el usuario.",
                &what,
            )));
        }
        End::Code(_) => {
            let mut text = why(&done.said);
            if done.has_own_settings {
                text.push_str(
                    "\nEl proyecto tiene su propio .npmrc, que aquí no se usa: si sus paquetes \
                     vienen de otro sitio, los tiene que instalar el usuario en su terminal.",
                );
            }
            return refused(&text);
        }
        _ => return refused("no ha acabado en 10 minutos y se ha parado."),
    }
    if !done.official {
        return refused(NOT_OFFICIAL);
    }
    let path = install.folder.join(MANIFEST);
    let (change, unsaved) = match propose(runner, draft, &path, &done.manifest, cancel) {
        Ok(change) => (change, false),
        Err(problem) => {
            eprintln!("[forjalai] no se ha propuesto {path}: {problem:?}");
            (None, true)
        }
    };
    // Si `package.json` ya los pedía, no hay nada que decidir: se ponen en su carpeta.
    if let Some(project) = draft.root() {
        let given = deliver(
            &runner.homes,
            &runner.project_id,
            project,
            &runner.progress,
            cancel,
        );
        if let Err(problem) = given {
            eprintln!("[forjalai] no se han puesto los paquetes: {problem:?}");
        }
    }
    let mut text = match &install.what {
        What::Remove { packages } => format!("Quitados: {}.", packages.join(", ")),
        _ if done.names.is_empty() => {
            "Instalado: los paquetes que pide package.json ya están.".to_string()
        }
        _ => format!("Instalado: {}.", done.names.join(", ")),
    };
    if change.is_some() {
        text.push_str(&format!(
            " npm ha cambiado {path}: lo verá el usuario, no lo cambies tú."
        ));
    }
    if unsaved {
        text.push_str(&format!(
            " No se ha podido proponer el cambio de {path}: díselo al usuario."
        ));
    }
    for (name, old, latest) in &done.behind {
        text.push_str(&format!(
            " De {name} hay una versión mucho más nueva: tienes la {old}, y va por la {latest}."
        ));
    }
    if !done.scripts.is_empty() {
        let names = done.scripts.join(" ");
        text.push_str(&format!(
            " Por seguridad no se ha ejecutado lo que hacen al instalarse {names}. Si alguno \
             falla al usarlo, el usuario tiene que ejecutar en su terminal `npm rebuild {names}`."
        ));
    }
    Ok(Installed { text, change })
}

const NOT_OFFICIAL: &str = "alguno de los paquetes no viene del registro de npm, y aquí solo se \
instalan los de ahí. No se ha cambiado nada.";

/// Lo que pide `package.json`, instalado por el usuario con un botón: en la copia, y de ahí a
/// su carpeta.
pub(crate) fn by_hand(runner: &Runner, draft: &Draft, cancel: &AtomicBool) -> Result<(), UiText> {
    let install = Install {
        folder: RelPath::default(),
        what: What::Declared,
    };
    let done = work(runner, draft, &install, cancel).map_err(|problem| problem_text(&problem))?;
    match done.end {
        End::Code(0) if done.official => {}
        End::Code(0) => return Err(UiText::new("packages.error.notOfficial")),
        End::Stopped => return Err(UiText::new("packages.error.stopped")),
        End::Code(_) => return Err(said_text(&done.said)),
        _ => return Err(UiText::new("packages.error.tooLong")),
    }
    let project = draft
        .root()
        .ok_or_else(|| UiText::new("change.refused.zip"))?;
    match deliver(
        &runner.homes,
        &runner.project_id,
        project,
        &runner.progress,
        cancel,
    ) {
        Ok(true) => Ok(()),
        Ok(false) => Err(UiText::new("packages.error.changed")),
        Err(problem) => Err(problem_text(&problem)),
    }
}

/// Lo que ha pasado, para quien lo ha pedido con un botón.
fn problem_text(problem: &BenchProblem) -> UiText {
    match problem {
        BenchProblem::Stopped => UiText::new("packages.error.stopped"),
        BenchProblem::TooBig => UiText::new("packages.error.tooBig"),
        BenchProblem::NoSpace => UiText::new("app.error.noSpace"),
        // Un servidor en marcha, el editor…: Windows no deja cambiar lo que está abierto.
        BenchProblem::Failed(error) if error.contains("(os error 32)") => {
            UiText::new("packages.error.inUse")
        }
        BenchProblem::Failed(error) => {
            UiText::new("packages.error.failed").text("error", error.as_str())
        }
    }
}

fn said_text(said: &str) -> UiText {
    if is_offline(said) {
        return UiText::new("packages.error.offline");
    }
    UiText::new("packages.error.failed").text("error", detail(said))
}

#[derive(Debug)]
struct Done {
    end: End,
    said: String,
    official: bool,
    /// El `package.json`, como lo ha dejado npm.
    manifest: String,
    /// `react 19.3.1`, los que se han pedido.
    names: Vec<String>,
    /// Los que tienen otra versión mayor: cuál, la que hay y la última.
    behind: Vec<(String, String, String)>,
    /// Los que ejecutan un programa al instalarse, que aquí no se ejecuta.
    scripts: Vec<String>,
    /// El proyecto tiene un `.npmrc`.
    has_own_settings: bool,
}

/// Lo que tiene que hacer npm.
fn words_for(what: &What) -> Vec<String> {
    let mut words = vec![match what {
        What::Remove { .. } => "uninstall".to_string(),
        _ => "install".to_string(),
    }];
    match what {
        What::Declared => {}
        What::Add { packages, dev } => {
            words.extend(packages.iter().cloned());
            words.extend(dev.then(|| "--save-dev".to_string()));
        }
        What::Remove { packages } => {
            words.extend(
                packages
                    .iter()
                    .map(|name| without_version(name).to_string()),
            );
        }
    }
    words.push(format!("--before={}", days_ago(DAYS)));
    words
}

fn work(
    runner: &Runner,
    draft: &Draft,
    install: &Install,
    cancel: &AtomicBool,
) -> Result<Done, BenchProblem> {
    let needs = Needs {
        node: true,
        installs: true,
        ..Needs::default()
    };
    let mut table = Table::set(runner, draft, needs, cancel)?;
    let npm = Npm::ready(runner, &table)?;
    let folder = inside(&table.bench.project(), &install.folder);
    let modules = folder.join(MODULES);
    npm.make_room(&table, &modules)?;
    // La que dejó la instalación anterior, si aún no la tiene el usuario.
    if let Some(lock) = table
        .shelf
        .lock_of(&install.folder)
        .filter(|lock| !lock.is_empty())
    {
        std::fs::write(folder.join(LOCK), lock)?;
    }
    let run = |words: Vec<String>, limit| npm.run(runner, &table, install, words, limit, cancel);
    let (end, said) = run(words_for(&install.what), TOO_LONG)?;
    let read = |name: &str| read_text(&folder.join(name));
    let mut done = Done {
        end,
        said,
        official: false,
        manifest: read(MANIFEST),
        names: Vec::new(),
        behind: Vec::new(),
        scripts: Vec::new(),
        has_own_settings: draft.root().is_some_and(|root| {
            inside(Path::new(&root.path()), &install.folder)
                .join(".npmrc")
                .is_file()
        }),
    };
    let listed = read_text(&modules.join(DONE));
    done.official = from_the_registry(&listed, &modules);
    if end != End::Code(0) || !done.official {
        // npm deja lo que había como estaba.
        for folder in table.lent.folders() {
            table.shelf.lock(&folder, &npm.runs)?;
        }
        return Ok(done);
    }
    let asked = match &install.what {
        What::Add { packages, .. } => packages.clone(),
        What::Declared => declared(draft, &install.folder),
        What::Remove { .. } => Vec::new(),
    };
    done.names = asked
        .iter()
        .map(|name| without_version(name))
        .map(|name| format!("{name} {}", version_of(&modules, name).unwrap_or_default()))
        .collect();
    done.scripts = with_scripts(&listed);
    // Si pide una versión, puede ser la que había cuando lo entrenaron. Sin ella ya es la
    // última.
    let fixed: Vec<String> = asked
        .iter()
        .filter(|name| without_version(name) != *name)
        .map(|name| without_version(name).to_string())
        .collect();
    if matches!(install.what, What::Add { .. }) && !fixed.is_empty() {
        let words = ["outdated", "--json"].map(str::to_string);
        let words = words.into_iter().chain(fixed).collect();
        if let Ok((_, said)) = run(words, Duration::from_secs(30)) {
            done.behind = far_behind(&said);
        }
    }
    let lock = read(LOCK);
    let places = table.bench.places().to_vec();
    let project = table.bench.project();
    table.lent.take(&project, &places, &table.shelf)?;
    for place in &places {
        let modules = table.shelf.modules(place);
        if modules.is_dir() {
            table.shelf.lock(&modules, &npm.runs)?;
        }
    }
    table.shelf.installed(
        &New {
            project: draft.root(),
            places: &places,
            folder: &install.folder,
            manifest: &done.manifest,
            lock: &lock,
            base: &table.project(),
        },
        cancel,
    )?;
    Ok(done)
}

/// npm, listo para trabajar en la mesa.
struct Npm {
    node: PathBuf,
    program: PathBuf,
    cache: PathBuf,
    installs: Cage,
    runs: Cage,
}

impl Npm {
    fn ready(runner: &Runner, table: &Table) -> Result<Self, BenchProblem> {
        let homes = &runner.homes;
        let installs = Cage::named(&installer(homes))?;
        let runs = Cage::named(&super::table::runner_of(homes, &key_of(&runner.project_id)))?;
        // Lo que baja se guarda para la próxima vez, comprimido.
        let cache = homes.common().join("npm-cache");
        std::fs::create_dir_all(&cache)?;
        let place =
            Root::own(&cache).map_err(|problem| BenchProblem::Failed(format!("{problem:?}")))?;
        if !installs.has(&place, Access::Change) {
            installs.allow(&place, Access::Change)?;
        }
        let missing = || BenchProblem::Failed("no hay Node".to_string());
        let node = table.node.clone().ok_or_else(missing)?;
        let program = node.with_file_name(MODULES).join(r"npm\bin\npm-cli.js");
        if !program.is_file() {
            return Err(BenchProblem::Failed("este Node no trae npm".to_string()));
        }
        Ok(Self {
            node,
            program,
            cache,
            installs,
            runs,
        })
    }

    /// Deja que npm cambie los paquetes: mientras instala, lo que ponga ahí nace con los
    /// permisos de la copia.
    fn make_room(&self, table: &Table, modules: &Path) -> Result<(), BenchProblem> {
        std::fs::create_dir_all(modules)?;
        table.shelf.begin(&self.runs, &self.installs)?;
        let mut folders = table.lent.folders();
        if !folders.iter().any(|folder| folder == modules) {
            folders.push(modules.to_path_buf());
        }
        for folder in folders {
            table.shelf.unlock(&folder)?;
        }
        Ok(())
    }

    fn run(
        &self,
        runner: &Runner,
        table: &Table,
        install: &Install,
        words: Vec<String>,
        limit: Duration,
        cancel: &AtomicBool,
    ) -> Result<(End, String), BenchProblem> {
        let home = table.at().join(super::bench::HOME);
        let args = arguments(&self.program, words, &self.cache, &home);
        let said = Said::default();
        let end = table.start(Launch {
            program: self.node.clone(),
            args,
            folder: &install.folder,
            variables: &[],
            limit,
            caps: Caps {
                written: MAX_WRITTEN,
                ..runner.caps
            },
            said: &said,
            progress: Some(&runner.progress),
            cancel,
        })?;
        Ok((end, tidy(&said.text().0, &table.project(), &table.bench)))
    }
}

/// La orden entera: npm, lo que tiene que hacer y, detrás, lo que no se le deja. Lo último que
/// se le dice es lo que vale.
fn arguments(program: &Path, words: Vec<String>, cache: &Path, home: &Path) -> Vec<String> {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    // El programa de npm está fuera de la unidad: que no busque su ruta desde la raíz.
    let mut args: Vec<String> = ["--preserve-symlinks", "--preserve-symlinks-main"]
        .map(str::to_string)
        .to_vec();
    args.push(text(program));
    args.extend(words);
    args.extend(OPTIONS.map(str::to_string));
    args.push(format!("--cache={}", text(cache)));
    // Los ajustes del usuario pueden llevar a otro sitio, y con sus claves.
    for (name, file) in [("userconfig", "npm-suyo"), ("globalconfig", "npm-de-todos")] {
        args.push(format!("--{name}={}", text(&home.join(file))));
    }
    args
}

/// El texto de un archivo de la copia; vacío si no está o es enorme.
fn read_text(path: &Path) -> String {
    let small = std::fs::metadata(path).is_ok_and(|info| info.len() <= MAX_TEXT);
    small
        .then(|| std::fs::read_to_string(path).ok())
        .flatten()
        .unwrap_or_default()
}

/// Propone lo que npm ha cambiado en un archivo. `None`: no ha cambiado nada.
fn propose(
    runner: &Runner,
    draft: &Draft,
    path: &RelPath,
    text: &str,
    cancel: &AtomicBool,
) -> Result<Option<StoredChange>, Refused> {
    let before = draft
        .text(path, cancel)
        .map_err(Refused::Unreadable)?
        .replace("\r\n", "\n");
    let text = text.replace("\r\n", "\n");
    if text.is_empty() || before.is_empty() || before == text {
        return Ok(None);
    }
    let proposal = draft.change(path, &before, &text, false, cancel)?;
    Ok((runner.keep)(&proposal))
}

/// ¿Ha salido todo del registro de npm? Lo dice lo que npm apunta de lo que ha puesto. Lo del
/// propio proyecto, que también apunta, vale.
fn from_the_registry(listed: &str, modules: &Path) -> bool {
    if listed.is_empty() {
        // Sin ningún paquete no apunta nada.
        return std::fs::read_dir(modules).map_or(true, |mut left| left.next().is_none());
    }
    let listed: Value = serde_json::from_str(listed).unwrap_or_default();
    let Some(packages) = listed["packages"].as_object() else {
        return false;
    };
    packages.iter().all(|(place, package)| {
        let from = package["resolved"].as_str();
        if !format!("/{place}").contains("/node_modules/") {
            return true;
        }
        if package["link"] == true {
            return from.is_some_and(|from| RelPath::parse(from).is_ok());
        }
        package["inBundle"] == true
            || from.is_some_and(|from| from.starts_with("https://registry.npmjs.org/"))
    })
}

/// Los que ejecutan algo al instalarse, por su nombre.
fn with_scripts(listed: &str) -> Vec<String> {
    let listed: Value = serde_json::from_str(listed).unwrap_or_default();
    let mut names: Vec<String> = listed["packages"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, package)| package["hasInstallScript"] == true)
        .filter_map(|(place, _)| Some(place.rsplit_once("node_modules/")?.1.to_string()))
        .filter(|name| !WORK_WITHOUT.contains(&name.as_str()))
        .collect();
    names.sort_unstable();
    names.dedup();
    names.truncate(6);
    names
}

/// Los que traen ya hecho lo que harían al instalarse, y sin eso van igual.
const WORK_WITHOUT: [&str; 6] = [
    "esbuild",
    "fsevents",
    "@parcel/watcher",
    "@swc/core",
    "core-js",
    "unrs-resolver",
];

fn version_of(modules: &Path, name: &str) -> Option<String> {
    let folder = modules.join(name.replace('/', "\\"));
    let text = std::fs::read(folder.join(MANIFEST)).ok()?;
    let package: Value = serde_json::from_slice(&text).ok()?;
    package["version"].as_str().map(str::to_string)
}

/// Los que van por otra versión mayor. Un modelo pide las que había cuando lo entrenaron.
fn far_behind(said: &str) -> Vec<(String, String, String)> {
    let json: Value = said
        .find('{')
        .and_then(|at| serde_json::from_str(&said[at..]).ok())
        .unwrap_or_default();
    let major = |version: &str| version.split('.').next()?.parse::<u32>().ok();
    json.as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, about)| {
            // De uno que está en varias partes del proyecto dice una lista.
            let about = about.get(0).unwrap_or(about);
            let (now, last) = (about["current"].as_str()?, about["latest"].as_str()?);
            (major(now)? < major(last)?).then(|| (name.clone(), now.to_string(), last.to_string()))
        })
        .collect()
}

fn is_offline(said: &str) -> bool {
    [
        "ENOTFOUND",
        "ECONNREFUSED",
        "ETIMEDOUT",
        "ECONNRESET",
        "EAI_AGAIN",
    ]
    .iter()
    .any(|code| said.contains(&format!("code {code}")))
}

/// Lo que dice npm al fallar, sin lo que no sirve.
fn detail(said: &str) -> String {
    said.lines()
        .map(|line| line.trim_start_matches("npm error").trim())
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("code ")
                && !line.contains("complete log of this run")
        })
        .take(8)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Por qué no ha podido, dicho para que el modelo sepa qué hacer.
fn why(said: &str) -> String {
    let about = |code: &str| said.contains(&format!("code {code}"));
    let detail = detail(said);
    if about("E404") {
        format!(
            "ese paquete no existe en el registro de npm. Comprueba el nombre: no te lo inventes. \
             No se ha instalado nada.\n{detail}"
        )
    } else if about("ETARGET") {
        format!(
            "no hay ninguna versión que sirva, o lleva publicada menos de tres días, y esas no se \
             instalan. Pídelo sin versión. No se ha instalado nada.\n{detail}"
        )
    } else if is_offline(said) {
        "no hay conexión a Internet. No se ha instalado nada: díselo al usuario.".to_string()
    } else if about("ERESOLVE") {
        format!(
            "esos paquetes no se llevan bien entre ellos: piden versiones distintas de otro. No se \
             ha instalado nada.\n{detail}"
        )
    } else {
        format!("npm no ha podido. No se ha instalado nada.\n{detail}")
    }
}

/// La fecha de hace esos días, como la escribe npm: `2026-12-22`.
fn days_ago(days: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() / 86_400);
    date_of(now.saturating_sub(days))
}

/// El día número `day` desde el 1 de enero de 1970.
fn date_of(day: u64) -> String {
    // Los años empiezan en marzo: así el día de más de los bisiestos es el último.
    let shifted = day + 719_468;
    let era = shifted / 146_097;
    let of_era = shifted % 146_097;
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let date = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{date:02}")
}

/// Pone en la carpeta del usuario lo que se instaló con su permiso, si su `package.json` ya
/// lo pide. Dice si lo ha hecho.
pub(crate) fn deliver(
    homes: &Homes,
    project_id: &str,
    project: &Root,
    progress: &Progress,
    cancel: &AtomicBool,
) -> Result<bool, BenchProblem> {
    // Si un programa los está usando, se espera a que acabe.
    let _turn = my_turn(cancel)?;
    let done = Shelf::of(&homes.programs, &key_of(project_id)).deliver(project, progress, cancel);
    progress.rest();
    done
}

/// Lo mismo, para enseñar al usuario por qué no se ha podido.
pub(crate) fn give(
    homes: &Homes,
    project_id: &str,
    project: &Root,
    progress: &Progress,
    cancel: &AtomicBool,
) -> Result<(), UiText> {
    let done = deliver(homes, project_id, project, progress, cancel);
    done.map(|_| ()).map_err(|problem| problem_text(&problem))
}

/// ¿Hay algo instalado en la copia que el `package.json` del usuario ya pide?
pub(crate) fn is_wanted(homes: &Homes, project_id: &str, project: &Root) -> bool {
    Shelf::of(&homes.programs, &key_of(project_id)).is_wanted(project)
}

/// El usuario no quiere ese `package.json`: lo que se instaló para él, tampoco.
pub(crate) fn refuse(homes: &Homes, project_id: &str, folder: &RelPath) {
    if let Ok(_turn) = my_turn(&AtomicBool::new(false)) {
        Shelf::of(&homes.programs, &key_of(project_id)).refuse(folder);
    }
}

/// El proyecto ya no está en la lista: su copia sobra.
pub(crate) fn forget(homes: &Homes, project_id: &str) {
    if let Ok(_turn) = my_turn(&AtomicBool::new(false)) {
        Shelf::of(&homes.programs, &key_of(project_id)).forget();
    }
}

/// Los paquetes que pide el `package.json` del usuario.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    pub asked: usize,
    /// Los que no están en su carpeta.
    pub missing: Vec<String>,
}

pub(crate) fn asked(draft: &Draft) -> Asked {
    let root = RelPath::default();
    let Some(project) = draft.root() else {
        return Asked::default();
    };
    let modules = in_project(project, &root);
    let names = declared(draft, &root);
    let is_there = |name: &str| {
        modules
            .as_ref()
            .is_some_and(|modules| modules.join(name.replace('/', "\\")).exists())
    };
    Asked {
        asked: names.len(),
        missing: names
            .iter()
            .map(|name| without_version(name).to_string())
            .filter(|name| !is_there(name))
            .collect(),
    }
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("packages.error.notOfficial", &[]),
    UiCode::new("packages.error.stopped", &[]),
    UiCode::new("packages.error.tooLong", &[]),
    UiCode::new("packages.error.tooBig", &[]),
    UiCode::new("packages.error.changed", &[]),
    UiCode::new("packages.error.inUse", &[]),
    UiCode::new("packages.error.offline", &[]),
    UiCode::new("packages.error.failed", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests;
