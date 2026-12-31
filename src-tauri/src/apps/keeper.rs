//! Quien arranca, cuida y cierra las aplicaciones (T9, fase 2a).
//!
//! Son programas pequeños de los que no depende ningún chat, y puede haber varios: el
//! supervisor de los motores no interviene.
//!
//! - Arrancan cuando hacen falta y se cierran tras cinco minutos sin usarse.
//! - Se atiende una llamada cada vez en cada una.
//! - La que calla se cierra, y la que gasta procesador sin que nadie le pida nada
//!   también. La próxima llamada la arranca de nuevo.
//! - Con el interruptor general apagado no arranca ninguna, y las que hubiera acaban.
//! - Si ForJalAI se cierra, o la cierran a la fuerza, Windows acaba con todas.

use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::client::{Answer, Client, Era, Fault, RemoteTool};
use super::{hide, hide_in};
use crate::processes::error::ProcessError;
use crate::processes::{
    Confinement, LineAssembler, OwnedProcess, PipeReadHandle, SpawnOptions, redact_secrets,
    spawn_confined,
};

/// Lo que se espera a cada cosa.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// Hasta el primer saludo. En frío, las de Python han tardado hasta 10 s en este
    /// equipo; otros irán más lentos.
    pub start: Duration,
    pub list: Duration,
    pub call: Duration,
    /// Sin usarse, se cierra.
    pub idle: Duration,
    /// Cada cuánto se mira si gasta procesador sin que nadie le pida nada.
    pub look: Duration,
    /// Y cuánto se tarda en mirarlo después de decirle que deje algo.
    pub look_soon: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(60),
            list: Duration::from_secs(30),
            call: Duration::from_secs(60),
            idle: Duration::from_secs(5 * 60),
            look: Duration::from_secs(30),
            look_soon: Duration::from_millis(1_500),
        }
    }
}

/// Lo que se le deja para acabar por las buenas. Las probadas tardan menos de 0,2 s.
const GOODBYE: Duration = Duration::from_secs(2);
/// Parte de un núcleo que ya no es estar esperando.
const TOO_BUSY: f64 = 0.5;
/// Lo que se guarda de lo que escriben en su registro.
const LOG_LINES: usize = 200;
const LOG_LINE_CHARS: usize = 500;

/// Con qué se arranca una aplicación. Sale de su ficha, que solo escribe Rust.
#[derive(Clone)]
pub(crate) struct Plan {
    pub id: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// La carpeta en la que trabaja. Si va encerrada, tiene que poder verla.
    pub folder: PathBuf,
    pub confinement: Confinement,
    /// Cómo se le habla, si se sabe de otra vez.
    pub era: Option<Era>,
    /// Sus claves: se tapan en lo que escriba en su registro.
    pub secrets: Vec<String>,
    pub still: Arc<Still>,
}

/// ¿Sigue valiendo ese plan? Se mira con ella ya en marcha: arrancar lleva segundos, y
/// entre tanto el usuario puede haberle quitado algo.
pub(crate) type Still = dyn Fn() -> bool + Send + Sync;

/// Por qué no ha podido ser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// El interruptor general está apagado.
    Off,
    /// Windows no la ha arrancado.
    NotStarted(ProcessError),
    /// La herramienta ya no es la que el usuario miró.
    Changed,
    /// El usuario ha cambiado algo suyo mientras arrancaba.
    Stale,
    Fault(Fault),
}

impl From<Fault> for Trouble {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

/// Una aplicación en marcha, para enseñarla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenApp {
    pub id: String,
    pub ram_bytes: u64,
}

struct Live {
    process: Arc<OwnedProcess>,
    talk: Mutex<Client>,
    tools: Vec<RemoteTool>,
    era: Era,
}

struct Entry {
    live: Arc<Live>,
    used: Instant,
    /// Llamadas en curso, contando las que esperan su turno.
    busy: usize,
    /// Cuándo se vuelve a mirar cuánto procesador gasta, y lo que llevaba la última vez.
    look: Instant,
    spent: (Instant, Duration),
}

#[derive(Default)]
struct State {
    off: bool,
    open: HashMap<String, Entry>,
    /// La que ha nacido y todavía no ha saludado: también se cierra si se lo piden.
    born: Option<(String, Arc<OwnedProcess>)>,
    /// Hay un hilo mirando los plazos. Sin aplicaciones abiertas no hay ninguno.
    watching: bool,
}

