//! Implementación REAL del sondeo de hechos del sistema (T1.4B).
//!
//! Fuentes (todas de solo lectura, sin red, sin lanzar procesos):
//! - `sysinfo`: nombre/versión de SO, modelo de CPU, núcleos, RAM y espacio
//!   libre del volumen de la carpeta de datos de la app.
//! - NVML (carga dinámica, ver [`super::nvml`]): GPUs NVIDIA en Windows y
//!   Linux. Ausente → «desconocido con motivo», nunca un error global.
//! - el núcleo gráfico de Windows ([`super::adapters`], T11): las demás tarjetas,
//!   y si hay alguna NVIDIA cuando NVML no contesta.
//! - sysfs (`/sys/class/drm/card*/device/*`, solo Linux): GPUs no NVIDIA
//!   (vendor PCI + VRAM cuando el driver la reporta).
//! - arquitectura del binario (macOS): Apple Silicon → GPU integrada con
//!   memoria unificada (= RAM del sistema); Mac Intel → sin sondeo (declarado).
//!
//! Política de versión de SO por plataforma (`os_version`, campo
//! comparable):
//! - **Windows**: «10.0.{build}». El requisito del manifiesto de Basalt está
//!   expresado como «10.0.18362» (Windows 10 1903 → build 18362, dato
//!   público de Microsoft) y la versión NT del kernel es 10.0 en TODO
//!   Windows 10/11 (dato público; Windows 11 sigue siendo NT 10.0): el
//!   build es el segmento que distingue versiones, así que «10.0.{build}»
//!   es la forma comparable y honesta. `sysinfo` reporta el build en
//!   `kernel_version()`; si no es un número puro se declara desconocida.
//! - **Linux**: la versión de distribución que reporta sysinfo
//!   (`os_version()`, p. ej. «24.04»): informativa (el manifiesto de
//!   Basalt no fija mínimos de SO en Linux).
//! - **macOS**: la versión de producto que reporta sysinfo (`os_version()`,
//!   p. ej. «14.5»): informativa.
//!
//! Fallos parciales → hechos parciales: cada lectura que falla deja su
//! campo desconocido y su motivo en [`SystemFacts::probe_notes`] o en
//! [`GpuFacts::unknown_reason`]. NUNCA un error global.

use std::path::Path;

use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System};

use crate::engines::system_facts::{SystemFacts, VolumeFacts, VolumeKind, current};
// Tipos de GPU solo se usan en las ramas de Linux/macOS (en Windows los
// hechos NVIDIA los produce `super::nvml` directamente).
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor};

use super::nvml::{NvmlProbeOutcome, probe_nvidia_gpus};
use super::probe::SystemProbe;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Sonda real: lee el equipo bajo demanda. Sin estado: cada [`probe`] es una
/// lectura fresca (la caché bajo demanda vive en [`super::cache`], no aquí).
pub struct RealSystemProbe;

impl SystemProbe for RealSystemProbe {
    fn probe(&self, data_dir: Option<&Path>) -> SystemFacts {
        // Hechos de compilación (T1.4A): SO, arquitectura y extensiones de
        // CPU. El sondeo los COMPLETA, no los pisa.
        let mut facts = current();
        let mut notes: Vec<UiText> = Vec::new();

        // --- sysinfo: SO, CPU, RAM (refresh mínimo, un solo hilo) ---
        let system = System::new_with_specifics(
            RefreshKind::new()
                .with_cpu(CpuRefreshKind::new())
                .with_memory(MemoryRefreshKind::new().with_ram()),
        );
        probe_os(&mut facts, &mut notes);
        probe_cpu(&system, &mut facts, &mut notes);
        probe_memory(&system, &mut facts, &mut notes);
        facts.disk_free_bytes = probe_disk_free(data_dir, &mut notes);

        // --- GPUs según la plataforma ---
        probe_gpus(&mut facts, &mut notes);

        // --- Hechos de dependencias del equipo (T1.4C) ---
        probe_dependencies(&mut facts, &mut notes);

        facts.probe_notes = notes;
        facts
    }
}

