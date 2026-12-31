//! Datos EN VIVO del equipo para Sistema › Ahora (T6, contrato 4.2).
//!
//! # De dónde sale cada cifra
//! - Tarjetas NVIDIA (uso, memoria, temperatura, consumo): NVML, la API del
//!   propio controlador. Nunca se leen UUID ni números de serie.
//! - Las demás tarjetas, en Windows: lo que da su núcleo gráfico, como en el
//!   Administrador de tareas ([`super::adapters`], T11). No da el consumo.
//! - Procesador, memoria y espacio de los discos: `sysinfo`.
//! - Actividad de los discos: los contadores de Windows «LogicalDisk», los
//!   mismos que usa el Administrador de tareas.
//! - Memoria RAM del motor: suma de la memoria física (working set) de los
//!   procesos de su Job Object.
//! - Memoria de tarjeta del motor: el contador de Windows «GPU Process
//!   Memory» (NVML no la da por proceso con el controlador de escritorio).
//!
//! # Honestidad
//! Cada cifra es un [`Reading`]: o hay valor, o hay motivo. Lo que no se pudo
//! leer nunca viaja como `0`.
//!
//! # Coste
//! Sin hilos propios ni sondeo de fondo: solo se lee cuando la pantalla
//! pregunta. Entre lecturas se conserva una sesión (NVML y el contador
//! abiertos, el espacio de los discos se relee cada 30 s); `system_live_stop` la suelta al
//! salir de la pestaña.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sysinfo::{Disks, MemoryRefreshKind, Pid, ProcessRefreshKind, System};
use tauri::{Manager, State};

use crate::processes::Supervisor;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// El espacio de los discos cambia despacio: no se relee en cada pregunta.
const DISKS_INTERVAL: Duration = Duration::from_secs(30);

/// Una cifra leída o el motivo por el que falta (nunca los dos ni ninguno).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading<T> {
    pub value: Option<T>,
    pub reason: Option<UiText>,
}

impl<T> Reading<T> {
    fn of(value: T) -> Self {
        Self {
            value: Some(value),
            reason: None,
        }
    }

    fn missing(reason: UiText) -> Self {
        Self {
            value: None,
            reason: Some(reason),
        }
    }
}

