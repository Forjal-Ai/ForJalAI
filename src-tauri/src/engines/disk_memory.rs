//! Memoria en disco: lo que el modelo ya ha leído de cada conversación (T12, segunda parte).
//!
//! Al cerrar ForJalAI, al cambiar de modelo y al descansar, el motor olvida lo leído, y la siguiente
//! pregunta de una conversación la hace releer entera. Medido el 2026-12-26 con gpt-oss 20B: 8
//! segundos con 24 páginas en una RTX 3060, y 46 con cuatro páginas sin tarjeta. Lo que se guarda es
//! el estado del propio motor, así que contesta lo mismo que si no se hubiera apagado.
//!
//! # Cuándo
//!
//! - **Se guarda** al dejar una conversación (abrir otra, cambiar de modelo, cerrar ForJalAI) y tras un
//!   minuto sin preguntar nada, y solo si releerla se notaría ([`Held::is_worth_keeping`]).
//! - **Se recupera** al abrirla, mientras el usuario lee o escribe, o como tarde al preguntar.
//! - Con el modelo contestando no se toca nada.
//!
//! # Con qué
//!
//! Solo con el llama.cpp que instala ForJalAI: de otro no se sabe qué opciones admite. Strata guarda
//! las de Inkling por su cuenta, y Basalt no tiene cómo.
//!
//! El motor solo deja guardar la última que ha contestado ([`engine`]), así que aquí se lleva la
//! cuenta de cuáles tiene. Si una vez se equivoca, lo peor que pasa es que relee: es él quien compara
//! lo recuperado con lo que se le pregunta. Lo que no puede notar, un archivo dañado o de otro
//! modelo, se comprueba antes ([`shelf`]).

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::basalt::now_ms;
use super::chat::{ChatTimings, ChatUsage};
use super::error::EngineError;

mod engine;
pub mod shelf;
mod slim;

use engine::{Engine, Slot};
use shelf::{FileId, Kept, ReadWith, Reading, Shelf, Stored, Usage};

pub const FOLDER: &str = "conversation-memory";
pub const SETTINGS_FILE: &str = "conversation-memory.json";
/// Con esto el motor puede guardar.
pub const SAVE_OPTION: &str = "--slot-save-path";

/// Si releerla cuesta menos, en segundos, no se nota.
const WORTH_KEEPING: f64 = 2.0;
/// Y para guardarla otra vez, lo que cueste releer lo nuevo.
const WORTH_AGAIN: f64 = 1.0;
/// Sin preguntas durante este tiempo, se guarda.
const QUIET: Duration = Duration::from_secs(60);
/// Lo que se espera a que el motor la escriba, sin prisa.
const UNHURRIED: Duration = Duration::from_secs(60);
/// Lo que puede alargar un cambio de modelo.
pub const SWITCHING: Duration = Duration::from_secs(5);
/// Lo que puede alargar el cierre de ForJalAI.
pub const CLOSING: Duration = Duration::from_secs(2);
/// Leyendo menos de una vez, la velocidad que sale es sobre todo lo que tarda en ponerse.
const FAIR_READING: f64 = 256.0;
/// Hasta poder medirla.
const UNKNOWN_SPEED: f64 = 1_000.0;
/// Las copias de la RAM, si no se le dice otra cosa (`--cache-ram`).
const ENGINE_COPIES_MIB: i64 = 8_192;
/// El motor dice uno menos si la respuesta acabó sola, y con el acelerador puede bailar alguno.
const NEAR: u64 = 8;
/// Lo que puede ocupar mientras se escribe, si aún no se sabe.
const ROOM_TO_WRITE: u64 = 2_000_000_000;

