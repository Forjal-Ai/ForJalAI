//! En qué equipos ha estado ForJalAI (T11).
//!
//! Lo que tardó cada modelo se guarda con sus respuestas y decide qué se recomienda. Con el disco en
//! otro ordenador, o con otra tarjeta, esas cifras son de una máquina que ya no está: se dirían
//! «medidas en este equipo» sin serlo.
//!
//! Aquí se apunta desde cuándo está cada procesador con cada tarjeta, en
//! `<datos de la app>/machines.json`. No se borra ninguna cifra: si el disco vuelve, las suyas vuelven
//! a contar. La primera vez no hay nada apuntado, y se toma por el equipo de siempre salvo que el
//! motor instalado sea para otra tarjeta ([`super::card_fit`]).

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::Manager;

use super::system_facts::{GpuMemoryKind, SystemFacts};

pub const FILE_NAME: &str = "machines.json";
const SCHEMA_VERSION: u32 = 1;
/// Cambios que se recuerdan como mucho; de los más antiguos se olvida cuál era el equipo.
const MAX_STAYS: usize = 32;
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// Un equipo y desde cuándo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stay {
    cpu: String,
    /// Nombre y memoria de cada tarjeta, en orden.
    cards: Vec<String>,
    since_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LogFile {
    schema_version: u32,
    /// Del más antiguo al de ahora.
    stays: Vec<Stay>,
}

/// Qué se midió en el equipo de ahora.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MeasuredHere {
    stays: Vec<Stay>,
}

impl MeasuredHere {
    /// En este equipo desde entonces; antes, en otro.
    #[cfg(test)]
    pub fn since(at_ms: i64) -> Self {
        let stay = |cpu: &str, since_ms| Stay {
            cpu: cpu.to_string(),
            cards: Vec::new(),
            since_ms,
        };
        Self {
            stays: vec![stay("otro", 0), stay("este", at_ms)],
        }
    }

    pub fn includes(&self, at_ms: i64) -> bool {
        let Some(now) = self.stays.last() else {
            return true;
        };
        self.stays
            .iter()
            .rev()
            .find(|stay| stay.since_ms <= at_ms)
            .is_some_and(|stay| stay.cpu == now.cpu && stay.cards == now.cards)
    }
}

pub struct MachineLog {
    path: PathBuf,
    lock: Mutex<()>,
}

/// El equipo de ahora: su procesador y sus tarjetas. `None` = no se ha podido ver entero: mejor
/// no apuntar nada que inventar un cambio.
pub(crate) fn machine_of(facts: &SystemFacts) -> Option<(String, Vec<String>)> {
    if !facts.nvidia_detection_conclusive {
        return None;
    }
    let mut cards: Vec<String> = facts
        .gpus
        .iter()
        .filter(|gpu| gpu.memory_kind == GpuMemoryKind::Vram)
        .map(|gpu| {
            let gib = gpu.memory_total_bytes? as f64 / (1u64 << 30) as f64;
            Some(format!("{} {gib:.0} GB", gpu.name.as_deref()?.trim()))
        })
        .collect::<Option<_>>()?;
    cards.sort();
    Some((facts.cpu_model.as_deref()?.trim().to_string(), cards))
}

impl MachineLog {
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::new(()),
        }
    }

    /// Lo apuntado. Uno dañado no vale: no es nada del usuario, y se empieza otra vez.
    fn read(&self) -> Option<Vec<Stay>> {
        let meta = std::fs::metadata(&self.path).ok()?;
        if meta.len() > MAX_FILE_BYTES {
            return None;
        }
        let file: LogFile = serde_json::from_slice(&std::fs::read(&self.path).ok()?).ok()?;
        (file.schema_version == SCHEMA_VERSION).then_some(file.stays)
    }

    /// De una vez, para que nunca quede a medias. Si no se puede, se vuelve a intentar la próxima.
    fn write(&self, stays: &[Stay]) -> Option<()> {
        let bytes = serde_json::to_vec_pretty(&LogFile {
            schema_version: SCHEMA_VERSION,
            stays: stays.to_vec(),
        })
        .ok()?;
        std::fs::create_dir_all(self.path.parent()?).ok()?;
        let temp = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temp, bytes)
            .and_then(|()| std::fs::rename(&temp, &self.path))
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&temp);
            })
            .ok()
    }

    /// Apunta el equipo de ahora, si no es el último, y dice qué es suyo. `moved` solo se pregunta
    /// cuando aún no hay nada apuntado: ¿hay señales de que el disco viene de otro?
    pub fn visit(
        &self,
        facts: &SystemFacts,
        now_ms: i64,
        moved: impl FnOnce() -> bool,
    ) -> MeasuredHere {
        let _guard = self
            .lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut stays = self.read().unwrap_or_default();
        let Some((cpu, cards)) = machine_of(facts) else {
            return MeasuredHere { stays };
        };
        let same = |stay: &Stay| stay.cpu == cpu && stay.cards == cards;
        if !stays.last().is_some_and(same) {
            let since_ms = if stays.is_empty() && !moved() {
                0
            } else {
                now_ms
            };
            stays.push(Stay {
                cpu,
                cards,
                since_ms,
            });
            let extra = stays.len().saturating_sub(MAX_STAYS);
            stays.drain(..extra);
            let _ = self.write(&stays);
        }
        MeasuredHere { stays }
    }
}

