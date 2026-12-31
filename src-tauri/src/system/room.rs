//! «Hacer sitio» (T12, parte D): qué programas abiertos ocupan más memoria, y pedirle a uno que se
//! cierre. Es la memoria que un modelo podría usar y no tiene.
//!
//! # Lo que no puede pasar
//! - **Nada de Windows ni un servicio.** Un programa sale solo si se sabe que es del usuario: su
//!   cuenta, su sesión y un ejecutable con ruta conocida que no viene con Windows
//!   ([`comes_with_windows`]). Lo que no se sabe, no sale.
//! - **Nunca a la fuerza, ni varios de golpe.** Se le pide a las ventanas de un programa lo mismo
//!   que al pulsar su X: puede preguntar por lo que no está guardado, o no hacer caso.
//! - **Nunca sin el clic.** Solo lo hace [`room_close`], que vuelve a mirarlo todo antes.
//! - Salen nombres de programa y cifras. Los títulos de las ventanas no se leen y las rutas no
//!   salen de aquí. No se guarda nada, tampoco en el informe de soporte.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

#[cfg(windows)]
mod windows;

#[cfg(windows)]
use windows as machine;

/// Otro sistema: no se ve nada, y no se ofrece nada.
#[cfg(not(windows))]
mod machine {
    use super::*;

    pub fn look(_me: u32, _card: bool) -> Option<Vec<Process>> {
        None
    }
    pub fn folders() -> Option<Folders> {
        None
    }
    pub fn name(_exe: &Path) -> Option<String> {
        None
    }
    pub fn ask(_windows: &[Window]) -> bool {
        false
    }
}

/// Los que ocupan menos no compensan el clic.
const WORTH_BYTES: u64 = 200 * 1024 * 1024;
/// Una lista corta.
const SHOWN: usize = 6;
/// Lo que se espera a que un programa se cierre. Si pregunta algo, tarda lo que tarde el usuario.
const PATIENCE: Duration = Duration::from_secs(6);
const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// Una ventana, y de quién es.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Window {
    pid: u32,
    handle: isize,
}

/// Un proceso, con lo justo para saber de qué programa es.
#[derive(Debug, Clone, Default)]
struct Process {
    pid: u32,
    parent: Option<u32>,
    /// Cuándo empezó, en segundos.
    born: u64,
    /// De la cuenta y la sesión de quien usa ForJalAI.
    mine: bool,
    /// `None` = no se sabe.
    exe: Option<PathBuf>,
    /// La RAM que no comparte con otros.
    ram: u64,
    /// Toda la que tiene cargada, también la compartida.
    loaded: u64,
    /// Memoria de tarjeta. `None` = Windows no lo ha dicho.
    card: Option<u64>,
    /// Ventanas que tienen su X.
    windows: Vec<Window>,
}

/// Dónde está Windows en este equipo.
#[derive(Debug, Clone, Default)]
struct Folders {
    windows: PathBuf,
    programs: Vec<PathBuf>,
    data: Option<PathBuf>,
}

/// Un programa con todos sus procesos.
#[derive(Debug, Clone, PartialEq)]
struct Program {
    exe: PathBuf,
    /// Lo que comparte con otros el proceso que más comparte.
    shared: u64,
    /// Los procesos que ejecutan ese archivo, con cuándo empezó cada uno: cuando no queda
    /// ninguno, se ha cerrado.
    own: Vec<(u32, u64)>,
    /// La RAM que devuelve al cerrarse.
    ram: u64,
    card: Option<u64>,
    windows: Vec<Window>,
}

// ---------------------------------------------------------------------------
// De quién es cada proceso
// ---------------------------------------------------------------------------

/// Una ruta, para comparar: Windows no distingue mayúsculas.
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy().to_lowercase().replace('/', "\\");
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

