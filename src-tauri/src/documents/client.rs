//! Quien lanza el lector ([`super::helper`]), le da el archivo y lo vigila.
//!
//! Cada archivo se abre en un proceso nuevo, y cada proceso, en un contenedor nuevo que se borra al
//! acabar: lo que intente dejar un archivo no se lo encuentra el siguiente. Sin Internet, sin
//! carpetas, sin poder abrir otros programas y con un tope de memoria.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use sysinfo::{MemoryRefreshKind, RefreshKind, System};

use super::helper::{MARK, Order, Said, VERSION};
use super::tables::{Answer, Sheet};
use super::{Problem, Reading};
use crate::apps::cage::Cage;
use crate::apps::plan::{Homes, caged_environment};
use crate::processes::{
    ConfinedProcess, Confinement, OwnedProcess, PipeReadHandle, SpawnOptions, spawn_confined,
};

const MEGA: u64 = 1024 * 1024;
/// Sin decir nada durante este tiempo, se ha atascado. Una página escaneada tarda menos de uno.
const SILENCE: Duration = Duration::from_secs(40);
/// Una cuenta tarda décimas. Si pasa de esto, el modelo ha pedido una barbaridad.
const QUERY: Duration = Duration::from_secs(20);
/// Y esto, aunque hable: un documento de dos mil páginas escaneadas son unos cinco minutos.
const LONGEST: Duration = Duration::from_secs(20 * 60);
/// Archivos que se abren a la vez.
const TOGETHER: usize = 2;
/// Lo que puede contestar.
const MAX_ANSWER_BYTES: usize = 192 * 1024 * 1024;
/// Cómo se llaman sus contenedores.
const PLACE: &str = "_lector";

/// Con qué se abre un archivo.
#[derive(Debug, Clone)]
pub(crate) struct Reader {
    program: PathBuf,
    args: Vec<String>,
    /// Lo que se añade a su entorno. Solo en las pruebas.
    more: Vec<(String, String)>,
    container: String,
    /// Lo que se le espera sin que diga nada.
    silence: Duration,
    /// Lo que puede contestar, en bytes.
    most: usize,
}

/// Cuánta memoria se le deja: la mitad de la libre, que un modelo cargado ocupa casi toda.
fn memory() -> u64 {
    let ram = RefreshKind::new().with_memory(MemoryRefreshKind::new().with_ram());
    let free = System::new_with_specifics(ram).available_memory();
    (free / 2).clamp(384 * MEGA, 2_048 * MEGA)
}

/// Un contenedor que se borra al soltarlo, con lo que hubiera guardado.
struct Booth {
    name: String,
    cage: Cage,
}

impl Booth {
    fn open(prefix: &str) -> Result<Self, Problem> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{prefix}.{:x}.{next:x}", std::process::id());
        Cage::delete(&name);
        let cage = Cage::open(&name).map_err(|problem| {
            eprintln!("[forjalai] no hay contenedor para el lector: {problem:?}");
            Problem::NotStarted
        })?;
        Ok(Self { name, cage })
    }
}

impl Drop for Booth {
    fn drop(&mut self) {
        Cage::delete(&self.name);
    }
}

/// Los que se están leyendo. Los demás esperan.
struct Turns {
    busy: Mutex<usize>,
    freed: Condvar,
}

static TURNS: Turns = Turns {
    busy: Mutex::new(0),
    freed: Condvar::new(),
};

struct Turn;

impl Turns {
    fn take(&self, cancel: &AtomicBool) -> Result<Turn, Problem> {
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Problem::Stopped);
            }
            if *busy < TOGETHER {
                *busy += 1;
                return Ok(Turn);
            }
            let wait = self.freed.wait_timeout(busy, Duration::from_millis(100));
            busy = wait.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *TURNS.busy.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        TURNS.freed.notify_one();
    }
}

/// Dónde deja Windows la carpeta de cada contenedor.
fn containers() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages"))
}