/// Hechos de dependencias del equipo (T1.4C): Python base (candidatos +
/// exclusiones declaradas) y rutas de búsqueda de bibliotecas compartidas.
/// Solo lectura de archivos y del entorno: NUNCA se ejecuta ningún programa.
/// Los fallos/limitaciones parciales (límite del PATH, plataforma sin rutas
/// de biblioteca conocidas) se declaran en los avisos del sondeo.
fn probe_dependencies(facts: &mut SystemFacts, notes: &mut Vec<UiText>) {
    let get_env = |variable: &str| std::env::var(variable).ok();
    let (path_directories, path_limit_hit) = super::dependencies::machine_path_directories();
    if path_limit_hit {
        notes.push(UiText::new("probe.note.pathCapped").int(
            "limit",
            super::dependencies::MAX_DEPENDENCY_PATH_DIRECTORIES,
        ));
    }
    let known_python_directories = super::dependencies::known_python_install_dirs(get_env);
    let (python_base, python_excluded) =
        super::dependencies::probe_python_base(&path_directories, &known_python_directories);
    facts.python_base = python_base;
    facts.python_base_excluded = python_excluded;
    facts.library_search_directories =
        super::dependencies::library_search_dirs(get_env, &path_directories);
    #[cfg(target_os = "macos")]
    notes.push(UiText::new("probe.note.macLibraries"));
}

/// Nombre y versión de SO comparables. Ver la política por plataforma en el
/// cabecero del módulo (los lectura son estáticas de sysinfo: no usan la
/// instancia refrescada).
fn probe_os(facts: &mut SystemFacts, notes: &mut Vec<UiText>) {
    facts.os_name = System::name();
    if facts.os_name.is_none() {
        notes.push(UiText::new("probe.note.osName"));
    }
    #[cfg(windows)]
    {
        // «10.0.{build}»: ver la política en el cabecero del módulo.
        match System::kernel_version() {
            Some(build) if !build.is_empty() && build.bytes().all(|b| b.is_ascii_digit()) => {
                facts.os_version = Some(format!("10.0.{build}"));
            }
            other => {
                notes.push(
                    UiText::new("probe.note.windowsBuild").text("build", format!("{:?}", other)),
                );
            }
        }
    }
    #[cfg(not(windows))]
    {
        facts.os_version = System::os_version();
        if facts.os_version.is_none() {
            notes.push(UiText::new("probe.note.osVersion"));
        }
    }
}

/// Modelo de CPU y núcleos.
fn probe_cpu(system: &System, facts: &mut SystemFacts, notes: &mut Vec<UiText>) {
    let cpus = system.cpus();
    facts.cpu_model = cpus
        .first()
        .map(|cpu| cpu.brand().trim())
        .filter(|brand| !brand.is_empty())
        .map(str::to_string);
    if facts.cpu_model.is_none() {
        notes.push(UiText::new("probe.note.cpuModel"));
    }
    facts.logical_cores = usize_to_u32_nonzero(cpus.len());
    if facts.logical_cores.is_none() {
        notes.push(UiText::new("probe.note.logicalCores"));
    }
    facts.physical_cores = system.physical_core_count().and_then(usize_to_u32_nonzero);
    if facts.physical_cores.is_none() {
        notes.push(UiText::new("probe.note.physicalCores"));
    }
    facts.fast_cores = super::cores::fast_cores();
}

/// RAM total y disponible en el instante del sondeo (valor instantáneo).
fn probe_memory(system: &System, facts: &mut SystemFacts, notes: &mut Vec<UiText>) {
    let total = system.total_memory();
    facts.ram_total_bytes = (total > 0).then_some(total);
    if facts.ram_total_bytes.is_none() {
        notes.push(UiText::new("probe.note.ramTotal"));
    }
    let available = system.available_memory();
    facts.ram_available_bytes = (available > 0).then_some(available);
    if facts.ram_available_bytes.is_none() {
        notes.push(UiText::new("probe.note.ramAvailable"));
    }
    facts.system_ram_bytes = super::room::system_ram();
    facts.ram_slots = super::ram_slots::ram_slots();
}

