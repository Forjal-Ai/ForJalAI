//! Las tarjetas gráficas que conoce Windows, sean de quien sean (T11, fase 1).
//!
//! NVML solo ve las NVIDIA. De las demás se lee lo mismo que enseña el Administrador de tareas:
//! las funciones `D3DKMT…` del núcleo gráfico de Windows (`gdi32.dll`). No cargan nada del
//! controlador, no piden permisos y no escriben nada.
//!
//! La lectura va aparte del juicio: [`Card`] y [`Pulse`] son lo que dice Windows, y las funciones
//! que las convierten en hechos no tocan el equipo.
//!
//! Privacidad: nombre, modelo, memoria, controlador y bus. Nunca números de serie.

use super::radeon;
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor};
#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

/// Lo que dice Windows de una tarjeta y no cambia mientras está encendida.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Card {
    pub pci_vendor: u32,
    pub pci_device: u32,
    pub name: Option<String>,
    /// Memoria de la propia tarjeta.
    pub own_bytes: u64,
    /// La RAM que puede llegar a usar.
    pub shared_bytes: u64,
    /// De la suya, la que tienen ocupada entre todos los programas.
    pub used_bytes: Option<u64>,
    pub driver_version: Option<String>,
    pub pci_bus: Option<String>,
}

/// Con menos memoria propia que esto, la tarjeta es la del procesador y trabaja con la RAM: las
/// integradas se reservan 512 MB como mucho si no se les cambia.
const MIN_OWN_BYTES: u64 = 1 << 30;

impl Card {
    pub fn vendor(&self) -> GpuVendor {
        match self.pci_vendor {
            0x10de => GpuVendor::Nvidia,
            0x1002 | 0x1022 => GpuVendor::Amd,
            0x8086 => GpuVendor::Intel,
            _ => GpuVendor::Other,
        }
    }

    fn radeon(&self) -> Option<radeon::Radeon> {
        (self.vendor() == GpuVendor::Amd)
            .then(|| radeon::find(self.pci_device))
            .flatten()
    }

    /// ¿Va dentro del procesador y usa la RAM?
    pub fn integrated(&self) -> bool {
        self.radeon().map_or(self.own_bytes < MIN_OWN_BYTES, |r| {
            r.integrated && self.own_bytes < MIN_OWN_BYTES.saturating_mul(16)
        })
    }

    /// Los hechos de esta tarjeta. De una NVIDIA que llega aquí no contesta su controlador
    /// (NVML): se sabe que está, y no lo que hace falta para elegirle un motor.
    pub fn facts(&self, index: u32) -> GpuFacts {
        let vendor = self.vendor();
        let integrated = self.integrated();
        let total = if integrated {
            self.shared_bytes
        } else {
            self.own_bytes
        };
        let free = self
            .used_bytes
            .filter(|_| !integrated)
            .map(|used| total.saturating_sub(used));
        let unknown_reason = if vendor == GpuVendor::Nvidia {
            Some(UiText::new("probe.gpu.windowsNvidia"))
        } else if self.name.is_none() || total == 0 {
            Some(UiText::new("probe.gpu.windowsPartial"))
        } else {
            None
        };
        GpuFacts {
            index,
            vendor,
            name: self.name.clone(),
            memory_kind: if integrated {
                GpuMemoryKind::Unified
            } else {
                GpuMemoryKind::Vram
            },
            memory_total_bytes: (total > 0).then_some(total),
            memory_free_bytes: free.filter(|_| total > 0),
            compute_capability: None,
            architecture: self.radeon().map(|r| r.architecture.to_string()),
            driver_version: self.driver_version.clone(),
            cuda_driver_api: None,
            pci_bus: self.pci_bus.clone(),
            unknown_reason,
        }
    }
}

