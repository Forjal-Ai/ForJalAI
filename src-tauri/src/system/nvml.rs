//! Lectura de GPUs NVIDIA vía NVML (T1.4B) y conversión NVML→hechos.
//!
//! NVML es la API del propio driver de NVIDIA; `nvml-wrapper` carga la
//! biblioteca DINÁMICAMENTE (libloading: `nvml.dll` en Windows,
//! `libnvidia-ml.so.1` en Linux). En un equipo sin driver NVIDIA la
//! inicialización devuelve un error que se traduce a «desconocido con
//! motivo»: NUNCA un error que bloquee la app ni datos inventados.
//!
//! La lectura cruda se aisla del juicio: [`read_nvml_devices`] produce
//! [`NvmlGpuReading`] (lecturas crudas, cada una con su Result) y
//! [`nvml_reading_to_facts`] —FUNCIÓN PURA sin NVML ni sysinfo— la convierte
//! en [`GpuFacts`] aplicando plausibilidad y declarando motivos. Así la
//! conversión se prueba con valores ficticios/raros/ausentes sin GPU real.
//!
//! PRIVACIDAD: de NVML solo se leen nombre, memoria, compute capability,
//! versiones de driver/API CUDA y bus PCI. NVML también expone UUID y
//! números de serie: NO se leen ni se registran nunca (decisión de T1.4B).

use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Lectura cruda de UNA GPU NVIDIA desde NVML. Cada campo es un `Result`
/// independiente: una lectura que falla se declara con su motivo, nunca se
/// rellena con suposiciones. Tipos solo de std: la conversión es pura.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvmlGpuReading {
    /// Índice del dispositivo en la enumeración NVML (no es identidad
    /// estable entre reinicios).
    pub index: u32,
    pub name: Result<String, String>,
    /// VRAM total instalada en bytes.
    pub memory_total_bytes: Result<u64, String>,
    /// VRAM libre en bytes en el instante de la lectura.
    pub memory_free_bytes: Result<u64, String>,
    /// Compute capability CUDA como `(major, minor)` tal cual la reporta
    /// NVML (p. ej. `(12, 0)`).
    pub compute_capability: Result<(i32, i32), String>,
    /// Versión del driver que sirve la GPU (texto de NVML).
    pub driver_version: Result<String, String>,
    /// Versión MAYOR de la API CUDA del driver (ya extraída del codificado
    /// `major*1000 + minor*10` de NVML). `0` = el driver no reporta API
    /// CUDA (lectura real: CUDA no soportado), no «desconocido».
    pub cuda_driver_api: Result<u32, String>,
    /// Bus PCI tal cual lo reporta NVML (p. ej. «0000:01:00»). NO es un
    /// UUID ni un número de serie.
    pub pci_bus: Result<String, String>,
}

/// Resultado del sondeo NVML de GPUs NVIDIA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NvmlProbeOutcome {
    /// NVML respondió a la enumeración: las GPUs NVIDIA del equipo SON
    /// exactamente estos hechos (una lista vacía es «no hay GPUs NVIDIA»:
    /// hecho definitivo).
    Conclusive(Vec<GpuFacts>),
    /// No se pudo sondear NVML (biblioteca ausente o fallo de
    /// inicialización): las GPUs NVIDIA se desconocen. El motivo viaja
    /// declarado; la ausencia de GPUs aquí NO prueba que no existan.
    Unavailable(UiText),
}

