//! ¿Aprovecha el motor instalado la tarjeta de este equipo? (T11, fase 2)
//!
//! Un llama.cpp hecho para otra tarjeta arranca igual y trabaja con el procesador, sin decirlo. Pasa
//! al poner el disco en otro ordenador o al cambiar de tarjeta. Aquí se mira con lo que ya hay en el
//! equipo: qué paquete se instaló (su recibo), para qué es (el manifiesto) y qué tarjeta hay. Sin
//! red y sin ejecutar nada.
//!
//! El cambio lo hace el instalador en la misma carpeta (`replace` en [`super::install`]), así que
//! los perfiles siguen valiendo.
//!
//! Strata es distinto: su programa vale para todas, y lo que puede faltar es el motor que baja aparte
//! ([`super::strata_engines`]). Lo pone «Preparar».

use serde::Serialize;
use tauri::State;

use super::catalog::{CatalogCache, CatalogRelease};
use super::install::{StoredReceipt, app_installation_root, scan_receipts};
use super::manifest::{EngineManifest, ManifestPackage, Vendor, glob_matches, load_builtin};
use super::requirements::{RequirementStatus, companion_assets, evaluate_card};
use super::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, SystemFacts};
use super::{strata, strata_engines};
use crate::system::cache::SystemFactsCache;
use crate::ui_text::UiText;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CardProblem {
    /// El motor es para otra tarjeta: trabaja con el procesador.
    Unused,
    /// La usa, pero hay un paquete hecho para ella.
    Slower,
    /// Le falta la parte que es para esta tarjeta, y sin ella no arranca (Strata).
    Missing,
}

/// Un motor instalado que tiene otro paquete mejor para este equipo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardFitDto {
    pub engine_id: String,
    pub version: String,
    pub installation_id: String,
    pub problem: CardProblem,
    /// La tarjeta de este equipo. `None` = no dice su nombre.
    pub card: Option<String>,
    /// Para qué tarjetas es el paquete instalado. `None` = para ninguna en concreto.
    pub made_for: Option<Vendor>,
    /// Lo que se descarga para cambiarlo. `None` = aún no se ha consultado el catálogo.
    pub download_bytes: Option<u64>,
}

fn verdict(package: &ManifestPackage, facts: &SystemFacts) -> Option<RequirementStatus> {
    evaluate_card(package, facts).map(|(status, _)| status)
}

fn fit_of(
    receipt: &StoredReceipt,
    manifest: &EngineManifest,
    releases: &[CatalogRelease],
    facts: &SystemFacts,
) -> Option<CardFitDto> {
    let cards = own_memory(facts);
    // Sin una tarjeta de verdad no hay nada que aprovechar.
    cards.first()?;
    let at = manifest
        .packages
        .iter()
        .position(|package| glob_matches(&package.name_pattern, &receipt.asset_name))?;
    let own = &manifest.packages[at];
    // El primero que vale es el mejor: el manifiesto los declara en ese orden.
    let best_at = manifest.packages.iter().position(|package| {
        (package.os, package.arch) == (own.os, own.arch)
            && matches!(verdict(package, facts), None | Some(RequirementStatus::Met))
    })?;
    let problem = if verdict(own, facts) == Some(RequirementStatus::NotMet) {
        CardProblem::Unused
    } else if best_at < at {
        CardProblem::Slower
    } else {
        return None;
    };
    let best = &manifest.packages[best_at];
    let vendor = best
        .accelerator
        .as_ref()
        .map(|accelerator| accelerator.vendor);
    let architectures: Vec<String> = cards
        .iter()
        .filter_map(|card| card.architecture.clone())
        .collect();
    Some(CardFitDto {
        engine_id: receipt.engine_id.clone(),
        version: receipt.version.clone(),
        installation_id: receipt.installation_id.clone(),
        problem,
        card: card_name(&cards, vendor),
        made_for: own
            .accelerator
            .as_ref()
            .map(|accelerator| accelerator.vendor),
        download_bytes: releases
            .iter()
            .find(|release| release.version.as_deref() == Some(&receipt.version))
            .and_then(|release| download_bytes(best, release, &architectures)),
    })
}

/// Las tarjetas con memoria propia.
fn own_memory(facts: &SystemFacts) -> Vec<&GpuFacts> {
    facts
        .gpus
        .iter()
        .filter(|gpu| gpu.memory_kind == GpuMemoryKind::Vram)
        .collect()
}

/// El nombre de la que es de ese fabricante, o de la primera.
fn card_name(cards: &[&GpuFacts], vendor: Option<Vendor>) -> Option<String> {
    let vendor = match vendor {
        Some(Vendor::Nvidia) => Some(GpuVendor::Nvidia),
        Some(Vendor::Amd) => Some(GpuVendor::Amd),
        _ => None,
    };
    cards
        .iter()
        .find(|card| Some(card.vendor) == vendor)
        .or(cards.first())?
        .name
        .clone()
}