impl<T> From<Result<T, UiText>> for Reading<T> {
    fn from(result: Result<T, UiText>) -> Self {
        match result {
            Ok(value) => Self::of(value),
            Err(reason) => Self::missing(reason),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveGpu {
    pub index: u32,
    pub name: Option<String>,
    pub load_percent: Reading<u32>,
    pub memory_used_bytes: Reading<u64>,
    pub memory_total_bytes: Reading<u64>,
    pub temperature_c: Reading<u32>,
    pub power_w: Reading<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCpu {
    pub name: Option<String>,
    pub load_percent: Reading<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveRam {
    pub used_bytes: Reading<u64>,
    pub total_bytes: Reading<u64>,
}

/// Qué guarda ForJalAI (o su motor) en un disco.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiskUse {
    Engines,
    Models,
    Conversations,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveDisk {
    /// Unidad («C:\»), o la carpeta cuando no se sabe en cuál está.
    pub mount: String,
    pub free_bytes: Reading<u64>,
    pub total_bytes: Reading<u64>,
    /// Parte del tiempo que el disco ha estado ocupado desde la lectura
    /// anterior.
    pub active_percent: Reading<u32>,
    pub read_bytes_per_second: Reading<u64>,
    pub written_bytes_per_second: Reading<u64>,
    pub uses: Vec<DiskUse>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveEngine {
    /// `basalt` / `strata`; `None` = perfil que ya no existe.
    pub engine: Option<String>,
    /// Estado del supervisor (`starting`, `ready`, `stopping`).
    pub state: String,
    pub ram_bytes: Reading<u64>,
    pub vram_bytes: Reading<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemLiveDto {
    pub taken_at_ms: u64,
    pub gpus: Vec<LiveGpu>,
    /// Por qué no hay lectura de tarjetas (solo con la lista vacía).
    pub gpus_reason: Option<UiText>,
    pub cpu: LiveCpu,
    pub ram: LiveRam,
    pub disks: Vec<LiveDisk>,
    /// `None` = esta app no tiene ningún motor en marcha.
    pub engine: Option<LiveEngine>,
}

/// Carpeta donde se guarda algo y qué es.
type UsedPath = (PathBuf, DiskUse);

/// Motor gestionado en el momento de la pregunta.
pub struct EngineTarget {
    pub engine: Option<String>,
    pub state: String,
    pub pids: Result<Vec<u32>, UiText>,
}

/// Lo que se conserva entre dos lecturas.
struct LiveSession {
    system: System,
    cpu_read_at: Option<Instant>,
    cpu_load: Option<f64>,
    gpus: GpuReader,
    others: OtherCards,
    paths: Vec<UsedPath>,
    disks: Vec<LiveDisk>,
    disks_read_at: Option<Instant>,
    /// Lo que mide Windows entre dos lecturas. `true` = ya hubo una primera.
    activity: Option<(Result<counters::Counters, UiText>, bool)>,
    vram: Option<Result<counters::Counters, UiText>>,
}

impl LiveSession {
    fn open(paths: Vec<UsedPath>) -> Self {
        Self {
            system: System::new(),
            cpu_read_at: None,
            cpu_load: None,
            gpus: GpuReader::open(),
            others: OtherCards::default(),
            paths,
            disks: Vec::new(),
            disks_read_at: None,
            activity: None,
            vram: None,
        }
    }

    fn read(&mut self, engine: Option<EngineTarget>) -> SystemLiveDto {
        let (mut gpus, mut gpus_reason) = self.gpus.read();
        gpus.extend(self.others.read(gpus.len() as u32));
        if !gpus.is_empty() {
            gpus_reason = None;
        }
        SystemLiveDto {
            taken_at_ms: now_ms(),
            gpus,
            gpus_reason,
            cpu: self.read_cpu(),
            ram: self.read_ram(),
            disks: self.read_disks(),
            engine: engine.map(|target| self.read_engine(target)),
        }
    }

    /// El uso es la diferencia entre dos lecturas: la primera no dice nada.
    fn read_cpu(&mut self) -> LiveCpu {
        let due = self
            .cpu_read_at
            .is_none_or(|at| at.elapsed() >= sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        if due {
            let first = self.cpu_read_at.is_none();
            self.system.refresh_cpu_usage();
            self.cpu_read_at = Some(Instant::now());
            if !first {
                self.cpu_load = Some(f64::from(self.system.global_cpu_info().cpu_usage()));
            }
        }
        LiveCpu {
            name: self
                .system
                .cpus()
                .first()
                .map(|cpu| cpu.brand().trim().to_string())
                .filter(|name| !name.is_empty()),
            load_percent: self
                .cpu_load
                .filter(|load| load.is_finite())
                .map(|load| load.clamp(0.0, 100.0))
                .ok_or_else(|| UiText::new("live.reason.firstReading"))
                .into(),
        }
    }

    fn read_ram(&mut self) -> LiveRam {
        self.system
            .refresh_memory_specifics(MemoryRefreshKind::new().with_ram());
        ram_reading(self.system.total_memory(), self.system.available_memory())
    }

    fn read_disks(&mut self) -> Vec<LiveDisk> {
        if self
            .disks_read_at
            .is_none_or(|at| at.elapsed() >= DISKS_INTERVAL)
        {
            let volumes: Vec<Volume> = Disks::new_with_refreshed_list()
                .iter()
                .map(|disk| Volume {
                    mount: disk.mount_point().to_path_buf(),
                    free: disk.available_space(),
                    total: disk.total_space(),
                })
                .collect();
            self.disks = group_disks(&self.paths, &volumes);
            self.disks_read_at = Some(Instant::now());
        }
        let activity = self.read_disk_activity();
        let mut disks = self.disks.clone();
        for disk in &mut disks {
            // Sin espacio leído la unidad no está: el motivo ya es ese.
            let measured = match &disk.total_bytes.reason {
                Some(reason) => Err(reason.clone()),
                None => activity
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|found| disk_activity(found, &disk.mount)),
            };
            (
                disk.active_percent,
                disk.read_bytes_per_second,
                disk.written_bytes_per_second,
            ) = match measured {
                Ok([idle, read, written]) => (
                    Reading::of(100 - idle.min(100) as u32),
                    Reading::of(read),
                    Reading::of(written),
                ),
                Err(reason) => (
                    Reading::missing(reason.clone()),
                    Reading::missing(reason.clone()),
                    Reading::missing(reason),
                ),
            };
        }
        disks
    }

    /// Como el uso del procesador: es la diferencia entre dos lecturas, así
    /// que la primera no dice nada.
    fn read_disk_activity(&mut self) -> Result<Vec<Instances>, UiText> {
        let (counters, ready) = self
            .activity
            .get_or_insert_with(|| (counters::Counters::open(DISK_COUNTERS), false));
        let counters = counters.as_ref().map_err(Clone::clone)?;
        if !std::mem::replace(ready, true) {
            counters.collect()?;
            return Err(UiText::new("live.reason.firstReading"));
        }
        counters.read()
    }

    fn read_engine(&mut self, target: EngineTarget) -> LiveEngine {
        let (ram_bytes, vram_bytes) = match target.pids {
            Err(reason) => (Reading::missing(reason.clone()), Reading::missing(reason)),
            Ok(pids) if pids.is_empty() => {
                let gone = || Reading::missing(UiText::new("live.reason.processGone"));
                (gone(), gone())
            }
            Ok(pids) => {
                let vram = self
                    .vram
                    .get_or_insert_with(|| counters::Counters::open(&[VRAM_COUNTER]))
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|counters| counters.read())
                    .and_then(|found| sum_process_vram(&found[0], &pids));
                (process_ram(&pids), vram.into())
            }
        };
        LiveEngine {
            engine: target.engine,
            state: target.state,
            ram_bytes,
            vram_bytes,
        }
    }
}

/// Memoria en uso = total − disponible (lo mismo que enseña Windows).
fn ram_reading(total: u64, available: u64) -> LiveRam {
    let unknown = || UiText::new("live.reason.memoryUnknown");
    LiveRam {
        used_bytes: (total > 0 && available > 0 && available <= total)
            .then(|| total - available)
            .ok_or_else(unknown)
            .into(),
        total_bytes: (total > 0).then_some(total).ok_or_else(unknown).into(),
    }
}

/// Los bytes de memoria física que usan esos procesos entre todos; cero si no queda
/// ninguno.
pub(crate) fn ram_of(pids: &[u32]) -> u64 {
    let pids: Vec<Pid> = pids.iter().map(|pid| Pid::from_u32(*pid)).collect();
    // Un `System` nuevo: no arrastra procesos que ya terminaron.
    let mut system = System::new();
    for pid in &pids {
        // Uno a uno: abre solo esos procesos, no recorre los del equipo.
        system.refresh_process_specifics(*pid, ProcessRefreshKind::new().with_memory());
    }
    pids.iter()
        .filter_map(|pid| system.process(*pid))
        .map(|process| process.memory())
        .sum()
}

/// Suma de la memoria física de los procesos que siguen vivos.
fn process_ram(pids: &[u32]) -> Reading<u64> {
    let sum = ram_of(pids);
    (sum > 0)
        .then_some(sum)
        .ok_or_else(|| UiText::new("live.reason.processGone"))
        .into()
}

struct Volume {
    mount: PathBuf,
    free: u64,
    total: u64,
}

/// Agrupa por unidad las carpetas donde se guarda algo, en su orden. Se elige
/// el montaje más específico, como en [`super::real::probe_volume_at`].
fn group_disks(paths: &[UsedPath], volumes: &[Volume]) -> Vec<LiveDisk> {
    let mut disks: Vec<LiveDisk> = Vec::new();
    for (path, usage) in paths {
        let volume = volumes
            .iter()
            .filter(|volume| path.starts_with(&volume.mount))
            .max_by_key(|volume| volume.mount.components().count());
        let mount = volume.map_or(path, |volume| &volume.mount);
        let mount = mount.display().to_string();
        if let Some(disk) = disks.iter_mut().find(|disk| disk.mount == mount) {
            if !disk.uses.contains(usage) {
                disk.uses.push(*usage);
            }
            continue;
        }
        let space = |bytes: fn(&Volume) -> u64| -> Reading<u64> {
            volume
                .map(bytes)
                // La carpeta ya se enseña como nombre del disco: el motivo no
                // la repite.
                .ok_or_else(|| UiText::new("live.reason.notMounted"))
                .into()
        };
        disks.push(LiveDisk {
            mount,
            free_bytes: space(|volume| volume.free),
            total_bytes: space(|volume| volume.total),
            // Se mide aparte, en cada lectura.
            active_percent: Reading::missing(UiText::new("live.reason.firstReading")),
            read_bytes_per_second: Reading::missing(UiText::new("live.reason.firstReading")),
            written_bytes_per_second: Reading::missing(UiText::new("live.reason.firstReading")),
            uses: vec![*usage],
        });
    }
    disks
}

/// Lo que da un contador: cada instancia (proceso, disco…) con su valor.
type Instances = Vec<(String, u64)>;

const VRAM_COUNTER: &str = r"\GPU Process Memory(*)\Dedicated Usage";

/// Por unidad: tiempo sin hacer nada (%), bytes leídos y escritos por segundo.
const DISK_COUNTERS: &[&str] = &[
    r"\LogicalDisk(*)\% Idle Time",
    r"\LogicalDisk(*)\Disk Read Bytes/sec",
    r"\LogicalDisk(*)\Disk Write Bytes/sec",
];

/// Los tres valores de una unidad. Windows la llama «C:» y aquí es «C:\»; una
/// que no lista (de red, montada en una carpeta) no se sabe.
fn disk_activity(found: &[Instances], mount: &str) -> Result<[u64; 3], UiText> {
    let name = mount.trim_end_matches('\\');
    let value = |counter: usize| {
        found
            .get(counter)?
            .iter()
            .find_map(|(instance, value)| instance.eq_ignore_ascii_case(name).then_some(*value))
    };
    match (value(0), value(1), value(2)) {
        (Some(idle), Some(read), Some(written)) => Ok([idle, read, written]),
        _ => Err(UiText::new("live.reason.diskNotListed")),
    }
}

/// Proceso de una instancia del contador: `pid_1234_luid_0x…_phys_0`.
fn instance_pid(instance: &str) -> Option<u32> {
    let (pid, _) = instance.strip_prefix("pid_")?.split_once('_')?;
    pid.parse().ok()
}

/// La memoria de tarjeta de cada proceso, ahora. Vacía = Windows no la da.
pub(crate) fn card_by_process() -> Vec<(u32, u64)> {
    let read = counters::Counters::open(&[VRAM_COUNTER]).and_then(|counters| counters.read());
    let mut found: Vec<(u32, u64)> = Vec::new();
    for (instance, bytes) in read.unwrap_or_default().into_iter().flatten() {
        let Some(pid) = instance_pid(&instance) else {
            continue;
        };
        // Uno por tarjeta.
        match found.iter_mut().find(|(it, _)| *it == pid) {
            Some((_, sum)) => *sum += bytes,
            None => found.push((pid, bytes)),
        }
    }
    found
}

/// Suma la memoria de tarjeta de los procesos del motor. Si Windows no lista
/// ninguno, no se sabe: no es lo mismo que «no usa nada».
fn sum_process_vram(instances: &[(String, u64)], pids: &[u32]) -> Result<u64, UiText> {
    let mut found = false;
    let mut total = 0;
    for (instance, bytes) in instances {
        if instance_pid(instance).is_some_and(|pid| pids.contains(&pid)) {
            found = true;
            total += bytes;
        }
    }
    found
        .then_some(total)
        .ok_or_else(|| UiText::new("live.reason.engineNotListed"))
}

// ── Tarjetas ──

/// Por qué falta un dato de una tarjeta.
#[derive(Clone)]
enum GpuMiss {
    /// La tarjeta no da ese dato (lo normal en muchas, p. ej. el consumo):
    /// tiene frase propia, sin el error del controlador en inglés.
    NotSupported,
    /// Sale de dos lecturas, y esta es la primera.
    FirstReading,
    /// Fallo de verdad: se dice cuál.
    Failed(String),
}

#[cfg(any(windows, target_os = "linux"))]
fn gpu_miss(error: nvml_wrapper::error::NvmlError) -> GpuMiss {
    match error {
        nvml_wrapper::error::NvmlError::NotSupported => GpuMiss::NotSupported,
        other => GpuMiss::Failed(other.to_string()),
    }
}

/// Lecturas crudas de una tarjeta (pura: se prueba sin controlador).
struct RawGpu {
    index: u32,
    name: Option<String>,
    load_percent: Result<u32, GpuMiss>,
    memory: Result<(u64, u64), GpuMiss>,
    temperature_c: Result<u32, GpuMiss>,
    power_mw: Result<u32, GpuMiss>,
}

fn live_gpu(raw: RawGpu) -> LiveGpu {
    let reason = |miss: GpuMiss| match miss {
        GpuMiss::NotSupported => UiText::new("live.reason.notSupported"),
        GpuMiss::FirstReading => UiText::new("live.reason.firstReading"),
        GpuMiss::Failed(error) => UiText::new("live.reason.notReported").text("error", error),
    };
    // Una tarjeta con 0 bytes en total no es una lectura: tampoco lo usado.
    let memory = match raw.memory {
        Ok((_, 0)) => Err(GpuMiss::NotSupported),
        other => other,
    };
    LiveGpu {
        index: raw.index,
        name: raw.name.filter(|name| !name.trim().is_empty()),
        load_percent: raw.load_percent.map_err(reason).into(),
        memory_used_bytes: memory.clone().map(|(used, _)| used).map_err(reason).into(),
        memory_total_bytes: memory.map(|(_, total)| total).map_err(reason).into(),
        temperature_c: raw.temperature_c.map_err(reason).into(),
        power_w: raw
            .power_mw
            .map(|milliwatts| f64::from(milliwatts) / 1000.0)
            .map_err(reason)
            .into(),
    }
}

/// Su biblioteca llega con el controlador: si no está, no es que falle, es que no hay ninguna NVIDIA
/// que leer.
#[cfg(any(windows, target_os = "linux"))]
fn no_nvidia(error: nvml_wrapper::error::NvmlError) -> UiText {
    match error {
        nvml_wrapper::error::NvmlError::LibloadingError(_) => UiText::new("live.reason.noGpu"),
        error => UiText::new("live.reason.gpuDriver").text("error", error.to_string()),
    }
}

#[cfg(any(windows, target_os = "linux"))]
struct GpuReader(Result<nvml_wrapper::Nvml, UiText>);

#[cfg(any(windows, target_os = "linux"))]
impl GpuReader {
    /// Un controlador ausente se anota una vez por sesión: no se reintenta en
    /// cada pregunta.
    fn open() -> Self {
        Self(nvml_wrapper::Nvml::init().map_err(no_nvidia))
    }

    fn read(&self) -> (Vec<LiveGpu>, Option<UiText>) {
        use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
        let nvml = match &self.0 {
            Ok(nvml) => nvml,
            Err(reason) => return (Vec::new(), Some(reason.clone())),
        };
        let count = match nvml.device_count() {
            Ok(0) => return (Vec::new(), Some(UiText::new("live.reason.noGpu"))),
            Ok(count) => count,
            Err(error) => {
                let reason = UiText::new("live.reason.gpuDriver").text("error", error.to_string());
                return (Vec::new(), Some(reason));
            }
        };
        let gpus = (0..count)
            .map(|index| match nvml.device_by_index(index) {
                Ok(device) => RawGpu {
                    index,
                    name: device.name().ok(),
                    load_percent: device
                        .utilization_rates()
                        .map(|rates| rates.gpu)
                        .map_err(gpu_miss),
                    memory: device
                        .memory_info()
                        .map(|info| (info.used, info.total))
                        .map_err(gpu_miss),
                    temperature_c: device.temperature(TemperatureSensor::Gpu).map_err(gpu_miss),
                    power_mw: device.power_usage().map_err(gpu_miss),
                },
                Err(error) => {
                    let miss = gpu_miss(error);
                    RawGpu {
                        index,
                        name: None,
                        load_percent: Err(miss.clone()),
                        memory: Err(miss.clone()),
                        temperature_c: Err(miss.clone()),
                        power_mw: Err(miss),
                    }
                }
            })
            .map(live_gpu)
            .collect();
        (gpus, None)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
struct GpuReader;

#[cfg(not(any(windows, target_os = "linux")))]
impl GpuReader {
    fn open() -> Self {
        Self
    }

    fn read(&self) -> (Vec<LiveGpu>, Option<UiText>) {
        (Vec::new(), Some(UiText::new("live.reason.noGpu")))
    }
}

// ── Las que no son NVIDIA ──

/// Las demás tarjetas, y lo último que se leyó de ellas: el uso es la diferencia entre dos
/// lecturas.
#[derive(Default)]
struct OtherCards {
    /// `None` = aún no se han buscado; una lista vacía, que no hay.
    #[cfg(windows)]
    open: Option<Option<(super::adapters::Adapters, Vec<Watched>)>>,
}

/// Una tarjeta que se enseña.
#[cfg(any(windows, test))]
struct Watched {
    /// Su sitio en la lista de Windows.
    at: usize,
    card: super::adapters::Card,
    last: Option<(super::adapters::Pulse, Instant)>,
}

impl OtherCards {
    #[cfg(windows)]
    fn read(&mut self, first: u32) -> Vec<LiveGpu> {
        let open = self.open.get_or_insert_with(|| {
            let adapters = super::adapters::Adapters::open().ok()?;
            let watched = watched(adapters.cards(), first > 0);
            (!watched.is_empty()).then_some((adapters, watched))
        });
        let Some((adapters, watched)) = open else {
            return Vec::new();
        };
        let pulses = adapters.pulses();
        (first..)
            .zip(watched)
            .filter_map(|(index, watched)| {
                let now = pulses.get(watched.at)?.clone();
                Some(live_gpu(watched.read(index, now, Instant::now())))
            })
            .collect()
    }

    #[cfg(not(windows))]
    fn read(&mut self, _first: u32) -> Vec<LiveGpu> {
        Vec::new()
    }
}

/// Las que se enseñan: sin las NVIDIA, que lee NVML, y sin la del procesador si hay otra. Los
/// modelos no la usan entonces, y su memoria es la RAM, que ya se ve aparte.
#[cfg(any(windows, test))]
fn watched(cards: Vec<super::adapters::Card>, has_nvidia: bool) -> Vec<Watched> {
    use crate::engines::system_facts::GpuVendor;
    let own_card = has_nvidia || cards.iter().any(|card| !card.integrated());
    cards
        .into_iter()
        .enumerate()
        .filter(|(_, card)| card.vendor() != GpuVendor::Nvidia && !(own_card && card.integrated()))
        .map(|(at, card)| Watched {
            at,
            card,
            last: None,
        })
        .collect()
}

#[cfg(any(windows, test))]
impl Watched {
    fn read(&mut self, index: u32, now: super::adapters::Pulse, at: Instant) -> RawGpu {
        let load_percent = match self.last.take() {
            None => Err(GpuMiss::FirstReading),
            Some((before, then)) => {
                let elapsed = at.saturating_duration_since(then).as_nanos() / 100;
                let elapsed = u64::try_from(elapsed).unwrap_or(u64::MAX);
                super::adapters::load_percent(&before, &now, elapsed).ok_or(GpuMiss::NotSupported)
            }
        };
        let (used, total) = if self.card.integrated() {
            (now.shared_used_bytes, self.card.shared_bytes)
        } else {
            (now.own_used_bytes, self.card.own_bytes)
        };
        let raw = RawGpu {
            index,
            name: self.card.name.clone(),
            load_percent,
            memory: used.map(|used| (used, total)).ok_or(GpuMiss::NotSupported),
            temperature_c: (now.decidegrees > 0)
                .then_some(now.decidegrees / 10)
                .ok_or(GpuMiss::NotSupported),
            // Windows solo da qué parte de su máximo está usando, no los vatios.
            power_mw: Err(GpuMiss::NotSupported),
        };
        self.last = Some((now, at));
        raw
    }
}

// ── Contadores de rendimiento de Windows ──

#[cfg(windows)]
mod counters {
    //! Contadores de Windows (PDH, solo lectura).

    use std::ptr;

    use windows_sys::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW,
    };

    use super::Instances;
    use crate::ui_text::UiText;

    /// Estados de un valor suelto que sí trae dato (`PDH_CSTATUS_VALID_DATA` y
    /// `PDH_CSTATUS_NEW_DATA`).
    const VALID: [u32; 2] = [0, 1];

    /// Consulta abierta; se cierra al soltarla.
    pub struct Counters {
        query: PDH_HQUERY,
        counters: Vec<PDH_HCOUNTER>,
    }

    // SAFETY: los identificadores de PDH no pertenecen a un hilo; aquí solo
    // se usan con el mutex de la sesión tomado (nunca a la vez).
    unsafe impl Send for Counters {}

    fn failed(status: u32) -> UiText {
        UiText::new("live.reason.counterFailed").text("status", format!("0x{status:08X}"))
    }

    impl Counters {
        pub fn open(paths: &[&str]) -> Result<Self, UiText> {
            let mut query: PDH_HQUERY = ptr::null_mut();
            // SAFETY: origen nulo = datos en vivo; `query` es válido.
            let status = unsafe { PdhOpenQueryW(ptr::null(), 0, &mut query) };
            if status != 0 {
                return Err(failed(status));
            }
            let mut this = Self {
                query,
                counters: Vec::new(),
            };
            for path in paths {
                let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
                let mut counter: PDH_HCOUNTER = ptr::null_mut();
                // SAFETY: consulta abierta y ruta terminada en nulo. Si falla,
                // soltar `this` cierra la consulta.
                let status =
                    unsafe { PdhAddEnglishCounterW(this.query, path.as_ptr(), 0, &mut counter) };
                if status != 0 {
                    return Err(failed(status));
                }
                this.counters.push(counter);
            }
            Ok(this)
        }

        /// Toma una muestra. Los que miden «por segundo» necesitan dos.
        pub fn collect(&self) -> Result<(), UiText> {
            // SAFETY: consulta abierta por `self`.
            match unsafe { PdhCollectQueryData(self.query) } {
                0 => Ok(()),
                status => Err(failed(status)),
            }
        }

        /// Toma una muestra y da las instancias de cada contador, en el orden
        /// en que se pidieron.
        pub fn read(&self) -> Result<Vec<Instances>, UiText> {
            self.collect()?;
            self.counters.iter().copied().map(instances).collect()
        }
    }

    impl Drop for Counters {
        fn drop(&mut self) {
            // SAFETY: consulta abierta por `open` y cerrada una sola vez.
            unsafe { PdhCloseQuery(self.query) };
        }
    }

    /// Las instancias de un contador en la última muestra.
    fn instances(counter: PDH_HCOUNTER) -> Result<Instances, UiText> {
        // La lista puede crecer entre medir y leer: se reintenta.
        let mut size = 0u32;
        let mut count = 0u32;
        let mut buffer: Vec<u64> = Vec::new();
        for _ in 0..4 {
            let items = if buffer.is_empty() {
                ptr::null_mut()
            } else {
                buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>()
            };
            // SAFETY: `size` es el tamaño real de `buffer` en bytes (0 =
            // solo medir) y `buffer` está alineado a 8, como pide el tipo.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, items)
            };
            match status {
                0 if buffer.is_empty() => return Ok(Vec::new()),
                0 => return Ok(parse(&buffer, count)),
                PDH_MORE_DATA => {
                    // Con sitio de sobra para algún proceso nuevo.
                    buffer = vec![0; (size as usize).div_ceil(8) + 256];
                    size = (buffer.len() * 8) as u32;
                }
                other => return Err(failed(other)),
            }
        }
        Err(failed(PDH_MORE_DATA))
    }

    fn parse(buffer: &[u64], count: u32) -> Instances {
        let items = buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        (0..count as usize)
            .filter_map(|index| {
                // SAFETY: PDH escribió `count` elementos al principio de
                // `buffer`, y sus nombres (terminados en nulo) dentro de él.
                let (status, bytes, name) = unsafe {
                    let item = &*items.add(index);
                    let mut length = 0;
                    while *item.szName.add(length) != 0 {
                        length += 1;
                    }
                    let name = std::slice::from_raw_parts(item.szName, length);
                    (
                        item.FmtValue.CStatus,
                        item.FmtValue.Anonymous.largeValue,
                        String::from_utf16_lossy(name),
                    )
                };
                let bytes = u64::try_from(bytes).ok()?;
                VALID.contains(&status).then_some((name, bytes))
            })
            .collect()
    }
}

#[cfg(not(windows))]
mod counters {
    use super::Instances;
    use crate::ui_text::UiText;

    pub struct Counters;

    impl Counters {
        pub fn open(_paths: &[&str]) -> Result<Self, UiText> {
            Err(UiText::new("live.reason.windowsOnly"))
        }

        pub fn collect(&self) -> Result<(), UiText> {
            Err(UiText::new("live.reason.windowsOnly"))
        }

        pub fn read(&self) -> Result<Vec<Instances>, UiText> {
            Err(UiText::new("live.reason.windowsOnly"))
        }
    }
}

// ── Estado y comandos ──

/// Sesión de lectura en vivo (`None` = nadie mira). Clonable con estado
/// compartido para viajar al hilo bloqueante.
#[derive(Clone, Default)]
pub struct SystemLive(Arc<Mutex<Option<LiveSession>>>);

impl SystemLive {
    /// `paths` solo se calcula al abrir la sesión.
    fn read(
        &self,
        paths: impl FnOnce() -> Vec<UsedPath>,
        engine: Option<EngineTarget>,
    ) -> SystemLiveDto {
        let mut session = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        session
            .get_or_insert_with(|| LiveSession::open(paths()))
            .read(engine)
    }

    /// Suelta NVML, el contador y todo lo conservado.
    fn stop(&self) {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
    }
}

/// Carpetas donde se guardan motores, modelos y conversaciones.
fn used_paths(app: &tauri::AppHandle) -> Vec<UsedPath> {
    let mut paths = Vec::new();
    if let Some(root) = crate::engines::install::app_installation_root(app) {
        paths.push((root, DiskUse::Engines));
    }
    if let Ok(models) = crate::engines::basalt_model_download::app_model_paths(app) {
        // Como la de Strata: solo si ya existe.
        let gguf = models.gguf_dir();
        if gguf.is_dir() {
            paths.push((gguf, DiskUse::Models));
        }
        paths.push((models.basalt_dir, DiskUse::Models));
    }
    // La carpeta de Strata puede no existir todavía: entonces no se enseña.
    let strata = PathBuf::from(
        crate::engines::strata_models::scan_models()
            .data_folder
            .path,
    );
    if strata.is_dir() {
        paths.push((strata, DiskUse::Models));
    }
    let folders = app
        .state::<crate::engines::model_folders::ModelFoldersStore>()
        .load();
    for folder in folders.map(|file| file.folders).unwrap_or_default() {
        paths.push((PathBuf::from(folder), DiskUse::Models));
    }
    if let Ok(data) = app.path().app_data_dir() {
        paths.push((data, DiskUse::Conversations));
    }
    paths
}

/// Motor gestionado vivo en este momento.
fn engine_target(app: &tauri::AppHandle, supervisor: &Supervisor) -> Option<EngineTarget> {
    let processes = supervisor.managed_processes()?;
    let engine = processes.profile_id.as_deref().and_then(|profile| {
        crate::engines::strata_serve::resolve_engine_kind(
            profile,
            app.state::<crate::engines::store::ProfileStore>().inner(),
            app.state::<crate::engines::strata_service::StrataProfileStore>()
                .inner(),
        )
    });
    Some(EngineTarget {
        engine: engine.map(str::to_string),
        state: supervisor.status().state.code().to_string(),
        pids: processes
            .pids
            .map_err(|error| UiText::new("live.reason.jobFailed").text("error", error.to_string())),
    })
}

/// Comando IPC: una lectura del equipo en este instante. Solo lectura. La
/// pantalla pregunta cada 2 s mientras la pestaña está a la vista, sin
/// solapar preguntas.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn system_live_get(
    app: tauri::AppHandle,
    live: State<'_, SystemLive>,
    supervisor: State<'_, Arc<Supervisor>>,
) -> Result<SystemLiveDto, UiText> {
    let live = SystemLive::clone(&live);
    let supervisor = Arc::clone(&supervisor);
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine_target(&app, &supervisor);
        live.read(|| used_paths(&app), engine)
    })
    .await
    .map_err(|error| UiText::new("live.error.failed").text("error", error.to_string()))
}

/// Comando IPC: nadie mira ya los datos en vivo. Idempotente.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn system_live_stop(live: State<'_, SystemLive>) -> Result<(), UiText> {
    let live = SystemLive::clone(&live);
    tauri::async_runtime::spawn_blocking(move || live.stop())
        .await
        .map_err(|error| UiText::new("live.error.failed").text("error", error.to_string()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("live.error.failed", &[("error", ParamKind::Text)]),
    UiCode::new("live.reason.firstReading", &[]),
    UiCode::new("live.reason.memoryUnknown", &[]),
    UiCode::new("live.reason.processGone", &[]),
    UiCode::new("live.reason.engineNotListed", &[]),
    UiCode::new("live.reason.notReported", &[("error", ParamKind::Text)]),
    UiCode::new("live.reason.notSupported", &[]),
    UiCode::new("live.reason.notMounted", &[]),
    UiCode::new("live.reason.diskNotListed", &[]),
    UiCode::new("live.reason.gpuDriver", &[("error", ParamKind::Text)]),
    UiCode::new("live.reason.noGpu", &[]),
    UiCode::new("live.reason.counterFailed", &[("status", ParamKind::Text)]),
    UiCode::new("live.reason.windowsOnly", &[]),
    UiCode::new("live.reason.jobFailed", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests;
