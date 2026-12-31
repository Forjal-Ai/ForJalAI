//! Para qué tarjeta está hecho un llama.cpp, y lo que hay que decirle para que la aproveche
//! (T11, fase 2).
//!
//! llama.cpp se publica en varios paquetes y cada uno lleva el código de un fabricante. El que no
//! encuentra su tarjeta no se queja: trabaja con el procesador, varias veces más despacio.
//!
//! Con una AMD hacen falta dos cosas que el motor no hace solo. Medido con gpt-oss 20B en una
//! RX 6650 XT de 8 GB, Windows 11 y llama.cpp b13368 (2026-12-26):
//!
//! - **La memoria libre de verdad.** ROCm en Windows no descuenta lo que ocupan los demás
//!   programas (`docs/AMD_HIP.md` de Strata dice lo mismo), así que el reparto automático se pasa y
//!   Windows saca a la RAM lo que no cabe: leía a 220 tokens por segundo en vez de a 472.
//! - **Leer en trozos mayores.** Lo que está en la RAM se copia a la tarjeta una vez por trozo: con
//!   1024 en vez de 512 leía a 604. Escribir, igual (27 por segundo).

use std::path::Path;

use super::super::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, SystemFacts};
use super::super::tuning;
use super::super::tuning::Tuning;

/// El código para tarjetas que lleva un llama.cpp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Backend {
    /// NVIDIA.
    Cuda,
    /// AMD.
    Rocm,
    /// Cualquier fabricante.
    Vulkan,
    /// Ninguno.
    Cpu,
    /// No se sabe: lo lleva dentro del programa, o es uno que ForJalAI no instala.
    Unknown,
}

const RESERVE: &str = "--fit-target";
const READ_BLOCK: &str = "--ubatch-size";
const READ_BLOCK_TOKENS: u64 = 1_024;
/// Lo que lee de una vez el motor si no se le dice (`--ubatch-size`).
const ENGINE_READ_BLOCK_TOKENS: u64 = 512;
/// Por debajo de esto, Windows empieza a sacar a la RAM lo que está en la tarjeta. Con ROCm:
/// dejando 790 no lo hacía y dejando 490 sí. Con Vulkan basta lo que deja el motor de fábrica.
const ROCM_RESERVE_MIB: u64 = 800;
const VULKAN_RESERVE_MIB: u64 = 1_024;
/// Lo que deja libre el motor si no se le dice (`--fit-target`).
const ENGINE_RESERVE_MIB: u64 = 1_024;
/// Las bibliotecas de AMD, dentro de la instalación (`into` en el manifiesto).
const ROCM_LIBRARIES: &str = "rocm/bin";

impl Backend {
    /// Lo dice la biblioteca que lleva al lado. En los paquetes de llama.cpp, `ggml-base.dll` va
    /// siempre; la de la tarjeta, solo si es para alguna.
    pub(crate) fn of(exe: &Path) -> Self {
        let has = |library: &str| exe.with_file_name(format!("ggml-{library}.dll")).is_file();
        if has("cuda") {
            Self::Cuda
        } else if has("hip") {
            Self::Rocm
        } else if has("vulkan") {
            Self::Vulkan
        } else if has("base") && !["sycl", "opencl", "openvino"].into_iter().any(has) {
            Self::Cpu
        } else {
            Self::Unknown
        }
    }

    fn can_use(self, card: &GpuFacts) -> bool {
        card.memory_kind == GpuMemoryKind::Vram
            && match self {
                Self::Cuda => card.vendor == GpuVendor::Nvidia,
                Self::Rocm => card.vendor == GpuVendor::Amd,
                Self::Vulkan | Self::Unknown => true,
                Self::Cpu => false,
            }
    }

    /// La tarjeta que hay y este motor no sabe usar. `None` = la usa, o no hay ninguna con memoria
    /// propia.
    pub(crate) fn idle_card(self, facts: &SystemFacts) -> Option<&GpuFacts> {
        if facts.gpus.iter().any(|card| self.can_use(card)) {
            return None;
        }
        facts
            .gpus
            .iter()
            .find(|card| card.memory_kind == GpuMemoryKind::Vram)
    }

    /// ¿Lo calcula todo el procesador? Solo si se sabe: el motor no lleva código para
    /// tarjetas, o el equipo no tiene ninguna de las suyas. La que va dentro del
    /// procesador también cuenta: el motor la usa (T12).
    pub(crate) fn has_no_card(self, facts: &SystemFacts) -> bool {
        let none = |vendor: Option<GpuVendor>| {
            facts.nvidia_detection_conclusive
                && !facts
                    .gpus
                    .iter()
                    .any(|card| vendor.is_none_or(|vendor| vendor == card.vendor))
        };
        match self {
            Self::Cpu => true,
            Self::Cuda => none(Some(GpuVendor::Nvidia)),
            Self::Rocm => none(Some(GpuVendor::Amd)),
            Self::Vulkan => none(None),
            Self::Unknown => false,
        }
    }

