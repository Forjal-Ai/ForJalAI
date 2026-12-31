//! La mesa en la que se ejecuta algo (T10): la copia del proyecto con sus paquetes, encerrada,
//! y con qué ejecutarla. Al soltarla no queda nada, salvo la copia de los paquetes.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use sysinfo::{MemoryRefreshKind, RefreshKind, System};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

use super::bench::{Bench, BenchProblem, HOME, PROJECT};
use super::drive::Drive;
use super::packages::{self, Lent, Refresh, Shelf, key_of};
use super::run::Runner;
use super::said::Said;
use super::{PLACE, inner, venv};
use crate::apps::cage::{Access, Cage, CageProblem};
use crate::apps::plan::{BOOT_FILE, Homes, caged_environment, python_help};
use crate::engines::tool_loop::Progress;
use crate::processes::{Confinement, SpawnOptions, TaskRequest, run_task_process};
use crate::projects::disk::Root;
use crate::projects::draft::Draft;
use crate::projects::names::RelPath;

/// Lo que carga antes que nada cada Node.
const BOOT: &str = include_str!("arranque.cjs");
const MEGA: u64 = 1024 * 1024;
/// Procesos que puede haber a la vez.
pub(super) const PROCESSES: u32 = 32;
/// Los de las cuentas de numpy y compañía: reservan memoria por cada núcleo.
const THREADS: [&str; 4] = [
    "OPENBLAS_NUM_THREADS",
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
    "NUMEXPR_NUM_THREADS",
];

/// Hasta dónde se le deja llegar a una orden.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Caps {
    pub time: Duration,
    /// A unas pruebas o a una compilación.
    pub slow: Duration,
    /// Lo que escribe en la pantalla. Uno que no para ya no va a decir nada nuevo.
    pub said: u64,
    /// Y en el disco, para que no lo llene.
    pub written: u64,
}

pub(crate) const CAPS: Caps = Caps {
    time: Duration::from_secs(60),
    slow: Duration::from_secs(180),
    said: 8 * MEGA,
    written: 1024 * MEGA,
};

/// Cómo ha acabado un programa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
    /// Él solo, con ese código.
    Code(u32),
    TooLong,
    /// Escribía sin parar en la pantalla, o en el disco.
    Endless,
    Stopped,
}

impl From<CageProblem> for BenchProblem {
    fn from(problem: CageProblem) -> Self {
        Self::Failed(format!("{problem:?}"))
    }
}

/// Lo que hace falta tener en la mesa.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Needs {
    pub node: bool,
    pub python: bool,
    /// Se van a instalar paquetes.
    pub installs: bool,
}

/// Un contenedor. Se borra al acabar, con lo que hubiera guardado: lo de un proyecto no se lo
/// encuentra otro.
struct Booth {
    name: String,
    cage: Cage,
}

impl Booth {
    fn open(name: String) -> Result<Self, CageProblem> {
        Cage::delete(&name);
        let cage = Cage::open(&name)?;
        Ok(Self { name, cage })
    }
}

impl Drop for Booth {
    fn drop(&mut self) {
        Cage::delete(&self.name);
    }
}

/// Cuánta memoria y cuántos núcleos se le dejan. Un modelo cargado ocupa casi toda, y es para
/// él: lo que queda se mira cada vez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Room {
    pub memory: u64,
    pub cores: usize,
}

impl Room {
    /// Las 2.422 pruebas de ForJalAI piden 0,8 GB con dos núcleos, 1,2 con cuatro y 2,1 con
    /// ocho (2026-12-25).
    fn for_free(free: u64, cores: usize) -> Self {
        let (memory, most) = match free / (1024 * MEGA) {
            8.. => (3 * 1024 * MEGA, 8),
            4.. => (2 * 1024 * MEGA, 4),
            _ => (1024 * MEGA, 2),
        };
        Self {
            memory,
            cores: most.min(cores).max(1),
        }
    }

    fn now() -> Self {
        let memory = RefreshKind::new().with_memory(MemoryRefreshKind::new().with_ram());
        let free = System::new_with_specifics(memory).available_memory();
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        Self::for_free(free, cores)
    }
}

/// El Python con el que se ejecuta, y los paquetes del proyecto.
struct Snake {
    program: PathBuf,
    /// Lo que necesita para funcionar encerrado.
    help: PathBuf,
    site: Option<PathBuf>,
}

