//! Instalar una aplicación (T9, fase 2b): una sola vez, con su versión exacta, en la
//! carpeta de ForJalAI y **sin ejecutar nada suyo**.
//!
//! Lo que publican sus autores dice `npx` o `uvx`, que bajan el programa cada vez que
//! arranca y cogen el último que haya: no se sabría qué se ha confirmado. Aquí se
//! instala con los mismos programas oficiales, npm y uv, que comprueban la huella de
//! cada paquete, y después se arranca directamente.
//!
//! Si faltan Node o Python se bajan de su página oficial, para uso de ForJalAI y sin
//! tocar los del equipo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use serde_json::Value;

use super::cage::share_with_caged;
use super::cards::{Card, Origin, Start};
use super::fetch::fetch;
use super::plan::Homes;
use super::ready::{
    NODE, NODE_VERSION, OLDEST_NODE, PYTHON_VERSION, Pinned, Runtime, TESTED_ON, UV, UV_VERSION,
    find,
};
use crate::engines::download::ProgressObserver;
use crate::engines::extract::{ExtractLimits, extract_archive_with_limits};
use crate::processes::{SpawnOptions, TaskRequest, TaskResult, redact_secrets, run_task_process};
use crate::projects::disk::Root;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// La mayor de las probadas pesa 187 MB y trae 664 paquetes.
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_FILES: usize = 60_000;
/// Con una conexión lenta puede llevar minutos.
const TOO_LONG: Duration = Duration::from_secs(15 * 60);
/// De quien está bajando algo a la carpeta que comparten todas.
static SHARED: Mutex<()> = Mutex::new(());
const MAX_REASON: usize = 300;

/// Qué se está haciendo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Stage {
    /// Bajando Node, o lo que instala las de Python.
    Runtime,
    /// Bajando la aplicación.
    Package,
    /// Lo hacen npm o uv, que no dicen cuánto falta.
    Installing,
}

/// A quién se le cuenta cómo va: la etapa, lo bajado y lo que hay que bajar.
pub(crate) type Tell<'a> = dyn Fn(Stage, u64, u64) + Send + Sync + 'a;

pub(crate) struct Installer<'a> {
    pub homes: &'a Homes,
    pub tell: &'a Tell<'a>,
    pub cancel: Arc<AtomicBool>,
}

/// Con qué se le pide a npm que instale. Los guiones que trae un paquete no se ejecutan:
/// correrían sueltos, con los permisos del usuario y antes de que haya confirmado nada.
const NPM_OPTIONS: [&str; 12] = [
    "--ignore-scripts",
    // Lo que arrastra, también del registro: ni de una dirección, ni de un repositorio, ni
    // de otra carpeta. Un npm antiguo no las conoce: lo comprueba después [`all_official`].
    "--allow-git=none",
    "--allow-remote=none",
    "--allow-file=none",
    "--allow-directory=none",
    "--save-exact",
    "--no-audit",
    "--no-fund",
    "--omit=dev",
    "--no-update-notifier",
    "--loglevel=error",
    "--registry=https://registry.npmjs.org/",
];
/// Y a uv. Construir un paquete de Python también es ejecutar lo suyo: solo valen los que
/// vienen ya hechos.
const UV_OPTIONS: [&str; 6] = [
    "--no-build",
    "--python",
    PYTHON_VERSION,
    "--link-mode",
    "copy",
    "--no-progress",
];

struct Meter<'a> {
    stage: Stage,
    tell: &'a Tell<'a>,
}

impl ProgressObserver for Meter<'_> {
    fn bytes_received(&self, received: u64, total: u64) {
        (self.tell)(self.stage, received, total);
    }
}

fn not_saved(error: std::io::Error) -> UiText {
    if error.kind() == std::io::ErrorKind::StorageFull {
        UiText::new("app.error.noSpace")
    } else {
        UiText::new("app.error.notSaved").text("error", error.to_string())
    }
}

fn own_node(homes: &Homes) -> PathBuf {
    homes
        .common()
        .join(format!("node-{NODE_VERSION}"))
        .join(format!("node-v{NODE_VERSION}-win-x64"))
        .join("node.exe")
}

