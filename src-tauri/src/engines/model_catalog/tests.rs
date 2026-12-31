//! Pruebas del catálogo de Model Studio (T5, fase 3): núcleo puro sobre la
//! evaluación real del recomendador con equipos ficticios, y golden.

use super::*;
use crate::engines::golden::assert_golden;
use crate::engines::manifest::{Arch, CpuExtension, Os, load_builtin};
use crate::engines::model_inventory::FitVerdict;
use crate::engines::model_knowledge::{BASE_MODELS, BaseModel, Evidence, proven};
use crate::engines::recommender::{
    Answers, Preference, PresentBasalt, RecommendInput, known_uses, recommend,
};
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, SystemFacts};

const GIB: u64 = 1024 * 1024 * 1024;
const GEMMA12: &str = "Gemma-4-12B-it-F8";

fn gpu(index: u32, name: &str, vram_gib: u64, cc: &str) -> GpuFacts {
    GpuFacts {
        index,
        vendor: GpuVendor::Nvidia,
        name: Some(name.to_string()),
        memory_kind: GpuMemoryKind::Vram,
        memory_total_bytes: Some(vram_gib * GIB),
        memory_free_bytes: Some(vram_gib * GIB - GIB / 2),
        compute_capability: Some(cc.to_string()),
        architecture: None,
        driver_version: Some("590.00".to_string()),
        cuda_driver_api: Some(13),
        pci_bus: None,
        unknown_reason: None,
    }
}

fn machine(gpus: Vec<GpuFacts>, ram_gib: u64) -> SystemFacts {
    SystemFacts {
        os: Some(Os::Windows),
        os_version: Some("10.0.26300".to_string()),
        arch: Some(Arch::X64),
        cpu_extensions: vec![CpuExtension::Avx2],
        ram_total_bytes: Some(ram_gib * GIB),
        ram_available_bytes: Some(ram_gib * GIB * 85 / 100),
        disk_free_bytes: Some(1500 * GIB),
        gpus,
        nvidia_detection_conclusive: true,
        ..crate::engines::system_facts::current()
    }
}

/// Como el equipo de desarrollo: una RTX 3060, sin Blackwell.
fn rtx3060() -> SystemFacts {
    machine(vec![gpu(0, "NVIDIA GeForce RTX 3060", 12, "8.6")], 32)
}

/// Como el equipo de referencia: dos RTX 5060 Ti de 16 GB.
fn two_blackwell() -> SystemFacts {
    machine(
        vec![
            gpu(0, "NVIDIA GeForce RTX 5060 Ti", 16, "12.0"),
            gpu(1, "NVIDIA GeForce RTX 5060 Ti", 16, "12.0"),
        ],
        64,
    )
}

fn catalog(facts: &SystemFacts, present: &[PresentBasalt]) -> ModelCatalogDto {
    let basalt = load_builtin("basalt").unwrap();
    let strata = load_builtin("strata").unwrap();
    let answers = Answers {
        uses: Vec::new(),
        preference: Preference::Balanced,
    };
    build_catalog(&recommend(&RecommendInput {
        facts,
        answers: &answers,
        basalt_manifest: basalt.as_ref(),
        strata_manifest: strata.as_ref(),
        basalt_disk_free_bytes: Some(1500 * GIB),
        basalt_disk_kind: None,
        strata_disk_free_bytes: Some(1500 * GIB),
        present_basalt: present,
        present_strata: &[],
        installed_engines: &[],
        measured: &[],
        usage: &[],
        strata_contexts: &[],
        llama_manifest: load_builtin("llama-cpp").unwrap().as_ref(),
        gguf_files: &[],
        can_see: &[],
    }))
}

/// Un paquete de la tabla ya descargado en una carpeta del usuario.
fn present_pack(stem: &str) -> PresentBasalt {
    let pack = crate::engines::model_knowledge::basalt_pack(stem).unwrap();
    let path = format!("D:\\IA\\{stem}.basalt");
    PresentBasalt {
        stem: stem.to_string(),
        size_bytes: Some(pack.size_bytes),
        path,
        header_verified: true,
        sections: None,
    }
}

fn row<'a>(catalog: &'a ModelCatalogDto, variant_id: &str) -> &'a CatalogRowDto {
    catalog
        .rows
        .iter()
        .find(|r| r.candidate.variant_id == variant_id)
        .unwrap_or_else(|| panic!("sin fila {variant_id}"))
}

#[test]
fn una_fila_por_variante_de_la_tabla_sin_repetir() {
    let catalog = catalog(&rtx3060(), &[]);
    assert_eq!(catalog.rows.len(), VARIANTS.len());
    assert_eq!(catalog.rows.len(), 51);
    let mut ids: Vec<&str> = catalog
        .rows
        .iter()
        .map(|r| r.candidate.variant_id.as_str())
        .collect();
    let mut table: Vec<&str> = VARIANTS.iter().map(|v| v.id).collect();
    ids.sort_unstable();
    table.sort_unstable();
    assert_eq!(ids, table);
}