#[derive(Default)]
struct Inner {
    limits: Limits,
    state: Mutex<State>,
    changed: Condvar,
    /// Se arranca una cada vez.
    starting: Mutex<()>,
    logs: Mutex<HashMap<String, VecDeque<String>>>,
}

#[derive(Default)]
pub(crate) struct Keeper(Arc<Inner>);

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Live {
    fn cpu(&self) -> Duration {
        self.process.job_cpu_time().unwrap_or_default()
    }

    fn is_alive(&self) -> bool {
        self.process.is_running().unwrap_or(false)
    }

    /// Acaba con ella: primero por las buenas, cerrándole la entrada. Si está a mitad de
    /// una llamada, sin esperar.
    fn end(&self) {
        if let Ok(mut talk) = self.talk.try_lock() {
            talk.hang_up();
            let _ = self.process.wait(GOODBYE);
        }
        let _ = self.process.terminate();
        // Los que haya abierto ella acaban al soltar el proceso, con su Job Object.
    }
}

impl Inner {
    fn note(&self, id: &str, secrets: &[String], line: &str) {
        let line = hide(line, secrets);
        let line: String = redact_secrets(&line).chars().take(LOG_LINE_CHARS).collect();
        if line.trim().is_empty() {
            return;
        }
        let mut logs = locked(&self.logs);
        let log = logs.entry(id.to_string()).or_default();
        if log.len() >= LOG_LINES {
            log.pop_front();
        }
        log.push_back(line);
    }

    /// Pasa a su registro lo que escribe por su salida de errores.
    fn write_log(self: &Arc<Self>, plan: &Plan, mut errors: PipeReadHandle) {
        let inner = Arc::clone(self);
        let (id, secrets) = (plan.id.clone(), plan.secrets.clone());
        let work = move || {
            let mut lines = LineAssembler::new();
            let mut chunk = [0u8; 4 * 1024];
            while let Ok(read) = errors.read(&mut chunk)
                && read > 0
            {
                for line in lines.push(&chunk[..read]) {
                    inner.note(&id, &secrets, &line.text);
                }
            }
            for line in lines.finish() {
                inner.note(&id, &secrets, &line.text);
            }
        };
        // Sin hilo no hay registro, y si llena el conducto se quedaría parada: al soltar
        // `errors`, lo que escriba se pierde y sigue.
        let _ = std::thread::Builder::new()
            .name("app-registro".to_string())
            .spawn(work);
    }

    fn spawn(
        self: &Arc<Self>,
        plan: &Plan,
        era: Option<Era>,
        cancel: &AtomicBool,
    ) -> Result<Live, Trouble> {
        let mut options = SpawnOptions::new(&plan.program);
        options.args.clone_from(&plan.args);
        options.env = Some(plan.env.clone());
        options.working_dir = Some(plan.folder.clone());
        options.hide_window = true;
        let spawned = spawn_confined(options, &plan.confinement).map_err(Trouble::NotStarted)?;
        let process = Arc::new(spawned.process);
        locked(&self.state).born = Some((plan.id.clone(), Arc::clone(&process)));
        // Quien cambiara algo antes de apuntarla no la ha encontrado.
        if locked(&self.state).off || !(plan.still)() {
            let _ = process.terminate();
        }
        self.write_log(plan, spawned.pipes.stderr);
        let mut client = Client::new(spawned.stdin, spawned.pipes.stdout)
            .map_err(|_| Trouble::NotStarted(ProcessError::PipeSetup))?;
        client
            .greet(era, self.limits.start, cancel)
            .map_err(|fault| match fault {
                Fault::Refused(why) => Fault::Refused(hide(&why, &plan.secrets)),
                fault => fault,
            })?;
        let mut tools = client.tools(self.limits.list, cancel)?;
        // Lo que dice de sus herramientas se guarda, se enseña y lo lee el modelo.
        for tool in &mut tools {
            tool.name = hide(&tool.name, &plan.secrets);
            tool.about = hide(&tool.about, &plan.secrets);
            hide_in(&mut tool.schema, &plan.secrets);
        }
        Ok(Live {
            process,
            era: client.era(),
            talk: Mutex::new(client),
            tools,
        })
    }

    /// La que está en marcha, o una recién arrancada, si sigue valiendo.
    fn live(self: &Arc<Self>, plan: &Plan, cancel: &AtomicBool) -> Result<Arc<Live>, Trouble> {
        let live = self.started(plan, cancel)?;
        // Ya apuntada: quien cambie algo desde aquí la encuentra, y la cierra él.
        if (plan.still)() {
            return Ok(live);
        }
        self.close(&plan.id);
        Err(Trouble::Stale)
    }