/// Una conversación que tiene el motor, en un hueco o en sus copias de la RAM.
#[derive(Debug, Clone, PartialEq)]
struct Held {
    conversation: String,
    /// Los tokens que ocupa. `None` = la respuesta se cortó, y no se sabe.
    tokens: Option<u64>,
    /// Los que servirán para la pregunta siguiente: lo que leyó con herramientas no se le vuelve a
    /// enviar.
    useful: u64,
    /// Lo que había leído al acabar la última pregunta.
    asked: Option<u64>,
    /// De lo útil, lo que ya está en el disco.
    covered: u64,
    /// Lo que ocupa entera en el motor.
    raw: u64,
    /// Lo que tardó en guardarse la última vez.
    save_took: Duration,
    /// No cabe ni sola: escribirla otra vez sería gastar el disco para nada.
    too_big: bool,
    /// Lleva imágenes.
    images: bool,
    recovered: Option<Recovered>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Recovered {
    ms: u64,
    reread_ms: u64,
}

impl Held {
    fn new(conversation: &str) -> Self {
        Self {
            conversation: conversation.to_string(),
            tokens: None,
            useful: 0,
            asked: None,
            covered: 0,
            raw: 0,
            save_took: Duration::ZERO,
            too_big: false,
            images: false,
            recovered: None,
        }
    }

    /// Releerla tiene que notarse. Y si ya está guardada, releer lo nuevo tiene que costar más que
    /// volver a escribirla: con Qwen son varios GB, y el disco no es de usar y tirar.
    fn is_worth_keeping(&self, speed: f64) -> bool {
        let secs = |tokens: u64| tokens as f64 / speed;
        let new = secs(self.useful.saturating_sub(self.covered));
        self.tokens.is_some()
            && !self.too_big
            && secs(self.useful) >= WORTH_KEEPING
            && new >= WORTH_AGAIN.max(self.save_took.as_secs_f64())
    }
}

/// El motor en marcha, si sabe guardar.
#[derive(Debug)]
struct Run {
    generation: u64,
    engine: Engine,
    read_with: ReadWith,
    /// Lo que le cabe en copias de la RAM.
    copies_bytes: u64,
    /// Ve imágenes. Sin eso, el motor rechaza una conversación guardada que las lleve; las demás valen
    /// igual en uno que ve y en uno que no (comprobado con b13368 el 2026-12-27).
    sees: bool,
    quiet: Duration,
    /// A cuántos tokens por segundo lee: lo mejor que se le ha visto.
    speed: Option<f64>,
    /// De la que hace más que no se usa a la última.
    held: Vec<Held>,
    /// Una recuperada por si acaso, mientras no se pregunte nada, y su hueco.
    ahead: Option<(String, i64)>,
}

/// Lo que se le dio a esa opción. Si está dos veces, manda la última.
pub(super) fn given<'a>(args: &'a [String], option: &str) -> Option<&'a str> {
    let at = args.iter().rposition(|arg| arg == option)?;
    args.get(at + 1).map(String::as_str)
}

impl Run {
    /// `None` = no puede guardar, o no se puede ver de qué motor y modelo es.
    fn of(generation: u64, port: u16, program: &Path, args: &[String]) -> Option<Self> {
        given(args, SAVE_OPTION)?;
        let number =
            |option: &str| -> Option<i64> { given(args, option).and_then(|it| it.parse().ok()) };
        let copies = number("--cache-ram").unwrap_or(ENGINE_COPIES_MIB);
        let rest = number("--sleep-idle-seconds").and_then(|secs| u64::try_from(secs).ok());
        let precision = ["--cache-type-k", "--cache-type-v"]
            .map(|option| given(args, option).unwrap_or_default());
        Some(Self {
            generation,
            engine: Engine { port },
            read_with: ReadWith {
                model: FileId::of(Path::new(given(args, "--model")?))?,
                engine: FileId::of_program(program)?,
                kv: precision.join(" ").trim().to_string(),
            },
            // Negativo = sin límite.
            copies_bytes: u64::try_from(copies).map_or(u64::MAX, |mib| mib << 20),
            sees: given(args, super::llama::VISION_OPTION).is_some(),
            // Antes de que se ponga a descansar, que lo olvida todo.
            quiet: rest.map_or(QUIET, |secs| QUIET.min(Duration::from_secs(secs) / 2)),
            speed: None,
            held: Vec::new(),
            ahead: None,
        })
    }

    fn speed(&self) -> f64 {
        self.speed.unwrap_or(UNKNOWN_SPEED)
    }

