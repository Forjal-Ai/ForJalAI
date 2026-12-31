//! Los motores que Strata tiene bajados (T11).
//!
//! Strata son dos cosas: el programa, que es lo que instala ForJalAI, y el motor de cada forma de
//! modelo para la tarjeta del equipo, que baja él a su carpeta de datos (`strata update`). Con el
//! disco en otro ordenador se queda con el de la tarjeta anterior y no arranca nada: «is a cuda
//! engine, this PC needs hip».
//!
//! Aquí se mira cuáles hay, leyendo la ficha que acompaña a cada uno. Sin red y sin ejecutar nada.

use std::path::Path;

use serde::Deserialize;

use super::manifest::Vendor;
use super::requirements::{RequirementStatus, evaluate_card};
use super::system_facts::{GpuMemoryKind, GpuVendor, SystemFacts};

/// La ficha de un motor (`engine-component.json`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StrataEngine {
    /// Forma de modelo para la que es (`strata-engine`, `strata-inkling`…).
    pub id: String,
    /// `cuda`, `hip`, `sycl`…
    pub backend: String,
    /// Tarjetas para las que lleva código.
    #[serde(default)]
    pub archs: Vec<String>,
}

/// Lo que hay es para otra tarjeta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingEngine {
    pub made_for: Vendor,
    /// El que hace falta, como lo llama Strata (`strata update --backend`).
    pub backend: &'static str,
}

const CARD_FILE: &str = "engine-component.json";
/// Las fichas pesan unos pocos KB.
const MAX_CARD_BYTES: u64 = 1024 * 1024;

fn subfolders(folder: &Path) -> impl Iterator<Item = std::path::PathBuf> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        // Los que empiezan por punto son descargas a medias.
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
}