fn own_uv(homes: &Homes) -> PathBuf {
    homes
        .common()
        .join(format!("uv-{UV_VERSION}"))
        .join("uv.exe")
}

fn own_python(homes: &Homes) -> PathBuf {
    homes.common().join("python")
}

fn node_of_this_pc(homes: &Homes) -> Option<PathBuf> {
    let node = homes.program_files.as_ref()?.join(r"nodejs\node.exe");
    node.is_file().then_some(node)
}

/// El Node con el que se arrancan las aplicaciones: el de ForJalAI o, si no lo ha bajado,
/// el del equipo.
pub(crate) fn node(homes: &Homes) -> Option<PathBuf> {
    let own = own_node(homes);
    own.is_file()
        .then_some(own)
        .or_else(|| node_of_this_pc(homes))
}

/// ¿Hay ya con qué ejecutarla, o habría que bajarlo?
pub(crate) fn has(homes: &Homes, runtime: Runtime) -> bool {
    match runtime {
        Runtime::Node => {
            own_node(homes).is_file() || node_of_this_pc(homes).is_some_and(|node| is_good(&node))
        }
        Runtime::Python => own_uv(homes).is_file() && own_python(homes).is_dir(),
    }
}

/// ¿Trae npm y no es demasiado antiguo?
fn is_good(node: &Path) -> bool {
    node_version(node).is_some_and(|(major, _)| major >= OLDEST_NODE) && npm_of(node).is_file()
}

/// La versión de un Node: `(26, 15)`. Para saberla hay que ejecutarlo, y la lista de
/// aplicaciones se pide a menudo: vale la de antes mientras el archivo sea el mismo.
pub(crate) fn node_version(node: &Path) -> Option<(u32, u32)> {
    type Known = (PathBuf, u64, Option<SystemTime>, Option<(u32, u32)>);
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let info = node.metadata().ok()?;
    let (size, date) = (info.len(), info.modified().ok());
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((path, old_size, old_date, version)) = &*known
        && (path.as_path(), *old_size, *old_date) == (node, size, date)
    {
        return *version;
    }
    let version = ask_version(node);
    *known = Some((node.to_path_buf(), size, date, version));
    version
}

fn ask_version(node: &Path) -> Option<(u32, u32)> {
    let mut options = SpawnOptions::new(node);
    options.args = vec!["--version".to_string()];
    options.hide_window = true;
    let request = TaskRequest {
        timeout: Some(Duration::from_secs(10)),
        ..TaskRequest::new(options)
    };
    let done = run_task_process(request)
        .ok()
        .filter(TaskResult::succeeded)?;
    let mut parts = done.stdout.trim().trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    Some((major, parts.next()?.parse().ok()?))
}

/// El Python que bajó ForJalAI, o uno instalado para todos en `Archivos de programa`. El de un
/// usuario no vale: encerrado, no se llega a su carpeta (T10, fase 1).
pub(crate) fn python(homes: &Homes) -> Option<PathBuf> {
    // Por sus números: por letras, 3.9 iría detrás de 3.13.
    let numbers = |name: &str| -> Vec<u32> {
        name.split(|c: char| !c.is_ascii_digit())
            .filter_map(|part| part.parse().ok())
            .collect()
    };
    let newest = |folder: &Path, start: &str| {
        std::fs::read_dir(folder)
            .ok()?
            .flatten()
            // `uv` deja también un enlace con el nombre corto.
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let python = entry.path().join("python.exe");
                (name.starts_with(start) && python.is_file()).then(|| (numbers(&name), python))
            })
            .max()
            .map(|(_, python)| python)
    };
    newest(&own_python(homes), "cpython-3")
        .or_else(|| newest(homes.program_files.as_ref()?, "Python3"))
}

fn npm_of(node: &Path) -> PathBuf {
    node.with_file_name("node_modules")
        .join(r"npm\bin\npm-cli.js")
}

/// Lo que ocupa una carpeta.
fn size_of_folder(folder: &Path) -> u64 {
    let mut total = 0;
    let mut pending = vec![folder.to_path_buf()];
    while let Some(place) = pending.pop() {
        for entry in std::fs::read_dir(place).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(info) if info.is_dir() => pending.push(entry.path()),
                Ok(info) if info.is_file() => total += info.len(),
                _ => {}
            }
        }
    }
    total
}

