//! Sonda FALSA para pruebas (T1.4B): devuelve hechos preconfigurados sin
//! tocar hardware. Solo existe en `cfg(test)`: ninguna prueba necesita GPU
//! real, NVML, sysfs ni red.
//!
//! Además de la sonda, este módulo construye los hechos de la «tabla de
//! máquinas» del evaluador (RTX 5060 Ti, RTX 4090, sin NVML, macOS arm64…)
//! sobre el contrato [`SystemFacts`]: el evaluador consume hechos, nunca una
//! sonda, así que las pruebas de compatibilidad inyectan directamente estos
//! hechos.

use std::path::Path;

use crate::engines::manifest::{Arch, CpuExtension, Os};
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, SystemFacts, current};
use crate::system::probe::SystemProbe;

/// Sonda falsa: siempre devuelve los mismos hechos preconfigurados.
pub struct FakeSystemProbe {
    pub facts: SystemFacts,
}

impl FakeSystemProbe {
    pub fn new(facts: SystemFacts) -> Self {
        Self { facts }
    }
}

impl SystemProbe for FakeSystemProbe {
    fn probe(&self, _data_dir: Option<&Path>) -> SystemFacts {
        self.facts.clone()
    }
}

// ---------------------------------------------------------------------------
// Constructores de hechos de la tabla de máquinas (T1.4B)
// ---------------------------------------------------------------------------

/// Hechos base de Windows x64 con AVX2 (la máquina de referencia del
/// proyecto) SIN sondeo de GPU: la detección NVIDIA NO concluyó.
pub fn maquina_windows_x64_avx2() -> SystemFacts {
    SystemFacts {
        os: Some(Os::Windows),
        os_version: None,
        arch: Some(Arch::X64),
        cpu_extensions: vec![CpuExtension::Avx2],
        ..current()
    }
}

/// GPU NVIDIA ficticia con los datos que la fuente reportaría.
pub fn gpu_nvidia(
    index: u32,
    name: &str,
    compute_capability: Option<&str>,
    cuda_driver_api: Option<u32>,
    vram_total_bytes: Option<u64>,
) -> GpuFacts {
    GpuFacts {
        index,
        vendor: GpuVendor::Nvidia,
        name: Some(name.to_string()),
        memory_kind: GpuMemoryKind::Vram,
        memory_total_bytes: vram_total_bytes,
        memory_free_bytes: None,
        compute_capability: compute_capability.map(str::to_string),
        architecture: None,
        driver_version: Some("581.42".to_string()),
        cuda_driver_api,
        pci_bus: Some(format!("0000:0{index}:00.0")),
        unknown_reason: None,
    }
}

/// Completa hechos con GPUs NVIDIA y detección concluyente (NVML respondió).
pub fn con_gpus_nvidia(mut facts: SystemFacts, gpus: Vec<GpuFacts>) -> SystemFacts {
    facts.gpus = gpus;
    facts.nvidia_detection_conclusive = true;
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_sonda_falsa_devuelve_sus_hechos_sin_tocar_hardware() {
        // La sonda falsa es el inyecto del trait `SystemProbe` para las
        // pruebas de plumbing: devuelve SIEMPRE sus hechos preconfigurados,
        // con o sin carpeta de datos, sin leer el equipo real.
        let facts = maquina_windows_x64_avx2();
        let probe = FakeSystemProbe::new(facts.clone());
        assert_eq!(probe.probe(None), facts);
        assert_eq!(probe.probe(Some(std::path::Path::new("C:\\datos"))), facts);
    }

    #[test]
    fn los_hechos_de_la_maquina_de_referencia_declaran_su_plataforma() {
        // La máquina de referencia del proyecto: Windows x64 con AVX2 y
        // detección NVIDIA NO concluyente (sin sondeo).
        let facts = maquina_windows_x64_avx2();
        assert_eq!(facts.os, Some(Os::Windows));
        assert_eq!(facts.arch, Some(Arch::X64));
        assert!(facts.cpu_extensions.contains(&CpuExtension::Avx2));
        assert!(!facts.nvidia_detection_conclusive);
        assert!(facts.gpus.is_empty());
    }
}