/// Convierte una lectura cruda NVML en [`GpuFacts`]. FUNCIÓN PURA (sin
/// NVML, sin sysinfo, sin disco, sin red): aplica plausibilidad a cada
/// lectura y declara en `unknown_reason` todo lo que no se pudo afirmar.
/// Reglas:
/// - Texto vacío o lectura fallida → campo `None` + motivo.
/// - Compute capability con `major < 1` → implausible → `None` + motivo.
/// - VRAM total `0` → NVML no la reporta en ese modo → `None` + motivo
///   (la VRAM libre se conserva tal cual: `0` es un valor posible).
/// - API CUDA `0` es una LECTURA REAL (el driver no soporta CUDA): se
///   conserva `Some(0)`; el evaluador la trata como lo que es.
pub fn nvml_reading_to_facts(reading: &NvmlGpuReading) -> GpuFacts {
    let mut unknown: Vec<UiText> = Vec::new();

    let name = match &reading.name {
        Ok(name) if !name.trim().is_empty() => Some(name.clone()),
        Ok(_) => {
            unknown.push(UiText::new("probe.gpu.nameUnreported"));
            None
        }
        Err(error) => {
            unknown.push(UiText::new("probe.gpu.nameUnreadable").text("error", error.to_string()));
            None
        }
    };

    let memory_total_bytes = match &reading.memory_total_bytes {
        Ok(total) if *total > 0 => Some(*total),
        Ok(_) => {
            unknown.push(UiText::new("probe.gpu.vramUnreported"));
            None
        }
        Err(error) => {
            unknown.push(UiText::new("probe.gpu.vramUnreadable").text("error", error.to_string()));
            None
        }
    };

    let memory_free_bytes = match &reading.memory_free_bytes {
        Ok(free) => Some(*free),
        Err(error) => {
            unknown
                .push(UiText::new("probe.gpu.freeVramUnreadable").text("error", error.to_string()));
            None
        }
    };

    let compute_capability = match &reading.compute_capability {
        Ok((major, minor)) if *major >= 1 && *minor >= 0 => Some(format!("{major}.{minor}")),
        Ok((major, minor)) => {
            unknown.push(
                UiText::new("probe.gpu.capabilityImplausible")
                    .int("major", *major)
                    .int("minor", *minor),
            );
            None
        }
        Err(error) => {
            unknown.push(
                UiText::new("probe.gpu.capabilityUnreadable").text("error", error.to_string()),
            );
            None
        }
    };

    let driver_version = match &reading.driver_version {
        Ok(version) if !version.trim().is_empty() => Some(version.clone()),
        Ok(_) => {
            unknown.push(UiText::new("probe.gpu.driverUnreported"));
            None
        }
        Err(error) => {
            unknown
                .push(UiText::new("probe.gpu.driverUnreadable").text("error", error.to_string()));
            None
        }
    };

    let cuda_driver_api = match &reading.cuda_driver_api {
        Ok(api) => Some(*api),
        Err(error) => {
            unknown
                .push(UiText::new("probe.gpu.cudaApiUnreadable").text("error", error.to_string()));
            None
        }
    };

    let pci_bus = match &reading.pci_bus {
        Ok(bus) if !bus.trim().is_empty() => Some(bus.clone()),
        Ok(_) => {
            unknown.push(UiText::new("probe.gpu.pciUnreported"));
            None
        }
        Err(error) => {
            unknown.push(UiText::new("probe.gpu.pciUnreadable").text("error", error.to_string()));
            None
        }
    };

    GpuFacts {
        index: reading.index,
        vendor: GpuVendor::Nvidia,
        name,
        memory_kind: GpuMemoryKind::Vram,
        memory_total_bytes,
        memory_free_bytes,
        compute_capability,
        architecture: None,
        driver_version,
        cuda_driver_api,
        pci_bus,
        unknown_reason: if unknown.is_empty() {
            None
        } else {
            Some(UiText::new("probe.gpu.reasons").list("items", unknown))
        },
    }
}

/// Sondeo NVML real de las GPUs NVIDIA del equipo. Solo existe en Windows y
/// Linux (NVML no existe en macOS). En macOS el llamador reporta la GPU por
/// arquitectura (ver [`super::real`]).
///
/// Contrato de honestidad: si `Nvml::init()` falla (driver ausente,
/// biblioteca ausente) devuelve [`NvmlProbeOutcome::Unavailable`] con el
/// motivo; si la enumeración concluye, devuelve [`NvmlProbeOutcome::
/// Conclusive`] con los hechos de CADA GPU NVIDIA (aunque alguna lectura
/// individual haya fallado: eso se declara dentro de cada [`GpuFacts`]).
#[cfg(any(windows, target_os = "linux"))]
pub fn probe_nvidia_gpus() -> NvmlProbeOutcome {
    use nvml_wrapper::Nvml;

    let nvml = match Nvml::init() {
        Ok(nvml) => nvml,
        Err(error) => {
            return NvmlProbeOutcome::Unavailable(
                UiText::new("probe.note.nvmlUnavailable").text("error", error.to_string()),
            );
        }
    };
    let count = match nvml.device_count() {
        Ok(count) => count,
        Err(error) => {
            return NvmlProbeOutcome::Unavailable(
                UiText::new("probe.note.nvmlEnumeration").text("error", error.to_string()),
            );
        }
    };

    // Las versiones de driver/API CUDA son de la biblioteca (todas las
    // GPUs NVIDIA del equipo comparten el mismo driver).
    let driver_version = nvml.sys_driver_version().map_err(|error| error.to_string());
    let cuda_api = nvml
        .sys_cuda_driver_version()
        .map(|version| {
            // Codificado NVML: major*1000 + minor*10. Se extrae la MAYOR.
            (nvml_wrapper::cuda_driver_version_major(version).max(0)) as u32
        })
        .map_err(|error| error.to_string());

    let mut gpus: Vec<GpuFacts> = Vec::new();
    for index in 0..count {
        let reading = match nvml.device_by_index(index) {
            Ok(device) => read_nvml_device(index, &device, &driver_version, &cuda_api),
            Err(error) => NvmlGpuReading {
                index,
                name: Err(error.to_string()),
                memory_total_bytes: Err(error.to_string()),
                memory_free_bytes: Err(error.to_string()),
                compute_capability: Err(error.to_string()),
                driver_version: driver_version.clone(),
                cuda_driver_api: cuda_api.clone(),
                pci_bus: Err(error.to_string()),
            },
        };
        gpus.push(nvml_reading_to_facts(&reading));
    }
    NvmlProbeOutcome::Conclusive(gpus)
}