    /// ¿Le sirve lo que hay guardado?
    fn can_use(&self, reading: &Reading) -> bool {
        reading.read_with == self.read_with && (self.sees || !reading.images)
    }

    /// ¿La tiene todavía? La última, en su hueco. Las demás, en las copias de la RAM, que se van
    /// quitando por la más antigua cuando no caben.
    fn holds(&self, conversation: &str) -> bool {
        let mut all = self.held.iter();
        let Some(at) = all.position(|held| held.conversation == conversation) else {
            return false;
        };
        let since = &self.held[at..];
        let bytes: u64 = since.iter().map(|held| held.raw).sum();
        since.len() == 1 || (self.copies_bytes > 0 && bytes <= self.copies_bytes)
    }

    fn take(&mut self, conversation: &str) -> Held {
        let mut all = self.held.iter();
        all.position(|held| held.conversation == conversation)
            .map_or_else(|| Held::new(conversation), |at| self.held.remove(at))
    }

    /// La última que ha contestado es esa.
    fn answered(&mut self, conversation: &str, seen: &Seen) {
        if let Some(speed) = seen.speed {
            self.speed = Some(self.speed.map_or(speed, |best| best.max(speed)));
        }
        let mut held = self.take(conversation);
        held.tokens = seen.total;
        held.images = seen.images;
        if let Some(asked) = seen.asked {
            held.asked = Some(asked);
            let whole = seen.total.filter(|_| seen.requests == 1);
            held.useful = whole.unwrap_or(asked);
            // Lo que ha tenido que releer ya no es lo que hay guardado.
            let already = asked.saturating_sub(seen.read.unwrap_or(asked));
            held.covered = held.covered.min(already);
        }
        self.held.push(held);
        self.ahead = None;
    }
}

#[derive(Default)]
struct Now {
    run: Option<Run>,
    /// Turnos en marcha.
    answering: usize,
    quiet_since: Option<Instant>,
    /// Ya hay quien espera a que pase el minuto.
    waiting: bool,
    /// Borradas mientras ForJalAI está abierto: que no vuelvan.
    gone: HashSet<String>,
    /// El motor se quedó escribiendo un archivo que ya no se espera.
    unfinished: bool,
}

pub struct DiskMemory {
    shelf: Arc<Shelf>,
    /// Con el motor, una cosa cada vez: guardar, recuperar o empezar un turno.
    gate: tauri::async_runtime::Mutex<()>,
    now: Mutex<Now>,
}

/// Lo que se cuenta de una conversación en Detalles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AboutDto {
    /// El motor en marcha sabe guardar, y está encendida.
    pub works: bool,
    /// Lo que ocupa en el disco. `None` = no está guardada.
    pub bytes: Option<u64>,
    /// Lo que costó recuperarla, y lo que habría costado releerla.
    pub recovered_ms: Option<u64>,
    pub reread_ms: Option<u64>,
}