impl Reader {
    /// Al abrir ForJalAI: borra los contenedores que dejara sin borrar si se cerró de golpe mientras
    /// leía.
    pub(crate) fn tidy(&self) {
        let own = format!("{}.", self.container).to_lowercase();
        let all = containers().and_then(|folder| std::fs::read_dir(folder).ok());
        for entry in all.into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.to_lowercase().starts_with(&own) {
                Cage::delete(&name);
            }
        }
    }

    pub(crate) fn new(homes: &Homes) -> std::io::Result<Self> {
        Ok(Self {
            program: std::env::current_exe()?,
            args: vec![MARK.to_string()],
            more: Vec::new(),
            container: homes.container(PLACE),
            silence: SILENCE,
            most: MAX_ANSWER_BYTES,
        })
    }

    /// Lee un archivo. `tell` dice cómo va: páginas o archivos leídos, y cuántos hay.
    pub(crate) fn read(
        &self,
        name: &str,
        bytes: &[u8],
        tell: &dyn Fn(u32, u32),
        cancel: &AtomicBool,
    ) -> Result<Reading, Problem> {
        if bytes.len() > super::MAX_FILE_BYTES {
            return Err(Problem::TooBig);
        }
        if bytes.is_empty() {
            return Err(Problem::Empty);
        }
        let name = name.to_string();
        match self.ask(&Order::Read { name }, bytes, tell, cancel)? {
            Said::Read(reading) => Ok(reading),
            _ => Err(Problem::Damaged),
        }
    }

    /// Lee las letras de una imagen: sus puntos en grises, uno por byte.
    pub(crate) fn look(
        &self,
        name: &str,
        (width, height): (u32, u32),
        gray: &[u8],
        cancel: &AtomicBool,
    ) -> Result<Reading, Problem> {
        if gray.len() > super::MAX_FILE_BYTES {
            return Err(Problem::TooBig);
        }
        let order = Order::Look {
            name: name.to_string(),
            width,
            height,
        };
        match self.ask(&order, gray, &|_, _| {}, cancel)? {
            Said::Read(reading) => Ok(reading),
            _ => Err(Problem::Damaged),
        }
    }

    /// Hace una cuenta en unas tablas. Si la orden está mal, lo que dice SQLite.
    pub(super) fn count(
        &self,
        sheets: &[Sheet],
        sql: &str,
        cancel: &AtomicBool,
    ) -> Result<Result<Answer, String>, Problem> {
        let order = Order::Count {
            sheets: sheets.to_vec(),
            sql: sql.to_string(),
        };
        let quick = Self {
            silence: self.silence.min(QUERY),
            ..self.clone()
        };
        match quick.ask(&order, b"", &|_, _| {}, cancel)? {
            Said::Counted(answer) => Ok(Ok(answer)),
            Said::Wrong(why) => Ok(Err(why)),
            _ => Err(Problem::Damaged),
        }
    }

    fn ask(
        &self,
        order: &Order,
        bytes: &[u8],
        tell: &dyn Fn(u32, u32),
        cancel: &AtomicBool,
    ) -> Result<Said, Problem> {
        let _turn = TURNS.take(cancel)?;
        let order = serde_json::to_vec(order).map_err(|_| Problem::TooBig)?;
        let size = u32::try_from(order.len()).map_err(|_| Problem::TooBig)?;
        let booth = Booth::open(&self.container)?;
        let memory = memory();
        let ConfinedProcess {
            process,
            mut stdin,
            pipes,
        } = self.launch(&booth, memory)?;
        let (send, heard) = channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                // Si se muere a medias, esto falla y no hay más que decirle.
                let _ = stdin
                    .write_all(&size.to_le_bytes())
                    .and_then(|()| stdin.write_all(&order))
                    .and_then(|()| stdin.write_all(bytes));
            });
            let most = self.most;
            scope.spawn(move || lines(&pipes.stdout, &send, most));
            let ended = self.listen(&process, &heard, memory, tell, cancel);
            // Los dos hilos acaban con él: se quedan sin nadie al otro lado.
            let _ = process.terminate();
            ended
        })
    }

    fn launch(&self, booth: &Booth, memory: u64) -> Result<ConfinedProcess, Problem> {
        let failed = |why: String| {
            eprintln!("[forjalai] no ha arrancado el lector de documentos: {why}");
            Problem::NotStarted
        };
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        let system = PathBuf::from(system).join("System32");
        let mut options = SpawnOptions::new(&self.program);
        options.args.clone_from(&self.args);
        // Tiene que poder estar en su carpeta, y a esa llega cualquiera.
        let mut environment = caged_environment(&system);
        environment.extend(self.more.iter().cloned());
        options.env = Some(environment);
        options.working_dir = Some(system);
        options.hide_window = true;
        let container = booth.cage.container(false);
        let confinement = Confinement {
            memory_bytes: usize::try_from(memory).ok(),
            processes: Some(1),
            container: Some(container.map_err(|problem| failed(format!("{problem:?}")))?),
        };
        spawn_confined(options, &confinement).map_err(|error| failed(error.to_string()))
    }

    /// Escucha lo que dice hasta que acaba, o hasta que ya no se le espera más.
    fn listen(
        &self,
        process: &OwnedProcess,
        heard: &Receiver<Vec<u8>>,
        memory: u64,
        tell: &dyn Fn(u32, u32),
        cancel: &AtomicBool,
    ) -> Result<Said, Problem> {
        let start = Instant::now();
        let mut last = start;
        let mut greeted = false;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Problem::Stopped);
            }
            if last.elapsed() > self.silence || start.elapsed() > LONGEST {
                return Err(Problem::TooSlow);
            }
            let line = match heard.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    // Se ha caído. Si había gastado lo que se le dejó, ha sido por eso.
                    let peak = process.job_peak_memory().unwrap_or(0);
                    return Err(match greeted {
                        false => Problem::NotStarted,
                        true if peak as u64 >= memory / 10 * 9 => Problem::TooBig,
                        true => Problem::Damaged,
                    });
                }
            };
            last = Instant::now();
            match serde_json::from_slice(&line) {
                Ok(Said::Hello(version)) if !greeted && version == VERSION => greeted = true,
                // Lo que se diga antes de saludar no es suyo.
                _ if !greeted => {}
                Ok(Said::At(done, total)) => tell(done, total),
                Ok(Said::Failed(problem)) => return Err(problem),
                Ok(Said::Hello(_)) | Err(_) => return Err(Problem::Damaged),
                Ok(said) => return Ok(said),
            }
        }
    }
}

/// Reparte su salida en líneas. Acaba cuando él, o cuando ya ha dicho demasiado.
fn lines(pipe: &PipeReadHandle, send: &Sender<Vec<u8>>, most: usize) {
    let mut chunk = vec![0; 256 * 1024];
    let (mut line, mut total) = (Vec::new(), 0);
    while let Ok(Some(read)) = pipe.read_blocking(&mut chunk) {
        total += read;
        if total > most {
            return;
        }
        let mut rest = &chunk[..read];
        while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
            line.extend_from_slice(&rest[..end]);
            if send.send(std::mem::take(&mut line)).is_err() {
                return;
            }
            rest = &rest[end + 1..];
        }
        line.extend_from_slice(rest);
    }
}

#[cfg(test)]
pub(crate) mod tests;