/// Espacio libre del volumen que contiene la carpeta de datos de la app
/// (donde T1.5 instalará los motores). Se elige el montaje que sea prefijo
/// de la ruta con más componentes (el más específico).
fn probe_disk_free(data_dir: Option<&Path>, notes: &mut Vec<UiText>) -> Option<u64> {
    let Some(data_dir) = data_dir else {
        notes.push(UiText::new("probe.note.dataFolder"));
        return None;
    };
    probe_volume_at(data_dir).free_bytes
}

/// Hechos del volumen donde vive `path` (T1.6B): tipo (SSD/HDD/desconocido) y
/// espacio libre. Solo lectura (sysinfo: la enumeración de discos ya existe
/// desde T1.4B; nunca se ejecuta ningún programa). Se elige el montaje que sea
/// prefijo de la ruta con más componentes (el más específico), misma política
/// que el espacio libre de la carpeta de datos.
///
/// Tipo del disco: `sysinfo` lo reporta vía `DiskKind` (Windows:
/// IOCTL_STORAGE_QUERY_PROPERTY; Linux: flag rotacional de sysfs; macOS: tipo
/// de medio). Lo que no pueda afirmarse queda `None` (desconocido
/// declarado). `note` declara el motivo de lo que falta.
pub fn probe_volume_at(path: &Path) -> VolumeFacts {
    let disks = Disks::new_with_refreshed_list();
    // El montaje que sea prefijo de la ruta con más componentes (el más
    // específico) es el volumen donde vive la ruta.
    let best = disks
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count());
    match best {
        Some(disk) => {
            let kind = match disk.kind() {
                sysinfo::DiskKind::SSD => Some(VolumeKind::Ssd),
                sysinfo::DiskKind::HDD => Some(VolumeKind::Hdd),
                // Desconocido: la fuente no lo reporta (declarado, nunca se
                // fuerza un tipo).
                _ => None,
            };
            let mut note = None;
            if kind.is_none() {
                note = Some(UiText::new("probe.volume.kindUnknown"));
            }
            VolumeFacts {
                kind,
                free_bytes: Some(disk.available_space()),
                note,
            }
        }
        None => VolumeFacts {
            kind: None,
            free_bytes: None,
            note: Some(
                UiText::new("probe.volume.notMounted").text("path", path.display().to_string()),
            ),
        },
    }
}

/// GPUs del equipo según la plataforma. Ver el cabecero del módulo.
fn probe_gpus(facts: &mut SystemFacts, notes: &mut Vec<UiText>) {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let nvidia = probe_nvidia_gpus();
        #[cfg(windows)]
        add_windows_cards(
            nvidia,
            super::adapters::Adapters::open().map(|adapters| adapters.cards()),
            facts,
            notes,
        );
        #[cfg(target_os = "linux")]
        {
            match nvidia {
                NvmlProbeOutcome::Conclusive(gpus) => {
                    facts.nvidia_detection_conclusive = true;
                    facts.gpus.extend(gpus);
                }
                NvmlProbeOutcome::Unavailable(reason) => notes.push(reason),
            }
            probe_linux_non_nvidia_gpus(facts, notes);
        }
    }
    #[cfg(target_os = "macos")]
    {
        // En Apple Silicon NO existen GPUs NVIDIA (solo la GPU integrada de
        // Apple): hecho definitivo. En Mac Intel sí pudo haber GPUs
        // dedicadas y no se sondean: desconocido declarado.
        if std::env::consts::ARCH == "aarch64" {
            facts.nvidia_detection_conclusive = true;
            facts.gpus.push(apple_integrated_gpu(facts.ram_total_bytes));
        } else {
            notes.push(UiText::new("probe.note.macIntelGpu"));
        }
    }
}