impl Installer<'_> {
    /// Instala lo que dice su ficha y le apunta con qué se arranca. Lo que hubiera de antes
    /// se borra.
    pub(crate) fn run(&self, card: &mut Card) -> Result<(), UiText> {
        let own = self.homes.own(&card.id);
        let command = card.command.as_deref();
        clear(self.homes, &card.id)?;
        std::fs::create_dir_all(self.homes.data(&card.id)).map_err(not_saved)?;
        let file = card.ready.and_then(|which| find(which).file);
        // Lo probado se instala como estaba aquel día, también lo que trae detrás.
        let tested = card.ready.map(|_| TESTED_ON);
        card.start = Some(match (&card.origin, file) {
            (_, Some(file)) => {
                let folder = own.join("programa");
                self.unpack(&file, Stage::Package, &folder)?;
                program_in(&folder.join("package"), command)?
            }
            (Origin::Npm { package, version }, None) => {
                let node = self.node()?;
                self.npm(&own, &node, &format!("{package}@{version}"), tested)?;
                Start::Node {
                    entry: Some(entry_of(&own, package, command)?),
                }
            }
            (Origin::PyPi { package, version }, None) => {
                self.uv()?;
                self.uv_tool(&own, &format!("{package}=={version}"), tested)?;
                let name = package.split('[').next().unwrap_or(package);
                program_in(&own.join("bin"), Some(command.unwrap_or(name)))?
            }
            (Origin::Here, None) => return Err(UiText::new("app.error.notInstalled")),
        });
        card.bytes = size_of_folder(&own);
        Ok(())
    }

    fn stopped(&self) -> Result<(), UiText> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(UiText::new("app.error.stopped"))
        } else {
            Ok(())
        }
    }

    /// Baja uno de los archivos apuntados, comprueba su huella y lo abre ahí.
    fn unpack(&self, file: &Pinned, stage: Stage, folder: &Path) -> Result<(), UiText> {
        self.stopped()?;
        let holder = folder.parent().unwrap_or(folder);
        std::fs::create_dir_all(holder).map_err(not_saved)?;
        let partial = folder.with_extension("bajando");
        let tell = self.tell;
        let meter = Meter { stage, tell };
        let done = fetch(file, &partial, &meter, &self.cancel).and_then(|()| {
            let limits = ExtractLimits {
                max_total_bytes: MAX_BYTES,
                max_file_bytes: MAX_BYTES,
                max_entries: MAX_FILES,
                ..ExtractLimits::default()
            };
            let _ = std::fs::remove_dir_all(folder);
            extract_archive_with_limits(&partial, folder, file.kind, &limits, Some(&self.cancel))
                .map_err(|error| error.text())
        });
        let _ = std::fs::remove_file(&partial);
        if done.is_err() {
            let _ = std::fs::remove_dir_all(folder);
        }
        self.stopped()?;
        done.map(drop)
    }

    /// Espera a que ninguna otra esté bajando Node o lo de Python: van al mismo sitio.
    fn turn(&self) -> Result<MutexGuard<'static, ()>, UiText> {
        loop {
            self.stopped()?;
            match SHARED.try_lock() {
                Ok(turn) => return Ok(turn),
                Err(TryLockError::Poisoned(turn)) => return Ok(turn.into_inner()),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    /// Un Node que valga: el del equipo o el de ForJalAI, que se baja si hace falta.
    fn node(&self) -> Result<PathBuf, UiText> {
        let _turn = self.turn()?;
        let own = own_node(self.homes);
        if !own.is_file() {
            if let Some(node) = node_of_this_pc(self.homes).filter(|node| is_good(node)) {
                return Ok(node);
            }
            let folder = self.homes.common().join(format!("node-{NODE_VERSION}"));
            self.unpack(&NODE, Stage::Runtime, &folder)?;
            share(&folder)?;
        }
        Ok(own)
    }

    /// Baja con qué ejecutar en Programar, si no está (T10, fase 1).
    pub(crate) fn language(&self, which: Runtime) -> Result<(), UiText> {
        match which {
            Runtime::Node => drop(self.node()?),
            Runtime::Python => {
                self.uv()?;
                let _turn = self.turn()?;
                (self.tell)(Stage::Installing, 0, 0);
                let home = own_python(self.homes);
                std::fs::create_dir_all(&home).map_err(not_saved)?;
                let args = ["python", "install", PYTHON_VERSION, "--no-progress"];
                let cache = self.homes.common().join("uv-cache");
                let done = self.task(
                    &own_uv(self.homes),
                    args.map(str::to_string).to_vec(),
                    &home,
                    self.uv_environment(&cache),
                );
                let _ = std::fs::remove_dir_all(cache);
                done?;
                share(&home)?;
            }
        }
        std::fs::write(kept(self.homes, which), "").map_err(not_saved)
    }

    /// Ni en el registro de Windows, ni en el PATH, ni con los ajustes del usuario.
    fn uv_environment(&self, cache: &Path) -> Vec<(String, String)> {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        [
            ("UV_CACHE_DIR", text(cache)),
            ("UV_PYTHON_INSTALL_DIR", text(&own_python(self.homes))),
            ("UV_PYTHON_PREFERENCE", "only-managed".to_string()),
            ("UV_PYTHON_INSTALL_REGISTRY", "0".to_string()),
            ("UV_PYTHON_INSTALL_BIN", "0".to_string()),
            ("UV_NO_MODIFY_PATH", "1".to_string()),
            ("UV_NO_CONFIG", "1".to_string()),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .to_vec()
    }

    /// Lo que instala las de Python.
    fn uv(&self) -> Result<PathBuf, UiText> {
        let _turn = self.turn()?;
        let own = own_uv(self.homes);
        if !own.is_file() {
            let folder = self.homes.common().join(format!("uv-{UV_VERSION}"));
            self.unpack(&UV, Stage::Runtime, &folder)?;
        }
        Ok(own)
    }

    fn npm(
        &self,
        own: &Path,
        node: &Path,
        package: &str,
        tested: Option<&str>,
    ) -> Result<(), UiText> {
        (self.tell)(Stage::Installing, 0, 0);
        std::fs::write(own.join("package.json"), "{ \"private\": true }\n").map_err(not_saved)?;
        // Los ajustes de npm del usuario pueden llevar a otro sitio, y con sus claves. No
        // admite el mismo archivo para los suyos y los del equipo.
        let work = own.join("npm");
        let (mine, all) = (work.join("usuario"), work.join("equipo"));
        std::fs::create_dir_all(&work)
            .and_then(|()| std::fs::write(&mine, ""))
            .and_then(|()| std::fs::write(&all, ""))
            .map_err(not_saved)?;
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut args: Vec<String> = vec![text(&npm_of(node)), "install".to_string()];
        args.push(package.to_string());
        args.extend(NPM_OPTIONS.map(str::to_string));
        args.push(format!("--cache={}", text(&work.join("cache"))));
        args.push(format!("--userconfig={}", text(&mine)));
        args.push(format!("--globalconfig={}", text(&all)));
        args.extend(tested.map(|day| format!("--before={day}")));
        // Si no, deja una caché en la carpeta temporal del usuario.
        let quiet = ("NODE_DISABLE_COMPILE_CACHE".to_string(), "1".to_string());
        let done = self.task(node, args, own, vec![quiet]);
        let _ = std::fs::remove_dir_all(work);
        done?;
        let lock = std::fs::read(own.join("package-lock.json")).unwrap_or_default();
        if !all_official(&lock) {
            return Err(UiText::new("app.error.elsewhere"));
        }
        Ok(())
    }

    fn uv_tool(&self, own: &Path, package: &str, tested: Option<&str>) -> Result<(), UiText> {
        (self.tell)(Stage::Installing, 0, 0);
        let cache = own.join("uv-cache");
        let place =
            |name: &str, path: PathBuf| (name.to_string(), path.to_string_lossy().into_owned());
        let mut env = self.uv_environment(&cache);
        env.push(place("UV_TOOL_DIR", own.join("entorno")));
        env.push(place("UV_TOOL_BIN_DIR", own.join("bin")));
        let mut args: Vec<String> = ["tool", "install", package].map(str::to_string).to_vec();
        args.extend(UV_OPTIONS.map(str::to_string));
        if let Some(day) = tested {
            args.extend(["--exclude-newer".to_string(), day.to_string()]);
        }
        let done = self.task(&own_uv(self.homes), args, own, env);
        let _ = std::fs::remove_dir_all(cache);
        done?;
        share(&own_python(self.homes))
    }

    /// Ejecuta npm o uv y espera. Los dos se paran con «Cancelar».
    fn task(
        &self,
        program: &Path,
        args: Vec<String>,
        folder: &Path,
        more: Vec<(String, String)>,
    ) -> Result<(), UiText> {
        self.stopped()?;
        let mut options = SpawnOptions::new(program);
        options.args = args;
        options.hide_window = true;
        options.working_dir = Some(folder.to_path_buf());
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        let mut env: Vec<(String, String)> = [
            "SystemRoot",
            "windir",
            "TEMP",
            "TMP",
            "PATHEXT",
            "OS",
            "PROCESSOR_ARCHITECTURE",
            "NUMBER_OF_PROCESSORS",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "NO_PROXY",
        ]
        .iter()
        .filter_map(|name| Some((name.to_string(), std::env::var(name).ok()?)))
        .collect();
        env.push(("PATH".to_string(), format!(r"{system}\System32")));
        env.extend(more);
        options.env = Some(env);
        let request = TaskRequest {
            timeout: Some(TOO_LONG),
            cancel: Some(Arc::clone(&self.cancel)),
            ..TaskRequest::new(options)
        };
        let done = run_task_process(request).map_err(|error| error.text())?;
        self.stopped()?;
        if done.succeeded() {
            return Ok(());
        }
        Err(UiText::new("app.error.installFailed").text("error", why(&done)))
    }
}

/// Lo último que ha dicho el que falla, sin claves y en una línea.
fn why(done: &TaskResult) -> String {
    let said = if done.stderr.trim().is_empty() {
        &done.stdout
    } else {
        &done.stderr
    };
    let lines: Vec<&str> = said
        .lines()
        .map(str::trim)
        // npm acaba siempre diciendo dónde deja su registro.
        .filter(|line| !line.is_empty() && !line.contains("complete log of this run"))
        .collect();
    let last = lines[lines.len().saturating_sub(4)..].join(" · ");
    let last = redact_secrets(&last).into_owned();
    let skip = last.chars().count().saturating_sub(MAX_REASON);
    last.chars().skip(skip).collect()
}

fn share(folder: &Path) -> Result<(), UiText> {
    let problem = |problem| super::plan::cage_problem(problem, &folder.to_string_lossy());
    let root = Root::own(folder).map_err(|_| problem(super::cage::CageProblem::Gone))?;
    share_with_caged(&root).map_err(problem)
}

/// El programa que hay en una carpeta: el que se llama así, o el único.
fn program_in(folder: &Path, name: Option<&str>) -> Result<Start, UiText> {
    let mut programs: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|end| end.eq_ignore_ascii_case("exe"))
        })
        .collect();
    programs.sort();
    let named = programs.iter().find(|path| {
        let own = path.file_stem().unwrap_or_default().to_string_lossy();
        name.is_some_and(|name| own.eq_ignore_ascii_case(name))
    });
    let found = named.or(if programs.len() == 1 {
        programs.first()
    } else {
        None
    });
    found
        .map(|path| Start::Program {
            path: path.to_string_lossy().into_owned(),
        })
        .ok_or_else(|| UiText::new("app.error.noProgram"))
}