    fn started(self: &Arc<Self>, plan: &Plan, cancel: &AtomicBool) -> Result<Arc<Live>, Trouble> {
        let _turn = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Fault::Cancelled.into());
            }
            match self.starting.try_lock() {
                Ok(turn) => break turn,
                Err(std::sync::TryLockError::Poisoned(turn)) => break turn.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        };
        {
            let mut state = locked(&self.state);
            if state.off {
                return Err(Trouble::Off);
            }
            if let Some(entry) = state.open.get_mut(&plan.id) {
                if entry.live.is_alive() {
                    // Que no le llegue su hora entre que se pide y se usa.
                    entry.used = Instant::now();
                    return Ok(Arc::clone(&entry.live));
                }
                state.open.remove(&plan.id);
            }
        }
        let mut live = self.spawn(plan, plan.era, cancel);
        // Las hay que se mueren si se les pregunta algo antes del saludo antiguo. Si la ha
        // cerrado el usuario, no se insiste.
        let closed = || locked(&self.state).off || !(plan.still)();
        if matches!(live, Err(Trouble::Fault(Fault::Died))) && plan.era.is_none() && !closed() {
            live = self.spawn(plan, Some(Era::Legacy), cancel);
        }
        locked(&self.state).born = None;
        let live = match live {
            Err(_) if locked(&self.state).off => return Err(Trouble::Off),
            Err(_) if !(plan.still)() => return Err(Trouble::Stale),
            live => live?,
        };
        let live = Arc::new(live);
        let mut state = locked(&self.state);
        // La han apagado mientras arrancaba.
        if state.off {
            drop(state);
            live.end();
            return Err(Trouble::Off);
        }
        let now = Instant::now();
        state.open.insert(
            plan.id.clone(),
            Entry {
                live: Arc::clone(&live),
                used: now,
                busy: 0,
                look: now + self.limits.look,
                spent: (now, live.cpu()),
            },
        );
        if !state.watching {
            let inner = Arc::clone(self);
            state.watching = std::thread::Builder::new()
                .name("app-plazos".to_string())
                .spawn(move || inner.watch())
                .is_ok();
        }
        self.changed.notify_all();
        Ok(live)
    }

    /// Cierra a su hora las que nadie usa, y las que gastan procesador sin motivo.
    fn watch(&self) {
        let Limits { idle, look, .. } = self.limits;
        let mut state = locked(&self.state);
        loop {
            let now = Instant::now();
            let mut over: Vec<(String, Arc<Live>, bool)> = Vec::new();
            for (id, entry) in &mut state.open {
                if entry.busy > 0 {
                    entry.look = now + look;
                    entry.spent = (now, entry.live.cpu());
                    continue;
                }
                if now >= entry.look {
                    let (since, before) = entry.spent;
                    let spent = entry.live.cpu();
                    let share = spent.saturating_sub(before).as_secs_f64()
                        / now.duration_since(since).as_secs_f64().max(0.001);
                    entry.spent = (now, spent);
                    entry.look = now + look;
                    if share > TOO_BUSY {
                        over.push((id.clone(), Arc::clone(&entry.live), true));
                        continue;
                    }
                }
                if now >= entry.used + idle || !entry.live.is_alive() {
                    over.push((id.clone(), Arc::clone(&entry.live), false));
                }
            }
            if !over.is_empty() {
                for (id, ..) in &over {
                    state.open.remove(id);
                }
                drop(state);
                for (id, live, burning) in over {
                    if burning {
                        self.note(
                            &id,
                            &[],
                            "(ForJalAI la ha cerrado: gastaba procesador sin que nadie le pidiera nada.)",
                        );
                        let _ = live.process.terminate();
                    }
                    live.end();
                }
                state = locked(&self.state);
                continue;
            }
            let Some(next) = state
                .open
                .values()
                .map(|entry| entry.look.min(entry.used + idle))
                .min()
            else {
                state.watching = false;
                return;
            };
            state = self
                .changed
                .wait_timeout(state, next.saturating_duration_since(now))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn close(&self, id: &str) {
        let entry = {
            let mut state = locked(&self.state);
            if let Some((born, process)) = &state.born
                && born == id
            {
                let _ = process.terminate();
            }
            state.open.remove(id)
        };
        self.changed.notify_all();
        if let Some(entry) = entry {
            entry.live.end();
        }
    }
}

impl Keeper {
    #[cfg(test)]
    pub(crate) fn with_limits(limits: Limits) -> Self {
        Self(Arc::new(Inner {
            limits,
            ..Inner::default()
        }))
    }

    /// El interruptor general. Al apagarlo se cierran todas.
    pub(crate) fn switch(&self, on: bool) {
        locked(&self.0.state).off = !on;
        if !on {
            self.close_all();
        }
    }

    /// Sus herramientas y cómo se le habla. La arranca si no estaba en marcha.
    pub(crate) fn look(
        &self,
        plan: &Plan,
        cancel: &AtomicBool,
    ) -> Result<(Vec<RemoteTool>, Era), Trouble> {
        let live = self.0.live(plan, cancel)?;
        Ok((live.tools.clone(), live.era))
    }

    /// Usa una herramienta. `seen` es la huella de lo que el usuario miró: si la
    /// herramienta ya no es esa, no se llama.
    pub(crate) fn call(
        &self,
        plan: &Plan,
        tool: &str,
        seen: &str,
        arguments: &serde_json::Value,
        cancel: &AtomicBool,
    ) -> Result<Answer, Trouble> {
        let live = self.0.live(plan, cancel)?;
        let known = live.tools.iter().find(|known| known.name == tool);
        if known.is_none_or(|known| known.fingerprint() != seen) {
            return Err(Trouble::Changed);
        }
        if let Some(entry) = locked(&self.0.state).open.get_mut(&plan.id) {
            entry.busy += 1;
        }
        let limit = self.0.limits.call;
        let answer = locked(&live.talk).call(tool, arguments, limit, cancel);
        {
            let mut state = locked(&self.0.state);
            if let Some(entry) = state.open.get_mut(&plan.id) {
                let now = Instant::now();
                entry.busy = entry.busy.saturating_sub(1);
                entry.used = now;
                entry.spent = (now, live.cpu());
                // Se le ha dicho que lo deje: pronto se mira si hace caso.
                if answer == Err(Fault::Cancelled) {
                    entry.look = now + self.0.limits.look_soon;
                }
            }
        }
        self.0.changed.notify_all();
        match answer {
            Ok(answer) => Ok(answer),
            Err(fault) => {
                if matches!(fault, Fault::Silent | Fault::TooLong | Fault::Died) {
                    self.0.close(&plan.id);
                }
                // Acabó porque se apagó todo a mitad.
                if fault == Fault::Died && locked(&self.0.state).off {
                    return Err(Trouble::Off);
                }
                Err(fault.into())
            }
        }
    }

    pub(crate) fn close(&self, id: &str) {
        self.0.close(id);
    }

    pub(crate) fn close_all(&self) {
        let open: Vec<Entry> = {
            let mut state = locked(&self.0.state);
            if let Some((_, process)) = &state.born {
                let _ = process.terminate();
            }
            state.open.drain().map(|(_, entry)| entry).collect()
        };
        self.0.changed.notify_all();
        // A la vez: una que no quiera acabar no retrasa a las demás.
        std::thread::scope(|all| {
            for entry in &open {
                all.spawn(|| entry.live.end());
            }
        });
    }

    pub(crate) fn is_open(&self, id: &str) -> bool {
        let state = locked(&self.0.state);
        state
            .open
            .get(id)
            .is_some_and(|entry| entry.live.is_alive())
    }

    /// Las que están en marcha, y la memoria que usan.
    pub(crate) fn open(&self) -> Vec<OpenApp> {
        let open: Vec<(String, Arc<Live>)> = locked(&self.0.state)
            .open
            .iter()
            .filter(|(_, entry)| entry.live.is_alive())
            .map(|(id, entry)| (id.clone(), Arc::clone(&entry.live)))
            .collect();
        open.into_iter()
            .map(|(id, live)| OpenApp {
                ram_bytes: crate::system::live::ram_of(
                    &live.process.job_process_ids().unwrap_or_default(),
                ),
                id,
            })
            .collect()
    }

    /// Lo último que ha escrito en su registro, sin claves.
    pub(crate) fn log(&self, id: &str) -> Vec<String> {
        locked(&self.0.logs)
            .get(id)
            .map(|log| log.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Apunta algo en su registro, dicho por ForJalAI.
    pub(crate) fn note(&self, id: &str, line: &str) {
        self.0.note(id, &[], line);
    }

    pub(crate) fn forget_log(&self, id: &str) {
        locked(&self.0.logs).remove(id);
    }
}

#[cfg(test)]
mod tests;