/// [`MachineLog::visit`] con lo que hay ahora. Bloqueante (disco).
pub(crate) fn measured_here(app: &tauri::AppHandle, facts: &SystemFacts) -> MeasuredHere {
    let Some(log) = app.try_state::<MachineLog>() else {
        return MeasuredHere::default();
    };
    let now = i64::try_from(super::basalt::now_ms()).unwrap_or(i64::MAX);
    log.visit(facts, now, || {
        super::card_fit::engines_for_another_card(app, facts)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::system_facts::{GpuFacts, GpuVendor, current};

    const GB: u64 = 1 << 30;

    fn card(name: &str, gib: u64) -> GpuFacts {
        GpuFacts {
            index: 0,
            vendor: GpuVendor::Amd,
            name: Some(name.to_string()),
            memory_kind: GpuMemoryKind::Vram,
            memory_total_bytes: Some(gib * GB),
            memory_free_bytes: None,
            compute_capability: None,
            architecture: None,
            driver_version: None,
            cuda_driver_api: None,
            pci_bus: None,
            unknown_reason: None,
        }
    }

    fn machine(cpu: &str, gpus: Vec<GpuFacts>) -> SystemFacts {
        SystemFacts {
            cpu_model: Some(cpu.to_string()),
            gpus,
            nvidia_detection_conclusive: true,
            ..current()
        }
    }

    fn with_log(name: &str, test: impl FnOnce(&MachineLog)) {
        let folder =
            std::env::temp_dir().join(format!("forjal-equipos-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        test(&MachineLog::new(folder.join(FILE_NAME)));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn lo_medido_en_otro_equipo_no_cuenta_y_vuelve_a_contar_si_se_vuelve() {
        with_log("ida-y-vuelta", |log| {
            let old = machine("i7", vec![card("RTX 3060", 12)]);
            let new = machine("Ryzen", vec![card("RX 6650 XT", 8)]);
            // El de siempre: vale todo lo anterior.
            let here = log.visit(&old, 1_000, || false);
            assert!(here.includes(5) && here.includes(2_000));
            // En el otro, solo desde que se llega.
            let here = log.visit(&new, 3_000, || unreachable!("ya hay algo apuntado"));
            assert!(!here.includes(2_999) && here.includes(3_000));
            // Abrirlo otra vez en el mismo no cambia nada.
            assert_eq!(log.visit(&new, 4_000, || unreachable!()), here);
            // De vuelta, lo suyo vuelve a contar, y lo del otro no.
            let here = log.visit(&old, 5_000, || unreachable!());
            assert!(here.includes(2_999) && !here.includes(3_500) && here.includes(5_000));
        });
    }

    #[test]
    fn la_primera_vez_se_mira_si_el_disco_viene_de_otro() {
        with_log("viene-de-otro", |log| {
            let here = log.visit(&machine("Ryzen", vec![card("RX", 8)]), 3_000, || true);
            assert!(!here.includes(2_999) && here.includes(3_000));
        });
    }

    #[test]
    fn cambiar_de_tarjeta_es_cambiar_de_equipo_y_el_orden_da_igual() {
        with_log("tarjetas", |log| {
            let two = |a, b| machine("i7", vec![a, b]);
            let first = log.visit(&two(card("A", 8), card("B", 8)), 10, || false);
            assert_eq!(
                log.visit(&two(card("B", 8), card("A", 8)), 20, || unreachable!()),
                first
            );
            // El mismo nombre con otra memoria es otra tarjeta.
            let here = log.visit(&two(card("A", 16), card("B", 8)), 30, || unreachable!());
            assert!(!here.includes(20) && here.includes(30));
            // La del procesador no cuenta: usa la memoria del equipo.
            let mut shared = card("Radeon Graphics", 1);
            shared.memory_kind = GpuMemoryKind::Unified;
            let mut same = two(card("A", 16), card("B", 8));
            same.gpus.push(shared);
            assert_eq!(log.visit(&same, 40, || unreachable!()), here);
        });
    }

    #[test]
    fn si_no_se_ve_el_equipo_entero_no_se_apunta_un_cambio() {
        with_log("a-medias", |log| {
            let whole = machine("i7", vec![card("A", 8)]);
            let here = log.visit(&whole, 10, || false);
            let mut unsure = machine("i7", Vec::new());
            unsure.nvidia_detection_conclusive = false;
            let mut nameless = machine("i7", vec![card("A", 8)]);
            nameless.gpus[0].name = None;
            let mut no_cpu = whole.clone();
            no_cpu.cpu_model = None;
            for facts in [unsure, nameless, no_cpu] {
                assert_eq!(log.visit(&facts, 20, || unreachable!()), here);
            }
            // Y sin nada apuntado, vale todo.
            assert!(MeasuredHere::default().includes(0));
        });
    }

    #[test]
    fn un_archivo_danado_se_empieza_otra_vez_y_no_crece_sin_fin() {
        with_log("danado", |log| {
            std::fs::create_dir_all(log.path.parent().unwrap()).unwrap();
            std::fs::write(&log.path, "{").unwrap();
            assert!(
                log.visit(&machine("i7", Vec::new()), 10, || false)
                    .includes(1)
            );
            for at in 0..100 {
                log.visit(&machine(&format!("cpu {at}"), Vec::new()), 20 + at, || true);
            }
            let stays = log.read().expect("se lee");
            assert_eq!(stays.len(), MAX_STAYS);
            assert_eq!(stays.last().unwrap().cpu, "cpu 99");
            // Ni deja temporales.
            let left = std::fs::read_dir(log.path.parent().unwrap())
                .unwrap()
                .count();
            assert_eq!(left, 1);
        });
    }
}