impl DiskMemory {
    pub fn new(shelf: Shelf) -> Self {
        Self {
            shelf: Arc::new(shelf),
            gate: tauri::async_runtime::Mutex::new(()),
            now: Mutex::default(),
        }
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Dónde tiene que escribir el motor. `None` = no se puede, y arranca como siempre.
    pub fn folder(&self) -> Option<&Path> {
        self.shelf.folder()
    }

    /// ¿Hay un motor en marcha que sabe guardar?
    pub fn is_ready(&self) -> bool {
        self.now().run.is_some()
    }

    pub fn usage(&self) -> Usage {
        self.shelf.usage(now_ms())
    }

    pub fn set_max_gb(&self, gb: u32) -> std::io::Result<()> {
        self.shelf.set_max_gb(gb)?;
        self.keep_again_what_is_gone();
        Ok(())
    }

    pub fn clear(&self) -> std::io::Result<()> {
        self.shelf.clear()?;
        self.keep_again_what_is_gone();
        Ok(())
    }

    /// Lo que ya no está en el disco habrá que volver a guardarlo.
    fn keep_again_what_is_gone(&self) {
        let mut now = self.now();
        let Some(run) = now.run.as_mut() else {
            return;
        };
        for held in &mut run.held {
            let kept = self.shelf.find(&held.conversation, &run.read_with.model);
            if kept.is_none() {
                held.covered = 0;
                held.save_took = Duration::ZERO;
                held.too_big = false;
            }
        }
    }

    /// Al abrir ForJalAI ([`Shelf::sweep`]).
    pub fn sweep(&self, exists: impl Fn(&str) -> bool) {
        self.shelf.sweep(exists);
    }

    /// Se ha borrado la conversación: lo suyo, también.
    pub fn forget(&self, conversation: &str) {
        {
            let mut now = self.now();
            now.gone.insert(conversation.to_string());
            if let Some(run) = now.run.as_mut() {
                run.held.retain(|held| held.conversation != conversation);
            }
        }
        self.shelf.forget(conversation);
    }

    pub fn about(&self, conversation: &str) -> AboutDto {
        let is_on = self.shelf.max_gb() > 0;
        let now = self.now();
        // Con un motor en marcha, lo que cuenta es lo que le sirve a él.
        let bytes = match &now.run {
            Some(run) => self.kept_for(conversation, run),
            None => self.shelf.bytes_of(conversation),
        };
        let mut held = now.run.iter().flat_map(|run| &run.held);
        let recovered = held
            .find(|held| held.conversation == conversation)
            .and_then(|held| held.recovered);
        AboutDto {
            works: is_on && now.run.is_some(),
            bytes,
            recovered_ms: recovered.map(|recovered| recovered.ms),
            reread_ms: recovered.map(|recovered| recovered.reread_ms),
        }
    }

    fn kept_for(&self, conversation: &str, run: &Run) -> Option<u64> {
        let kept = self.shelf.find(conversation, &run.read_with.model)?;
        run.can_use(&kept.reading).then_some(kept.bytes)
    }

    /// Ha arrancado un motor con esos argumentos.
    pub fn started(&self, generation: u64, port: u16, program: &Path, args: &[String]) {
        let run = Run::of(generation, port, program, args);
        let mut now = self.now();
        now.run = run;
        now.quiet_since = None;
    }

    /// Ya no hay motor.
    pub fn stopped(&self) {
        let unfinished = {
            let mut now = self.now();
            now.run = None;
            std::mem::take(&mut now.unfinished)
        };
        if unfinished {
            self.shelf.sweep_files();
        }
    }

    /// Empieza un turno de esa conversación. `None` = ese motor no sabe guardar, y no hay nada que
    /// hacer.
    pub(crate) fn turn(self: &Arc<Self>, generation: u64, conversation: &str) -> Option<Watch> {
        let mut now = self.now();
        if now.run.as_ref()?.generation != generation {
            // Ese motor se cayó, y ahora hay otro.
            now.run = None;
            return None;
        }
        now.answering += 1;
        Some(Watch {
            memory: Arc::clone(self),
            generation,
            conversation: conversation.to_string(),
            seen: Mutex::default(),
        })
    }

    /// El usuario tiene delante esa conversación, o ninguna. Se guarda la que deja, y la suya se
    /// recupera ya si no molesta a nadie: ni despierta al motor ni le quita el sitio a otra.
    pub async fn open(&self, conversation: Option<&str>) {
        if self.is_answering() {
            return;
        }
        let _one = self.gate.lock().await;
        if !self.is_answering() {
            self.bring(conversation, false).await;
        }
    }

    /// Guarda la última, si compensa: puede no haber otra ocasión.
    pub async fn leave(&self, limit: Duration) {
        if !self.has_news() {
            return;
        }
        let _one = self.gate.lock().await;
        if !self.is_answering() {
            self.save_last(limit).await;
        }
    }

    fn is_answering(&self) -> bool {
        self.now().answering > 0
    }

    /// ¿Hay algo que compense guardar ahora?
    pub fn has_news(&self) -> bool {
        if self.shelf.max_gb() == 0 {
            return false;
        }
        let now = self.now();
        let is_worth = |run: &Run| {
            let last = run.held.last();
            last.is_some_and(|held| held.is_worth_keeping(run.speed()))
        };
        now.answering == 0 && now.run.as_ref().is_some_and(is_worth)
    }

    /// Deja en el motor lo leído de esa conversación, si está guardado y no lo tiene ya. `asking`:
    /// le van a preguntar ahora mismo.
    async fn bring(&self, conversation: Option<&str>, asking: bool) {
        if self.shelf.max_gb() == 0 {
            return;
        }
        let (engine, leaving, kept) = {
            let now = self.now();
            let Some(run) = now.run.as_ref() else {
                return;
            };
            let leaving = run.held.last().is_some_and(|held| {
                Some(held.conversation.as_str()) != conversation
                    && held.is_worth_keeping(run.speed())
            });
            let kept = conversation
                .and_then(|conversation| self.shelf.find(conversation, &run.read_with.model))
                .filter(|kept| run.can_use(&kept.reading));
            (run.engine, leaving, kept)
        };
        // Lo normal: al motor ni se le pregunta.
        if !leaving && kept.is_none() {
            return;
        }
        let Some(asleep) = engine.is_asleep().await else {
            return;
        };
        if asleep {
            self.emptied();
            if !asking {
                return;
            }
        } else if leaving {
            self.save_last(UNHURRIED).await;
        }
        let Some(kept) = kept else {
            return;
        };
        let Some(slots) = engine.slots(asleep).await else {
            return;
        };
        // También puede haberse dormido y despertado sin que nadie lo viera desde aquí.
        if slots.iter().all(|slot| slot.tokens == 0) {
            self.emptied();
        }
        let has_it = |run: &Run| run.holds(&kept.conversation);
        if !self.now().run.as_ref().is_some_and(has_it) {
            self.restore(engine, kept, slots, asking).await;
        }
    }

    /// El motor ya no tiene ninguna.
    fn emptied(&self) {
        if let Some(run) = self.now().run.as_mut() {
            run.held.clear();
            run.ahead = None;
        }
    }

    async fn restore(&self, engine: Engine, kept: Kept, mut slots: Vec<Slot>, asking: bool) {
        let started = Instant::now();
        slots.retain(|slot| !slot.busy && slot.context >= kept.reading.tokens);
        if slots.is_empty() || !self.is_whole(&kept).await {
            return;
        }
        // La que se recuperó por si acaso, y al final no, deja su hueco.
        let ahead = self.now().run.as_mut().and_then(|run| run.ahead.take());
        if let Some((unused, at)) = ahead
            && engine.erase(at).await.is_ok()
        {
            if let Some(slot) = slots.iter_mut().find(|slot| slot.id == at) {
                slot.tokens = 0;
            }
            if let Some(run) = self.now().run.as_mut() {
                run.take(&unused);
            }
        }
        let empty = slots.iter().find(|slot| slot.tokens == 0);
        // Sin ninguno vacío, el que hace más que no se usa.
        let oldest = slots.iter().min_by_key(|slot| slot.task);
        let Some(slot) = empty.or(oldest.filter(|_| asking)) else {
            return;
        };
        let mut done = engine.restore(slot.id, &kept.file).await;
        if is_refused(&done) && asking {
            // No caben las dos. La otra está guardada, o releerla no se nota.
            for other in slots.iter().filter(|other| other.tokens > 0) {
                let _ = engine.erase(other.id).await;
            }
            if let Some(run) = self.now().run.as_mut() {
                run.held.pop();
            }
            done = engine.restore(slot.id, &kept.file).await;
            if is_refused(&done) {
                // Está entero, es de este modelo y tenía sitio: no sirve.
                self.shelf.discard(&kept);
            }
        }
        if done.is_err() {
            return;
        }
        self.shelf.used(&kept, now_ms());
        let reading = kept.reading;
        if let Some(run) = self.now().run.as_mut() {
            let mut held = run.take(&kept.conversation);
            held.tokens = Some(reading.tokens);
            held.useful = reading.useful;
            held.covered = reading.useful;
            held.raw = kept.bytes;
            held.images = reading.images;
            held.recovered = Some(Recovered {
                ms: millis(started.elapsed()),
                reread_ms: (reading.useful as f64 / reading.speed * 1_000.0) as u64,
            });
            run.held.push(held);
            run.ahead = (!asking).then(|| (kept.conversation.clone(), slot.id));
            run.speed.get_or_insert(reading.speed);
        }
    }

    async fn is_whole(&self, kept: &Kept) -> bool {
        let kept = kept.clone();
        let whole = self.on_disk(move |shelf| shelf.is_whole(&kept)).await;
        whole == Some(true)
    }

    /// Guarda la última que ha contestado, si compensa.
    async fn save_last(&self, limit: Duration) {
        let (engine, held, speed, read_with) = {
            let now = self.now();
            let Some(run) = now.run.as_ref() else {
                return;
            };
            let Some(held) = run.held.last() else {
                return;
            };
            if !held.is_worth_keeping(run.speed()) {
                return;
            }
            let read_with = run.read_with.clone();
            (run.engine, held.clone(), run.speed(), read_with)
        };
        // Dormido ya no la tiene, y mirar los huecos lo despertaría.
        if engine.is_asleep().await != Some(false) {
            return;
        }
        let Some(slots) = engine.slots(false).await else {
            return;
        };
        // El que ha trabajado el último, y solo si tiene lo que ella ocupa: el motor puede haberle
        // contestado a otro programa.
        let last = slots.iter().max_by_key(|slot| slot.task);
        let is_hers = |slot: &&Slot| {
            let near = |tokens: u64| tokens.abs_diff(slot.tokens) <= NEAR;
            !slot.busy && held.tokens.is_some_and(near)
        };
        let Some(slot) = last.filter(is_hers) else {
            return;
        };
        let started = Instant::now();
        let conversation = held.conversation.clone();
        let (name, room) = (conversation.clone(), held.raw.max(ROOM_TO_WRITE));
        let draft = self.on_disk(move |shelf| shelf.room_for(&name, room, now_ms()));
        let Some(draft) = draft.await.flatten() else {
            return;
        };
        let tokens = match engine.save(slot.id, &draft, limit).await {
            Ok(tokens) => tokens,
            Err(EngineError::HttpStatus(_)) => {
                // Ha acabado, y mal: lo que haya escrito no vale.
                self.on_disk(|shelf| shelf.sweep_files()).await;
                return;
            }
            Err(_) => {
                // Puede seguir escribiéndolo: se quita cuando se pare.
                self.now().unfinished = true;
                return;
            }
        };
        let reading = Reading {
            read_with,
            tokens,
            useful: held.useful,
            speed,
            images: held.images,
        };
        let (name, asked) = (conversation.clone(), held.asked);
        let kept = self.on_disk(move |shelf| shelf.keep(&draft, &name, reading, asked, now_ms()));
        let Some(Ok(stored)) = kept.await else {
            return;
        };
        if stored == Stored::Useless {
            // Al motor tampoco le sirve, y son GB de RAM. Lo que hubiera de antes en el disco, sí.
            let _ = engine.erase(slot.id).await;
            if let Some(run) = self.now().run.as_mut() {
                run.take(&conversation);
            }
            return;
        }
        let mut now = self.now();
        if now.gone.contains(&conversation) {
            drop(now);
            self.shelf.forget(&conversation);
            return;
        }
        let mut all = now.run.iter_mut().flat_map(|run| &mut run.held);
        if let Some(held) = all.find(|held| held.conversation == conversation) {
            held.covered = held.useful;
            held.save_took = started.elapsed();
            match stored {
                Stored::Kept(kept) => held.raw = kept.raw,
                _ => held.too_big = true,
            }
        }
    }

    /// Lo que toca el disco, fuera de los hilos que atienden a la interfaz.
    async fn on_disk<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Shelf) -> T + Send + 'static,
    ) -> Option<T> {
        let shelf = Arc::clone(&self.shelf);
        let work = tauri::async_runtime::spawn_blocking(move || work(&shelf));
        work.await.ok()
    }

    /// Ha acabado un turno.
    fn ended(self: &Arc<Self>, watch: &Watch) {
        {
            let mut now = self.now();
            now.answering = now.answering.saturating_sub(1);
            let seen = watch.see();
            let run = now.run.as_mut();
            // Si no llegó a preguntar, el motor sigue como estaba.
            if let Some(run) = run.filter(|run| seen.sent && run.generation == watch.generation) {
                run.answered(&watch.conversation, &seen);
                now.quiet_since = Some(Instant::now());
            }
        }
        self.wait_for_quiet();
    }

    /// Guarda cuando pase un rato sin preguntas. Es un hilo dormido, y uno solo.
    fn wait_for_quiet(self: &Arc<Self>) {
        if std::mem::replace(&mut self.now().waiting, true) {
            return;
        }
        let memory = Arc::clone(self);
        tauri::async_runtime::spawn_blocking(move || {
            while let Some(left) = memory.quiet_left() {
                std::thread::sleep(left);
            }
        });
    }

    /// Lo que falta para que pase el rato. `None` = ya no se espera: o hay otro turno, que al acabar
    /// volverá a contar, o ya ha pasado, y se guarda.
    fn quiet_left(self: &Arc<Self>) -> Option<Duration> {
        let mut now = self.now();
        let left = now
            .run
            .as_ref()
            .filter(|_| now.answering == 0)
            .zip(now.quiet_since)
            .map(|(run, since)| run.quiet.saturating_sub(since.elapsed()));
        if left.is_some_and(|left| !left.is_zero()) {
            return left;
        }
        now.waiting = false;
        drop(now);
        if left.is_some() {
            let memory = Arc::clone(self);
            tauri::async_runtime::spawn(async move { memory.leave(UNHURRIED).await });
        }
        None
    }
}