    /// Lo que suman `amount` las tarjetas que usa este motor. `None` = no hay ninguna a la vista,
    /// o de alguna no se sabe.
    pub(crate) fn sum_cards(
        self,
        facts: &SystemFacts,
        amount: impl Fn(&GpuFacts) -> Option<u64>,
    ) -> Option<u64> {
        facts
            .gpus
            .iter()
            .filter(|card| self.can_use(card))
            .map(amount)
            .reduce(|sum, next| Some(sum? + next?))
            .flatten()
    }

    /// Memoria libre de las tarjetas que usa este motor.
    pub(crate) fn free_memory(self, facts: &SystemFacts) -> Option<u64> {
        self.sum_cards(facts, |card| card.memory_free_bytes)
    }

    /// Lo que se propone dejar libre en la tarjeta, en vez de lo que deja el motor.
    pub(crate) fn proposed_reserve_mib(self) -> u32 {
        match self {
            // Medido con una RTX 3060 (decisión 112).
            Self::Cuda | Self::Cpu | Self::Unknown => 512,
            Self::Rocm => ROCM_RESERVE_MIB as u32,
            Self::Vulkan => VULKAN_RESERVE_MIB as u32,
        }
    }

    /// Cuánto texto lee de una vez si no se elige. `own` = el motor lo instaló ForJalAI.
    pub(crate) fn read_block(self, own: bool) -> u64 {
        if own && self.least_mib().is_some() {
            READ_BLOCK_TOKENS
        } else {
            ENGINE_READ_BLOCK_TOKENS
        }
    }

    /// Lo mínimo que hay que dejar libre en la tarjeta. `None` = basta lo que se pida.
    fn least_mib(self) -> Option<u64> {
        match self {
            Self::Rocm => Some(ROCM_RESERVE_MIB),
            Self::Vulkan => Some(VULKAN_RESERVE_MIB),
            Self::Cuda | Self::Cpu | Self::Unknown => None,
        }
    }

    /// Lo que quedará libre de verdad si el perfil pide dejar `wanted` (`None` = no lo dice).
    /// `own` = el motor lo instaló ForJalAI, que no baja del mínimo.
    pub(crate) fn kept_mib(self, wanted: Option<u64>, own: bool) -> u64 {
        if !own {
            return wanted.unwrap_or(ENGINE_RESERVE_MIB);
        }
        let automatic = match self {
            Self::Rocm => ROCM_RESERVE_MIB,
            _ => ENGINE_RESERVE_MIB,
        };
        wanted
            .unwrap_or(automatic)
            .max(self.least_mib().unwrap_or(0))
    }

    /// Prepara los argumentos de un arranque, o de la herramienta que hace su misma cuenta, para la
    /// tarjeta que hay ahora. Con las NVIDIA no cambia nada.
    ///
    /// Solo vale para un motor que haya instalado ForJalAI: otro puede no conocer las opciones.
    pub(crate) fn adapt(self, args: &mut Vec<String>, tuning: &Tuning, facts: &SystemFacts) {
        if self.least_mib().is_none() {
            return;
        }
        if !args.iter().any(|arg| arg == READ_BLOCK) {
            args.extend([READ_BLOCK.to_string(), READ_BLOCK_TOKENS.to_string()]);
        }
        // Con el reparto a mano, el motor no lo ajusta a la memoria.
        if tuning::llama_split(tuning).is_some() {
            return;
        }
        // Vulkan ya descuenta lo de los demás.
        let taken = if self == Self::Rocm {
            taken_mib(self, facts)
        } else {
            0
        };
        let kept = self.kept_mib(tuning::llama_reserve(tuning), true);
        let reserve = (kept + taken).to_string();
        match args.iter().position(|arg| arg == RESERVE) {
            Some(at) if at + 1 < args.len() => args[at + 1] = reserve,
            _ => args.extend([RESERVE.to_string(), reserve]),
        }
    }
}

/// Lo que ocupan los demás programas en la tarjeta que más ocupada está, en MiB.
fn taken_mib(backend: Backend, facts: &SystemFacts) -> u64 {
    facts
        .gpus
        .iter()
        .filter(|card| backend.can_use(card))
        .filter_map(|card| {
            Some(
                card.memory_total_bytes?
                    .saturating_sub(card.memory_free_bytes?),
            )
        })
        .max()
        .unwrap_or(0)
        >> 20
}