/// El guion que arranca un paquete de npm, según su `package.json`.
fn entry_of(own: &Path, package: &str, command: Option<&str>) -> Result<String, UiText> {
    let missing = || UiText::new("app.error.noProgram");
    let folder = own.join("node_modules").join(package.replace('/', "\\"));
    let text = std::fs::read(folder.join("package.json")).map_err(|_| missing())?;
    let json: Value = serde_json::from_slice(&text).map_err(|_| missing())?;
    let short = package.rsplit('/').next().unwrap_or(package);
    let script = match &json["bin"] {
        Value::String(script) if command.is_none_or(|name| name == short) => script.as_str(),
        Value::Object(all) => command
            .map_or_else(
                || all.get(short).or_else(|| all.values().next()),
                |name| all.get(name),
            )
            .and_then(Value::as_str)
            .ok_or_else(missing)?,
        _ => return Err(missing()),
    };
    // Lo dice el paquete: que no se salga de su carpeta. Antes de mirar nada en el disco,
    // porque una ruta de red ya se abre con solo preguntar si existe.
    let script = script.trim_start_matches("./");
    let inside = !script.contains(['\\', ':'])
        && script
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    let path = folder.join(script.replace('/', "\\"));
    if !inside || !path.is_file() {
        return Err(missing());
    }
    Ok(path.to_string_lossy().into_owned())
}