/// Junta lo que dicen NVML y Windows (T11). NVML manda en las NVIDIA. Si no contesta, Windows
/// dice si hay alguna: sin ninguna, que falte su controlador es lo normal y no se avisa.
#[cfg(windows)]
fn add_windows_cards(
    nvidia: NvmlProbeOutcome,
    cards: Result<Vec<super::adapters::Card>, i32>,
    facts: &mut SystemFacts,
    notes: &mut Vec<UiText>,
) {
    use crate::engines::system_facts::GpuVendor;
    let is_nvidia = |card: &super::adapters::Card| card.vendor() == GpuVendor::Nvidia;
    let mut cards = match cards {
        Ok(cards) => cards,
        Err(status) => {
            notes.push(
                UiText::new("probe.note.windowsCards").text("status", format!("0x{status:08X}")),
            );
            Vec::new()
        }
    };
    match nvidia {
        NvmlProbeOutcome::Conclusive(gpus) => {
            facts.nvidia_detection_conclusive = true;
            facts.gpus.extend(gpus);
            cards.retain(|card| !is_nvidia(card));
        }
        NvmlProbeOutcome::Unavailable(reason) => {
            facts.nvidia_detection_conclusive = !cards.is_empty() && !cards.iter().any(is_nvidia);
            if !facts.nvidia_detection_conclusive {
                notes.push(reason);
            }
        }
    }
    let first = facts
        .gpus
        .iter()
        .map(|gpu| gpu.index + 1)
        .max()
        .unwrap_or(0);
    facts
        .gpus
        .extend((first..).zip(&cards).map(|(index, card)| card.facts(index)));
}

/// GPU integrada de Apple Silicon: memoria unificada (= RAM del sistema).
/// NO es VRAM dedicada: [`GpuMemoryKind::Unified`] lo declara.
#[cfg(target_os = "macos")]
fn apple_integrated_gpu(ram_total_bytes: Option<u64>) -> GpuFacts {
    GpuFacts {
        index: 0,
        vendor: GpuVendor::Apple,
        name: None,
        memory_kind: GpuMemoryKind::Unified,
        memory_total_bytes: ram_total_bytes,
        memory_free_bytes: None,
        compute_capability: None,
        architecture: None,
        driver_version: None,
        cuda_driver_api: None,
        pci_bus: None,
        unknown_reason: Some(UiText::new("probe.gpu.appleIntegrated")),
    }
}

/// Tarjetas DRM vía sysfs (solo Linux). Las NVIDIA las cubre NVML (fuente
/// autorizada): si NVML concluyó, sus tarjetas se OMITEN aquí; si NVML no
/// estuvo disponible y sysfs detecta un vendor NVIDIA, se reporta su
/// EXISTENCIA con detalles desconocidos declarados. El `index` de cada
/// tarjeta sysfs es su número de tarjeta DRM.
#[cfg(target_os = "linux")]
fn probe_linux_non_nvidia_gpus(facts: &mut SystemFacts, notes: &mut Vec<UiText>) {
    const DRM_ROOT: &str = "/sys/class/drm";
    let Ok(entries) = std::fs::read_dir(DRM_ROOT) else {
        notes.push(UiText::new("probe.note.noDrm"));
        return;
    };
    for entry in entries.filter_map(|entry| entry.ok()) {
        let name = entry.file_name();
        let Some(card_number) = name
            .to_str()
            .and_then(|n| n.strip_prefix("card"))
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue; // conectores, Virtual, etc.: no son tarjetas.
        };
        let device = entry.path().join("device");
        let Ok(vendor_raw) = std::fs::read_to_string(device.join("vendor")) else {
            continue; // tarjeta sin atributo vendor: no es una GPU PCI.
        };
        let vendor = match vendor_raw.trim() {
            "0x10de" => GpuVendor::Nvidia,
            "0x1002" => GpuVendor::Amd,
            "0x8086" => GpuVendor::Intel,
            _ => GpuVendor::Other,
        };
        if vendor == GpuVendor::Nvidia {
            if facts.nvidia_detection_conclusive {
                continue; // NVML es la fuente autorizada de GPUs NVIDIA.
            }
            // NVML no estuvo disponible pero sysfs ve una NVIDIA: se
            // reporta su EXISTENCIA con detalles desconocidos declarados.
            notes.push(UiText::new("probe.note.drmNvidia").int("number", card_number));
            facts.gpus.push(unknown_nvidia_placeholder(card_number));
            continue;
        }
        let memory_total_bytes = std::fs::read_to_string(device.join("mem_info_vram_total"))
            .ok()
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .filter(|total| *total > 0);
        facts.gpus.push(GpuFacts {
            index: card_number,
            vendor,
            name: None,
            memory_kind: GpuMemoryKind::Vram,
            memory_total_bytes,
            memory_free_bytes: None,
            compute_capability: None,
            architecture: None,
            driver_version: None,
            cuda_driver_api: None,
            pci_bus: None,
            unknown_reason: Some(UiText::new("probe.gpu.sysfs")),
        });
    }
}