fn read_card(folder: &Path) -> Option<StrataEngine> {
    let file = folder.join(CARD_FILE);
    if std::fs::metadata(&file).ok()?.len() > MAX_CARD_BYTES {
        return None;
    }
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Los motores que hay: el principal en `engine` y los de cada forma en `shapes/<forma>/engine`.
pub fn downloaded(components: &Path) -> Vec<StrataEngine> {
    std::iter::once(components.to_path_buf())
        .chain(subfolders(&components.join("shapes")))
        .flat_map(|place| subfolders(&place.join("engine")).collect::<Vec<_>>())
        .filter_map(|folder| read_card(&folder))
        .collect()
}

/// El motor que usaría Strata aquí: el de NVIDIA si hay una, y si no el de la AMD. `None` = no se
/// sabe.
fn needed(facts: &SystemFacts) -> Option<(&'static str, Option<&str>)> {
    let mut cards = facts
        .gpus
        .iter()
        .filter(|gpu| gpu.memory_kind == GpuMemoryKind::Vram);
    if cards.clone().any(|gpu| gpu.vendor == GpuVendor::Nvidia) {
        return Some(("cuda", None));
    }
    if !facts.nvidia_detection_conclusive {
        return None;
    }
    cards
        .find_map(|gpu| {
            gpu.architecture
                .as_deref()
                .filter(|_| gpu.vendor == GpuVendor::Amd)
        })
        .map(|architecture| ("hip", Some(architecture)))
}

/// ¿Le falta a alguna forma de modelo el motor de esta tarjeta? `only` = mirar solo esa. Lo que
/// nunca se ha bajado no falta: eso es «Preparar».
pub fn missing(
    engines: &[StrataEngine],
    only: Option<&str>,
    facts: &SystemFacts,
) -> Option<MissingEngine> {
    let (backend, architecture) = needed(facts)?;
    let suits = |engine: &StrataEngine| {
        engine.backend == backend
            && architecture.is_none_or(|wanted| {
                engine
                    .archs
                    .iter()
                    .any(|arch| arch.split(':').next().unwrap_or(arch) == wanted)
            })
    };
    let other = engines.iter().find(|engine| {
        only.is_none_or(|id| id == engine.id)
            && !engines.iter().any(|one| one.id == engine.id && suits(one))
    })?;
    let made_for = match other.backend.as_str() {
        "cuda" => Vendor::Nvidia,
        "hip" => Vendor::Amd,
        "sycl" => Vendor::Intel,
        // El del procesador, o uno que no se conoce: no se afirma nada.
        _ => return None,
    };
    Some(MissingEngine { made_for, backend })
}

/// [`missing`] en este equipo. `None` también si Strata no tiene motor para esta tarjeta: no hay
/// nada que bajar.
pub fn missing_here(only: Option<&str>, facts: &SystemFacts) -> Option<MissingEngine> {
    let manifest = super::manifest::load_builtin(super::strata::ENGINE_ID).ok()??;
    let package = super::guided::platform_package(&manifest)?;
    if evaluate_card(package, facts)?.0 != RequirementStatus::Met {
        return None;
    }
    missing(
        &downloaded(&super::strata_models::components_folder()?),
        only,
        facts,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::system_facts::{GpuFacts, current};

    fn card(vendor: GpuVendor, architecture: Option<&str>) -> GpuFacts {
        GpuFacts {
            index: 0,
            vendor,
            name: None,
            memory_kind: GpuMemoryKind::Vram,
            memory_total_bytes: Some(8 << 30),
            memory_free_bytes: Some(7 << 30),
            compute_capability: None,
            architecture: architecture.map(str::to_string),
            driver_version: None,
            cuda_driver_api: None,
            pci_bus: None,
            unknown_reason: None,
        }
    }

    fn machine(gpus: Vec<GpuFacts>) -> SystemFacts {
        SystemFacts {
            gpus,
            nvidia_detection_conclusive: true,
            ..current()
        }
    }

    fn engine(id: &str, backend: &str, archs: &[&str]) -> StrataEngine {
        StrataEngine {
            id: id.to_string(),
            backend: backend.to_string(),
            archs: archs.iter().map(|arch| arch.to_string()).collect(),
        }
    }

    #[test]
    fn el_disco_de_un_equipo_con_nvidia_en_uno_con_radeon() {
        let radeon = machine(vec![card(GpuVendor::Amd, Some("gfx1032"))]);
        let geforce = machine(vec![card(GpuVendor::Nvidia, None)]);
        let cuda = engine("strata-inkling", "cuda", &["sm_86"]);
        let hip = engine("strata-inkling", "hip", &["gfx1030", "gfx1032:xnack-"]);
        let missing_hip = Some(MissingEngine {
            made_for: Vendor::Nvidia,
            backend: "hip",
        });
        assert_eq!(missing(&[cuda.clone()], None, &radeon), missing_hip);
        assert_eq!(missing(&[cuda.clone()], None, &geforce), None);
        // Con los dos, cada uno en su sitio.
        let both = [cuda.clone(), hip.clone()];
        assert_eq!(missing(&both, None, &radeon), None);
        assert_eq!(missing(&both, None, &geforce), None);
        // Y de vuelta.
        assert_eq!(
            missing(&[hip.clone()], None, &geforce),
            Some(MissingEngine {
                made_for: Vendor::Amd,
                backend: "cuda",
            })
        );
        // El de otra familia de Radeon tampoco vale.
        let rdna3 = engine("strata-inkling", "hip", &["gfx1100", "gfx1101"]);
        assert_eq!(
            missing(&[rdna3], None, &radeon).map(|found| found.made_for),
            Some(Vendor::Amd)
        );
    }

    #[test]
    fn cada_forma_de_modelo_lleva_su_motor() {
        let radeon = machine(vec![card(GpuVendor::Amd, Some("gfx1032"))]);
        let engines = [
            engine("strata-inkling", "hip", &["gfx1032"]),
            engine("strata-engine", "cuda", &["sm_86"]),
        ];
        assert!(missing(&engines, None, &radeon).is_some());
        assert!(missing(&engines, Some("strata-engine"), &radeon).is_some());
        assert_eq!(missing(&engines, Some("strata-inkling"), &radeon), None);
        // Uno que nunca se ha bajado no «falta».
        assert_eq!(missing(&engines, Some("strata-hy4"), &radeon), None);
        assert_eq!(missing(&[], None, &radeon), None);
    }

    #[test]
    fn sin_saber_que_tarjeta_hay_no_se_dice_nada() {
        let engines = [engine("strata-inkling", "cuda", &["sm_86"])];
        assert_eq!(missing(&engines, None, &machine(Vec::new())), None);
        // Una Radeon que no está en la lista, o la del procesador.
        let unknown = machine(vec![card(GpuVendor::Amd, None)]);
        assert_eq!(missing(&engines, None, &unknown), None);
        let mut shared = card(GpuVendor::Amd, Some("gfx1036"));
        shared.memory_kind = GpuMemoryKind::Unified;
        assert_eq!(missing(&engines, None, &machine(vec![shared])), None);
        // Puede haber una NVIDIA que no ha contestado.
        let mut unsure = machine(vec![card(GpuVendor::Amd, Some("gfx1032"))]);
        unsure.nvidia_detection_conclusive = false;
        assert_eq!(missing(&engines, None, &unsure), None);
        // Un motor que no se conoce.
        let radeon = machine(vec![card(GpuVendor::Amd, Some("gfx1032"))]);
        let odd = [engine("strata-inkling", "otro", &[])];
        assert_eq!(missing(&odd, None, &radeon), None);
    }

    #[test]
    fn lee_las_fichas_de_su_carpeta_y_se_salta_lo_que_no_lo_es() {
        let root = std::env::temp_dir().join(format!("forjal-motores-{}", std::process::id()));
        let put = |folder: &str, text: &str| {
            let folder = root.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(CARD_FILE), text).unwrap();
        };
        // Con más campos de los que se leen, como las de verdad.
        put(
            "engine/0.1.84-windows-x86_64-cuda-cuda13",
            r#"{"schema_version":2,"id":"strata-engine","backend":"cuda","archs":["sm_86"],"files":[]}"#,
        );
        put(
            "shapes/inkling2/engine/0.1.83-windows-x86_64-hip-rdna2",
            r#"{"id":"strata-inkling","backend":"hip","archs":["gfx1032"]}"#,
        );
        put(
            "shapes/inkling2/engine/.a-medias",
            r#"{"id":"x","backend":"hip"}"#,
        );
        put("shapes/inkling2/engine/rota", "{");
        std::fs::create_dir_all(root.join("shapes/hy4/engine/vacía")).unwrap();
        let found = downloaded(&root);
        let nothing = downloaded(&root.join("no-existe"));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            found,
            vec![
                engine("strata-engine", "cuda", &["sm_86"]),
                engine("strata-inkling", "hip", &["gfx1032"]),
            ]
        );
        assert_eq!(nothing, Vec::new());
    }
}