/// Lo que cambia a cada momento.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pulse {
    pub own_used_bytes: Option<u64>,
    pub shared_used_bytes: Option<u64>,
    /// Décimas de grado. Cero = la tarjeta no la da.
    pub decidegrees: u32,
    /// Lo que lleva trabajado cada parte de la tarjeta (dibujar, calcular, copiar…), en unidades de
    /// 100 ns.
    pub worked: Vec<u64>,
}

/// Uso entre dos momentos: el de la parte que más ha trabajado, como el Administrador de tareas.
/// `elapsed` va en unidades de 100 ns.
pub fn load_percent(before: &Pulse, now: &Pulse, elapsed: u64) -> Option<u32> {
    if elapsed == 0 || before.worked.len() != now.worked.len() {
        return None;
    }
    let busiest = before
        .worked
        .iter()
        .zip(&now.worked)
        .map(|(before, now)| now.saturating_sub(*before))
        .max()?;
    Some((busiest.saturating_mul(100) / elapsed).min(100) as u32)
}

#[cfg(windows)]
pub use windows::Adapters;

#[cfg(windows)]
mod windows {
    use std::mem;

    use windows_sys::Wdk::Graphics::Direct3D::*;
    use windows_sys::Win32::Foundation::LUID;

    use super::{Card, Pulse};

    /// Bits de `D3DKMT_ADAPTERTYPE`: dibuja, es de mentira (sin tarjeta), es una pantalla virtual.
    const RENDERS: u32 = 1;
    const SOFTWARE: u32 = 1 << 2;
    const VIRTUAL_DISPLAY: u32 = 1 << 6;
    /// Sitio de sobra: un equipo con más no es para lo que se hizo ForJalAI.
    const MAX_ADAPTERS: usize = 32;
    /// Topes por si el controlador dice un número imposible.
    const MAX_PARTS: u32 = 64;

    struct Open {
        adapter: u32,
        luid: LUID,
    }

    /// Las tarjetas de verdad de este equipo, abiertas para preguntarles. Se cierran al soltarlas.
    pub struct Adapters(Vec<Open>);

    // SAFETY: los identificadores de `D3DKMT` son del proceso, no de un hilo.
    unsafe impl Send for Adapters {}

    impl Adapters {
        /// `Err` = lo que contesta Windows cuando no puede dar la lista.
        pub fn open() -> Result<Self, i32> {
            let mut found = [D3DKMT_ADAPTERINFO::default(); MAX_ADAPTERS];
            let mut request = D3DKMT_ENUMADAPTERS2 {
                NumAdapters: MAX_ADAPTERS as u32,
                pAdapters: found.as_mut_ptr(),
            };
            // SAFETY: `found` tiene sitio para los que se piden y vive durante la llamada.
            let status = unsafe { D3DKMTEnumAdapters2(&mut request) };
            if status < 0 {
                return Err(status);
            }
            let count = (request.NumAdapters as usize).min(MAX_ADAPTERS);
            // Se guardan todos, para cerrarlos también si no son tarjetas.
            let mut all = Self(
                found[..count]
                    .iter()
                    .map(|info| Open {
                        adapter: info.hAdapter,
                        luid: info.AdapterLuid,
                    })
                    .collect(),
            );
            all.0.retain(|open| {
                let real = open.is_real_card();
                if !real {
                    open.close();
                }
                real
            });
            Ok(all)
        }

        pub fn cards(&self) -> Vec<Card> {
            self.0.iter().map(Open::card).collect()
        }

        /// En el orden de [`cards`](Self::cards).
        pub fn pulses(&self) -> Vec<Pulse> {
            self.0.iter().map(Open::pulse).collect()
        }
    }

    impl Drop for Adapters {
        fn drop(&mut self) {
            self.0.iter().for_each(Open::close);
        }
    }