/// A Strata le falta el motor de esta tarjeta.
fn strata_fit(
    receipt: &StoredReceipt,
    missing: strata_engines::MissingEngine,
    facts: &SystemFacts,
) -> CardFitDto {
    let vendor = if missing.backend == "hip" {
        Vendor::Amd
    } else {
        Vendor::Nvidia
    };
    CardFitDto {
        engine_id: receipt.engine_id.clone(),
        version: receipt.version.clone(),
        installation_id: receipt.installation_id.clone(),
        problem: CardProblem::Missing,
        card: card_name(&own_memory(facts), Some(vendor)),
        made_for: Some(missing.made_for),
        // Lo dice Strata al bajarlo.
        download_bytes: None,
    }
}

/// Lo que se baja con ese paquete: él, sus compañeros y sus bibliotecas.
fn download_bytes(
    package: &ManifestPackage,
    release: &CatalogRelease,
    architectures: &[String],
) -> Option<u64> {
    let main = release
        .assets
        .iter()
        .find(|asset| glob_matches(&package.name_pattern, &asset.name))?;
    let companions = companion_assets(package, release).ok()?;
    let published = std::iter::once(main)
        .chain(companions)
        .map(|asset| asset.size_bytes)
        .sum::<Option<u64>>()?;
    let libraries = package.libraries_for(architectures);
    Some(
        published
            + libraries
                .iter()
                .map(|library| library.size_bytes)
                .sum::<u64>(),
    )
}

/// Los motores que hay y no son los mejores para la tarjeta de ahora.
fn fits(
    receipts: &[StoredReceipt],
    missing: Option<strata_engines::MissingEngine>,
    facts: &SystemFacts,
    releases: impl Fn(&str) -> Vec<CatalogRelease>,
) -> Vec<CardFitDto> {
    receipts
        .iter()
        .filter_map(|receipt| {
            if receipt.engine_id == strata::ENGINE_ID {
                return missing.map(|missing| strata_fit(receipt, missing, facts));
            }
            let manifest = load_builtin(&receipt.engine_id).ok()??;
            fit_of(receipt, &manifest, &releases(&receipt.engine_id), facts)
        })
        .collect()
}

/// ¿Hay algún motor hecho para otra tarjeta? Es señal de que el disco viene de otro equipo.
/// Bloqueante (disco).
pub(crate) fn engines_for_another_card(app: &tauri::AppHandle, facts: &SystemFacts) -> bool {
    app_installation_root(app).is_some_and(|root| {
        let receipts = scan_receipts(&root).receipts;
        let missing = strata_engines::missing_here(None, facts);
        fits(&receipts, missing, facts, |_| Vec::new())
            .iter()
            .any(|fit| fit.problem != CardProblem::Slower)
    })
}