#[test]
fn solo_se_ofrece_lo_que_cabe_y_cada_veredicto_trae_su_motivo() {
    for facts in [rtx3060(), two_blackwell()] {
        let catalog = catalog(&facts, &[]);
        for row in &catalog.rows {
            let id = &row.candidate.variant_id;
            assert_eq!(row.start.is_some(), row.candidate.eligible, "{id}");
            assert_eq!(
                row.fit.verdict == FitVerdict::Fits,
                row.candidate.eligible,
                "{id}"
            );
            if !row.candidate.eligible {
                assert_eq!(
                    Some(&row.fit.reason),
                    row.candidate.exclusion.as_ref(),
                    "{id}"
                );
            }
        }
    }
}

#[test]
fn en_una_rtx_3060_basalt_no_cabe_y_no_se_ofrece() {
    let catalog = catalog(&rtx3060(), &[]);
    let basalt: Vec<&CatalogRowDto> = catalog
        .rows
        .iter()
        .filter(|r| r.candidate.engine_id == "basalt")
        .collect();
    assert_eq!(basalt.len(), 13);
    for row in basalt {
        assert_eq!(row.fit.verdict, FitVerdict::DoesNotFit);
        assert_eq!(
            row.fit.reason.code,
            "recommender.exclusion.engineIncompatible"
        );
        assert_eq!(row.start, None);
    }
}

#[test]
fn lo_ya_descargado_se_empieza_y_lo_demas_se_instala() {
    let id = format!("basalt:{GEMMA12}");
    let catalog = catalog(&two_blackwell(), &[present_pack(GEMMA12)]);
    let gemma = row(&catalog, &id);
    assert!(gemma.candidate.present);
    assert_eq!(gemma.start, Some(CatalogStart::StartWithThis));
    let others: Vec<&CatalogRowDto> = catalog
        .rows
        .iter()
        .filter(|r| r.candidate.variant_id != id && r.start.is_some())
        .collect();
    assert!(!others.is_empty(), "en este equipo cabe algo más");
    for row in others {
        assert_eq!(
            row.start,
            Some(CatalogStart::InstallAndStart),
            "{}",
            row.candidate.variant_id
        );
    }
}

#[test]
fn los_usos_son_los_que_se_saben_y_sin_dato_no_cuenta() {
    let check = |base: &BaseModel| {
        let uses = known_uses(base);
        assert!(uses.contains(&Use::Chat), "{}", base.id);
        // Para programar manda lo que ForJalAI ha probado (T12); lo demás, su ficha.
        let codes = match proven(base.id) {
            Some(it) => it.coding.0 * 2 >= it.coding.1,
            None => base.coding.value == Evidence::Yes,
        };
        assert_eq!(uses.contains(&Use::Coding), codes, "{}", base.id);
        assert_eq!(
            uses.contains(&Use::Agents),
            base.tools.value == Evidence::Yes,
            "{}",
            base.id
        );
        assert_eq!(
            uses.contains(&Use::Reasoning),
            base.reasoning.value == Evidence::Yes,
            "{}",
            base.id
        );
        assert_eq!(
            uses.contains(&Use::Documents),
            base.max_context.is_some_and(|t| t >= 131_072),
            "{}",
            base.id
        );
    };
    BASE_MODELS.iter().for_each(check);
    // La ficha de gpt-oss no dice que programe y lo hace; la de MiniCPM5, al revés.
    let codes = |id: &str| {
        let base = BASE_MODELS.iter().find(|base| base.id == id).unwrap();
        known_uses(base).contains(&Use::Coding)
    };
    assert!(codes("gpt-oss-20b") && !codes("minicpm5-2b"));
    // Hay modelos con algún «sin dato»: la regla se ejerce de verdad.
    assert!(BASE_MODELS.iter().any(|b| b.tools.value == Evidence::NoData
        || b.coding.value == Evidence::NoData
        || b.reasoning.value == Evidence::NoData));
    // Y cada fila del catálogo lleva los usos de su modelo base, y si ve imágenes.
    let catalog = catalog(&rtx3060(), &[]);
    for row in &catalog.rows {
        let base = BASE_MODELS
            .iter()
            .find(|b| b.id == row.candidate.base_id)
            .unwrap();
        let id = &row.candidate.variant_id;
        let (images, others): (Vec<Use>, Vec<Use>) =
            row.uses.iter().partition(|it| **it == Use::Images);
        assert_eq!(others, known_uses(base), "{id}");
        // Ver imágenes es cosa del modelo y del motor (T16).
        let variant = VARIANTS.iter().find(|variant| variant.id == *id).unwrap();
        let sees = variant.images_in_app.value == Evidence::Yes;
        assert_eq!(!images.is_empty(), sees, "{id}");
    }
}