    impl Open {
        fn close(&self) {
            // SAFETY: lo abrió `Adapters::open` y se cierra una sola vez.
            unsafe {
                D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                    hAdapter: self.adapter,
                })
            };
        }

        /// Una pregunta sobre la tarjeta. `T` tiene que ser el tipo que documenta Windows para
        /// `kind`, y todos son datos sueltos en los que vale cualquier valor.
        fn ask<T: Copy>(&self, kind: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
            // SAFETY: `T` es una estructura de C sin punteros: a cero es válida.
            let mut data: T = unsafe { mem::zeroed() };
            let mut request = D3DKMT_QUERYADAPTERINFO {
                hAdapter: self.adapter,
                Type: kind,
                pPrivateDriverData: (&raw mut data).cast(),
                PrivateDriverDataSize: mem::size_of::<T>() as u32,
            };
            // SAFETY: el tamaño es el de `data`, que vive durante la llamada.
            (unsafe { D3DKMTQueryAdapterInfo(&mut request) } >= 0).then_some(data)
        }

        fn is_real_card(&self) -> bool {
            self.ask::<D3DKMT_ADAPTERTYPE>(KMTQAITYPE_ADAPTERTYPE)
                .is_some_and(|kind| {
                    // SAFETY: los dos lados de la unión son los mismos 32 bits.
                    let bits = unsafe { kind.Anonymous.Value };
                    bits & RENDERS != 0 && bits & (SOFTWARE | VIRTUAL_DISPLAY) == 0
                })
        }

        fn card(&self) -> Card {
            let ids = self
                .ask::<D3DKMT_QUERY_DEVICE_IDS>(KMTQAITYPE_PHYSICALADAPTERDEVICEIDS)
                .unwrap_or_default()
                .DeviceIds;
            let memory = self
                .ask::<D3DKMT_SEGMENTSIZEINFO>(KMTQAITYPE_GETSEGMENTSIZE)
                .unwrap_or_default();
            Card {
                pci_vendor: ids.VendorID,
                pci_device: ids.DeviceID,
                name: self
                    .ask::<D3DKMT_ADAPTERREGISTRYINFO>(KMTQAITYPE_ADAPTERREGISTRYINFO)
                    .and_then(|info| text(&info.AdapterString)),
                own_bytes: memory.DedicatedVideoMemorySize,
                shared_bytes: memory.SharedSystemMemorySize,
                used_bytes: self.memory_in_use().map(|(own, _)| own),
                driver_version: self
                    .ask::<D3DKMT_UMD_DRIVER_VERSION>(KMTQAITYPE_UMD_DRIVER_VERSION)
                    .map(|version| version.DriverVersion as u64)
                    .filter(|version| *version != 0)
                    .map(|version| {
                        let part = |shift: u32| (version >> shift) & 0xffff;
                        format!("{}.{}.{}.{}", part(48), part(32), part(16), part(0))
                    }),
                pci_bus: self
                    .ask::<D3DKMT_ADAPTERADDRESS>(KMTQAITYPE_ADAPTERADDRESS)
                    .map(|at| {
                        format!(
                            "0000:{:02x}:{:02x}.{:x}",
                            at.BusNumber, at.DeviceNumber, at.FunctionNumber
                        )
                    }),
            }
        }

        fn pulse(&self) -> Pulse {
            let used = self.memory_in_use();
            let parts = self.totals().map_or(0, |totals| totals.NodeCount);
            Pulse {
                own_used_bytes: used.map(|(own, _)| own),
                shared_used_bytes: used.map(|(_, shared)| shared),
                decidegrees: self
                    .ask::<D3DKMT_ADAPTER_PERFDATA>(KMTQAITYPE_ADAPTERPERFDATA)
                    .map_or(0, |now| now.Temperature),
                worked: (0..parts.min(MAX_PARTS))
                    .map(|part| {
                        self.statistics(D3DKMT_QUERYSTATISTICS_NODE, part)
                            .map_or(0, |found| {
                                // SAFETY: es la respuesta que corresponde a esa pregunta.
                                let node = unsafe { found.NodeInformation };
                                let sum = node.GlobalInformation.RunningTime
                                    + node.SystemInformation.RunningTime;
                                u64::try_from(sum).unwrap_or(0)
                            })
                    })
                    .collect(),
            }
        }

        fn totals(&self) -> Option<D3DKMT_QUERYSTATISTICS_ADAPTER_INFORMATION> {
            self.statistics(D3DKMT_QUERYSTATISTICS_ADAPTER, 0)
                // SAFETY: es la respuesta que corresponde a esa pregunta.
                .map(|found| unsafe { found.AdapterInformation })
        }

        /// Memoria ocupada entre todos los programas: la de la tarjeta y la RAM que le prestan.
        fn memory_in_use(&self) -> Option<(u64, u64)> {
            let segments = self.totals()?.NbSegments.min(MAX_PARTS);
            let (mut own, mut shared, mut found) = (0u64, 0u64, false);
            for segment in 0..segments {
                let Some(answer) = self.statistics(D3DKMT_QUERYSTATISTICS_SEGMENT, segment) else {
                    continue;
                };
                // SAFETY: es la respuesta que corresponde a esa pregunta.
                let segment = unsafe { answer.SegmentInformation };
                found = true;
                *(if segment.Aperture == 0 {
                    &mut own
                } else {
                    &mut shared
                }) += segment.BytesResident;
            }
            found.then_some((own, shared))
        }

        /// `id` = qué segmento de memoria o qué parte de la tarjeta.
        fn statistics(
            &self,
            kind: D3DKMT_QUERYSTATISTICS_TYPE,
            id: u32,
        ) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
            // SAFETY: estructura de C; a cero es una pregunta válida (proceso nulo = todos).
            let mut request: D3DKMT_QUERYSTATISTICS = unsafe { mem::zeroed() };
            request.Type = kind;
            request.AdapterLuid = self.luid;
            request.Anonymous.QueryNode = D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: id };
            // SAFETY: `request` es válida y Windows escribe en ella la respuesta.
            (unsafe { D3DKMTQueryStatistics(&raw mut request) } >= 0).then_some(request.QueryResult)
        }
    }

    fn text(raw: &[u16]) -> Option<String> {
        let end = raw.iter().position(|unit| *unit == 0).unwrap_or(raw.len());
        let text = String::from_utf16_lossy(&raw[..end]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("probe.gpu.windowsNvidia", &[]),
    UiCode::new("probe.gpu.windowsPartial", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    fn rx_6650_xt() -> Card {
        Card {
            pci_vendor: 0x1002,
            pci_device: 0x73ef,
            name: Some("AMD Radeon RX 6650 XT".into()),
            own_bytes: 8 * GIB,
            shared_bytes: 16 * GIB,
            used_bytes: Some(GIB),
            driver_version: Some("32.0.21045.35002".into()),
            pci_bus: Some("0000:0b:00.0".into()),
        }
    }

    #[test]
    fn una_radeon_da_su_memoria_y_su_arquitectura() {
        let facts = rx_6650_xt().facts(0);
        assert_eq!(facts.vendor, GpuVendor::Amd);
        assert_eq!(facts.architecture.as_deref(), Some("gfx1032"));
        assert_eq!(facts.memory_kind, GpuMemoryKind::Vram);
        assert_eq!(facts.memory_total_bytes, Some(8 * GIB));
        assert_eq!(facts.memory_free_bytes, Some(7 * GIB));
        // CUDA no va con ella: no es algo que falte.
        assert_eq!(facts.unknown_reason, None);
        assert_eq!(facts.compute_capability, None);
    }

    #[test]
    fn la_del_procesador_no_tiene_memoria_suya() {
        let raphael = Card {
            pci_device: 0x164e,
            own_bytes: GIB / 2,
            ..rx_6650_xt()
        };
        let intel = Card {
            pci_vendor: 0x8086,
            pci_device: 0x4680,
            own_bytes: 128 << 20,
            ..rx_6650_xt()
        };
        for card in [raphael, intel] {
            let facts = card.facts(1);
            assert_eq!(facts.memory_kind, GpuMemoryKind::Unified);
            assert_eq!(facts.memory_total_bytes, Some(16 * GIB));
            // Lo que le quede libre es RAM: no se cuenta como memoria de tarjeta.
            assert_eq!(facts.memory_free_bytes, None);
        }
        // Strix Halo con 96 GB apartados para ella trabaja como una tarjeta.
        let halo = Card {
            pci_device: 0x1586,
            own_bytes: 96 * GIB,
            ..rx_6650_xt()
        };
        assert!(!halo.integrated());
        // Una Intel Arc de 16 GB también lo es.
        let arc = Card {
            pci_vendor: 0x8086,
            pci_device: 0x56a0,
            own_bytes: 16 * GIB,
            ..rx_6650_xt()
        };
        assert!(!arc.integrated());
        assert_eq!(arc.facts(0).architecture, None);
    }

    #[test]
    fn lo_que_no_se_sabe_se_dice() {
        // Una Radeon que no está en la lista: es una tarjeta, sin arquitectura.
        let newer = Card {
            pci_device: 0x7fff,
            ..rx_6650_xt()
        };
        assert_eq!(newer.facts(0).architecture, None);
        assert_eq!(newer.facts(0).memory_kind, GpuMemoryKind::Vram);
        // Sin nombre o sin memoria, con su motivo.
        let nameless = Card {
            name: None,
            ..rx_6650_xt()
        };
        assert!(nameless.facts(0).unknown_reason.is_some());
        // Sin saber lo ocupado no se dice que esté libre.
        let unread = Card {
            used_bytes: None,
            ..rx_6650_xt()
        };
        assert_eq!(unread.facts(0).memory_free_bytes, None);
        // Una NVIDIA que llega por aquí es la que no contesta a NVML.
        let nvidia = Card {
            pci_vendor: 0x10de,
            pci_device: 0x2503,
            ..rx_6650_xt()
        };
        let facts = nvidia.facts(0);
        assert_eq!(facts.vendor, GpuVendor::Nvidia);
        assert_eq!(facts.architecture, None);
        assert!(facts.unknown_reason.is_some());
    }

    #[test]
    fn el_uso_es_el_de_la_parte_que_mas_trabaja() {
        let at = |worked: &[u64]| Pulse {
            worked: worked.to_vec(),
            ..Pulse::default()
        };
        let second = 10_000_000;
        assert_eq!(
            load_percent(&at(&[0, 5, 0]), &at(&[1_000_000, 7_500_005, 0]), second),
            Some(75)
        );
        // Nunca pasa de cien, ni sale negativo si el controlador se reinicia.
        assert_eq!(
            load_percent(&at(&[0]), &at(&[99 * second]), second),
            Some(100)
        );
        assert_eq!(load_percent(&at(&[50]), &at(&[0]), second), Some(0));
        // Sin tiempo entre las dos, o si no son comparables, no se sabe.
        assert_eq!(load_percent(&at(&[0]), &at(&[1]), 0), None);
        assert_eq!(load_percent(&at(&[0]), &at(&[1, 2]), second), None);
        assert_eq!(load_percent(&at(&[]), &at(&[]), second), None);
    }

    /// Lee las tarjetas de este equipo. A mano:
    /// `cargo test --lib system::adapters -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore = "lee las tarjetas del equipo que ejecuta las pruebas"]
    fn las_tarjetas_de_este_equipo() {
        let open = std::time::Instant::now();
        let adapters = Adapters::open().expect("Windows da la lista");
        for (index, card) in (0u32..).zip(adapters.cards()) {
            println!("{card:#x?}\n{:#?}", card.facts(index));
        }
        let before = adapters.pulses();
        println!("abrir y leer: {:?}", open.elapsed());
        let at = std::time::Instant::now();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let now = adapters.pulses();
        let elapsed = (at.elapsed().as_nanos() / 100) as u64;
        for (before, now) in before.iter().zip(&now) {
            println!("{now:?}\nuso: {:?} %", load_percent(before, now, elapsed));
        }
    }
}