/// ¿Ha salido todo del registro oficial? Lo dice lo que npm apunta al instalar.
fn all_official(lock: &[u8]) -> bool {
    let Ok(lock) = serde_json::from_slice::<Value>(lock) else {
        return false;
    };
    let Some(packages) = lock["packages"].as_object() else {
        return false;
    };
    packages.iter().all(|(place, package)| {
        // La primera es la carpeta de ForJalAI, y las que van dentro de otra vienen con ella.
        place.is_empty()
            || package["inBundle"] == true
            || package["link"] != true
                && package["resolved"]
                    .as_str()
                    .is_some_and(|from| from.starts_with("https://registry.npmjs.org/"))
    })
}

/// Borra lo instalado de una aplicación. No sigue enlaces.
pub(crate) fn clear(homes: &Homes, id: &str) -> Result<(), UiText> {
    // Viene de una ficha, donde ya se comprobó. Aquí se borra: se comprueba otra vez.
    if crate::skills::slug(id).as_deref() != Some(id) {
        return Err(UiText::new("app.error.noName"));
    }
    match std::fs::remove_dir_all(homes.own(id)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(UiText::new("app.error.inUse").text("error", error.to_string()))
        }
        _ => Ok(()),
    }
}

/// La marca de que el usuario añadió Node o Python para Programar: entonces no se borra al
/// quitar la última aplicación que lo usaba.
fn kept(homes: &Homes, which: Runtime) -> PathBuf {
    homes.common().join(match which {
        Runtime::Node => "node.programar",
        Runtime::Python => "python.programar",
    })
}