/// Los motores instalados por ForJalAI que no aprovechan la tarjeta de este equipo. Solo lectura.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_card_fit(
    app: tauri::AppHandle,
    cache: State<'_, CatalogCache>,
    facts_cache: State<'_, SystemFactsCache>,
) -> Result<Vec<CardFitDto>, UiText> {
    let facts = crate::system::ipc::resolve_system_facts(&app, &facts_cache, false)
        .await?
        .facts;
    let Some(root) = app_installation_root(&app) else {
        return Ok(Vec::new());
    };
    let probed = facts.clone();
    let (receipts, missing) = tauri::async_runtime::spawn_blocking(move || {
        // Antes de que nadie cambie el motor: después ya no se notaría que el disco es de otro
        // equipo.
        super::machine_log::measured_here(&app, &probed);
        let receipts = scan_receipts(&root).receipts;
        (receipts, strata_engines::missing_here(None, &probed))
    })
    .await
    .map_err(|error| UiText::literal(error.to_string()))?;
    Ok(fits(&receipts, missing, &facts, |engine_id| {
        cache.cached_releases(engine_id)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::system_facts::current;

    fn card(vendor: GpuVendor, architecture: Option<&str>) -> GpuFacts {
        GpuFacts {
            index: 0,
            vendor,
            name: Some(format!("{vendor:?}")),
            memory_kind: GpuMemoryKind::Vram,
            memory_total_bytes: Some(8 << 30),
            memory_free_bytes: Some(7 << 30),
            compute_capability: (vendor == GpuVendor::Nvidia).then(|| "8.6".to_string()),
            architecture: architecture.map(str::to_string),
            driver_version: None,
            cuda_driver_api: (vendor == GpuVendor::Nvidia).then_some(13),
            pci_bus: None,
            unknown_reason: None,
        }
    }

    fn receipt(package: &str) -> StoredReceipt {
        StoredReceipt {
            schema_version: 1,
            engine_id: "llama-cpp".into(),
            version: "1.2.0".into(),
            installation_id: "app-llama-cpp-1".into(),
            install_dir: "C:\\motores\\llama-cpp\\1.2.0".into(),
            entrypoint: "llama-server.exe".into(),
            source_owner: "ggml-org".into(),
            source_repo: "llama.cpp".into(),
            release_id: 1,
            release_tag: "b13368".into(),
            asset_id: 1,
            asset_name: format!("llama-b13368-bin-win-{package}-x64.zip"),
            digest: "sha256:0".into(),
            size_bytes: 1,
            companions: Vec::new(),
            installed_at_ms: 1,
        }
    }

    fn fit(package: &str, gpus: Vec<GpuFacts>) -> Option<CardFitDto> {
        let manifest = load_builtin("llama-cpp").unwrap().unwrap();
        let facts = SystemFacts {
            gpus,
            nvidia_detection_conclusive: true,
            ..current()
        };
        fit_of(&receipt(package), &manifest, &[], &facts)
    }

    #[test]
    fn el_disco_de_un_equipo_con_nvidia_en_uno_con_radeon() {
        let radeon = || vec![card(GpuVendor::Amd, Some("gfx1032"))];
        let found = fit("cuda-13.5", radeon()).expect("no la usa");
        assert_eq!(found.problem, CardProblem::Unused);
        assert_eq!(found.made_for, Some(Vendor::Nvidia));
        assert_eq!(found.card.as_deref(), Some("Amd"));
        assert_eq!(found.download_bytes, None);
        // Y de vuelta.
        let geforce = || vec![card(GpuVendor::Nvidia, None)];
        let found = fit("rocm-10.0", geforce()).expect("no la usa");
        assert_eq!(
            (found.problem, found.made_for),
            (CardProblem::Unused, Some(Vendor::Amd))
        );
        // Con el que toca no hay nada que decir.
        assert_eq!(fit("rocm-10.0", radeon()), None);
        assert_eq!(fit("cuda-13.5", geforce()), None);
    }

    #[test]
    fn el_que_vale_para_todas_va_mas_despacio_que_el_suyo() {
        let found = fit("vulkan", vec![card(GpuVendor::Amd, Some("gfx1032"))]).expect("hay otro");
        assert_eq!((found.problem, found.made_for), (CardProblem::Slower, None));
        // Si no hay uno hecho para ella, es el mejor.
        assert_eq!(fit("vulkan", vec![card(GpuVendor::Amd, None)]), None);
        assert_eq!(fit("vulkan", vec![card(GpuVendor::Intel, None)]), None);
        // El de solo procesador, con una tarjeta delante, siempre es peor.
        assert!(fit("cpu", vec![card(GpuVendor::Intel, None)]).is_some());
    }

    #[test]
    fn el_contrato_con_la_interfaz() {
        let radeon = || vec![card(GpuVendor::Amd, Some("gfx1032"))];
        let mut unused = fit("cuda-13.5", radeon()).unwrap();
        unused.download_bytes = Some(614_539_760);
        let mut slower = fit("vulkan", radeon()).unwrap();
        slower.card = None;
        let mut installed = receipt("cuda-13.5");
        installed.engine_id = strata::ENGINE_ID.into();
        let facts = SystemFacts {
            // La del procesador va delante: la que cuenta es la otra.
            gpus: vec![
                card(GpuVendor::Intel, None),
                card(GpuVendor::Amd, Some("gfx1032")),
            ],
            ..current()
        };
        let hip = strata_engines::MissingEngine {
            made_for: Vendor::Nvidia,
            backend: "hip",
        };
        let missing = strata_fit(&installed, hip, &facts);
        assert_eq!(missing.card.as_deref(), Some("Amd"));
        crate::engines::golden::assert_golden("engine_card_fit", &[unused, slower, missing]);
    }

    #[test]
    fn sin_tarjeta_o_sin_conocer_el_paquete_no_se_dice_nada() {
        assert_eq!(fit("cuda-13.5", vec![]), None);
        let mut in_cpu = card(GpuVendor::Amd, Some("gfx1036"));
        in_cpu.memory_kind = GpuMemoryKind::Unified;
        assert_eq!(fit("cuda-13.5", vec![in_cpu]), None);
        assert_eq!(
            fit("otro", vec![card(GpuVendor::Amd, Some("gfx1032"))]),
            None
        );
    }

    #[test]
    fn se_dice_cuanto_se_descarga() {
        let manifest = load_builtin("llama-cpp").unwrap().unwrap();
        let package = manifest
            .packages
            .iter()
            .find(|package| !package.libraries.is_empty())
            .unwrap();
        let release = CatalogRelease {
            id: 1,
            tag: "b13368".into(),
            name: None,
            version: Some("1.2.0".into()),
            published_at_ms: None,
            channel: crate::engines::catalog::ReleaseChannel::Stable,
            compatibility: crate::engines::registry::CapabilitySupport::Unknown,
            assets: vec![crate::engines::catalog::CatalogAsset {
                asset_id: 1,
                name: "llama-b13368-bin-win-rocm-10.0-x64.zip".into(),
                size_bytes: Some(1_000),
                digest: None,
                download_url: String::new(),
                platform: None,
            }],
        };
        let bytes = download_bytes(package, &release, &["gfx1032".to_string()]);
        assert_eq!(bytes, Some(1_000 + 116_831_755 + 52_182_885));
        // Sin tamaño publicado no se inventa.
        let mut unsized_release = release.clone();
        unsized_release.assets[0].size_bytes = None;
        assert_eq!(download_bytes(package, &unsized_release, &[]), None);
    }
}