/// Pone en `env` las bibliotecas de AMD que ForJalAI instala con el motor. Sin ellas el motor no ve
/// la tarjeta, y no avisa. Van delante de las que pueda haber en el equipo.
pub(crate) fn add_libraries(env: &mut Vec<(String, String)>, exe: &Path) {
    let libraries = exe.with_file_name("").join(ROCM_LIBRARIES);
    if !libraries.is_dir() {
        return;
    }
    let folder = libraries.to_string_lossy().into_owned();
    match env
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
    {
        Some((_, path)) => *path = format!("{folder};{path}"),
        None => env.push(("PATH".to_string(), folder)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::engines::system_facts::current;

    const MIB: u64 = 1 << 20;

    fn card(vendor: GpuVendor, total: u64, free: Option<u64>) -> GpuFacts {
        GpuFacts {
            index: 0,
            vendor,
            name: None,
            memory_kind: GpuMemoryKind::Vram,
            memory_total_bytes: Some(total * MIB),
            memory_free_bytes: free.map(|mib| mib * MIB),
            compute_capability: None,
            architecture: None,
            driver_version: None,
            cuda_driver_api: None,
            pci_bus: None,
            unknown_reason: None,
        }
    }

    fn with(gpus: Vec<GpuFacts>) -> SystemFacts {
        SystemFacts { gpus, ..current() }
    }

    fn tuning(value: serde_json::Value) -> Tuning {
        serde_json::from_value(value).expect("ajustes")
    }

    fn adapted(backend: Backend, args: &[&str], chosen: serde_json::Value) -> String {
        // La RX 6650 XT con el escritorio abierto.
        let facts = with(vec![card(GpuVendor::Amd, 8_176, Some(7_476))]);
        let mut args = args.iter().map(|arg| arg.to_string()).collect();
        backend.adapt(&mut args, &tuning(chosen), &facts);
        args.join(" ")
    }

    #[test]
    fn el_paquete_se_sabe_por_su_biblioteca() {
        let dir = crate::processes::native_tests::TestDir::new("llama-paquete");
        let exe = dir.path().join("llama-server.exe");
        // Uno que lo lleva todo dentro puede usar la tarjeta o no: no se afirma nada.
        assert_eq!(Backend::of(&exe), Backend::Unknown);
        for (library, expected) in [
            ("ggml-base.dll", Backend::Cpu),
            ("ggml-sycl.dll", Backend::Unknown),
            ("ggml-vulkan.dll", Backend::Vulkan),
            ("ggml-hip.dll", Backend::Rocm),
            ("ggml-cuda.dll", Backend::Cuda),
        ] {
            std::fs::write(dir.path().join(library), b"").expect("escribir");
            assert_eq!(Backend::of(&exe), expected);
        }
    }

    #[test]
    fn cada_motor_cuenta_solo_con_las_tarjetas_que_usa() {
        let both = with(vec![
            card(GpuVendor::Nvidia, 12_288, Some(11_000)),
            card(GpuVendor::Amd, 8_176, Some(7_000)),
        ]);
        assert_eq!(Backend::Cuda.free_memory(&both), Some(11_000 * MIB));
        assert_eq!(Backend::Rocm.free_memory(&both), Some(7_000 * MIB));
        assert_eq!(Backend::Vulkan.free_memory(&both), Some(18_000 * MIB));
        assert_eq!(Backend::Cpu.free_memory(&both), None);
        // La del procesador no tiene memoria suya, y lo que no se puede leer no se inventa.
        let mut in_cpu = card(GpuVendor::Amd, 16_000, None);
        in_cpu.memory_kind = GpuMemoryKind::Unified;
        assert_eq!(Backend::Rocm.free_memory(&with(vec![in_cpu])), None);
        let unread = with(vec![card(GpuVendor::Amd, 8_176, None)]);
        assert_eq!(Backend::Rocm.free_memory(&unread), None);
    }

    #[test]
    fn se_sabe_cuando_el_motor_no_es_para_la_tarjeta() {
        let radeon = || card(GpuVendor::Amd, 8_176, Some(7_000));
        let geforce = || card(GpuVendor::Nvidia, 12_288, Some(11_000));
        let idle = |backend: Backend, gpus| {
            let facts = with(gpus);
            backend.idle_card(&facts).map(|card| card.vendor)
        };
        // El disco de un equipo con NVIDIA, en otro con una Radeon; y al revés.
        assert_eq!(idle(Backend::Cuda, vec![radeon()]), Some(GpuVendor::Amd));
        assert_eq!(
            idle(Backend::Rocm, vec![geforce()]),
            Some(GpuVendor::Nvidia)
        );
        assert_eq!(idle(Backend::Cpu, vec![radeon()]), Some(GpuVendor::Amd));
        // El que toca, el que vale para todas, y con las dos.
        assert_eq!(idle(Backend::Rocm, vec![radeon()]), None);
        assert_eq!(idle(Backend::Vulkan, vec![radeon()]), None);
        assert_eq!(idle(Backend::Unknown, vec![radeon()]), None);
        assert_eq!(idle(Backend::Cuda, vec![radeon(), geforce()]), None);
        // Sin tarjeta no hay nada que aprovechar.
        assert_eq!(idle(Backend::Cuda, vec![]), None);
    }

    #[test]
    fn solo_se_da_por_hecho_que_trabaja_el_procesador_si_se_sabe() {
        let known = |gpus, conclusive| SystemFacts {
            nvidia_detection_conclusive: conclusive,
            ..with(gpus)
        };
        let nothing = known(vec![], true);
        let radeon = known(vec![card(GpuVendor::Amd, 8_176, None)], true);
        let mut in_cpu = card(GpuVendor::Intel, 16_000, None);
        in_cpu.memory_kind = GpuMemoryKind::Unified;
        let integrated = known(vec![in_cpu], true);
        for (backend, expected) in [
            // Sin tarjeta, con una Radeon, con la del procesador, y sin haberlo podido ver.
            (Backend::Cpu, [true, true, true, true]),
            (Backend::Cuda, [true, true, true, false]),
            (Backend::Rocm, [true, false, true, false]),
            (Backend::Vulkan, [true, false, false, false]),
            (Backend::Unknown, [false, false, false, false]),
        ] {
            let unseen = known(vec![], false);
            let seen = [&nothing, &radeon, &integrated, &unseen];
            assert_eq!(
                seen.map(|facts| backend.has_no_card(facts)),
                expected,
                "{backend:?}"
            );
        }
    }

    #[test]
    fn con_rocm_se_descuenta_lo_que_usan_los_demas() {
        // 700 ocupados + 800 que hay que dejar.
        assert_eq!(
            adapted(Backend::Rocm, &["--port", "1"], json!({})),
            "--port 1 --ubatch-size 1024 --fit-target 1500"
        );
        // Un perfil hecho para la NVIDIA de otro equipo pide dejar 512: aquí se pasaría.
        assert_eq!(
            adapted(
                Backend::Rocm,
                &["--fit-target", "512", "--port", "1"],
                json!({ "vramReserveMib": 512 })
            ),
            "--fit-target 1500 --port 1 --ubatch-size 1024"
        );
        // Quien pide dejar más, lo tiene.
        assert_eq!(
            adapted(
                Backend::Rocm,
                &["--fit-target", "2000"],
                json!({ "vramReserveMib": 2000 })
            ),
            "--fit-target 2700 --ubatch-size 1024"
        );
        // Vulkan ya sabe lo que ocupan los demás.
        assert_eq!(
            adapted(
                Backend::Vulkan,
                &["--fit-target", "512"],
                json!({ "vramReserveMib": 512 })
            ),
            "--fit-target 1024 --ubatch-size 1024"
        );
    }

    #[test]
    fn lo_elegido_a_mano_y_las_nvidia_se_quedan_igual() {
        assert_eq!(
            adapted(
                Backend::Cuda,
                &["--fit-target", "512"],
                json!({ "vramReserveMib": 512 })
            ),
            "--fit-target 512"
        );
        assert_eq!(
            adapted(Backend::Cpu, &["--port", "1"], json!({})),
            "--port 1"
        );
        assert_eq!(
            adapted(
                Backend::Rocm,
                &["--gpu-layers", "12", "--ubatch-size", "256"],
                json!({ "gpuLayers": 12, "promptBatch": 256 })
            ),
            "--gpu-layers 12 --ubatch-size 256"
        );
    }

    #[test]
    fn las_bibliotecas_de_amd_van_las_primeras() {
        let dir = crate::processes::native_tests::TestDir::new("llama-rocm");
        let exe = dir.path().join("llama-server.exe");
        let base = || vec![("Path".to_string(), "C:\\Windows".to_string())];
        let mut env = base();
        add_libraries(&mut env, &exe);
        assert_eq!(env, base());
        std::fs::create_dir_all(dir.path().join("rocm/bin")).expect("carpeta");
        add_libraries(&mut env, &exe);
        let (name, path) = &env[0];
        assert_eq!((env.len(), name.as_str()), (1, "Path"));
        let first = path.strip_suffix(";C:\\Windows").expect("lo demás, detrás");
        assert!(Path::new(first).ends_with("rocm/bin"), "{path}");
    }
}