/// ¿Es un archivo de Windows? También lo que trae puesto fuera de su carpeta: su antivirus, los
/// accesorios y las aplicaciones de Microsoft de la Tienda. De más, antes que de menos.
fn comes_with_windows(exe: &Path, folders: &Folders) -> bool {
    let path = plain(exe);
    let within = |root: &Path| -> Option<String> {
        let root = plain(root);
        let rest = path.strip_prefix(root.trim_end_matches('\\'))?;
        rest.strip_prefix('\\').map(str::to_string)
    };
    if within(&folders.windows).is_some() {
        return true;
    }
    if let Some(rest) = folders.data.as_deref().and_then(within) {
        return rest.starts_with(r"microsoft\");
    }
    folders
        .programs
        .iter()
        .filter_map(|root| within(root))
        .any(|rest| {
            let (first, inside) = rest.split_once('\\').unwrap_or((&rest, ""));
            match first {
                "windowsapps" => inside.starts_with("microsoft") || inside.starts_with("windows"),
                "internet explorer" => true,
                "common files" => inside.starts_with(r"microsoft shared\"),
                _ => first.starts_with("windows"),
            }
        })
}

/// Un trozo de otro programa, que nunca es uno por sí mismo.
fn is_helper(exe: &Path) -> bool {
    exe.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("msedgewebview2.exe"))
}

/// Qué es un proceso, antes de mirar de quién depende.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Program,
    /// De Windows, en la sesión del usuario.
    Windows,
    /// Un servicio, de otra cuenta, o no se sabe de qué archivo es.
    Other,
}

/// Todo lo que hay en marcha.
struct Everything<'a> {
    by_pid: BTreeMap<u32, &'a Process>,
    folders: &'a Folders,
    /// ForJalAI.
    me: u32,
}

impl<'a> Everything<'a> {
    fn new(processes: &'a [Process], folders: &'a Folders, me: u32) -> Self {
        Self {
            by_pid: processes.iter().map(|one| (one.pid, one)).collect(),
            folders,
            me,
        }
    }

    fn kind(&self, one: &Process) -> Kind {
        match &one.exe {
            Some(exe) if one.mine && exe.is_absolute() => {
                if comes_with_windows(exe, self.folders) {
                    Kind::Windows
                } else {
                    Kind::Program
                }
            }
            _ => Kind::Other,
        }
    }