/// El motor ha dicho que no: no le cabe, o no lo entiende. Que no conteste es otra cosa.
fn is_refused(done: &Result<u64, EngineError>) -> bool {
    matches!(done, Err(EngineError::HttpStatus(400..=499)))
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// Un turno, visto desde aquí. Mientras viva, el modelo está contestando.
pub(crate) struct Watch {
    memory: Arc<DiskMemory>,
    generation: u64,
    conversation: String,
    seen: Mutex<Seen>,
}

/// Lo que se ha visto de sus peticiones. Con herramientas son varias.
#[derive(Debug, Clone, Default)]
struct Seen {
    /// Ya se le ha podido enviar algo al motor.
    sent: bool,
    /// Se le han enviado imágenes.
    images: bool,
    requests: usize,
    /// Los tokens de la primera, y cuántos ha tenido que leer.
    asked: Option<u64>,
    read: Option<u64>,
    /// Lo que ocupa todo al acabar la última.
    total: Option<u64>,
    speed: Option<f64>,
}

impl Watch {
    fn see(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// La conversación lleva imágenes, y el modelo las va a ver.
    pub(crate) fn with_images(&self) {
        self.see().images = true;
    }

    /// Antes de preguntarle: guarda la que deje y recupera esta. Si algo va mal, relee.
    pub(crate) async fn prepare(&self) {
        let _one = self.memory.gate.lock().await;
        self.memory.bring(Some(&self.conversation), true).await;
        self.see().sent = true;
    }

    /// Cómo ha ido una petición de la respuesta. Las cifras pueden llegar en dos veces.
    pub(crate) fn answered(&self, usage: Option<&ChatUsage>, timings: Option<&ChatTimings>) {
        let mut seen = self.see();
        if let Some(usage) = usage {
            seen.requests += 1;
            seen.asked.get_or_insert(usage.prompt_tokens);
            seen.total = Some(usage.total_tokens);
        }
        let figures = timings.and_then(|it| it.prompt_ms.zip(it.prompt_per_second));
        let Some((ms, speed)) = figures.filter(|(ms, speed)| (ms * speed).is_finite()) else {
            return;
        };
        let read = ms * speed / 1_000.0;
        seen.read.get_or_insert(read.round() as u64);
        if read >= FAIR_READING {
            seen.speed = Some(seen.speed.map_or(speed, |best| best.max(speed)));
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.memory.ended(self);
    }
}

#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod tests;