/// Placeholder de una GPU NVIDIA vista por sysfs sin NVML: existe (hecho),
/// sus detalles se desconocen (declarado).
#[cfg(target_os = "linux")]
fn unknown_nvidia_placeholder(card_number: u32) -> GpuFacts {
    GpuFacts {
        index: card_number,
        vendor: GpuVendor::Nvidia,
        name: None,
        memory_kind: GpuMemoryKind::Vram,
        memory_total_bytes: None,
        memory_free_bytes: None,
        compute_capability: None,
        architecture: None,
        driver_version: None,
        cuda_driver_api: None,
        pci_bus: None,
        unknown_reason: Some(UiText::new("probe.gpu.sysfsNvidia")),
    }
}

fn usize_to_u32_nonzero(value: usize) -> Option<u32> {
    u32::try_from(value).ok().filter(|v| *v > 0)
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("probe.note.pathCapped", &[("limit", ParamKind::Int)]),
    UiCode::new("probe.note.macLibraries", &[]),
    UiCode::new("probe.note.osName", &[]),
    UiCode::new("probe.note.windowsBuild", &[("build", ParamKind::Text)]),
    UiCode::new("probe.note.osVersion", &[]),
    UiCode::new("probe.note.cpuModel", &[]),
    UiCode::new("probe.note.logicalCores", &[]),
    UiCode::new("probe.note.physicalCores", &[]),
    UiCode::new("probe.note.ramTotal", &[]),
    UiCode::new("probe.note.ramAvailable", &[]),
    UiCode::new("probe.note.dataFolder", &[]),
    UiCode::new("probe.volume.kindUnknown", &[]),
    UiCode::new("probe.volume.notMounted", &[("path", ParamKind::Text)]),
    UiCode::new("probe.note.windowsCards", &[("status", ParamKind::Text)]),
    UiCode::new("probe.note.macIntelGpu", &[]),
    UiCode::new("probe.gpu.appleIntegrated", &[]),
    UiCode::new("probe.note.noDrm", &[]),
    UiCode::new("probe.note.drmNvidia", &[("number", ParamKind::Int)]),
    UiCode::new("probe.gpu.sysfs", &[]),
    UiCode::new("probe.gpu.sysfsNvidia", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn nvml_manda_en_las_nvidia_y_windows_dice_las_demas() {
        use super::super::adapters::Card;
        use crate::engines::system_facts::{GpuMemoryKind, GpuVendor};
        let card = |vendor: u32, device: u32| Card {
            pci_vendor: vendor,
            pci_device: device,
            name: Some("tarjeta".into()),
            own_bytes: 8 << 30,
            used_bytes: Some(1 << 30),
            ..Card::default()
        };
        let radeon = || card(0x1002, 0x73ef);
        let geforce = || card(0x10de, 0x2503);
        let from_nvml = || {
            let mut gpu = geforce().facts(0);
            gpu.unknown_reason = None;
            NvmlProbeOutcome::Conclusive(vec![gpu])
        };
        let missing = || {
            NvmlProbeOutcome::Unavailable(
                UiText::new("probe.note.nvmlUnavailable").text("error", "no está"),
            )
        };
        let probe = |nvidia, cards| {
            let (mut facts, mut notes) = (current(), Vec::new());
            add_windows_cards(nvidia, cards, &mut facts, &mut notes);
            let vendors: Vec<_> = facts
                .gpus
                .iter()
                .map(|gpu| (gpu.index, gpu.vendor))
                .collect();
            (facts, notes, vendors)
        };

        // Solo una Radeon: es un hecho que no hay NVIDIA, y no hay nada que avisar.
        let (facts, notes, vendors) = probe(missing(), Ok(vec![radeon()]));
        assert_eq!(vendors, [(0, GpuVendor::Amd)]);
        assert!(facts.nvidia_detection_conclusive);
        assert!(notes.is_empty());
        // Las dos: la NVIDIA sale una vez, la de NVML, y la otra sigue la cuenta.
        let (facts, notes, vendors) = probe(from_nvml(), Ok(vec![geforce(), radeon()]));
        assert_eq!(vendors, [(0, GpuVendor::Nvidia), (1, GpuVendor::Amd)]);
        assert!(facts.nvidia_detection_conclusive && notes.is_empty());
        assert_eq!(facts.gpus[0].unknown_reason, None);
        // Una NVIDIA cuyo controlador no contesta: se dice que está y qué ha pasado.
        let (facts, notes, vendors) = probe(missing(), Ok(vec![geforce()]));
        assert_eq!(vendors, [(0, GpuVendor::Nvidia)]);
        assert!(!facts.nvidia_detection_conclusive);
        assert_eq!(notes.len(), 1);
        assert_eq!(facts.gpus[0].memory_kind, GpuMemoryKind::Vram);
        // Windows no da la lista, o no ve ninguna: no se afirma nada.
        let (facts, notes, _) = probe(missing(), Err(-1));
        assert!(!facts.nvidia_detection_conclusive && facts.gpus.is_empty());
        assert_eq!(notes.len(), 2);
        let (facts, ..) = probe(missing(), Ok(Vec::new()));
        assert!(!facts.nvidia_detection_conclusive);
    }

    /// Sondeo REAL de esta máquina (T1.4B). Prueba MANUAL:lee hardware real
    /// (sysinfo/NVML/sysfs), así que nunca corre en el lot normal.
    ///
    /// Ejecución manual documentada:
    /// ```text
    /// cargo test --lib system::real -- --ignored --nocapture
    /// ```
    /// Imprime el JSON que devolvería `system_facts_get` (ver el criterio 1
    /// del cierre de T1.4B) y verifica sólo invariantes de coherencia: no
    /// necesita GPU real, NVML ni red — pero sí lee el equipo.
    #[test]
    #[ignore = "sondeo real de la máquina que ejecuta las pruebas: ejecución manual"]
    fn el_sondeo_real_de_esta_maquina_produce_hechos_consistentes() {
        // Un directorio real para asociar el volumen de disco.
        let data_dir = std::env::temp_dir();
        let facts = RealSystemProbe.probe(Some(&data_dir));
        // El JSON idéntico al que devuelve el comando `system_facts_get`.
        println!(
            "system_facts_get -> {}",
            serde_json::to_string_pretty(&facts).expect("los hechos son serializables")
        );
        // Invariantes de coherencia (sin afirmar GPUs ni versiones).
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            assert!(
                facts.os.is_some(),
                "el SO de una plataforma objetivo se conoce"
            );
            assert!(
                facts.os_name.is_some(),
                "el sondeo reporta el nombre del SO"
            );
        }
        assert!(
            facts.arch.is_some(),
            "la arquitectura del binario está en el catálogo"
        );
        // Todo motivo declarado es texto no vacío (honestidad).
        assert!(
            facts.probe_notes.iter().all(|note| !note.code.is_empty()),
            "todo aviso del sondeo es texto declarado"
        );
        assert!(
            facts.gpus.iter().all(|gpu| gpu
                .unknown_reason
                .as_ref()
                .is_none_or(|r| !r.code.is_empty())),
            "todo motivo de GPU desconocida es texto declarado"
        );
    }
}