    /// Quien lo abrió. Windows reutiliza los números: uno que empezó después no es su padre.
    fn parent(&self, one: &Process) -> Option<&'a Process> {
        let parent = self.by_pid.get(&one.parent?)?;
        (parent.pid != one.pid && parent.born <= one.born).then_some(*parent)
    }

    /// Él y quienes lo abrieron, hasta el primero.
    fn line(&self, one: &'a Process) -> Vec<&'a Process> {
        let mut line = vec![one];
        while let Some(parent) = self.parent(line[line.len() - 1]) {
            // Un círculo es imposible, pero los números los pone Windows.
            if line.iter().any(|it| it.pid == parent.pid) {
                break;
            }
            line.push(parent);
        }
        line
    }

    fn is_forjal(&self, one: &'a Process) -> bool {
        let mine = self
            .by_pid
            .get(&self.me)
            .and_then(|me| me.exe.as_deref())
            .map(plain);
        self.line(one).iter().any(|it| it.pid == self.me)
            || (mine.is_some() && one.exe.as_deref().map(plain) == mine)
    }

    /// De qué programa es: el primero de su línea que tiene ventana o, si ninguno tiene, el que
    /// empezó todo. `None` = de Windows, de un servicio, de ForJalAI, o no se sabe.
    fn program(&self, one: &'a Process) -> Option<&'a Path> {
        if !one.mine || self.is_forjal(one) {
            return None;
        }
        let mut last = None;
        for it in self.line(one) {
            match self.kind(it) {
                Kind::Program if it.exe.as_deref().is_some_and(is_helper) => {}
                Kind::Program if !it.windows.is_empty() => return it.exe.as_deref(),
                Kind::Program => last = Some(it),
                // El escritorio abre los programas, pero no son suyos.
                Kind::Windows if self.is_desktop(it) => break,
                // Uno abierto por otro de Windows (la búsqueda, los widgets, una consola) es de
                // Windows, salvo que más arriba haya un programa: su consola, por ejemplo.
                Kind::Windows => last = None,
                Kind::Other => break,
            }
        }
        last?.exe.as_deref()
    }

    fn is_desktop(&self, one: &Process) -> bool {
        one.exe.as_deref().map(plain) == Some(plain(&self.folders.windows.join("explorer.exe")))
    }

    /// Los programas del usuario, del que más ocupa al que menos.
    fn programs(&self) -> Vec<Program> {
        let mut found: BTreeMap<String, Program> = BTreeMap::new();
        for one in self.by_pid.values() {
            let Some(exe) = self.program(one) else {
                continue;
            };
            let program = found.entry(plain(exe)).or_insert_with(|| Program {
                exe: exe.to_path_buf(),
                own: Vec::new(),
                ram: 0,
                card: None,
                windows: Vec::new(),
                shared: 0,
            });
            program.shared = program.shared.max(one.loaded.saturating_sub(one.ram));
            program.ram += one.ram;
            program.card = match (program.card, one.card) {
                (Some(a), Some(b)) => Some(a + b),
                (a, b) => a.or(b),
            };
            let same = one.exe.as_deref().map(plain) == Some(plain(exe));
            if same {
                program.own.push((one.pid, one.born));
                program.windows.extend(&one.windows);
            }
        }
        let mut all: Vec<Program> = found.into_values().collect();
        // Lo que comparten entre ellos también se libera, y es casi lo mismo en todos: se cuenta
        // una vez. Medido cerrando un navegador de 8 a 16 procesos y programas de uno solo: sin
        // ello se queda corto hasta un 16 %; con ello, un 6 % como mucho.
        for one in &mut all {
            one.ram += one.shared;
        }
        all.sort_by_key(|one| std::cmp::Reverse(one.size()));
        all
    }

    /// Lo que usan Windows, los servicios y los controladores, de la RAM que está en uso: todo
    /// menos los programas del usuario y ForJalAI. De ForJalAI se quita también lo compartido: un
    /// modelo leído del disco lo es.
    fn system_ram(&self, used: u64) -> u64 {
        let forjal = self.by_pid.values().filter(|one| self.is_forjal(one));
        let forjal: u64 = forjal.map(|one| one.loaded).sum();
        let programs: u64 = self.programs().iter().map(|one| one.ram).sum();
        used.saturating_sub(forjal + programs)
    }
}

impl Program {
    fn size(&self) -> u64 {
        self.ram + self.card.unwrap_or(0)
    }

    /// Con qué lo pide la interfaz, sin decirle la ruta.
    fn id(&self) -> String {
        let mut hasher = DefaultHasher::new();
        plain(&self.exe).hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }
}

// ---------------------------------------------------------------------------
// Lo que se enseña
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgramDto {
    pub id: String,
    pub name: String,
    /// Lo que quedaría libre al cerrarlo.
    pub ram_bytes: u64,
    /// `None` = Windows no lo ha dicho.
    pub card_bytes: Option<u64>,
    /// Ventanas que se cerrarían. 0 = no tiene ninguna: no se puede cerrar desde aquí.
    pub windows: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomDto {
    /// Los que más ocupan, del mayor al menor.
    pub programs: Vec<ProgramDto>,
    /// RAM libre ahora.
    pub free_ram_bytes: Option<u64>,
    /// Lo que usan Windows, los servicios y los controladores.
    pub system_ram_bytes: Option<u64>,
}

/// Cómo ha acabado una petición de cerrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CloseOutcome {
    Closed,
    /// La ventana sigue ahí: puede estar preguntando algo.
    Asking,
    /// Ya no tiene ventana, pero sigue en marcha.
    Background,
    /// Windows no deja pedírselo: se abrió como administrador.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseDto {
    pub outcome: CloseOutcome,
    /// RAM libre después.
    pub free_ram_bytes: Option<u64>,
}

/// El nombre que se da a sí mismo, en una línea corta; si no tiene, el de su archivo.
fn shown_name(exe: &Path, described: Option<String>) -> String {
    let clean = |text: &str| -> String {
        let text: String = text
            .chars()
            .filter(|it| !it.is_control())
            .take(60)
            .collect();
        text.trim().to_string()
    };
    described
        .map(|text| clean(&text))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| clean(&exe.file_stem().unwrap_or_default().to_string_lossy()))
}

fn summary(
    everything: &Everything<'_>,
    ram: Option<(u64, u64)>,
    name: impl Fn(&Path) -> Option<String>,
) -> RoomDto {
    RoomDto {
        programs: everything
            .programs()
            .iter()
            .filter(|one| one.size() >= WORTH_BYTES)
            .take(SHOWN)
            .map(|one| ProgramDto {
                id: one.id(),
                name: shown_name(&one.exe, name(&one.exe)),
                ram_bytes: one.ram,
                card_bytes: one.card,
                windows: one.windows.len(),
            })
            .collect(),
        free_ram_bytes: ram.map(|(free, _)| free),
        system_ram_bytes: ram
            .map(|(free, total)| everything.system_ram(total.saturating_sub(free))),
    }
}

// ---------------------------------------------------------------------------
// Pedir que se cierre
// ---------------------------------------------------------------------------