/// Lee un dispositivo NVML concreto en lecturas crudas independientes.
#[cfg(any(windows, target_os = "linux"))]
fn read_nvml_device(
    index: u32,
    device: &nvml_wrapper::Device<'_>,
    driver_version: &Result<String, String>,
    cuda_api: &Result<u32, String>,
) -> NvmlGpuReading {
    // Una sola lectura de memoria para ambos campos (una llamada NVML).
    let memory = device
        .memory_info()
        .map(|info| (info.total, info.free))
        .map_err(|error| error.to_string());
    let (memory_total_bytes, memory_free_bytes) = match &memory {
        Ok((total, free)) => (Ok(*total), Ok(*free)),
        Err(error) => (Err(error.clone()), Err(error.clone())),
    };
    NvmlGpuReading {
        index,
        name: device.name().map_err(|error| error.to_string()),
        memory_total_bytes,
        memory_free_bytes,
        compute_capability: device
            .cuda_compute_capability()
            .map(|capability| (capability.major, capability.minor))
            .map_err(|error| error.to_string()),
        driver_version: driver_version.clone(),
        cuda_driver_api: cuda_api.clone(),
        pci_bus: device
            .pci_info()
            .map(|pci| pci.bus_id)
            .map_err(|error| error.to_string()),
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("probe.gpu.reasons", &[("items", ParamKind::UiTextList)]),
    UiCode::new("probe.gpu.nameUnreported", &[]),
    UiCode::new("probe.gpu.nameUnreadable", &[("error", ParamKind::Text)]),
    UiCode::new("probe.gpu.vramUnreported", &[]),
    UiCode::new("probe.gpu.vramUnreadable", &[("error", ParamKind::Text)]),
    UiCode::new(
        "probe.gpu.freeVramUnreadable",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new(
        "probe.gpu.capabilityImplausible",
        &[("major", ParamKind::Int), ("minor", ParamKind::Int)],
    ),
    UiCode::new(
        "probe.gpu.capabilityUnreadable",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new("probe.gpu.driverUnreported", &[]),
    UiCode::new("probe.gpu.driverUnreadable", &[("error", ParamKind::Text)]),
    UiCode::new("probe.gpu.cudaApiUnreadable", &[("error", ParamKind::Text)]),
    UiCode::new("probe.gpu.pciUnreported", &[]),
    UiCode::new("probe.gpu.pciUnreadable", &[("error", ParamKind::Text)]),
    UiCode::new("probe.note.nvmlUnavailable", &[("error", ParamKind::Text)]),
    UiCode::new("probe.note.nvmlEnumeration", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Lectura ficticia COMPLETA y plausible (valores inventados, sin GPU
    /// real): la conversión debe producir hechos completos sin motivos.
    fn lectura_completa() -> NvmlGpuReading {
        NvmlGpuReading {
            index: 0,
            name: Ok("GPU de prueba 9099".to_string()),
            memory_total_bytes: Ok(17_179_869_184),
            memory_free_bytes: Ok(8_589_934_592),
            compute_capability: Ok((99, 8)),
            driver_version: Ok("999.999".to_string()),
            cuda_driver_api: Ok(99),
            pci_bus: Ok("ffff:ff:00.0".to_string()),
        }
    }

    #[test]
    fn una_lectura_completa_se_convierte_en_hechos_sin_motivos() {
        let facts = nvml_reading_to_facts(&lectura_completa());
        assert_eq!(facts.index, 0);
        assert_eq!(facts.vendor, GpuVendor::Nvidia);
        assert_eq!(facts.name.as_deref(), Some("GPU de prueba 9099"));
        assert_eq!(facts.memory_kind, GpuMemoryKind::Vram);
        assert_eq!(facts.memory_total_bytes, Some(17_179_869_184));
        assert_eq!(facts.memory_free_bytes, Some(8_589_934_592));
        assert_eq!(facts.compute_capability.as_deref(), Some("99.8"));
        assert_eq!(facts.driver_version.as_deref(), Some("999.999"));
        assert_eq!(facts.cuda_driver_api, Some(99));
        assert_eq!(facts.pci_bus.as_deref(), Some("ffff:ff:00.0"));
        assert_eq!(facts.unknown_reason, None);
    }

    #[test]
    fn una_lectura_fallida_declara_cada_campo_como_desconocido_con_motivo() {
        let lectura = NvmlGpuReading {
            name: Err("Driver Not Found".to_string()),
            memory_total_bytes: Err("Invalid Device Handle".to_string()),
            memory_free_bytes: Err("Invalid Device Handle".to_string()),
            compute_capability: Err("Invalid Device Handle".to_string()),
            driver_version: Err("Not Supported".to_string()),
            cuda_driver_api: Err("Not Supported".to_string()),
            pci_bus: Err("Invalid Device Handle".to_string()),
            ..lectura_completa()
        };
        let facts = nvml_reading_to_facts(&lectura);
        assert_eq!(facts.name, None);
        assert_eq!(facts.memory_total_bytes, None);
        assert_eq!(facts.memory_free_bytes, None);
        assert_eq!(facts.compute_capability, None);
        assert_eq!(facts.driver_version, None);
        assert_eq!(facts.cuda_driver_api, None);
        assert_eq!(facts.pci_bus, None);
        let reason = facts.unknown_reason.expect("motivo declarado");
        // Cada fallo se declara con su causa (privacidad: el motivo es el
        // error de NVML, jamás un identificador del equipo).
        assert!(reason.carries("Driver Not Found"), "{reason}");
        assert!(reason.has("probe.gpu.capabilityUnreadable"), "{reason}");
    }

    #[test]
    fn los_valores_raros_se_declaran_desconocidos_con_motivo() {
        // VRAM total 0, nombre vacío, compute capability implausible y
        // bus vacío: NVML los reporta en modos raros (vGPU, simuladores);
        // la conversión NO los acepta como hechos.
        let lectura = NvmlGpuReading {
            name: Ok("   ".to_string()),
            memory_total_bytes: Ok(0),
            compute_capability: Ok((0, 0)),
            pci_bus: Ok(String::new()),
            ..lectura_completa()
        };
        let facts = nvml_reading_to_facts(&lectura);
        assert_eq!(facts.name, None);
        assert_eq!(facts.memory_total_bytes, None);
        assert_eq!(facts.compute_capability, None);
        assert_eq!(facts.pci_bus, None);
        // Lo plausible se conserva tal cual.
        assert_eq!(facts.memory_free_bytes, Some(8_589_934_592));
        assert_eq!(facts.driver_version.as_deref(), Some("999.999"));
        let reason = facts.unknown_reason.expect("motivo declarado");
        assert!(reason.has("probe.gpu.capabilityImplausible"), "{reason}");
    }

    #[test]
    fn la_api_cuda_cero_es_lectura_real_no_desconocida() {
        // cuDriverGetVersion devuelve 0 cuando el driver no soporta CUDA:
        // es un HECHO (el driver no sirve CUDA), no un «no se pudo leer».
        let lectura = NvmlGpuReading {
            cuda_driver_api: Ok(0),
            ..lectura_completa()
        };
        let facts = nvml_reading_to_facts(&lectura);
        assert_eq!(facts.cuda_driver_api, Some(0));
        assert_eq!(facts.unknown_reason, None);
    }

    #[test]
    fn la_vram_libre_cero_es_un_valor_posible() {
        // Una GPU al 100% de uso tiene 0 bytes libres: dato real, se conserva.
        let lectura = NvmlGpuReading {
            memory_free_bytes: Ok(0),
            ..lectura_completa()
        };
        let facts = nvml_reading_to_facts(&lectura);
        assert_eq!(facts.memory_free_bytes, Some(0));
        assert_eq!(facts.unknown_reason, None);
    }
}