/// La mesa puesta. Se recoge en el orden en que están los campos: primero los paquetes, que
/// se guardan, y al final los permisos.
pub(super) struct Table {
    pub lent: Lent,
    drive: Option<Drive>,
    pub bench: Bench,
    pub shelf: Shelf,
    runs: Booth,
    installs: Option<Booth>,
    _lock: File,
    _turn: MutexGuard<'static, ()>,
    pub node: Option<PathBuf>,
    python: Option<Snake>,
    /// Los paquetes son demasiados para copiarlos.
    pub without: bool,
    room: Room,
}

/// De uno en uno: dos programas a la vez se quitarían el equipo el uno al otro.
pub(super) fn my_turn(cancel: &AtomicBool) -> Result<MutexGuard<'static, ()>, BenchProblem> {
    static TURN: Mutex<()> = Mutex::new(());
    loop {
        match TURN.try_lock() {
            Ok(turn) => return Ok(turn),
            Err(TryLockError::Poisoned(turn)) => return Ok(turn.into_inner()),
            Err(TryLockError::WouldBlock) if cancel.load(Ordering::Relaxed) => {
                return Err(BenchProblem::Stopped);
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(40)),
        }
    }
}

/// Que otra ventana de ForJalAI no use la misma mesa a la vez. Se suelta al cerrarse, también
/// si se cierra a la fuerza.
fn lock(file: &Path, cancel: &AtomicBool) -> Result<File, BenchProblem> {
    const IN_USE: i32 = 32;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    loop {
        let opened = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(file);
        match opened {
            Ok(file) => return Ok(file),
            Err(error) if error.raw_os_error() != Some(IN_USE) => return Err(error.into()),
            Err(_) if cancel.load(Ordering::Relaxed) => return Err(BenchProblem::Stopped),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn own(folder: &Path) -> Result<Root, BenchProblem> {
    Root::own(folder).map_err(|_| CageProblem::Gone.into())
}

/// El contenedor de quien instala. Es el mismo en todos los proyectos: solo ejecuta npm.
pub(super) fn installer(homes: &Homes) -> String {
    homes.container("_instala")
}

/// El de lo que se ejecuta en un proyecto. Cada uno tiene el suyo: lo de uno no lo ve otro.
pub(super) fn runner_of(homes: &Homes, key: &str) -> String {
    homes.container(&format!("{PLACE}.{key}"))
}

impl Table {
    pub(super) fn set(
        runner: &Runner,
        draft: &Draft,
        needs: Needs,
        cancel: &AtomicBool,
    ) -> Result<Self, BenchProblem> {
        let turn = my_turn(cancel)?;
        let (homes, progress) = (&runner.homes, runner.progress.as_ref());
        let key = key_of(&runner.project_id);
        let place = homes.programs.join(PLACE);
        let lock = lock(&place.join(format!("{key}.candado")), cancel)?;
        let node = match runner.programs.node.as_ref().filter(|_| needs.node) {
            None => None,
            Some(node) => Some(match inner::node(homes, node, progress, cancel) {
                Err(BenchProblem::Stopped) => return Err(BenchProblem::Stopped),
                // Con el del equipo se puede casi todo: solo no podrá abrir otro Node.
                Err(problem) => {
                    eprintln!("[forjalai] no se ha copiado Node: {problem:?}");
                    node.clone()
                }
                Ok(node) => node,
            }),
        };

        let mut bench = Bench::empty(place.join(&key))?;
        std::fs::write(bench.folder().join(BOOT_FILE), BOOT)?;
        let runs = Booth::open(runner_of(homes, &key))?;
        let installs = needs
            .installs
            .then(|| Booth::open(installer(homes)))
            .transpose()?;
        let installer = Cage::named(&installer(homes))?;
        runs.cage.allow(&own(bench.folder())?, Access::Read)?;
        runs.cage.allow(&own(&bench.home())?, Access::Change)?;
        let project = own(&bench.project())?;
        if needs.installs {
            installer.allow(&own(bench.folder())?, Access::Read)?;
            installer.allow(&own(&bench.home())?, Access::Change)?;
            installer.allow(&project, Access::Change)?;
        }
        // Lo que se copie será suyo para hacer lo que quiera, menos los paquetes.
        runs.cage.allow_new(&project)?;
        bench.fill(draft, cancel)?;

        bench.yours = draft.root().map(|root| PathBuf::from(root.path()));
        let shelf = Shelf::of(&homes.programs, &key);
        let drive = Drive::map(bench.folder(), shelf.letter());
        let at = drive
            .as_ref()
            .map_or_else(|| bench.folder().to_path_buf(), Drive::root);
        let refreshed = shelf.refresh(&Refresh {
            project: draft.root(),
            places: bench.places(),
            base: at.join(PROJECT),
            reads: &runs.cage,
            installs: &installer,
            progress,
            cancel,
        });
        let without = match refreshed {
            Ok(()) => false,
            Err(BenchProblem::TooBig) => true,
            Err(problem) => return Err(problem),
        };
        let python = if needs.python {
            snake(runner, draft, &shelf, &runs.cage, &installer, cancel)?
        } else {
            None
        };
        let lent = shelf.lend(&bench.project())?;
        progress.rest();
        packages::tidy(&homes.programs, &key);
        Ok(Self {
            lent,
            drive,
            bench,
            shelf,
            runs,
            installs,
            _lock: lock,
            _turn: turn,
            node,
            python,
            without,
            room: Room::now(),
        })
    }

    /// La copia, como la ve quien ejecuta.
    pub(super) fn at(&self) -> PathBuf {
        self.drive
            .as_ref()
            .map_or_else(|| self.bench.folder().to_path_buf(), Drive::root)
    }

    pub(super) fn project(&self) -> PathBuf {
        self.at().join(PROJECT)
    }

    pub(super) fn python(&self) -> Option<PathBuf> {
        self.python.as_ref().map(|python| python.program.clone())
    }

    /// Con qué nace un programa. `more` es lo que pone la orden delante.
    fn environment(&self, more: &[(String, String)]) -> Vec<(String, String)> {
        let at = self.at();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let mut env = caged_environment(&at.join(HOME));
        let mut put = |name: &str, value: String| {
            env.retain(|(known, _)| !known.eq_ignore_ascii_case(name));
            env.push((name.to_string(), value));
        };
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        let node = self.node.as_ref().and_then(|node| node.parent());
        put(
            "PATH",
            match node {
                // Hay quien llama a `node` por su nombre.
                Some(node) => format!(r"{};{system}\System32", node.display()),
                None => format!(r"{system}\System32"),
            },
        );
        let cores = self.room.cores.to_string();
        put("FORJAL_CORES", cores.clone());
        put("NUMBER_OF_PROCESSORS", cores.clone());
        for name in THREADS {
            put(name, cores.clone());
        }
        let theirs = |name: &str| {
            more.iter()
                .find(|(known, _)| known.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        };
        let boot = text(at.join(BOOT_FILE)).replace('\\', r"\\");
        let mut options = format!("--require \"{boot}\"");
        if self.drive.is_none() {
            options.insert_str(0, "--preserve-symlinks --preserve-symlinks-main ");
        }
        if let Some(theirs) = theirs("NODE_OPTIONS") {
            options.push_str(&format!(" {theirs}"));
        }
        put("NODE_OPTIONS", options);
        if let Some(python) = &self.python {
            let help = text(python.help.clone());
            put(
                "PYTHONPATH",
                theirs("PYTHONPATH")
                    .map_or_else(|| help.clone(), |theirs| format!("{help};{theirs}")),
            );
            if let Some(site) = &python.site {
                put("FORJAL_PATHS", self.editable(site));
                put("FORJAL_SITE", text(site.clone()));
            }
        }
        for (name, value) in more {
            // Las que necesita el encierro no se cambian.
            if !env
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(name))
            {
                env.push((name.clone(), value.clone()));
            }
        }
        env
    }

    /// Las carpetas del proyecto que tiene instaladas en modo editable, en la copia.
    fn editable(&self, site: &Path) -> String {
        let Some(yours) = &self.bench.yours else {
            return String::new();
        };
        let mut found = Vec::new();
        for entry in std::fs::read_dir(site).into_iter().flatten().flatten() {
            if entry.path().extension().is_some_and(|end| end == "pth") {
                let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
                found.extend(text.lines().filter_map(|line| {
                    let inside = packages::inside_of(Path::new(line.trim()), yours)?;
                    Some(self.project().join(inside).to_string_lossy().into_owned())
                }));
            }
        }
        found.join(";")
    }

    /// Arranca un programa y espera a que acabe.
    pub(super) fn start(&self, launch: Launch<'_>) -> Result<End, BenchProblem> {
        let Launch {
            program,
            args,
            folder,
            variables,
            limit,
            caps,
            said,
            progress,
            cancel,
        } = launch;
        let mut options = SpawnOptions::new(program);
        options.args = args;
        options.env = Some(self.environment(variables));
        options.hide_window = true;
        options.working_dir = Some(
            folder
                .parts()
                .iter()
                .fold(self.project(), |folder, part| folder.join(part)),
        );
        let booth = self.installs.as_ref().unwrap_or(&self.runs);
        let confinement = Confinement {
            memory_bytes: usize::try_from(self.room.memory).ok(),
            processes: Some(PROCESSES),
            // Internet, solo quien instala.
            container: Some(booth.cage.container(self.installs.is_some())?),
        };

        let stop = Arc::new(AtomicBool::new(false));
        let endless = Arc::new(AtomicBool::new(false));
        let too_much = {
            let (stop, endless) = (Arc::clone(&stop), Arc::clone(&endless));
            move || {
                endless.store(true, Ordering::Relaxed);
                stop.store(true, Ordering::SeqCst);
            }
        };
        let telling = progress.cloned();
        let request = TaskRequest {
            timeout: Some(limit),
            // Lo que dice se recoge según llega, lo bueno y lo malo en su orden.
            max_output_bytes: 0,
            on_output: Some({
                let (said, too_much) = (said.clone(), too_much.clone());
                Arc::new(move |bytes: &[u8]| {
                    if said.push(bytes) > caps.said {
                        too_much();
                    }
                })
            }),
            io_poll_interval: Some(Duration::from_millis(250)),
            io_observer: Some(Arc::new(move |io| {
                if let Some(progress) = &telling {
                    progress.installing(io.write_bytes);
                }
                if io.write_bytes > caps.written {
                    too_much();
                }
            })),
            cancel: Some(Arc::clone(&stop)),
            confinement: Some(confinement),
            ..TaskRequest::new(options)
        };
        let finished = AtomicBool::new(false);
        let result = std::thread::scope(|scope| {
            // «Detener» llega por otra señal, que no se puede guardar.
            scope.spawn(|| {
                while !finished.load(Ordering::Relaxed) {
                    if cancel.load(Ordering::Relaxed) {
                        stop.store(true, Ordering::SeqCst);
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
            });
            let result = run_task_process(request);
            finished.store(true, Ordering::Relaxed);
            result
        });
        let result = result.map_err(|error| BenchProblem::Failed(error.to_string()))?;
        Ok(match result.exit_code {
            Some(code) => End::Code(code),
            None if cancel.load(Ordering::Relaxed) => End::Stopped,
            None if endless.load(Ordering::Relaxed) => End::Endless,
            None => End::TooLong,
        })
    }
}

/// Un programa que hay que arrancar en la mesa.
pub(super) struct Launch<'a> {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub folder: &'a RelPath,
    pub variables: &'a [(String, String)],
    pub limit: Duration,
    pub caps: Caps,
    pub said: &'a Said,
    /// A quién se le cuenta lo que lleva bajado.
    pub progress: Option<&'a Arc<Progress>>,
    pub cancel: &'a AtomicBool,
}

/// El Python que toca: el del entorno del proyecto, con sus paquetes, o el del equipo.
fn snake(
    runner: &Runner,
    draft: &Draft,
    shelf: &Shelf,
    reads: &Cage,
    installs: &Cage,
    cancel: &AtomicBool,
) -> Result<Option<Snake>, BenchProblem> {
    let (homes, progress) = (&runner.homes, runner.progress.as_ref());
    let help = python_help(homes).map_err(BenchProblem::Failed)?;
    let plain = || {
        runner.programs.python.clone().map(|program| Snake {
            program,
            help: help.clone(),
            site: None,
        })
    };
    let Some(venv) = draft.root().and_then(venv::find) else {
        return Ok(plain());
    };
    let done = inner::python(homes, &venv.home, progress, cancel).and_then(|home| {
        let folder = shelf.begin(reads, installs)?;
        let site = venv.copy(Path::new(&folder.path()), progress, cancel)?;
        Ok(Snake {
            program: home.join("python.exe"),
            help: help.clone(),
            site: Some(site),
        })
    });
    match done {
        Ok(snake) => Ok(Some(snake)),
        Err(BenchProblem::Stopped) => Err(BenchProblem::Stopped),
        // Sin sus paquetes se puede ejecutar lo que no los use, y si falta uno se dice.
        Err(problem) => {
            eprintln!("[forjalai] no se ha copiado el entorno de Python: {problem:?}");
            Ok(plain())
        }
    }
}