/// Lo que hace falta del equipo para cerrar un programa: el de verdad, o uno inventado.
trait Desk {
    fn look(&self) -> Option<Vec<Process>>;
    fn programs(&self, processes: &[Process]) -> Option<Vec<Program>>;
    /// Pide a esas ventanas que se cierren. `false` = Windows no ha dejado pedírselo a ninguna.
    fn ask(&self, windows: &[Window]) -> bool;
    /// Espera un poco. Devuelve lo que se lleva esperando desde el principio.
    fn wait(&self, time: Duration) -> Duration;
}

/// Pide a UN programa que se cierre y mira qué pasa.
fn close(desk: &dyn Desk, id: &str) -> Result<CloseOutcome, UiText> {
    let see = || {
        desk.look()
            .ok_or_else(|| UiText::new("room.error.unavailable"))
    };
    let program = desk
        .programs(&see()?)
        .unwrap_or_default()
        .into_iter()
        .find(|one| one.id() == id && !one.windows.is_empty())
        .ok_or_else(|| UiText::new("room.error.gone"))?;
    if !desk.ask(&program.windows) {
        return Ok(CloseOutcome::Refused);
    }
    loop {
        let waited = desk.wait(LOOK_AGAIN);
        // Cuentan los procesos que había: uno que se vuelve a abrir solo es otro, y al
        // esconderse no deja de ser él.
        let now = see()?;
        let mut left = now
            .iter()
            .filter(|it| program.own.contains(&(it.pid, it.born)))
            .peekable();
        if left.peek().is_none() {
            return Ok(CloseOutcome::Closed);
        }
        if waited >= PATIENCE {
            return Ok(if left.any(|it| !it.windows.is_empty()) {
                CloseOutcome::Asking
            } else {
                CloseOutcome::Background
            });
        }
    }
}

struct RealDesk {
    /// ForJalAI: ni él ni lo que ha abierto se tocan.
    me: u32,
    since: Instant,
}

impl Desk for RealDesk {
    fn look(&self) -> Option<Vec<Process>> {
        machine::look(self.me, false)
    }

    fn programs(&self, processes: &[Process]) -> Option<Vec<Program>> {
        let folders = machine::folders()?;
        Some(Everything::new(processes, &folders, self.me).programs())
    }

    fn ask(&self, windows: &[Window]) -> bool {
        machine::ask(windows)
    }

    fn wait(&self, time: Duration) -> Duration {
        std::thread::sleep(time);
        self.since.elapsed()
    }
}

fn see(me: u32, card: bool) -> Option<(Vec<Process>, Folders)> {
    Some((machine::look(me, card)?, machine::folders()?))
}

/// RAM libre y total, ahora.
fn ram_now() -> Option<(u64, u64)> {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    let (free, total) = (system.available_memory(), system.total_memory());
    (free > 0 && total >= free).then_some((free, total))
}

/// La RAM que usan ahora Windows, los servicios y los controladores. `None` = no se ha podido
/// medir.
pub(crate) fn system_ram() -> Option<u64> {
    let me = std::process::id();
    let (processes, folders) = see(me, false)?;
    let (free, total) = ram_now()?;
    Some(Everything::new(&processes, &folders, me).system_ram(total - free))
}

/// Una petición de cerrar cada vez.
static CLOSING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Qué programas ocupan más, ahora. No se queda mirando.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn room_programs() -> Result<RoomDto, UiText> {
    let look = || {
        let me = std::process::id();
        let (processes, folders) = see(me, true)?;
        let everything = Everything::new(&processes, &folders, me);
        Some(summary(&everything, ram_now(), machine::name))
    };
    tauri::async_runtime::spawn_blocking(look)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| UiText::new("room.error.unavailable"))
}

/// Pide a uno de [`room_programs`] que se cierre. Lo ha pedido el usuario.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn room_close(id: String) -> Result<CloseDto, UiText> {
    let ask = move || {
        let _one = CLOSING
            .try_lock()
            .map_err(|_| UiText::new("room.error.busy"))?;
        let desk = RealDesk {
            me: std::process::id(),
            since: Instant::now(),
        };
        let outcome = close(&desk, &id)?;
        Ok(CloseDto {
            outcome,
            free_ram_bytes: ram_now().map(|(free, _)| free),
        })
    };
    tauri::async_runtime::spawn_blocking(ask)
        .await
        .unwrap_or_else(|_| Err(UiText::new("room.error.unavailable")))
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("room.error.unavailable", &[]),
    UiCode::new("room.error.busy", &[]),
    UiCode::new("room.error.gone", &[]),
];

#[cfg(test)]
mod tests;