#[test]
fn documentos_largos_solo_desde_el_umbral_y_sin_dato_no_cuenta() {
    // Hoy todos los modelos con contexto documentado superan el umbral: se
    // ejerce la regla con copias de un modelo real que solo cambian ese dato.
    let base = BASE_MODELS[0];
    let with = |max_context| BaseModel {
        max_context,
        ..base
    };
    assert!(known_uses(&with(Some(131_072))).contains(&Use::Documents));
    assert!(!known_uses(&with(Some(131_071))).contains(&Use::Documents));
    assert!(!known_uses(&with(Some(32_768))).contains(&Use::Documents));
    assert!(!known_uses(&with(None)).contains(&Use::Documents));
}

#[test]
fn cada_variante_se_distingue_de_las_otras_de_su_modelo() {
    let catalog = catalog(&rtx3060(), &[]);
    let same = |a: &CatalogRowDto, b: &CatalogRowDto| {
        a.candidate.base_id == b.candidate.base_id && a.candidate.engine_id == b.candidate.engine_id
    };
    for row in &catalog.rows {
        let id = &row.candidate.variant_id;
        let siblings: Vec<&CatalogRowDto> = catalog
            .rows
            .iter()
            .filter(|r| same(r, row) && r.candidate.variant_id != *id)
            .collect();
        // Sin otras variantes no hay nada que distinguir.
        assert_eq!(row.variant_note.is_some(), !siblings.is_empty(), "{id}");
        let Some(note) = &row.variant_note else {
            continue;
        };
        // Hoy la fuente documenta algo de todas: con su cita y sin repetir.
        assert!(note.source.is_some(), "{id}");
        for other in siblings {
            assert_ne!(
                Some(&note.text),
                other.variant_note.as_ref().map(|n| &n.text),
                "{id} y {} no se distinguen",
                other.candidate.variant_id
            );
        }
    }
    let code = |id: &str| row(&catalog, id).variant_note.as_ref().unwrap().text.code;
    assert_eq!(
        code("strata:inkling-2-mini/SQ-10"),
        "modelStudio.variant.compactFast"
    );
    assert_eq!(
        code("strata:inkling-2-mini/GSQ-RCO-IQ3_S"),
        "modelStudio.variant.keepsResults"
    );
}

#[test]
fn las_diferencias_no_contradicen_los_ordenes_documentados() {
    use crate::engines::recommender::SPEED_ORDERS;
    let extreme = |orders: &[crate::engines::recommender::DocumentedOrder], scale: &str| {
        orders
            .iter()
            .filter(|(s, ..)| *s == scale)
            .max_by_key(|(_, _, rank, _)| *rank)
            .map(|(_, id, ..)| *id)
            .unwrap()
    };
    let with = |code: &str| {
        VARIANT_NOTES
            .iter()
            .find(|(_, c, ..)| *c == code)
            .map(|(id, ..)| *id)
            .unwrap()
    };
    for (code, orders, scale) in [
        (
            "modelStudio.variant.istaFastest",
            SPEED_ORDERS,
            "strata-qwen-ista",
        ),
        (
            "modelStudio.variant.istaBest",
            QUALITY_ORDERS,
            "strata-qwen-ista",
        ),
        (
            "modelStudio.variant.nvidiaBest",
            QUALITY_ORDERS,
            "strata-nvfp4",
        ),
        (
            "modelStudio.variant.nvidiaShort",
            SPEED_ORDERS,
            "strata-nvfp4",
        ),
        (
            "modelStudio.variant.lossless",
            QUALITY_ORDERS,
            "strata-inkling",
        ),
        (
            "modelStudio.variant.closerSlower",
            QUALITY_ORDERS,
            "basalt-qwen4",
        ),
        (
            "modelStudio.variant.lighterFaster",
            SPEED_ORDERS,
            "basalt-qwen4",
        ),
        (
            "modelStudio.variant.closerSlowerSpill",
            QUALITY_ORDERS,
            "basalt-deepseek41",
        ),
        (
            "modelStudio.variant.lighterFasterSpill",
            SPEED_ORDERS,
            "basalt-deepseek41",
        ),
    ] {
        assert_eq!(with(code), extreme(orders, scale), "{code}");
    }
}

#[test]
fn si_la_fuente_no_documenta_la_diferencia_se_declara() {
    let variant = VARIANTS
        .iter()
        .find(|v| v.id == "strata:inkling-2-mini/SQ-10")
        .unwrap();
    let note = variant_note(variant, VARIANTS, &[]).unwrap();
    assert_eq!(note.text.code, "modelStudio.variant.undocumented");
    assert_eq!(note.source, None);
    // La única de su modelo no lleva nota aunque la tabla esté vacía.
    assert_eq!(
        variant_note(variant, std::slice::from_ref(variant), &[]),
        None
    );
}

#[test]
fn golden_catalogo() {
    assert_golden(
        "model_catalog",
        &catalog(&two_blackwell(), &[present_pack(GEMMA12)]),
    );
}

#[test]
fn todo_texto_emitido_esta_registrado() {
    for facts in [rtx3060(), two_blackwell()] {
        let value = serde_json::to_value(catalog(&facts, &[present_pack(GEMMA12)])).unwrap();
        let problems = crate::ui_text::unregistered(&value);
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