/// ¿Se puede quitar? Lo bajó ForJalAI para Programar, y no lo usa ninguna aplicación.
pub(crate) fn can_drop(homes: &Homes, cards: &[Card], which: Runtime) -> bool {
    kept(homes, which).exists() && !is_used(cards, which)
}

pub(crate) fn drop_language(homes: &Homes, cards: &[Card], which: Runtime) {
    if can_drop(homes, cards, which) {
        let _ = std::fs::remove_file(kept(homes, which));
        sweep(homes, cards);
    }
}

fn is_used(cards: &[Card], which: Runtime) -> bool {
    cards.iter().any(|card| match which {
        // La que aún no tiene con qué arrancar puede estar instalándose ahora mismo.
        Runtime::Node => {
            matches!(card.start, Some(Start::Node { .. }))
                || card.start.is_none() && matches!(card.origin, Origin::Npm { .. })
        }
        Runtime::Python => matches!(card.origin, Origin::PyPi { .. }),
    })
}

/// Borra Node y Python si ya no los usa ninguna, ni se añadieron para Programar.
pub(crate) fn sweep(homes: &Homes, cards: &[Card]) {
    let uses = |which: Runtime| kept(homes, which).exists() || is_used(cards, which);
    let common = homes.common();
    if !uses(Runtime::Node) {
        let _ = std::fs::remove_dir_all(common.join(format!("node-{NODE_VERSION}")));
    }
    if !uses(Runtime::Python) {
        let _ = std::fs::remove_dir_all(common.join(format!("uv-{UV_VERSION}")));
        let _ = std::fs::remove_dir_all(own_python(homes));
    }
    // Solo si se ha quedado vacía.
    let _ = std::fs::remove_dir(common);
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("app.error.elsewhere", &[]),
    UiCode::new("app.error.noSpace", &[]),
    UiCode::new("app.error.stopped", &[]),
    UiCode::new("app.error.installFailed", &[("error", ParamKind::Text)]),
    UiCode::new("app.error.noProgram", &[]),
    UiCode::new("app.error.inUse", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests;
