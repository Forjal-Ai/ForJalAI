//! Pruebas del recomendador (T2, fase 3): equipos FICTICIOS (nunca los
//! hechos de la máquina de pruebas) × respuestas.

mod images;

use super::*;
use crate::engines::manifest::{Arch, CpuExtension, Os, load_builtin};
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor};

const GIB: u64 = 1024 * 1024 * 1024;

// T3b 4b-1 (D6 A): los textos son códigos estables + datos; las pruebas que
// buscaban frases en español buscan ahora el código que las sustituye y sus
// datos (la redacción, en los dos idiomas, se prueba en el front).

/// ¿Algún texto con este código?
fn has(texts: &[UiText], code: &str) -> bool {
    texts.iter().any(|t| t.code == code)
}

/// Dato de un texto (falla si no lo lleva).
fn param<'t>(text: &'t UiText, name: &str) -> &'t crate::ui_text::UiParam {
    text.params
        .get(name)
        .unwrap_or_else(|| panic!("{} sin el dato «{name}»", text.code))
}

/// Criterio de Avanzado por su código.
fn criterion<'c>(c: &'c CandidateDto, code: &str) -> Option<&'c Criterion> {
    c.evidence.iter().find(|e| e.criterion.code == code)
}

fn gpu(index: u32, name: &str, vram_gib: u64, cc: &str, cuda: u32) -> GpuFacts {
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
        cuda_driver_api: Some(cuda),
        pci_bus: None,
        unknown_reason: None,
    }
}

/// Equipo ficticio Windows 11 x64 con AVX2.
fn machine(gpus: Vec<GpuFacts>, ram_gib: u64, disk_free_gib: u64) -> SystemFacts {
    SystemFacts {
        os: Some(Os::Windows),
        os_version: Some("10.0.26300".to_string()),
        arch: Some(Arch::X64),
        cpu_extensions: vec![CpuExtension::Avx2],
        ram_total_bytes: Some(ram_gib * GIB),
        ram_available_bytes: Some(ram_gib * GIB * 85 / 100),
        disk_free_bytes: Some(disk_free_gib * GIB),
        gpus,
        nvidia_detection_conclusive: true,
        ..crate::engines::system_facts::current()
    }
}

fn two_blackwell_16() -> SystemFacts {
    machine(
        vec![
            gpu(0, "NVIDIA GeForce RTX 5060 Ti", 16, "12.0", 13),
            gpu(1, "NVIDIA GeForce RTX 5060 Ti", 16, "12.0", 13),
        ],
        64,
        1500,
    )
}

struct Env {
    basalt: Option<EngineManifest>,
    strata: Option<EngineManifest>,
}

fn env() -> Env {
    Env {
        basalt: load_builtin("basalt").unwrap(),
        strata: load_builtin("strata").unwrap(),
    }
}

fn run(facts: &SystemFacts, answers: &Answers, disk_free: Option<u64>) -> RecommendationDto {
    run_with(facts, answers, disk_free, &[], &[], &[])
}

fn run_with(
    facts: &SystemFacts,
    answers: &Answers,
    disk_free: Option<u64>,
    present_basalt: &[PresentBasalt],
    present_strata: &[(String, String)],
    installed: &[String],
) -> RecommendationDto {
    run_measured(
        facts,
        answers,
        disk_free,
        present_basalt,
        present_strata,
        installed,
        &[],
    )
}

fn run_measured(
    facts: &SystemFacts,
    answers: &Answers,
    disk_free: Option<u64>,
    present_basalt: &[PresentBasalt],
    present_strata: &[(String, String)],
    installed: &[String],
    measured: &[MeasuredSpeedDto],
) -> RecommendationDto {
    let env = env();
    recommend(&RecommendInput {
        facts,
        answers,
        basalt_manifest: env.basalt.as_ref(),
        strata_manifest: env.strata.as_ref(),
        basalt_disk_free_bytes: disk_free,
        basalt_disk_kind: Some(VolumeKind::Ssd),
        strata_disk_free_bytes: disk_free,
        present_basalt,
        present_strata,
        installed_engines: installed,
        measured,
        usage: &[],
        strata_contexts: &[],
        llama_manifest: None,
        gguf_files: &[],
        can_see: &[],
    })
}

fn answers(uses: &[Use], preference: Preference) -> Answers {
    Answers {
        uses: uses.to_vec(),
        preference,
    }
}

fn one_ampere_8() -> SystemFacts {
    machine(
        vec![gpu(0, "NVIDIA GeForce RTX 3070", 8, "8.6", 12)],
        32,
        800,
    )
}

fn no_nvidia() -> SystemFacts {
    machine(Vec::new(), 32, 800)
}

fn nvidia_unknown() -> SystemFacts {
    SystemFacts {
        nvidia_detection_conclusive: false,
        ..machine(Vec::new(), 32, 800)
    }
}

fn blackwell_16_little_ram() -> SystemFacts {
    machine(
        vec![gpu(0, "NVIDIA GeForce RTX 5060 Ti", 16, "12.0", 13)],
        16,
        800,
    )
}

fn big_workstation() -> SystemFacts {
    machine(
        vec![
            gpu(0, "NVIDIA RTX PRO 6000 Blackwell", 96, "12.0", 13),
            gpu(1, "NVIDIA RTX PRO 6000 Blackwell", 96, "12.0", 13),
        ],
        512,
        4000,
    )
}

const MACHINES: &[(&str, fn() -> SystemFacts, u64)] = &[
    ("2x Blackwell 16 GB, 64 GB RAM", two_blackwell_16, 1500),
    ("1x Ampere 8 GB, 32 GB RAM", one_ampere_8, 800),
    ("sin NVIDIA (detección concluida)", no_nvidia, 800),
    ("detección NVIDIA no concluida", nvidia_unknown, 800),
    (
        "1x Blackwell 16 GB, 16 GB RAM",
        blackwell_16_little_ram,
        800,
    ),
    (
        "2x Blackwell 16 GB, 64 GB RAM, 25 GB de disco",
        two_blackwell_16,
        25,
    ),
    ("2x Blackwell 96 GB, 512 GB RAM", big_workstation, 4000),
];

fn answer_sets() -> Vec<(&'static str, Answers)> {
    vec![
        ("para todo, equilibrado", answers(&[], Preference::Balanced)),
        ("para todo, rápido", answers(&[], Preference::Fast)),
        ("para todo, calidad", answers(&[], Preference::Quality)),
        (
            "programar, equilibrado",
            answers(&[Use::Coding], Preference::Balanced),
        ),
        (
            "programar, rápido",
            answers(&[Use::Coding], Preference::Fast),
        ),
        ("conversar, rápido", answers(&[Use::Chat], Preference::Fast)),
        (
            "documentos + razonar, calidad",
            answers(&[Use::Documents, Use::Reasoning], Preference::Quality),
        ),
        (
            "herramientas, equilibrado",
            answers(&[Use::Agents], Preference::Balanced),
        ),
    ]
}

/// Resumen determinista de un caso (golden de la tabla de casos).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CaseSummary {
    machine: String,
    answers: String,
    recommended: Option<String>,
    alternatives: Vec<String>,
    eligible: usize,
    /// Código del motivo (T3b 4b-1: antes, la frase).
    none_reason: Option<&'static str>,
}

fn all_cases() -> Vec<(String, String, RecommendationDto)> {
    let mut out = Vec::new();
    for (name, make, disk) in MACHINES {
        let facts = make();
        for (label, answers) in answer_sets() {
            out.push((
                name.to_string(),
                label.to_string(),
                run(&facts, &answers, Some(disk * GIB)),
            ));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Propiedades (todas las combinaciones)
// ---------------------------------------------------------------------------

#[test]
fn nunca_recomienda_algo_que_no_cabe_o_cuyo_motor_no_sirve() {
    for (machine, label, out) in all_cases() {
        for candidate in out.recommended.iter().chain(out.alternatives.iter()) {
            assert!(
                candidate.eligible,
                "{machine} / {label}: {}",
                candidate.variant_id
            );
            assert!(candidate.exclusion.is_none());
            assert_eq!(candidate.engine_status, EngineStatus::Compatible);
            assert!(candidate.speed_tier.is_some());
        }
        for candidate in &out.ranking {
            assert_eq!(candidate.eligible, candidate.exclusion.is_none());
        }
        assert_eq!(
            out.ranking.len(),
            VARIANTS.len(),
            "todas las variantes, una vez"
        );
        assert_eq!(out.recommended.is_none(), out.none_reason.is_some());
    }
}

#[test]
fn es_determinista() {
    let first: Vec<_> = all_cases().into_iter().map(|(_, _, out)| out).collect();
    let second: Vec<_> = all_cases().into_iter().map(|(_, _, out)| out).collect();
    assert_eq!(first, second);
}

#[test]
fn las_alternativas_son_otro_modelo_u_otro_motor_y_explican_su_diferencia() {
    for (machine, label, out) in all_cases() {
        let Some(rec) = &out.recommended else {
            continue;
        };
        let mut seen = vec![(rec.engine_id.clone(), rec.base_id.clone())];
        for alt in &out.alternatives {
            let key = (alt.engine_id.clone(), alt.base_id.clone());
            assert!(!seen.contains(&key), "{machine} / {label}: grupo repetido");
            seen.push(key);
            assert!(alt.difference.as_deref().is_some_and(|d| !d.is_empty()));
        }
        assert!(rec.difference.is_none());
    }
}

#[test]
fn sin_motor_compatible_no_hay_recomendacion_y_se_dice_por_que() {
    for make in [no_nvidia, nvidia_unknown] {
        let out = run(
            &make(),
            &answers(&[], Preference::Balanced),
            Some(800 * GIB),
        );
        assert!(out.recommended.is_none());
        assert!(out.ranking.iter().all(|c| !c.eligible));
        // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
        assert_eq!(out.none_reason.unwrap().code, "recommender.none.noEngine");
    }
    let out = run(
        &nvidia_unknown(),
        &answers(&[], Preference::Balanced),
        Some(800 * GIB),
    );
    assert!(
        out.ranking
            .iter()
            .all(|c| c.engine_status == EngineStatus::Unverified),
        "no sé ≠ no tiene: sin comprobar, no incompatible"
    );
}

#[test]
fn basalt_queda_fuera_sin_tarjeta_blackwell_y_strata_sigue() {
    let out = run(
        &one_ampere_8(),
        &answers(&[], Preference::Balanced),
        Some(800 * GIB),
    );
    for candidate in &out.ranking {
        if candidate.engine_id == "basalt" {
            assert_eq!(candidate.engine_status, EngineStatus::Incompatible);
            assert!(!candidate.eligible);
        }
    }
    assert_eq!(out.recommended.unwrap().engine_id, "strata");
}

/// T6 (1c): instalar Basalt «de todos modos» es una elección del usuario; no
/// cambia lo que se recomienda.
#[test]
fn tener_basalt_instalado_sin_tarjeta_blackwell_no_cambia_la_recomendacion() {
    let facts = one_ampere_8();
    let strata = ["strata".to_string()];
    let both = ["basalt".to_string(), "strata".to_string()];
    for (name, answers) in answer_sets() {
        let before = run_with(&facts, &answers, Some(500 * GIB), &[], &[], &strata);
        let after = run_with(&facts, &answers, Some(500 * GIB), &[], &[], &both);
        let picked = |out: &RecommendationDto| {
            (
                out.recommended.as_ref().map(|c| c.variant_id.clone()),
                out.alternatives
                    .iter()
                    .map(|c| c.variant_id.clone())
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(picked(&before), picked(&after), "{name}");
        assert!(
            after
                .ranking
                .iter()
                .all(|c| !(c.eligible && c.variant_id.starts_with("basalt:"))),
            "{name}"
        );
    }
}

#[test]
fn sin_espacio_no_se_recomienda_lo_que_hay_que_descargar_salvo_lo_ya_descargado() {
    let facts = two_blackwell_16();
    let a = answers(&[], Preference::Balanced);
    let out = run(&facts, &a, Some(5 * GIB));
    assert!(out.recommended.is_none(), "5 GB: nada cabe en el disco");
    let gemma = basalt_pack_present("Gemma-4-26B-A4B-it-NVFP4-F8");
    let out = run_with(&facts, &a, Some(5 * GIB), &[gemma], &[], &[]);
    let rec = out.recommended.expect("lo ya descargado no necesita disco");
    assert_eq!(rec.variant_id, "basalt:Gemma-4-26B-A4B-it-NVFP4-F8");
    assert!(rec.present);
    assert_eq!(
        rec.present_path.as_deref(),
        Some("D:\\modelos\\Gemma-4-26B-A4B-it-NVFP4-F8.basalt")
    );
}

fn basalt_pack_present(stem: &str) -> PresentBasalt {
    let pack = crate::engines::model_knowledge::basalt_pack(stem).unwrap();
    PresentBasalt {
        stem: stem.to_string(),
        size_bytes: Some(pack.size_bytes),
        path: format!("D:\\modelos\\{stem}.basalt"),
        header_verified: true,
        sections: None,
    }
}

// Sustituye a la versión de la fase 3: su premisa (Gemma 31B empatado con
// la recomendación en 2× Blackwell) ya no se da, porque la velocidad
// publicada los separa. La misma regla se prueba en un equipo sin Blackwell
// (solo Strata, sin cifras publicadas aplicables) y paso a paso con
// `desempates_entre_modelos_en_su_orden_declarado`.
#[test]
fn en_empate_gana_lo_ya_descargado() {
    // Equipo ficticio sin Blackwell (solo Strata; ninguna cifra publicada
    // aplica): RTX 3090 24 GB, 128 GB de RAM.
    let facts = machine(
        vec![gpu(0, "NVIDIA GeForce RTX 3090", 24, "8.6", 12)],
        128,
        2000,
    );
    let a = answers(&[], Preference::Balanced);
    let out = run(&facts, &a, Some(1500 * GIB));
    let firsts = |out: &RecommendationDto| -> Vec<(String, String)> {
        // Mejor variante (primera en el ranking) de cada modelo elegible.
        let mut seen: Vec<(String, String)> = Vec::new();
        for c in out.ranking.iter().filter(|c| c.eligible) {
            if !seen.iter().any(|(b, _)| b == &c.base_id) {
                seen.push((c.base_id.clone(), c.variant_id.clone()));
            }
        }
        seen
    };
    // Dos modelos empatados en rapidez y usos (Flash-Next Gyro y Hy4: tarjetas
    // y memoria, mismos usos): el que va detrás pasa delante si está descargado.
    let order = firsts(&out);
    let pos =
        |order: &[(String, String)], base: &str| order.iter().position(|(b, _)| b == base).unwrap();
    let (ahead, behind) = ("qwen38-flash-next", "hy4-flash");
    let tier_uses = |id: &str| {
        let c = candidate(&out, id);
        (c.speed_tier, c.uses_score)
    };
    assert_eq!(
        tier_uses("strata:gyro/Gyro-S"),
        tier_uses("strata:hy4-flash/SQ-64"),
        "empate"
    );
    assert!(pos(&order, ahead) < pos(&order, behind));
    let present = [("hy4-flash".to_string(), "SQ-64".to_string())];
    let out = run_with(&facts, &a, Some(1500 * GIB), &[], &present, &[]);
    let order = firsts(&out);
    assert!(
        pos(&order, behind) < pos(&order, ahead),
        "con empate, lo ya descargado"
    );
    assert!(
        candidate(&out, "strata:hy4-flash/SQ-64")
            .reasons
            .iter()
            .any(|r| r.code == "recommender.reason.downloaded")
    );
}

#[test]
fn un_archivo_con_el_mismo_nombre_y_otro_tamano_no_cambia_nada() {
    let facts = two_blackwell_16();
    let a = answers(&[], Preference::Balanced);
    let base = run(&facts, &a, Some(1500 * GIB)).recommended.unwrap();
    let mut wrong = basalt_pack_present("Gemma-4-31B-it-NVFP4-F8");
    wrong.size_bytes = Some(1);
    let out = run_with(&facts, &a, Some(1500 * GIB), &[wrong], &[], &[]);
    assert_eq!(out.recommended.unwrap().variant_id, base.variant_id);
}

#[test]
fn desempates_entre_modelos_en_su_orden_declarado() {
    // Dos candidatos idénticos salvo el criterio que se prueba: cada paso
    // decide solo si los anteriores empatan.
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    let mut a = out.recommended.clone().unwrap();
    a.measured = None;
    a.published = None;
    a.present = false;
    a.answers_here = 0;
    a.engine_installed = false;
    a.engine_for_card = false;
    a.declared_billions = Some(12.0);
    a.download_bytes = Some(20);
    let mut b = a.clone();
    b.variant_id = "z".to_string();
    let first =
        |x: &CandidateDto, y: &CandidateDto, p| cross_order(x, y, p) == std::cmp::Ordering::Less;
    // Motor hecho para la tarjeta > ya descargado.
    let mut x = a.clone();
    x.engine_for_card = true;
    let mut y = b.clone();
    y.present = true;
    assert!(first(&x, &y, Preference::Balanced));
    // Ya descargado > más usado.
    let mut x = a.clone();
    x.present = true;
    let mut y = b.clone();
    y.answers_here = 50;
    assert!(first(&x, &y, Preference::Balanced));
    // Entre ya descargados: más usado > motor instalado > tamaño.
    let mut x = a.clone();
    x.present = true;
    x.answers_here = 5;
    x.download_bytes = Some(99);
    let mut y = b.clone();
    y.present = true;
    y.answers_here = 4;
    y.engine_installed = true;
    assert!(first(&x, &y, Preference::Balanced));
    // Motor instalado > tamaño.
    let mut x = a.clone();
    x.engine_installed = true;
    x.download_bytes = Some(99);
    assert!(first(&x, &b, Preference::Fast));
    // Tamaño según la preferencia.
    let mut big = a.clone();
    big.declared_billions = Some(35.0);
    big.download_bytes = Some(99);
    let small = b.clone();
    assert!(
        first(&small, &big, Preference::Fast),
        "rápido: descarga menor"
    );
    let mut quick = big.clone();
    quick.tried_speed = Some(40.0);
    assert!(
        first(&quick, &small, Preference::Fast),
        "rápido: el que más corre"
    );
    // Hasta T12 era la descarga menor: con sitio de sobra salía el modelo más pequeño de todos.
    assert!(
        first(&big, &small, Preference::Balanced),
        "equilibrado: el mayor"
    );
    assert!(
        first(&big, &small, Preference::Quality),
        "calidad: el mayor"
    );
    // Calidad: sin tamaño declarado va detrás; a igual tamaño, el archivo mayor.
    let mut unknown = a.clone();
    unknown.declared_billions = None;
    unknown.download_bytes = Some(500);
    assert!(first(&small, &unknown, Preference::Quality));
    let mut same_bigger_file = b.clone();
    same_bigger_file.download_bytes = Some(40);
    assert!(first(&same_bigger_file, &a, Preference::Quality));
}

// Sustituye a la versión de la fase 3: su parte «la calidad no cambia de
// modelo» quedó superada por la regla nueva del usuario («más calidad» → el
// mayor que cabe, entre modelos). Lo que sigue valiendo se mantiene: dentro
// de un modelo, «calidad» elige la versión documentada de más calidad.
#[test]
fn la_calidad_dentro_del_modelo_elige_la_version_documentada() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Quality),
        Some(1500 * GIB),
    );
    let group: Vec<&CandidateDto> = out
        .ranking
        .iter()
        .filter(|c| c.eligible && c.variant_id.starts_with("strata:inkling-2-mini/"))
        .collect();
    assert!(group.len() > 1);
    // Inkling 2 Mini en Strata: SQ-20 es la versión documentada sin pérdida.
    assert_eq!(
        best_in_group(&group, Preference::Quality).variant_id,
        "strata:inkling-2-mini/SQ-20"
    );
}

#[test]
fn orden_documentado_dentro_del_modelo_segun_la_preferencia() {
    // Flash-Next ISTA (Strata): Q2_0 «fastest» … IQ3_S «best». Con todo en
    // la misma rapidez relativa, «rápido» elige Q2_0 y «calidad» IQ3_S.
    let facts = big_workstation();
    let group = |preference| {
        let out = run(&facts, &answers(&[], preference), Some(4000 * GIB));
        let group: Vec<&CandidateDto> = out
            .ranking
            .iter()
            .filter(|c| c.eligible && c.variant_id.starts_with("strata:qwen/"))
            .collect();
        assert_eq!(group.len(), 4, "las cuatro caben en la estación grande");
        best_in_group(&group, preference).variant_id.clone()
    };
    assert_eq!(group(Preference::Fast), "strata:qwen/Q2_0");
    assert_eq!(group(Preference::Quality), "strata:qwen/IQ3_S");
    assert_eq!(group(Preference::Balanced), "strata:qwen/IQ3_S");
}

#[test]
fn sin_dato_nunca_cuenta_como_si() {
    // Qwen3.8 Flash-Next: programar = sin dato (criterio estricto).
    let base = crate::engines::model_knowledge::base_by_id("qwen38-flash-next").unwrap();
    assert_eq!(base.coding.value, Evidence::NoData);
    let (mut r, mut c, mut e) = (Vec::new(), Vec::new(), Vec::new());
    assert_eq!(
        score_uses(base, None, &[Use::Coding], &mut r, &mut c, &mut e),
        0
    );
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    assert!(has(&c, "recommender.caution.codingNoData"));
    // El especialista en código suma en programar y resta fuera de él.
    let coder = crate::engines::model_knowledge::base_by_id("qwen38-flash-next-coder").unwrap();
    let (mut r, mut c, mut e) = (Vec::new(), Vec::new(), Vec::new());
    assert_eq!(
        score_uses(coder, None, &[Use::Coding], &mut r, &mut c, &mut e),
        3
    );
    let (mut r, mut c, mut e) = (Vec::new(), Vec::new(), Vec::new());
    assert_eq!(
        score_uses(
            coder,
            None,
            &[Use::Chat, Use::Coding],
            &mut r,
            &mut c,
            &mut e
        ),
        2
    );
}

#[test]
fn los_usos_llegan_ordenados_y_sin_ninguno_es_para_todo() {
    let ok: Answers =
        serde_json::from_str(r#"{"uses":["images","coding","coding","chat"],"preference":"fast"}"#)
            .unwrap();
    assert_eq!(
        ok.effective_uses(),
        vec![Use::Chat, Use::Coding, Use::Images]
    );
    let unknown = r#"{"uses":["video"],"preference":"fast"}"#;
    assert!(serde_json::from_str::<Answers>(unknown).is_err());
    assert_eq!(
        answers(&[], Preference::Fast).effective_uses(),
        ALL_USES.to_vec()
    );
}

#[test]
fn los_ordenes_documentados_apuntan_a_variantes_reales_del_mismo_modelo() {
    for orders in [QUALITY_ORDERS, SPEED_ORDERS] {
        for (scale, id, _, source) in orders {
            let variant = crate::engines::model_knowledge::variant_by_id(id)
                .unwrap_or_else(|| panic!("{id} no existe"));
            assert!(!source.is_blank());
            for (other_scale, other, _, _) in orders.iter() {
                if other_scale == scale {
                    let o = crate::engines::model_knowledge::variant_by_id(other).unwrap();
                    assert_eq!(o.base, variant.base, "escala {scale}: un solo modelo");
                    assert_eq!(o.engine, variant.engine, "escala {scale}: un solo motor");
                }
            }
        }
    }
}

/// T3b 4b-1 (D6 A): las frases llanas ya no están en Rust: su redacción
/// (es y en) la comprueba sin jerga la prueba del front sobre este mismo
/// golden. Aquí queda lo que sigue siendo de Rust: los DATOS de texto que
/// viajan en las frases llanas (nombres del motor) no llevan jerga.
#[test]
fn las_frases_llanas_no_llevan_jerga() {
    let jargon = [
        "KV", "GGUF", "token", "cuantiz", "VRAM", "SHA", "Hugging", "puerto", "NVFP4", "MXFP",
    ];
    for (_, _, out) in all_cases() {
        for c in out.recommended.iter().chain(out.alternatives.iter()) {
            for text in c
                .reasons
                .iter()
                .chain(c.cautions.iter())
                .chain(c.difference.iter().flatten())
                .chain(c.exclusion.iter())
                .chain(c.speed_plain.iter())
                .chain(out.none_reason.iter())
            {
                for value in text.params.values() {
                    if let crate::ui_text::UiParam::Text(value) = value {
                        for word in jargon {
                            assert!(!value.contains(word), "«{word}» en {}", text.code);
                        }
                    }
                }
            }
        }
    }
}

/// T3b 4b-1: todo texto que emite el recomendador (en todos los casos, con
/// lo medido y lo descargado) está registrado con sus datos exactos; así
/// ningún código llega al front sin texto en los dos idiomas.
#[test]
fn todo_texto_emitido_esta_registrado() {
    for (machine, label, out) in all_cases() {
        let value = serde_json::to_value(&out).unwrap();
        let problems = crate::ui_text::unregistered(&value);
        assert!(problems.is_empty(), "{machine} / {label}: {problems:?}");
    }
    let facts = two_blackwell_16();
    let a = answers(&[Use::Coding, Use::Documents], Preference::Quality);
    for out in [
        run_with(
            &facts,
            &a,
            Some(1500 * GIB),
            &[qwen4_earlier_outside()],
            &[],
            &[],
        ),
        run_with(
            &facts,
            &a,
            Some(GIB),
            &[basalt_pack_present(QWEN4)],
            &[],
            &[],
        ),
    ] {
        let problems = crate::ui_text::unregistered(&serde_json::to_value(&out).unwrap());
        assert!(problems.is_empty(), "{problems:?}");
    }
}

/// T3b 4b-1 (revisión): la prueba y el equipo de cada velocidad publicada
/// son códigos registrados sin datos (el front los redacta en su idioma);
/// solo la fuente (`source`) queda como cita literal.
#[test]
fn la_prueba_y_el_equipo_de_cada_velocidad_publicada_son_codigos_registrados() {
    let codes = crate::ui_text::all_codes();
    for p in crate::engines::model_knowledge::PUBLISHED_SPEEDS {
        for code in [p.test_code, p.hardware_code] {
            let registered = codes.iter().find(|c| c.code == code);
            assert!(
                registered.is_some(),
                "{}: {code} sin registrar",
                p.variant_id
            );
            assert!(registered.unwrap().params.is_empty(), "{code}");
        }
        assert!(p.test_code.starts_with("recommender.publishedTest."));
        assert!(
            p.hardware_code
                .starts_with("recommender.publishedHardware.")
        );
    }
    // En la salida viajan como texto con código, nunca como frase.
    let out = run(
        &two_blackwell_16(),
        &answers(&[Use::Coding], Preference::Fast),
        Some(1500 * GIB),
    );
    let value = serde_json::to_value(out.recommended.unwrap().published.unwrap()).unwrap();
    for field in ["test", "hardware"] {
        assert!(value[field]["code"].is_string(), "{field}: {value}");
        assert!(value[field]["params"].is_object(), "{field}: {value}");
    }
}

/// El tamaño se puede desglosar (modelo + adicionales) sin que ninguna cifra
/// deje de ser la documentada; el modelo es lo que enseña su progreso.
#[test]
fn el_tamano_se_desglosa_en_modelo_y_archivos_adicionales() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    let mut split = 0;
    for c in &out.ranking {
        match &c.action {
            ModelAction::BasaltPack { .. } | ModelAction::GgufModel { .. } => {
                assert_eq!(c.extra_download_bytes, None)
            }
            ModelAction::StrataModel { family, model } => {
                let row = StrataModelRow::find(family, model).unwrap();
                let bytes = |gb: f64| (gb * 1e9).round() as u64;
                assert_eq!(c.extra_download_bytes, row.extra_download_gb.map(bytes));
                if let Some(extra) = c.extra_download_bytes {
                    split += 1;
                    let of_model = c.download_bytes.unwrap() - extra;
                    assert!(of_model.abs_diff(bytes(row.download_gb.unwrap())) <= 1);
                }
            }
        }
    }
    assert!(split > 0, "ninguna variante con archivos adicionales");
    let gsq = candidate(&out, "strata:inkling-2-mini/GSQ-RCO-IQ3_S");
    assert_eq!(gsq.download_bytes, Some(12_590_000_000));
    assert_eq!(gsq.extra_download_bytes, Some(1_190_000_000));
}

// ---------------------------------------------------------------------------
// Goldens
// ---------------------------------------------------------------------------

/// T6: el Catálogo y «Empezar» son la MISMA respuesta. En todos los equipos y
/// respuestas de la tabla, la primera fila del catálogo es la recomendación
/// (o no hay ninguna que se pueda empezar) y el orden es el del recomendador.
#[test]
fn el_primero_del_catalogo_es_la_recomendacion_de_empezar() {
    let mut with_recommendation = 0;
    for (machine, label, out) in all_cases() {
        let case = format!("{machine} · {label}");
        let catalog = crate::engines::model_catalog::build_catalog(&out);
        assert_eq!(catalog.answers, out.answers, "{case}");
        assert_eq!(catalog.effective_uses, out.effective_uses, "{case}");
        assert_eq!(catalog.rules, out.rules, "{case}");
        let rows: Vec<&CandidateDto> = catalog.rows.iter().map(|r| &r.candidate).collect();
        let ranking: Vec<&CandidateDto> = out.ranking.iter().collect();
        assert_eq!(rows, ranking, "{case}");
        match &out.recommended {
            Some(recommended) => {
                with_recommendation += 1;
                let first = &catalog.rows[0];
                assert_eq!(&first.candidate, recommended, "{case}");
                assert_eq!(first.candidate.rank, Some(1), "{case}");
                assert!(first.start.is_some(), "{case}");
                let best = rows.iter().filter(|c| c.rank == Some(1)).count();
                assert_eq!(best, 1, "{case}");
            }
            None => assert!(catalog.rows.iter().all(|r| r.start.is_none()), "{case}"),
        }
    }
    assert!(with_recommendation > 20, "{with_recommendation}");
}

/// Las cifras de la tarjeta grande: memoria y contexto.
#[test]
fn memoria_y_contexto_dicen_de_donde_salen_y_no_se_inventan() {
    let all = || {
        all_cases()
            .into_iter()
            .flat_map(|(_, _, out)| out.ranking)
            .collect::<Vec<_>>()
    };
    for c in all() {
        let id = &c.variant_id;
        assert_eq!(
            c.context_pages,
            c.context_tokens.map(|t| t / TOKENS_PER_PAGE),
            "{id}"
        );
        if c.engine_id == "strata" {
            // Sin descargar: el contexto que pone la app.
            assert_eq!(
                c.context_tokens,
                Some(super::super::strata_models::DEFAULT_CONTEXT_TOKENS),
                "{id}"
            );
            let code = c.memory_plain.as_ref().expect("su autor da la cifra").code;
            assert!(
                code.starts_with("recommender.memory.author"),
                "{id}: {code}"
            );
        } else if c.eligible {
            assert!(c.context_tokens.is_some_and(|t| t >= 8_192), "{id}");
            let code = c.memory_plain.as_ref().expect("reparto estimado").code;
            assert!(!code.contains("author"), "{id}: {code}");
        }
    }
}

/// Un modelo de Strata ya presente arranca con el contexto de SU archivo; si
/// no se puede leer, no se supone el de la app.
#[test]
fn el_contexto_de_un_strata_presente_es_el_de_su_configuracion() {
    let (facts, all) = (two_blackwell_16(), Answers::for_everything());
    let present = [("inkling-2-mini".to_string(), "GSQ-RCO-IQ3_S".to_string())];
    let contexts = [(present[0].0.clone(), present[0].1.clone(), 65_536)];
    let env = env();
    let tokens = |contexts: &[(String, String, u32)]| {
        let out = recommend(&RecommendInput {
            facts: &facts,
            answers: &all,
            basalt_manifest: env.basalt.as_ref(),
            strata_manifest: env.strata.as_ref(),
            basalt_disk_free_bytes: Some(1500 * GIB),
            basalt_disk_kind: Some(VolumeKind::Ssd),
            strata_disk_free_bytes: Some(1500 * GIB),
            present_basalt: &[],
            present_strata: &present,
            strata_contexts: contexts,
            llama_manifest: None,
            gguf_files: &[],
            can_see: &[],
            installed_engines: &[],
            measured: &[],
            usage: &[],
        });
        candidate(&out, INKLING_GSQ_ID).context_tokens
    };
    assert_eq!(tokens(&contexts), Some(65_536));
    assert_eq!(tokens(&[]), None);
}

/// La memoria de Basalt es la del modelo y la conversación: sin las reservas
/// que se dejan libres.
#[test]
fn la_memoria_de_basalt_no_cuenta_las_reservas() {
    use super::super::guided::{Certainty, GuidedMemoryPlan, GuidedPlanLevel};
    let mib = 1024 * 1024;
    let reserved = (super::super::guided::CHECKPOINT_POOL_MIB as u64
        + super::super::guided::RAM_RESERVE_PROPOSED_MIB as u64)
        * mib;
    let plan = |vram: Option<u64>, ram: Option<u64>| GuidedMemoryPlan {
        levels: [(PlanLevel::Vram, vram), (PlanLevel::Ram, ram)]
            .into_iter()
            .map(|(level, bytes)| GuidedPlanLevel {
                level,
                description: UiText::literal("x"),
                bytes,
                evidence: UiText::literal("x"),
                certainty: Certainty::Estimated,
            })
            .collect(),
        verdict: BasaltVerdict::Cards,
        verdict_simple: UiText::literal("x"),
        estimate: UiText::literal("x"),
        model_in_ram_bytes: None,
    };
    assert_eq!(
        basalt_memory(&plan(Some(10_000_000_000), Some(reserved))),
        Some(UiText::new("recommender.memory.cards").num("cardsGb", 10.0))
    );
    assert_eq!(
        basalt_memory(&plan(Some(10_000_000_000), Some(reserved + 4_000_000_000))),
        Some(
            UiText::new("recommender.memory.cardsAndRam")
                .num("cardsGb", 10.0)
                .num("ramGb", 4.0)
        )
    );
    assert_eq!(basalt_memory(&plan(Some(1), None)), None);
    assert_eq!(basalt_memory(&plan(None, Some(reserved))), None);
}

#[test]
fn golden_tabla_de_casos() {
    let summary: Vec<CaseSummary> = all_cases()
        .into_iter()
        .map(|(machine, label, out)| CaseSummary {
            machine,
            answers: label,
            recommended: out.recommended.as_ref().map(|c| c.variant_id.clone()),
            alternatives: out
                .alternatives
                .iter()
                .map(|c| c.variant_id.clone())
                .collect(),
            eligible: out.ranking.iter().filter(|c| c.eligible).count(),
            none_reason: out.none_reason.map(|reason| reason.code),
        })
        .collect();
    crate::engines::golden::assert_golden("model_recommend_cases", &summary);
}

#[test]
fn golden_recomendacion_completa() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[Use::Coding, Use::Documents], Preference::Balanced),
        Some(1500 * GIB),
    );
    let trimmed = RecommendationDto {
        ranking: out.ranking.iter().take(3).cloned().collect(),
        ..out
    };
    crate::engines::golden::assert_golden("model_recommend_report", &trimmed);
}

/// Regresión T3b (fallo de la app real con la 4b-3 a medias): el golden
/// completo no traía con valor `presentPath`, `presentNote`, `exclusion`,
/// `measured`, `published.notAppliedReason`, `cautions` ni `noneReason`
/// (el de casos es un resumen), así que la guarda TS de esas piezas nunca
/// se había validado con salida real. Dos informes REALES y completos: uno
/// en una tarjeta Ampere de 8 GB con el Qwen4 ya descargado fuera de la app
/// y una velocidad medida (exclusiones, nota, avisos, medida, cifra
/// publicada que no aplica), y el primero de la tabla de casos sin
/// recomendación posible.
#[test]
fn golden_recomendaciones_con_todos_los_campos() {
    let measured = [MeasuredSpeedDto {
        variant_id: INKLING_GSQ_ID.to_string(),
        tokens_per_second: 90.0,
        answers: 3,
        min_answers: MEASURED_MIN_ANSWERS,
        counts: true,
        first_at_ms: 1,
        last_at_ms: 3,
    }];
    let varied = run_measured(
        &one_ampere_8(),
        &answers(&[Use::Coding, Use::Documents], Preference::Balanced),
        Some(1500 * GIB),
        &[qwen4_earlier_outside()],
        &[],
        &[],
        &measured,
    );
    let all = || varied.recommended.iter().chain(varied.ranking.iter());
    assert!(all().any(|c| c.present_note.is_some() && c.present_path.is_some()));
    assert!(all().any(|c| c.exclusion.is_some()));
    assert!(all().any(|c| c.measured.is_some()));
    assert!(all().any(|c| !c.cautions.is_empty()));
    assert!(all().any(|c| {
        c.published
            .as_ref()
            .is_some_and(|p| p.not_applied_reason.is_some())
    }));
    let none = all_cases()
        .into_iter()
        .map(|(_, _, out)| out)
        .find(|out| out.none_reason.is_some())
        .expect("algún caso sin recomendación");
    // Como el golden completo: la clasificación se recorta (aquí, a los
    // candidatos que traen alguno de esos campos, más los tres primeros);
    // cada candidato es el de la salida real, sin tocar.
    let trim = |out: RecommendationDto| RecommendationDto {
        ranking: out
            .ranking
            .iter()
            .enumerate()
            .filter(|(index, c)| {
                *index < 3
                    || c.exclusion.is_some()
                        && (c.present_note.is_some()
                            || c.measured.is_some()
                            || c.published
                                .as_ref()
                                .is_some_and(|p| p.not_applied_reason.is_some()))
            })
            .map(|(_, c)| c.clone())
            .collect(),
        ..out
    };
    let (varied, none) = (trim(varied), trim(none));
    let kept = || varied.recommended.iter().chain(varied.ranking.iter());
    assert!(kept().any(|c| c.present_note.is_some() && c.present_path.is_some()));
    assert!(kept().any(|c| c.exclusion.is_some()));
    assert!(kept().any(|c| c.measured.is_some()));
    assert!(kept().any(|c| !c.cautions.is_empty()));
    assert!(kept().any(|c| {
        c.published
            .as_ref()
            .is_some_and(|p| p.not_applied_reason.is_some())
    }));
    crate::engines::golden::assert_golden("model_recommend_report_varied", &vec![varied, none]);
}

// ---------------------------------------------------------------------------
// Corrección de la validación de la fase 4: archivo fuera de la carpeta de
// la app con una versión ANTERIOR publicada, y velocidad medida.
// ---------------------------------------------------------------------------

const QWEN4: &str = "Qwen4-35B-A3B-NVFP4";
const QWEN4_ID: &str = "basalt:Qwen4-35B-A3B-NVFP4";
const INKLING_GSQ_ID: &str = "strata:inkling-2-mini/GSQ-RCO-IQ3_S";

fn candidate<'a>(out: &'a RecommendationDto, id: &str) -> &'a CandidateDto {
    out.ranking.iter().find(|c| c.variant_id == id).unwrap()
}

/// El caso real de esta máquina: el `.basalt` de la versión publicada el
/// 2026-12-05 (34 384 266 479 bytes) en una carpeta propia del usuario.
fn qwen4_earlier_outside() -> PresentBasalt {
    PresentBasalt {
        stem: QWEN4.to_string(),
        size_bytes: Some(34_384_266_479),
        path: "C:\\IA-Local\\Models\\Basalt\\Qwen4-35B-A3B-NVFP4\\Qwen4-35B-A3B-NVFP4.basalt"
            .to_string(),
        header_verified: true,
        sections: None,
    }
}

#[test]
fn version_anterior_publicada_fuera_de_la_app_cuenta_como_descargada_y_dice_donde_esta() {
    let facts = two_blackwell_16();
    let a = answers(&[], Preference::Balanced);
    let out = run_with(
        &facts,
        &a,
        Some(1500 * GIB),
        &[qwen4_earlier_outside()],
        &[],
        &[],
    );
    let qwen = candidate(&out, QWEN4_ID);
    assert!(
        qwen.present,
        "nombre + cabecera + tamaño de una versión publicada"
    );
    assert!(qwen.eligible, "{:?}", qwen.exclusion);
    assert_eq!(
        qwen.present_path.as_deref(),
        Some("C:\\IA-Local\\Models\\Basalt\\Qwen4-35B-A3B-NVFP4\\Qwen4-35B-A3B-NVFP4.basalt")
    );
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    let note = qwen.present_note.as_ref().unwrap();
    assert_eq!(note.code, "recommender.presentNote.earlier");
    let text = |name| match param(note, name) {
        crate::ui_text::UiParam::Text(value) => value.clone(),
        other => panic!("{other:?}"),
    };
    assert!(
        text("path").contains("C:\\IA-Local\\Models\\Basalt"),
        "{note:?}"
    );
    assert_eq!(
        (text("commit"), text("date")),
        ("1b30702".to_string(), "2026-12-05".to_string())
    );
    assert!(has(&qwen.cautions, "recommender.caution.earlierVersion"));
    // Sin espacio en disco sigue siendo elegible: no hay que descargar.
    let out = run_with(&facts, &a, Some(GIB), &[qwen4_earlier_outside()], &[], &[]);
    assert!(candidate(&out, QWEN4_ID).eligible);

    // La versión fijada también cuenta, con su nota.
    let mut current = qwen4_earlier_outside();
    current.size_bytes = Some(34_384_266_513);
    let out = run_with(&facts, &a, Some(1500 * GIB), &[current], &[], &[]);
    let qwen = candidate(&out, QWEN4_ID);
    assert!(qwen.present);
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    assert_eq!(
        qwen.present_note.as_ref().unwrap().code,
        "recommender.presentNote.pinned"
    );
    assert!(!has(&qwen.cautions, "recommender.caution.earlierVersion"));
}

#[test]
fn sin_cabecera_valida_o_con_otro_tamano_no_cuenta_como_descargado() {
    let facts = two_blackwell_16();
    let a = answers(&[], Preference::Balanced);
    let mut bad_header = qwen4_earlier_outside();
    bad_header.header_verified = false;
    let mut other_size = qwen4_earlier_outside();
    other_size.size_bytes = Some(34_384_266_480);
    // El empaquetado anterior (Basalt 0.7.0, 46,2 GB) no es una versión
    // registrada: tampoco cuenta.
    let mut old_format = qwen4_earlier_outside();
    old_format.size_bytes = Some(46_176_601_478);
    let mut other_name = qwen4_earlier_outside();
    other_name.stem = "Qwen4-35B-A3B-NVFP4-copia".to_string();
    for file in [bad_header, other_size, old_format, other_name] {
        let out = run_with(&facts, &a, Some(1500 * GIB), &[file.clone()], &[], &[]);
        let qwen = candidate(&out, QWEN4_ID);
        assert!(!qwen.present, "{file:?}");
        assert!(qwen.present_note.is_none());
    }
}

#[test]
fn las_secciones_de_la_cabecera_real_sustituyen_a_las_publicadas() {
    // Con secciones leídas del archivo que no reconoce el evaluador, el
    // veredicto deja de ser el de la tabla: prueba de que se usan las reales.
    let facts = two_blackwell_16();
    let a = answers(&[], Preference::Balanced);
    let base = candidate(&run(&facts, &a, Some(1500 * GIB)), QWEN4_ID).clone();
    let mut real = qwen4_earlier_outside();
    real.sections = Some(vec![ModelSection {
        name: "desconocida".to_string(),
        size_bytes: 34_384_266_479,
    }]);
    let out = run_with(&facts, &a, Some(1500 * GIB), &[real], &[], &[]);
    let with_real = candidate(&out, QWEN4_ID);
    let fit = |c: &CandidateDto| {
        criterion(c, "recommender.criterion.memoryFit")
            .unwrap()
            .value
            .clone()
    };
    assert_ne!(fit(&base), fit(with_real));
}

fn sample(profile: Option<&str>, model: Option<&str>, tps: f64, at: i64) -> SpeedSample {
    SpeedSample {
        profile_id: profile.map(str::to_string),
        model_id: model.map(str::to_string),
        tokens_per_second: tps,
        completion_tokens: Some(200),
        created_at_ms: at,
    }
}

fn qwen4_profile() -> Vec<ProfileVariant> {
    profile_variants(
        &[(
            "basalt-qwen4".to_string(),
            std::path::PathBuf::from(
                "C:\\IA-Local\\Models\\Basalt\\Qwen4-35B-A3B-NVFP4\\Qwen4-35B-A3B-NVFP4.basalt",
            ),
        )],
        &[(
            "strata-gsq".to_string(),
            "inkling-2-mini".to_string(),
            "GSQ-RCO-IQ3_S".to_string(),
        )],
    )
}

#[test]
fn perfiles_guardados_se_traducen_a_variantes_de_la_tabla() {
    let map = qwen4_profile();
    assert_eq!(
        map,
        vec![
            ProfileVariant {
                profile_id: "basalt-qwen4".to_string(),
                variant_id: QWEN4_ID.to_string()
            },
            ProfileVariant {
                profile_id: "strata-gsq".to_string(),
                variant_id: INKLING_GSQ_ID.to_string()
            },
        ]
    );
}

#[test]
fn mediana_de_lo_medido_con_minimo_ventana_y_respuestas_cortas_fuera() {
    let profiles = qwen4_profile();
    // Dos respuestas: se informa, pero no llega al mínimo y no cuenta.
    let two = [
        sample(Some("basalt-qwen4"), None, 120.0, 1),
        sample(Some("basalt-qwen4"), None, 150.0, 2),
    ];
    let m = measured_speeds(&two, &profiles);
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].answers, m[0].counts), (2, false));
    assert_eq!(m[0].tokens_per_second, 135.0);
    // Tres: mediana (impar) y fechas.
    let three = [
        sample(Some("basalt-qwen4"), None, 158.0, 30),
        sample(Some("basalt-qwen4"), None, 120.0, 10),
        sample(Some("basalt-qwen4"), None, 140.0, 20),
    ];
    let m = measured_speeds(&three, &profiles);
    assert_eq!(
        m,
        vec![MeasuredSpeedDto {
            variant_id: QWEN4_ID.to_string(),
            tokens_per_second: 140.0,
            answers: 3,
            min_answers: MEASURED_MIN_ANSWERS,
            counts: true,
            first_at_ms: 10,
            last_at_ms: 30,
        }]
    );
    // Par: media de las dos centrales.
    let mut four = three.to_vec();
    four.push(sample(Some("basalt-qwen4"), None, 150.0, 40));
    assert_eq!(
        measured_speeds(&four, &profiles)[0].tokens_per_second,
        145.0
    );
    // Las respuestas cortas (< 16 tokens), las de velocidad no válida y las
    // de un perfil/modelo desconocido no cuentan.
    let mut noisy = two.to_vec();
    let mut short = sample(Some("basalt-qwen4"), None, 999.0, 3);
    short.completion_tokens = Some(5);
    noisy.push(short);
    noisy.push(sample(Some("basalt-qwen4"), None, f64::NAN, 4));
    noisy.push(sample(Some("basalt-qwen4"), None, 0.0, 5));
    noisy.push(sample(Some("otro"), Some("desconocido"), 50.0, 6));
    let m = measured_speeds(&noisy, &profiles);
    assert_eq!(m.len(), 1, "el desconocido no aparece");
    assert_eq!(
        (m[0].answers, m[0].counts),
        (2, false),
        "ni la corta ni las no válidas"
    );
    // Ventana: solo las últimas MEASURED_WINDOW (las antiguas lentas no pesan).
    let mut many: Vec<SpeedSample> = (0..MEASURED_WINDOW as i64)
        .map(|i| sample(Some("basalt-qwen4"), None, 130.0, 1000 + i))
        .collect();
    many.extend((0..30).map(|i| sample(Some("basalt-qwen4"), None, 10.0, i)));
    let m = measured_speeds(&many, &profiles);
    assert_eq!(m[0].answers, MEASURED_WINDOW);
    assert_eq!(m[0].tokens_per_second, 130.0);
}

#[test]
fn perfil_borrado_se_reconoce_por_el_nombre_del_modelo() {
    // Caso real: la respuesta de Inkling GSQ guardada con un perfil que ya
    // no existe (`…-iq3-s-4`) y `model_id` «inkling-2-mini-gsq-rco-iq3_s».
    let rows = [
        sample(
            Some("strata-borrado-4"),
            Some("inkling-2-mini-gsq-rco-iq3_s"),
            82.8,
            1,
        ),
        sample(None, Some("inkling-2-mini-gsq-rco-iq3_s"), 80.0, 2),
        sample(None, Some("inkling-2-mini-gsq-rco-iq3_s"), 78.0, 3),
    ];
    let m = measured_speeds(&rows, &[]);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].variant_id, INKLING_GSQ_ID);
    assert_eq!(m[0].tokens_per_second, 80.0);
    // T11: el mismo archivo con llama.cpp, que lo llama como a su archivo.
    let named = |model_id| row_variant(None, Some(model_id), &[]);
    assert_eq!(
        named("Inkling-2-Mini-GSQ-RCO-IQ3_S"),
        Some("llama-cpp:Inkling-2-Mini-GSQ-RCO-IQ3_S")
    );
    // Escrito de otra forma no se sabe de cuál es; si solo hay uno, da igual.
    assert_eq!(named("INKLING-2-MINI-GSQ-RCO-IQ3_S"), None);
    assert_eq!(named("ORNITH-1.5-9b-q4_k_m"), Some(ORNITH_9B));
}

/// T11: Inkling con una tarjeta menor de la que documenta Strata. Si ya está en el
/// equipo, vale repartido; si no, no se propone bajarlo así.
#[test]
fn un_modelo_de_strata_ya_descargado_vale_repartido() {
    let facts = one_ampere_8();
    let present = [("inkling-2-mini".to_string(), "GSQ-RCO-IQ3_S".to_string())];
    let a = answers(&[], Preference::Balanced);
    let of = |present: &[(String, String)], facts: &SystemFacts| {
        let out = run_measured(facts, &a, Some(1500 * GIB), &[], present, &[], &[]);
        candidate(&out, INKLING_GSQ_ID).clone()
    };
    let here = of(&present, &facts);
    assert!(here.eligible);
    // Por detrás de lo que reparte llama.cpp.
    assert_eq!(here.speed_tier, Some(SpeedTier::MostlyRam));
    assert!(codes(&here.cautions).contains(&"recommender.caution.partlyInRam"));
    assert!(!of(&[], &facts).eligible);
    // Con 4 GB, o sin memoria para el resto, tampoco.
    let small = machine(
        vec![gpu(0, "NVIDIA GeForce GTX 1650", 4, "7.5", 13)],
        32,
        800,
    );
    assert!(!of(&present, &small).eligible);
    let tight = machine(
        vec![gpu(0, "NVIDIA GeForce RTX 3070", 8, "8.6", 13)],
        6,
        800,
    );
    assert!(!of(&present, &tight).eligible);
    // Donde cabe entero, como siempre.
    let whole = of(&present, &two_blackwell_16());
    assert_eq!(whole.speed_tier, Some(SpeedTier::AllInCards));
}

#[test]
fn programar_y_rapido_con_lo_medido_recomienda_qwen4_con_basalt() {
    // Caso de la validación: 2× RTX 5060 Ti 16 GB, el `.basalt` de Qwen4 en
    // la carpeta del usuario y lo medido en AI Workspace (Qwen4 con Basalt
    // ~120–158; Inkling GSQ con Strata ~80).
    let facts = two_blackwell_16();
    let a = answers(&[Use::Coding], Preference::Fast);
    let present = [qwen4_earlier_outside()];
    let strata_present = [("inkling-2-mini".to_string(), "GSQ-RCO-IQ3_S".to_string())];
    let installed = ["basalt".to_string(), "strata".to_string()];
    let profiles = qwen4_profile();
    let mut rows: Vec<SpeedSample> = [120.0, 158.0, 151.0, 133.0, 147.0]
        .iter()
        .enumerate()
        .map(|(i, tps)| sample(Some("basalt-qwen4"), None, *tps, i as i64))
        .collect();
    rows.extend(
        [80.0, 79.0, 82.8]
            .iter()
            .enumerate()
            .map(|(i, tps)| sample(Some("strata-gsq"), None, *tps, 100 + i as i64)),
    );
    let measured = measured_speeds(&rows, &profiles);
    assert_eq!(measured.len(), 2);

    // Sin lo medido: desde la mejora para usuarios nuevos, ya gana Qwen4 por
    // la velocidad publicada por su autor (sustituye a la aserción anterior,
    // «sin lo medido no va delante», superada por esa regla). Con lo medido,
    // gana por lo medido.
    let before = run_measured(
        &facts,
        &a,
        Some(1500 * GIB),
        &present,
        &strata_present,
        &installed,
        &[],
    );
    let before = before.recommended.unwrap();
    assert_eq!(before.variant_id, QWEN4_ID);
    assert!(before.measured.is_none());
    assert!(
        before
            .reasons
            .iter()
            .any(|r| r.code == "recommender.reason.topPublished")
    );

    let out = run_measured(
        &facts,
        &a,
        Some(1500 * GIB),
        &present,
        &strata_present,
        &installed,
        &measured,
    );
    let rec = out.recommended.unwrap();
    assert_eq!(rec.variant_id, QWEN4_ID);
    assert_eq!(rec.engine_id, "basalt");
    assert!(rec.present);
    let m = rec.measured.as_ref().unwrap();
    assert_eq!((m.tokens_per_second, m.answers), (147.0, 5));
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    use crate::ui_text::UiParam;
    assert_eq!(rec.reasons[0].code, "recommender.speed.measured");
    assert_eq!(
        param(&rec.reasons[0], "tokensPerSecond"),
        &UiParam::Int(147)
    );
    assert_eq!(param(&rec.reasons[0], "answers"), &UiParam::Int(5));
    let e = criterion(&rec, "recommender.criterion.measuredSpeed").unwrap();
    assert_eq!(e.value.code, "recommender.value.measuredCounts");
    assert_eq!(param(&e.value, "tokensPerSecond"), &UiParam::Number(147.0));
    assert_eq!(param(&e.value, "answers"), &UiParam::Int(5));
    // Inkling GSQ (medido, más lento) va detrás y lo dice en llano.
    let gsq_pos = out
        .ranking
        .iter()
        .position(|c| c.variant_id == INKLING_GSQ_ID)
        .unwrap();
    assert!(gsq_pos > 0);
    assert_eq!(
        out.ranking[gsq_pos]
            .measured
            .as_ref()
            .unwrap()
            .tokens_per_second,
        80.0
    );
    if let Some(alt) = out
        .alternatives
        .iter()
        .find(|c| c.variant_id == INKLING_GSQ_ID)
    {
        assert!(has(
            alt.difference.as_deref().unwrap(),
            "recommender.difference.slower"
        ));
    }
}

#[test]
fn lo_medido_prevalece_sobre_la_regla_relativa_dentro_del_modelo() {
    // Dentro del mismo modelo, una variante medida más rápida gana aunque la
    // regla relativa o el orden documentado dijeran otra cosa.
    let facts = big_workstation();
    let a = answers(&[], Preference::Fast);
    let measured = [MeasuredSpeedDto {
        variant_id: "strata:qwen/IQ3_S".to_string(),
        tokens_per_second: 90.0,
        answers: 3,
        min_answers: MEASURED_MIN_ANSWERS,
        counts: true,
        first_at_ms: 1,
        last_at_ms: 3,
    }];
    let out = run_measured(&facts, &a, Some(4000 * GIB), &[], &[], &[], &measured);
    let group: Vec<&CandidateDto> = out
        .ranking
        .iter()
        .filter(|c| c.eligible && c.variant_id.starts_with("strata:qwen/"))
        .collect();
    assert_eq!(
        best_in_group(&group, Preference::Fast).variant_id,
        "strata:qwen/IQ3_S"
    );
}

/// Comprobación MANUAL con los datos reales de este equipo (ignorada: lee el
/// hardware, los perfiles y los archivos reales). La base de conversaciones
/// se abre SOLO desde una COPIA (`LAWA_REAL_DB_COPY`), nunca la original.
/// `cargo test --lib recommender::tests::equipo_real -- --ignored --nocapture`
#[test]
#[ignore = "manual: datos reales del equipo (Windows, %APPDATA%)"]
fn equipo_real_programar_y_rapido() {
    let app_data = std::path::PathBuf::from(std::env::var("APPDATA").unwrap())
        .join("io.github.forjal-ai.forjalai");
    let local = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap())
        .join("io.github.forjal-ai.forjalai");
    let copy = std::env::var("LAWA_REAL_DB_COPY").expect("ruta de una COPIA de la base");
    let storage = crate::storage::StorageState::open(std::path::Path::new(&copy));
    let basalt_profiles: Vec<(String, std::path::PathBuf)> =
        crate::engines::store::ProfileStore::new(app_data.join("profiles"))
            .list()
            .unwrap()
            .into_iter()
            .map(|r| (r.profile.id, r.profile.model_path))
            .collect();
    let strata_profiles: Vec<(String, String, String)> =
        crate::engines::strata_service::StrataProfileStore::new(app_data.join("strata-profiles"))
            .list()
            .unwrap()
            .into_iter()
            .map(|r| (r.profile.id, r.profile.family, r.profile.model))
            .collect();
    let rows = storage.speed_samples(SPEED_SAMPLES_READ);
    println!("respuestas con velocidad en la base: {}", rows.len());
    for row in &rows {
        println!(
            "  {:?} {:?} {} tok/s ({:?} tokens)",
            row.profile_id, row.model_id, row.tokens_per_second, row.completion_tokens
        );
    }
    let gathered = gather_local(GatherRequest {
        basalt_profiles,
        strata_profiles,
        llama_profiles: Vec::new(),
        app_local_data: Some(local.clone()),
        engines_root: Some(local.join("engines")),
        speed_rows: rows,
        usage_rows: storage.answer_counts(),
        user_folders: Vec::new(),
    });
    println!(
        "presentes Basalt: {:#?}",
        gathered
            .present_basalt
            .iter()
            .map(|p| (&p.stem, p.size_bytes, p.header_verified, &p.path))
            .collect::<Vec<_>>()
    );
    println!("presentes Strata: {:?}", gathered.present_strata);
    println!("instalados: {:?}", gathered.installed);
    println!("medido: {:?}", gathered.measured);
    let facts = crate::system::cache::SystemFactsCache::new()
        .resolve(false, false, Some(&app_data))
        .facts;
    let env = env();
    let a = answers(&[Use::Coding], Preference::Fast);
    let out =
        recommend(&gathered.input(&facts, &a, env.basalt.as_ref(), env.strata.as_ref(), None));
    let qwen = candidate(&out, QWEN4_ID);
    println!(
        "Qwen4 NVFP4: presente={} elegible={} motivo={:?} rapidez={:?}\n  nota={:?}",
        qwen.present, qwen.eligible, qwen.exclusion, qwen.speed_tier, qwen.present_note
    );
    for (i, c) in out
        .ranking
        .iter()
        .filter(|c| c.eligible)
        .take(8)
        .enumerate()
    {
        println!(
            "{}. {} [{:?}] medido={:?} usos={} presente={}",
            i + 1,
            c.variant_id,
            c.speed_tier,
            c.measured
                .as_ref()
                .map(|m| (m.tokens_per_second, m.answers)),
            c.uses_score,
            c.present
        );
    }
    println!(
        "recomendado: {:?}",
        out.recommended.as_ref().map(|c| &c.variant_id)
    );
}

// ---------------------------------------------------------------------------
// Segunda validación: la tabla n-gram leída del disco es neutra.
// ---------------------------------------------------------------------------

#[test]
fn qwen4_nvfp4_en_dos_tarjetas_de_16_gb_es_todo_en_las_tarjetas() {
    // Núcleo y expertos caben en 2×16 GB (colocación por secciones de
    // T1.6B); la tabla n-gram se lee del SSD (`ple-io direct`): modo normal
    // documentado, no un desbordamiento.
    let facts = two_blackwell_16();
    let out = run(
        &facts,
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    let qwen = candidate(&out, QWEN4_ID);
    assert!(qwen.eligible, "{:?}", qwen.exclusion);
    assert_eq!(qwen.speed_tier, Some(SpeedTier::AllInCards));
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    let fit = criterion(qwen, "recommender.criterion.memoryFit").unwrap();
    assert_eq!(
        param(&fit.value, "verdict"),
        &crate::ui_text::UiParam::Text("CardsRamDisk".to_string()),
        "el veredicto de T1.6B no cambia: {:?}",
        fit.value
    );
    assert!(has(&qwen.reasons, "recommender.reason.tableFromDisk"));
    assert!(!has(&qwen.reasons, "recommender.speed.withDiskReads"));
}

#[test]
fn con_expertos_en_la_memoria_del_equipo_es_tarjetas_y_memoria() {
    // 1× RTX 5060 Ti 16 GB: los expertos de Qwen4 no caben en la tarjeta y
    // van a la memoria del equipo → tarjetas + memoria (no «disco»).
    let facts = machine(
        vec![gpu(0, "NVIDIA GeForce RTX 5060 Ti", 16, "12.0", 13)],
        64,
        1500,
    );
    let out = run(
        &facts,
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    let qwen = candidate(&out, QWEN4_ID);
    assert!(qwen.eligible, "{:?}", qwen.exclusion);
    assert_eq!(qwen.speed_tier, Some(SpeedTier::CardsAndRam));
}

#[test]
fn ninguna_familia_de_basalt_con_colocacion_conocida_queda_en_el_nivel_de_disco() {
    for facts in [two_blackwell_16(), big_workstation()] {
        let out = run(
            &facts,
            &answers(&[], Preference::Balanced),
            Some(4000 * GIB),
        );
        for c in out
            .ranking
            .iter()
            .filter(|c| c.eligible && c.engine_id == "basalt")
        {
            if c.speed_tier == Some(SpeedTier::WithDiskReads) {
                // Solo sin colocación por secciones (sin tamaños publicados).
                let pack = match &crate::engines::model_knowledge::VARIANTS
                    .iter()
                    .find(|v| v.id == c.variant_id)
                    .unwrap()
                    .download
                {
                    Download::BasaltPack(pack) => *pack,
                    _ => unreachable!(),
                };
                assert!(pack.sections.is_empty(), "{}", c.variant_id);
            }
        }
    }
}

/// El equipo del caso real (2026-12-18): 16 GB de RAM y una RTX 3060 de 12 GB.
/// La app recomendaba Gyro-S (27,6 GB) porque la suma de toda la memoria daba
/// 29,8 GB, y al arrancarlo el equipo se bloqueaba.
#[test]
fn gyro_no_se_recomienda_en_un_equipo_de_16_gb_con_una_tarjeta_de_12() {
    const GYRO: &str = "strata:gyro/Gyro-S";
    let all = answers(&[], Preference::Balanced);
    let of = |ram_gib: u64, present: bool| {
        let facts = machine(
            vec![gpu(0, "NVIDIA GeForce RTX 3060", 12, "8.6", 13)],
            ram_gib,
            500,
        );
        let present: Vec<(String, String)> = present
            .then(|| ("gyro".to_string(), "Gyro-S".to_string()))
            .into_iter()
            .collect();
        let out = run_with(&facts, &all, Some(500 * GIB), &[], &present, &[]);
        candidate(&out, GYRO).clone()
    };
    let here = of(16, false);
    assert!(!here.eligible);
    assert_eq!(
        here.exclusion.expect("motivo").code,
        "recommender.exclusion.doesNotFit"
    );
    // Con 32 GB sí cabe, y se avisa de la copia que escribe al prepararlo.
    let copy = |c: &CandidateDto| {
        c.cautions
            .iter()
            .any(|text| text.code == "recommender.caution.lowRamCopy")
    };
    let roomy = of(32, false);
    assert!(roomy.eligible, "{:?}", roomy.exclusion);
    assert!(copy(&roomy));
    assert!(!copy(&of(32, true)), "ya preparado");
    assert!(!copy(&of(64, false)), "con RAM de sobra no hay copia");
}

#[test]
fn strata_la_tabla_en_el_ssd_no_cuenta_para_la_rapidez() {
    // Gyro (Flash-Next con tabla n-gram de 28 GB en el SSD) y Hy4 (shard
    // Engram en el SSD): la rapidez sale del criterio de memoria documentado,
    // que no incluye esos archivos. Nunca «con lecturas de disco».
    let facts = big_workstation();
    let out = run(
        &facts,
        &answers(&[], Preference::Balanced),
        Some(4000 * GIB),
    );
    let tier = |id: &str| candidate(&out, id).speed_tier;
    assert_eq!(tier("strata:gyro/Gyro-S"), Some(SpeedTier::CardsAndRam));
    assert_eq!(tier("strata:gyro/Gyro-M"), Some(SpeedTier::CardsAndRam));
    assert_eq!(tier("strata:hy4-flash/SQ-64"), Some(SpeedTier::CardsAndRam));
    assert!(
        out.ranking
            .iter()
            .filter(|c| c.engine_id == "strata")
            .all(|c| c.speed_tier != Some(SpeedTier::WithDiskReads))
    );
}

#[test]
fn lo_medido_por_debajo_del_minimo_se_ensena_pero_no_cambia_nada() {
    // Caso real de este equipo: 1 respuesta de Inkling GSQ (82,8) y 2 de
    // UD-Q4_K_XL (48,9 y 50): por debajo del mínimo de 3.
    let rows = [
        sample(
            Some("borrado-4"),
            Some("inkling-2-mini-gsq-rco-iq3_s"),
            82.8,
            3,
        ),
        sample(None, Some("inkling-2-mini-ud-q4_k_xl"), 48.9, 1),
        sample(None, Some("inkling-2-mini-ud-q4_k_xl"), 50.0, 2),
    ];
    let measured = measured_speeds(&rows, &[]);
    assert_eq!(measured.len(), 2);
    assert!(measured.iter().all(|m| !m.counts));
    let facts = two_blackwell_16();
    let a = answers(&[Use::Coding], Preference::Fast);
    let without = run(&facts, &a, Some(1500 * GIB));
    let with = run_measured(&facts, &a, Some(1500 * GIB), &[], &[], &[], &measured);
    let ids = |out: &RecommendationDto| {
        out.ranking
            .iter()
            .map(|c| c.variant_id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&without), ids(&with), "no cambia el orden");
    let gsq = candidate(&with, INKLING_GSQ_ID);
    let m = gsq.measured.as_ref().unwrap();
    assert_eq!((m.tokens_per_second, m.answers, m.counts), (82.8, 1, false));
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    assert!(
        !has(&gsq.reasons, "recommender.speed.measured"),
        "Sencillo no lo dice"
    );
    let evidence = criterion(gsq, "recommender.criterion.measuredSpeed").unwrap();
    assert_eq!(
        evidence.value.code, "recommender.value.measuredNotCounted",
        "{:?}",
        evidence.value
    );
}

// ---------------------------------------------------------------------------
// Usuario NUEVO (sin medidas): motor hecho para la tarjeta, velocidad
// publicada por el autor y desempates según la preferencia.
// ---------------------------------------------------------------------------

#[test]
fn equipo_nuevo_2x16_programar_y_rapido_es_qwen4_con_basalt() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[Use::Coding], Preference::Fast),
        Some(1500 * GIB),
    );
    let rec = out.recommended.unwrap();
    assert_eq!(rec.variant_id, QWEN4_ID);
    assert!(rec.engine_for_card);
    let p = rec.published.as_ref().unwrap();
    assert!(p.applies);
    assert_eq!(p.tokens_per_second, 445.0);
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    use crate::ui_text::UiParam;
    assert!(has(&rec.reasons, "recommender.reason.topPublished"));
    assert!(has(&rec.reasons, "recommender.reason.engineForCard"));
    // Avanzado: cifra, hardware y fuente.
    let e = criterion(&rec, "recommender.criterion.publishedSpeed").unwrap();
    assert_eq!(e.value.code, "recommender.value.publishedApplies");
    assert_eq!(param(&e.value, "tokensPerSecond"), &UiParam::Number(445.0));
    // T3b 4b-1 (revisión): la prueba y el equipo ya no son frases en
    // español sino códigos (antes: «hardware» contenía «RTX 5090»).
    assert!(matches!(param(&e.value, "hardware"),
        UiParam::Ui(h) if h.code == "recommender.publishedHardware.rtx5090At400W" && h.params.is_empty()));
    assert!(matches!(param(&e.value, "test"),
        UiParam::Ui(t) if t.code == "recommender.publishedTest.conversationDflash2Default"));
    assert_eq!(
        p.hardware.code,
        "recommender.publishedHardware.rtx5090At400W"
    );
    assert_eq!(
        p.test.code,
        "recommender.publishedTest.conversationDflash2Default"
    );
    assert!(e.source.has("cite.basalt.speedQwen4"));
    // Sencillo nunca da la cifra publicada como si fuera de este equipo:
    // ningún porqué lleva el número 445.
    assert!(rec.reasons.iter().flat_map(|r| r.params.values()).all(
        |v| !matches!(v, UiParam::Number(n) if *n == 445.0) && !matches!(v, UiParam::Int(445))
    ));
}

#[test]
fn estacion_2x96_mas_calidad_no_es_la_gemma_12b_sino_la_mayor_que_cabe() {
    let out = run(
        &big_workstation(),
        &answers(&[], Preference::Quality),
        Some(4000 * GIB),
    );
    let rec = out.recommended.unwrap();
    assert_ne!(rec.base_id, "gemma4-12b");
    assert_eq!(rec.declared_billions, Some(35.0));
    // A igual tamaño declarado (Qwen4 y Qwen3.6: 35B), el archivo mayor:
    // Qwen4 MXFP8 («closer to BF16»).
    assert_eq!(rec.variant_id, "basalt:Qwen4-35B-A3B-MXFP8");
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    let size = criterion(&rec, "recommender.criterion.declaredSize").unwrap();
    assert_eq!(size.value.code, "recommender.value.declaredSize");
    assert_eq!(
        param(&size.value, "billions"),
        &crate::ui_text::UiParam::Number(35.0)
    );
}

#[test]
fn la_cifra_publicada_solo_ordena_con_tarjeta_de_la_misma_familia_y_encaje_completo() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Fast),
        Some(1500 * GIB),
    );
    // Qwen3.6 publica 544 pero su encaje es parcial (memoria de la
    // conversación sin cifra documentada): se informa y no ordena.
    let q36 = candidate(&out, "basalt:Qwen3.6-35B-A3B-NVFP4");
    let p = q36.published.as_ref().unwrap();
    assert!(!p.applies);
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    assert_eq!(
        p.not_applied_reason.as_ref().unwrap().code,
        "recommender.notApplied.fitIncomplete"
    );
    assert!(!has(&q36.reasons, "recommender.reason.topPublished"));
    // Qwen4 en una sola tarjeta de 16 GB: no cabe entero → no ordena.
    let one = machine(
        vec![gpu(0, "NVIDIA GeForce RTX 5060 Ti", 16, "12.0", 13)],
        64,
        1500,
    );
    let out = run(&one, &answers(&[], Preference::Fast), Some(1500 * GIB));
    let qwen = candidate(&out, QWEN4_ID);
    assert!(!qwen.published.as_ref().unwrap().applies);
    // Sin tarjeta de la misma familia (Ampere): nunca aplica.
    let out = run(
        &one_ampere_8(),
        &answers(&[], Preference::Fast),
        Some(1500 * GIB),
    );
    assert!(
        out.ranking
            .iter()
            .filter_map(|c| c.published.as_ref())
            .all(|p| !p.applies)
    );
}

#[test]
fn medido_aqui_va_antes_que_lo_publicado() {
    // Prioridad declarada: una medida propia que cuenta (Inkling GSQ con
    // Strata, 80) va delante de una cifra publicada (Qwen4, 445).
    let measured = [MeasuredSpeedDto {
        variant_id: INKLING_GSQ_ID.to_string(),
        tokens_per_second: 80.0,
        answers: 3,
        min_answers: MEASURED_MIN_ANSWERS,
        counts: true,
        first_at_ms: 1,
        last_at_ms: 3,
    }];
    let out = run_measured(
        &two_blackwell_16(),
        &answers(&[Use::Coding], Preference::Fast),
        Some(1500 * GIB),
        &[],
        &[],
        &[],
        &measured,
    );
    assert_eq!(out.recommended.unwrap().variant_id, INKLING_GSQ_ID);
}

#[test]
fn motor_hecho_para_la_tarjeta_solo_basalt_en_blackwell() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    for c in out
        .ranking
        .iter()
        .filter(|c| c.engine_status == EngineStatus::Compatible)
    {
        assert_eq!(
            c.engine_for_card,
            c.engine_id == "basalt",
            "{}",
            c.variant_id
        );
    }
    let basalt = out
        .ranking
        .iter()
        .find(|c| c.engine_id == "basalt")
        .unwrap();
    assert!(basalt.evidence.iter().any(|e| e.criterion.code
        == "recommender.criterion.engineForCard"
        && e.source.carries("12.0")));
    // Strata (7.5–12.0) es genérico: nunca «hecho para tu tarjeta».
    let out = run(
        &one_ampere_8(),
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    assert!(out.ranking.iter().all(|c| !c.engine_for_card));
}

#[test]
fn uso_en_este_equipo_por_perfil_o_nombre_del_modelo() {
    let profiles = qwen4_profile();
    let rows = [
        UsageRow {
            profile_id: Some("basalt-qwen4".into()),
            model_id: None,
            answers: 7,
        },
        UsageRow {
            profile_id: Some("borrado".into()),
            model_id: Some("Qwen4-35B-A3B-NVFP4".into()),
            answers: 2,
        },
        UsageRow {
            profile_id: Some("strata-gsq".into()),
            model_id: None,
            answers: 1,
        },
        UsageRow {
            profile_id: None,
            model_id: Some("desconocido".into()),
            answers: 9,
        },
    ];
    assert_eq!(
        answer_usage(&rows, &profiles),
        vec![
            VariantUsage {
                variant_id: QWEN4_ID.into(),
                answers: 9
            },
            VariantUsage {
                variant_id: INKLING_GSQ_ID.into(),
                answers: 1
            },
        ]
    );
}

#[test]
fn la_diferencia_dice_de_donde_sale_la_comparacion_de_rapidez() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[Use::Coding], Preference::Fast),
        Some(1500 * GIB),
    );
    let rec = out.recommended.clone().unwrap();
    // Las dos alternativas tienen cifra publicada aplicable: «según su autor».
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    for alt in &out.alternatives {
        let parts = alt.difference.as_deref().unwrap();
        assert!(
            has(parts, "recommender.difference.slowerByAuthor"),
            "{parts:?}"
        );
        assert!(
            !has(parts, "recommender.difference.slower")
                && !has(parts, "recommender.difference.faster"),
            "{parts:?}"
        );
    }
    // Mezcla (una con cifra publicada, otra sin ella, mismo nivel): no se
    // afirma ninguna diferencia de rapidez.
    let mut alt = rec.clone();
    alt.variant_id = "otra".to_string();
    alt.published = None;
    let parts = super::difference(&alt, &rec);
    for code in [
        "recommender.difference.faster",
        "recommender.difference.slower",
        "recommender.difference.fasterByAuthor",
        "recommender.difference.slowerByAuthor",
    ] {
        assert!(!has(&parts, code), "{parts:?}");
    }
}

#[test]
fn la_cifra_publicada_exige_cada_condicion_por_separado() {
    // Prueba directa de la regla (hoy Basalt solo corre en 12.0, así que la
    // condición de familia no se puede aislar con el recomendador completo).
    let figure = crate::engines::model_knowledge::published_speed(QWEN4_ID).unwrap();
    let blackwell = two_blackwell_16();
    let ampere = one_ampere_8();
    let all = Some(SpeedTier::AllInCards);
    assert_eq!(
        super::published_not_applied(figure, &blackwell, all, true),
        None
    );
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    assert_eq!(
        super::published_not_applied(figure, &ampere, all, true),
        Some("recommender.notApplied.otherFamily")
    );
    assert_eq!(
        super::published_not_applied(figure, &blackwell, Some(SpeedTier::CardsAndRam), true),
        Some("recommender.notApplied.notAllInCards")
    );
    assert_eq!(
        super::published_not_applied(figure, &blackwell, all, false),
        Some("recommender.notApplied.fitIncomplete")
    );
    // Una tarjeta Blackwell de OTRO fabricante no cuenta: solo NVIDIA.
    let mut other = blackwell.clone();
    for gpu in &mut other.gpus {
        gpu.vendor = crate::engines::system_facts::GpuVendor::Amd;
    }
    assert!(super::published_not_applied(figure, &other, all, true).is_some());
}

#[test]
fn con_medida_propia_que_cuenta_no_se_cita_al_autor_en_sencillo() {
    let measured = [MeasuredSpeedDto {
        variant_id: QWEN4_ID.to_string(),
        tokens_per_second: 142.0,
        answers: 3,
        min_answers: MEASURED_MIN_ANSWERS,
        counts: true,
        first_at_ms: 1,
        last_at_ms: 3,
    }];
    let out = run_measured(
        &two_blackwell_16(),
        &answers(&[Use::Coding], Preference::Fast),
        Some(1500 * GIB),
        &[],
        &[],
        &[],
        &measured,
    );
    let rec = out.recommended.unwrap();
    assert_eq!(rec.variant_id, QWEN4_ID);
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    assert!(has(&rec.reasons, "recommender.speed.measured"));
    assert!(!has(&rec.reasons, "recommender.reason.topPublished"));
    // La cifra publicada sigue en Avanzado (solo se informa).
    assert!(rec.published.as_ref().is_some_and(|p| p.applies));
}

// ---------------------------------------------------------------------------
// Revisión del informe de usuarios nuevos: encaje comprobado del todo antes
// que «motor hecho para la tarjeta», y «más calidad» dentro del mejor nivel.
// ---------------------------------------------------------------------------

/// Presencia de la versión `c` (archivo de Basalt o modelo de Strata).
fn make_present(c: &CandidateDto) -> (Vec<PresentBasalt>, Vec<(String, String)>) {
    match &c.action {
        ModelAction::BasaltPack { pack_id } => (vec![basalt_pack_present(pack_id)], vec![]),
        ModelAction::StrataModel { family, model } => {
            (vec![], vec![(family.clone(), model.clone())])
        }
        // Estas pruebas no pasan el manifiesto de llama.cpp: nunca se elige.
        ModelAction::GgufModel { .. } => unreachable!(),
    }
}

#[test]
fn equipo_1x16_poca_ram_gana_el_encaje_comprobado_del_todo() {
    let facts = blackwell_16_little_ram();
    for (label, a) in answer_sets() {
        let out = run(&facts, &a, Some(800 * GIB));
        let rec = out.recommended.unwrap();
        assert!(rec.fit_complete, "{label}: {}", rec.variant_id);
        assert_ne!(rec.variant_id, "basalt:Gemma-4-12B-it-F8", "{label}");
    }
    // La Gemma 12B con Basalt sigue elegible, con encaje solo del modelo, y
    // Avanzado lo dice.
    let out = run(&facts, &answers(&[], Preference::Balanced), Some(800 * GIB));
    let gemma = candidate(&out, "basalt:Gemma-4-12B-it-F8");
    assert!(gemma.eligible && !gemma.fit_complete);
    assert!(
        gemma
            .evidence
            .iter()
            .any(|e| e.criterion.code == "recommender.criterion.fitChecked"
                && e.value.code == "recommender.value.fitModelOnly")
    );
    let rec = out.recommended.unwrap();
    assert_eq!(rec.variant_id, "strata:inkling-2-mini/SQ-10");
    assert!(
        rec.evidence
            .iter()
            .any(|e| e.criterion.code == "recommender.criterion.fitChecked"
                && e.value.code == "recommender.value.fitStrataComplete")
    );
}

#[test]
fn equipo_2x16_mas_calidad_es_qwen4_nvfp4_dentro_de_su_mejor_nivel() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Quality),
        Some(1500 * GIB),
    );
    let rec = out.recommended.clone().unwrap();
    assert_eq!(
        rec.variant_id, QWEN4_ID,
        "no Qwen3.6 ni la MXFP8 que baja de nivel"
    );
    assert_eq!(rec.speed_tier, Some(SpeedTier::AllInCards));
    // La MXFP8 (más calidad documentada) baja de nivel en 2×16: no compite.
    let mxfp8 = candidate(&out, "basalt:Qwen4-35B-A3B-MXFP8");
    assert!(mxfp8.eligible);
    assert_eq!(mxfp8.speed_tier, Some(SpeedTier::CardsAndRam));
    assert_eq!(mxfp8.rank, None);
    // Con Qwen4 ya descargado: se queda Qwen4.
    let out = run_with(
        &two_blackwell_16(),
        &answers(&[], Preference::Quality),
        Some(1500 * GIB),
        &[basalt_pack_present(QWEN4)],
        &[],
        &[],
    );
    let rec = out.recommended.unwrap();
    assert_eq!(rec.variant_id, QWEN4_ID);
    assert!(rec.present);
}

#[test]
fn mas_calidad_dentro_del_modelo_solo_mira_el_mejor_nivel() {
    let out = run(
        &big_workstation(),
        &answers(&[], Preference::Quality),
        Some(4000 * GIB),
    );
    let group: Vec<&CandidateDto> = out
        .ranking
        .iter()
        .filter(|c| c.eligible && c.base_id == "qwen4-35b-a3b" && c.engine_id == "basalt")
        .collect();
    assert_eq!(group.len(), 2);
    // Mismo nivel (2×96): gana la de más calidad documentada (MXFP8).
    assert_eq!(
        best_in_group(&group, Preference::Quality).variant_id,
        "basalt:Qwen4-35B-A3B-MXFP8"
    );
    // Si la MXFP8 baja de nivel, gana la NVFP4 aunque documente menos calidad.
    let mut lower: Vec<CandidateDto> = group.iter().map(|c| (*c).clone()).collect();
    for c in &mut lower {
        if c.variant_id.ends_with("MXFP8") {
            c.speed_tier = Some(SpeedTier::CardsAndRam);
        }
    }
    let refs: Vec<&CandidateDto> = lower.iter().collect();
    assert_eq!(
        best_in_group(&refs, Preference::Quality).variant_id,
        QWEN4_ID
    );
}

#[test]
fn mas_calidad_nunca_propone_descargar_otro_modelo_del_mismo_tamano_declarado() {
    // Para cada equipo de la tabla y cada respuesta con «más calidad»: se da
    // por descargada, una a una, cada versión elegida con tamaño declarado;
    // la recomendación nunca es OTRO modelo sin descargar del mismo tamaño
    // con los mismos usos y el mismo nivel de rapidez (es un DESEMPATE: el
    // nivel de rapidez va antes; ese caso se prueba aparte).
    for (machine, make, disk) in MACHINES {
        let facts = make();
        for (label, a) in answer_sets()
            .into_iter()
            .filter(|(_, a)| a.preference == Preference::Quality)
        {
            let base = run(&facts, &a, Some(disk * GIB));
            for x in base.ranking.iter().filter(|c| c.rank.is_some()) {
                let Some(size) = x.declared_billions else {
                    continue;
                };
                let (pb, ps) = make_present(x);
                let out = run_with(&facts, &a, Some(disk * GIB), &pb, &ps, &[]);
                let rec = out.recommended.unwrap();
                let tie = rec.uses_score == x.uses_score && rec.speed_tier == x.speed_tier;
                assert!(
                    !tie || rec.present
                        || rec.base_id == x.base_id
                        || rec.declared_billions != Some(size),
                    "{machine} / {label}: con {} descargado propone {}",
                    x.variant_id,
                    rec.variant_id
                );
            }
        }
    }
}

#[test]
fn el_ranking_de_avanzado_sigue_el_orden_de_la_recomendacion() {
    for (machine, label, out) in all_cases() {
        let ranked: Vec<&CandidateDto> = out.ranking.iter().filter(|c| c.rank.is_some()).collect();
        // Puestos 1..n, al principio y seguidos.
        for (i, c) in ranked.iter().enumerate() {
            assert_eq!(c.rank, Some(i as u32 + 1), "{machine} / {label}");
            assert_eq!(
                out.ranking[i].variant_id, c.variant_id,
                "{machine} / {label}"
            );
        }
        if let Some(rec) = &out.recommended {
            assert_eq!(
                out.ranking[0].variant_id, rec.variant_id,
                "{machine} / {label}"
            );
            assert_eq!(rec.rank, Some(1));
        }
        for (i, alt) in out.alternatives.iter().enumerate() {
            assert_eq!(
                out.ranking[i + 1].variant_id,
                alt.variant_id,
                "{machine} / {label}"
            );
            assert_eq!(alt.rank, Some(i as u32 + 2));
        }
        // Una versión elegida por modelo y motor; las demás, sin puesto.
        for c in &ranked {
            assert_eq!(
                ranked
                    .iter()
                    .filter(|o| o.base_id == c.base_id && o.engine_id == c.engine_id)
                    .count(),
                1
            );
        }
        assert!(
            out.ranking
                .iter()
                .filter(|c| !c.eligible)
                .all(|c| c.rank.is_none())
        );
    }
}

#[test]
fn primer_desempate_encaje_completo_y_en_calidad_lo_descargado_del_mismo_tamano() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    let mut a = out.recommended.clone().unwrap();
    a.measured = None;
    a.published = None;
    a.present = false;
    a.answers_here = 0;
    a.engine_installed = false;
    a.engine_for_card = false;
    a.fit_complete = false;
    a.declared_billions = Some(35.0);
    a.download_bytes = Some(20);
    let mut b = a.clone();
    b.variant_id = "z".to_string();
    b.base_id = "otro".to_string();
    let first =
        |x: &CandidateDto, y: &CandidateDto, p| cross_order(x, y, p) == std::cmp::Ordering::Less;
    // Encaje completo > motor hecho para la tarjeta (y > ya descargado).
    let mut x = a.clone();
    x.fit_complete = true;
    let mut y = b.clone();
    y.engine_for_card = true;
    y.present = true;
    for p in [Preference::Fast, Preference::Balanced] {
        assert!(first(&x, &y, p));
    }
    // «Más calidad», mismo tamaño declarado: lo descargado va antes incluso
    // que el encaje completo.
    let mut kept = b.clone();
    kept.present = true;
    assert!(first(&kept, &x, Preference::Quality));
    // … pero no con otro tamaño declarado, ni fuera de «más calidad».
    let mut smaller = kept.clone();
    smaller.declared_billions = Some(12.0);
    assert!(first(&x, &smaller, Preference::Quality));
    assert!(first(&x, &kept, Preference::Balanced));
}

#[test]
fn mas_calidad_el_nivel_de_rapidez_va_antes_que_lo_ya_descargado_del_mismo_tamano() {
    // Límite declarado: con Qwen3.6 de Strata ya descargado (sobre todo en la
    // memoria del equipo en 2×16), «más calidad» propone Qwen4 con Basalt
    // (todo en las tarjetas, mismo tamaño declarado): el nivel de rapidez es
    // criterio principal y el «ya descargado del mismo tamaño», desempate.
    let out = run_with(
        &two_blackwell_16(),
        &answers(&[], Preference::Quality),
        Some(1500 * GIB),
        &[],
        &[("qwen36".to_string(), "Q8_0".to_string())],
        &[],
    );
    let rec = out.recommended.clone().unwrap();
    assert_eq!(rec.variant_id, QWEN4_ID);
    let q36 = candidate(&out, "strata:qwen36/Q8_0");
    assert!(q36.present && q36.speed_tier < rec.speed_tier);
}

#[test]
fn mas_calidad_dentro_del_mismo_modelo_propone_la_version_de_mas_calidad_del_mismo_nivel() {
    // Comportamiento declarado (pendiente de confirmar por el usuario): en
    // 2×96, con Qwen4 NVFP4 ya descargado, «más calidad» propone Qwen4 MXFP8
    // (mismo modelo, mismo nivel, más calidad documentada: «closer to BF16»).
    // La regla «no proponer otro del mismo tamaño declarado» es entre
    // modelos distintos; dentro del modelo manda la calidad documentada.
    let out = run_with(
        &big_workstation(),
        &answers(&[], Preference::Quality),
        Some(4000 * GIB),
        &[basalt_pack_present(QWEN4)],
        &[],
        &[],
    );
    let rec = out.recommended.unwrap();
    assert_eq!(rec.variant_id, "basalt:Qwen4-35B-A3B-MXFP8");
    assert!(!rec.present);
}

// ---------------------------------------------------------------------------
// Alternativa YA DESCARGADA cuando la recomendación exige descargar.
// ---------------------------------------------------------------------------

#[test]
fn con_qwen36_de_strata_descargado_aparece_como_alternativa_para_empezar_ya() {
    let out = run_with(
        &two_blackwell_16(),
        &answers(&[], Preference::Quality),
        Some(1500 * GIB),
        &[],
        &[("qwen36".to_string(), "Q8_0".to_string())],
        &[],
    );
    let rec = out.recommended.clone().unwrap();
    assert_eq!(rec.variant_id, QWEN4_ID);
    assert!(!rec.present);
    assert_eq!(out.alternatives.len(), 2);
    // El primer hueco sigue siendo la siguiente opción del ranking.
    assert_eq!(out.alternatives[0].variant_id, out.ranking[1].variant_id);
    let ready = &out.alternatives[1];
    assert_eq!(ready.variant_id, "strata:qwen36/Q8_0");
    assert!(ready.present);
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    // (La frase unida, «Ya lo tienes descargado: puedes empezar ahora; usa
    // el motor Strata; …», la redacta y la prueba el front.)
    let parts = ready.difference.as_deref().unwrap();
    assert_eq!(
        parts.iter().map(|p| p.code).collect::<Vec<_>>(),
        [
            "recommender.difference.alreadyDownloaded",
            "recommender.difference.otherEngine",
            "recommender.difference.engineNotForCard",
            "recommender.difference.slower",
        ]
    );
    assert_eq!(
        param(&parts[1], "engine"),
        &crate::ui_text::UiParam::Text("Strata".to_string())
    );
    // Conserva su puesto real en el ranking (no se inventa uno).
    let in_ranking = candidate(&out, "strata:qwen36/Q8_0");
    assert_eq!(ready.rank, in_ranking.rank);
}

#[test]
fn con_qwen4_nvfp4_descargado_la_misma_familia_aparece_como_alternativa() {
    let out = run_with(
        &big_workstation(),
        &answers(&[], Preference::Quality),
        Some(4000 * GIB),
        &[basalt_pack_present(QWEN4)],
        &[],
        &[],
    );
    let rec = out.recommended.clone().unwrap();
    assert_eq!(rec.variant_id, "basalt:Qwen4-35B-A3B-MXFP8");
    let ready = &out.alternatives[1];
    assert_eq!(ready.variant_id, QWEN4_ID, "otra versión del mismo modelo");
    assert_eq!(ready.rank, None, "no compite como modelo: es otra versión");
    // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
    assert_eq!(
        ready
            .difference
            .as_deref()
            .unwrap()
            .iter()
            .map(|p| p.code)
            .collect::<Vec<_>>(),
        [
            "recommender.difference.alreadyDownloaded",
            "recommender.difference.lessQuality",
        ]
    );
}

#[test]
fn si_hay_algo_descargado_elegible_y_la_recomendacion_exige_descargar_siempre_se_ofrece() {
    // Propiedad sobre todos los equipos y respuestas de la tabla: se da por
    // descargada, una a una, cada opción elegible.
    for (machine, make, disk) in MACHINES {
        let facts = make();
        for (label, a) in answer_sets() {
            let base = run(&facts, &a, Some(disk * GIB));
            for x in base.ranking.iter().filter(|c| c.eligible) {
                let (pb, ps) = make_present(x);
                let out = run_with(&facts, &a, Some(disk * GIB), &pb, &ps, &[]);
                let rec = out.recommended.unwrap();
                if rec.present {
                    continue;
                }
                let ready = out.alternatives.iter().find(|alt| alt.present);
                assert!(
                    ready.is_some(),
                    "{machine} / {label}: con {} descargado no se ofrece",
                    x.variant_id
                );
                let ready = ready.unwrap();
                assert!(ready.eligible);
                // T3b 4b-1 (D6 A): antes comprobaba la frase en español; ahora el código.
                let parts = ready.difference.as_deref().unwrap();
                assert_eq!(parts[0].code, "recommender.difference.alreadyDownloaded");
                // Nunca habla de descargas en la alternativa ya descargada.
                assert!(
                    !has(parts, "recommender.difference.smallerDownload")
                        && !has(parts, "recommender.difference.largerDownload")
                );
                assert!(out.alternatives.len() <= 2);
            }
        }
    }
}

#[test]
fn sin_nada_descargado_o_con_la_recomendada_descargada_no_cambia_nada() {
    // Sin presencia: las alternativas son las dos siguientes del ranking.
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Quality),
        Some(1500 * GIB),
    );
    let ids: Vec<&str> = out
        .alternatives
        .iter()
        .map(|c| c.variant_id.as_str())
        .collect();
    let next: Vec<&str> = out.ranking[1..3]
        .iter()
        .map(|c| c.variant_id.as_str())
        .collect();
    assert_eq!(ids, next);
    // La recomendada ya descargada: no hace falta ofrecer otra descargada.
    let out = run_with(
        &two_blackwell_16(),
        &answers(&[], Preference::Quality),
        Some(1500 * GIB),
        &[basalt_pack_present(QWEN4)],
        &[("qwen36".to_string(), "Q8_0".to_string())],
        &[],
    );
    assert!(out.recommended.as_ref().unwrap().present);
    let ids: Vec<&str> = out
        .alternatives
        .iter()
        .map(|c| c.variant_id.as_str())
        .collect();
    let next: Vec<&str> = out.ranking[1..3]
        .iter()
        .map(|c| c.variant_id.as_str())
        .collect();
    assert_eq!(ids, next);
}

// ---------------------------------------------------------------------------
// «Equilibrado» entre modelos: SUMA de usos + nivel de rapidez (0–3).
// ---------------------------------------------------------------------------

#[test]
fn equipo_2x16_programar_y_equilibrado_es_qwen4_con_basalt() {
    let a = answers(&[Use::Coding], Preference::Balanced);
    // Equipo nuevo: nada descargado ni medido.
    let out = run(&two_blackwell_16(), &a, Some(1500 * GIB));
    let rec = out.recommended.clone().unwrap();
    assert_eq!(rec.variant_id, QWEN4_ID);
    assert_eq!(rec.uses_score, 2);
    assert_eq!(rec.speed_tier, Some(SpeedTier::AllInCards));
    // El especialista en código suma +1 en usos, pero corre sobre todo en la
    // memoria del equipo: 3 + 1 = 4 < 2 + 3 = 5.
    let coder = candidate(&out, "strata:coder/IQ1_M");
    assert!(coder.eligible);
    assert_eq!(coder.uses_score, 3);
    assert_eq!(coder.speed_tier, Some(SpeedTier::MostlyRam));
    assert!(coder.rank.unwrap() > 1);
    // El caso validado en la app: Qwen4 descargado y medido a 142 tok/s.
    let measured = [MeasuredSpeedDto {
        variant_id: QWEN4_ID.to_string(),
        tokens_per_second: 142.0,
        answers: 3,
        min_answers: MEASURED_MIN_ANSWERS,
        counts: true,
        first_at_ms: 1,
        last_at_ms: 3,
    }];
    let out = run_measured(
        &two_blackwell_16(),
        &a,
        Some(1500 * GIB),
        &[basalt_pack_present(QWEN4)],
        &[],
        &[],
        &measured,
    );
    let rec = out.recommended.unwrap();
    assert_eq!(rec.variant_id, QWEN4_ID);
    assert!(rec.present);
}

#[test]
fn equilibrado_ordena_por_la_suma_y_dentro_de_la_suma_por_la_rapidez() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    let mut a = out.recommended.clone().unwrap();
    a.measured = None;
    a.published = None;
    a.present = false;
    a.answers_here = 0;
    a.engine_installed = false;
    a.engine_for_card = false;
    a.fit_complete = true;
    a.declared_billions = Some(12.0);
    a.download_bytes = Some(20);
    a.base_id = "uno".to_string();
    let mut b = a.clone();
    b.variant_id = "z".to_string();
    b.base_id = "otro".to_string();
    let first =
        |x: &CandidateDto, y: &CandidateDto, p| cross_order(x, y, p) == std::cmp::Ordering::Less;
    // Especialista (usos 3) sobre todo en memoria del equipo (1) = 4 frente a
    // usos 2 todo en las tarjetas (3) = 5: gana la suma mayor.
    let mut specialist = a.clone();
    specialist.uses_score = 3;
    specialist.speed_tier = Some(SpeedTier::MostlyRam);
    let mut general = b.clone();
    general.uses_score = 2;
    general.speed_tier = Some(SpeedTier::AllInCards);
    assert!(first(&general, &specialist, Preference::Balanced));
    // «Más calidad» y «más rápido» no cambian: usos primero / rapidez primero.
    assert!(first(&specialist, &general, Preference::Quality));
    assert!(first(&general, &specialist, Preference::Fast));
    // «Más rápido»: la rapidez manda aunque la suma sea menor (3 + 0 < 2 + 4).
    let mut quick = b.clone();
    quick.uses_score = 0;
    quick.speed_tier = Some(SpeedTier::AllInCards);
    let mut useful = a.clone();
    useful.uses_score = 4;
    useful.speed_tier = Some(SpeedTier::CardsAndRam);
    assert!(first(&quick, &useful, Preference::Fast));
    assert!(first(&useful, &quick, Preference::Balanced));
    // Misma suma (3 + 2 = 2 + 3): ordena la rapidez (regla relativa) …
    specialist.speed_tier = Some(SpeedTier::CardsAndRam);
    assert!(first(&general, &specialist, Preference::Balanced));
    // … y lo medido manda dentro de la misma suma.
    specialist.measured = Some(MeasuredSpeedDto {
        variant_id: specialist.variant_id.clone(),
        tokens_per_second: 90.0,
        answers: 3,
        min_answers: MEASURED_MIN_ANSWERS,
        counts: true,
        first_at_ms: 1,
        last_at_ms: 3,
    });
    assert!(first(&specialist, &general, Preference::Balanced));
    // Lo medido NO salta por encima de una suma mayor.
    specialist.speed_tier = Some(SpeedTier::MostlyRam);
    assert!(first(&general, &specialist, Preference::Balanced));
    // Misma suma y misma rapidez: los desempates de siempre (encaje
    // completo, aquí).
    specialist.measured = None;
    specialist.speed_tier = Some(SpeedTier::CardsAndRam);
    general.speed_tier = Some(SpeedTier::CardsAndRam);
    general.uses_score = 3;
    general.fit_complete = false;
    assert!(first(&specialist, &general, Preference::Balanced));
}

/// T3b 4b-1 (D6 A): el texto de las reglas vive en el diccionario del
/// front; la aserción sobre su redacción («equilibrado = la suma…», «3 =
/// todo en las tarjetas») se mudó, palabra por palabra, a la prueba de
/// i18n. Aquí: las siete reglas, en orden, con la de orden entre modelos.
#[test]
fn las_reglas_declaran_la_suma_de_equilibrado() {
    let out = run(
        &two_blackwell_16(),
        &answers(&[], Preference::Balanced),
        Some(1500 * GIB),
    );
    let codes: Vec<&str> = out.rules.iter().map(|r| r.code).collect();
    assert_eq!(codes, RULES);
    assert_eq!(codes.len(), 7);
    assert!(codes.contains(&"recommender.rule.order"));
}

// ---------------------------------------------------------------------------
// llama.cpp (T7, fase 2b)
// ---------------------------------------------------------------------------

const ORNITH_9B: &str = "llama-cpp:Ornith-1.5-9B-Q4_K_M";
const GPT_OSS: &str = "llama-cpp:gpt-oss-20b-MXFP4";
const QWEN_27B: &str = "llama-cpp:Qwen3.8-27B-UD-Q4_K_M";

fn codes(texts: &[UiText]) -> Vec<&'static str> {
    texts.iter().map(|text| text.code).collect()
}

/// Con los tres motores, como la app.
fn run_llama(
    facts: &SystemFacts,
    preference: Preference,
    disk_free: u64,
    gguf_files: &[GgufFile],
) -> RecommendationDto {
    let env = env();
    let llama = super::super::manifest::load_builtin("llama-cpp").unwrap();
    recommend(&RecommendInput {
        facts,
        answers: &answers(&[], preference),
        basalt_manifest: env.basalt.as_ref(),
        strata_manifest: env.strata.as_ref(),
        llama_manifest: llama.as_ref(),
        gguf_files,
        can_see: &[],
        basalt_disk_free_bytes: Some(disk_free),
        basalt_disk_kind: Some(VolumeKind::Ssd),
        strata_disk_free_bytes: Some(disk_free),
        present_basalt: &[],
        present_strata: &[],
        installed_engines: &[],
        measured: &[],
        usage: &[],
        strata_contexts: &[],
    })
}

fn gguf_file(path: &str, size: u64, header: Result<GgufInfo, GgufProblem>) -> GgufFile {
    let path = std::path::PathBuf::from(path);
    GgufFile {
        file: super::super::guided::ScannedModel {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            folder: path.parent().unwrap().to_path_buf(),
            path,
            size_bytes: Some(size),
        },
        header,
    }
}

fn gguf_info(size_bytes: u64) -> GgufInfo {
    GgufInfo {
        architecture: "llama".to_string(),
        name: None,
        context_length: Some(131_072),
        block_count: Some(1),
        expert_count: None,
        size_bytes,
        ..GgufInfo::default()
    }
}

#[test]
fn llama_cabe_en_la_tarjeta_repartido_o_no_cabe() {
    // RTX 3060 de 12 GB y 32 GB de memoria: quedan 11 GiB para repartir.
    let facts = machine(
        vec![gpu(0, "NVIDIA GeForce RTX 3060", 12, "8.6", 13)],
        32,
        800,
    );
    let out = run_llama(&facts, Preference::Balanced, 800 * GIB, &[]);

    // 5,78 GB + 131.072 tokens × 36.864 bytes = 10,6 GB: solo 9 de sus 33 capas guardan la
    // conversación (T12).
    let ornith = candidate(&out, ORNITH_9B);
    assert!(ornith.eligible, "{:?}", ornith.exclusion);
    assert_eq!(ornith.speed_tier, Some(SpeedTier::AllInCards));
    assert_eq!(ornith.context_tokens, Some(131_072));
    assert!(ornith.fit_complete && ornith.cautions.is_empty());
    assert_eq!(
        ornith.action,
        ModelAction::GgufModel {
            pack_id: "Ornith-1.5-9B-Q4_K_M".to_string(),
            vision_pack_id: None,
        }
    );

    // 12,1 GB: no entra entero, el resto va a la memoria del equipo.
    let oss = candidate(&out, GPT_OSS);
    assert_eq!(oss.speed_tier, Some(SpeedTier::CardsAndRam));
    // Su conversación pesa poco (1,6 GB con 32.768): se amplía. La de este, también (2,3 de 16,5).
    assert_eq!(oss.context_tokens, Some(32_768));
    let qwen = candidate(&out, QWEN_27B);
    assert_eq!(qwen.speed_tier, Some(SpeedTier::CardsAndRam));
    assert_eq!(qwen.context_tokens, Some(32_768));
    // Repartido en una de 6 GB, la de Ornith sería más de la sexta parte de lo que pesa: la mitad.
    let small = sized(Some(("NVIDIA GeForce RTX 3050 6GB", 6, false)), 16);
    let out = run_sized(&small, &answers(&[], Preference::Balanced));
    let ornith = candidate(&out, ORNITH_9B);
    assert_eq!(ornith.speed_tier, Some(SpeedTier::CardsAndRam));
    assert_eq!(ornith.context_tokens, Some(16_384));
    // Y en una Radeon de 8, donde cabe entero, lo que se ha medido que no le quita velocidad.
    let radeon = sized(Some(("AMD Radeon RX 6650 XT", 8, true)), 32);
    let out = run_sized(&radeon, &answers(&[], Preference::Balanced));
    let ornith = candidate(&out, ORNITH_9B);
    assert_eq!(ornith.speed_tier, Some(SpeedTier::AllInCards));
    assert_eq!(ornith.context_tokens, Some(16_384));
    let out = run_llama(&facts, Preference::Balanced, 800 * GIB, &[]);
    let oss = candidate(&out, GPT_OSS);
    assert!(codes(&oss.cautions).contains(&"recommender.caution.partlyInRam"));

    // Sin memoria suficiente entre las dos (11,8 y 3,2 GB para 17,1), no se ofrece.
    let small = machine(
        vec![gpu(0, "NVIDIA GeForce RTX 3060", 12, "8.6", 13)],
        4,
        800,
    );
    let out = run_llama(&small, Preference::Balanced, 800 * GIB, &[]);
    let big = candidate(&out, QWEN_27B);
    assert!(!big.eligible);
    assert_eq!(
        big.exclusion.as_ref().map(|e| e.code),
        Some("recommender.exclusion.doesNotFit")
    );
}

/// Los paquetes de Vulkan y del procesador no piden tarjeta: sin una NVIDIA el
/// motor sirve, y se avisa de lo que no se sabe.
#[test]
fn llama_sirve_sin_tarjeta_nvidia_y_lo_avisa() {
    let mut facts = machine(Vec::new(), 32, 800);
    let out = run_llama(&facts, Preference::Balanced, 800 * GIB, &[]);
    let ornith = candidate(&out, ORNITH_9B);
    assert_eq!(ornith.engine_status, EngineStatus::Compatible);
    assert_eq!(ornith.speed_tier, Some(SpeedTier::MostlyRam));
    assert!(codes(&ornith.cautions).contains(&"recommender.caution.noCardMemory"));

    // Lo que no se pudo leer no se convierte en un «no cabe».
    facts.ram_available_bytes = None;
    let out = run_llama(&facts, Preference::Balanced, 800 * GIB, &[]);
    assert_eq!(
        candidate(&out, ORNITH_9B)
            .exclusion
            .as_ref()
            .map(|e| e.code),
        Some("recommender.exclusion.cannotEstimate")
    );
}

/// T11: la memoria de una Radeon cuenta como la de una NVIDIA, dejando sitio a
/// lo que ocupan los demás programas. Con las dos, llama.cpp usa la NVIDIA.
#[test]
fn llama_cuenta_la_memoria_de_una_radeon() {
    use super::super::system_facts::{GpuMemoryKind, GpuVendor};
    let mut radeon = gpu(0, "AMD Radeon RX 6650 XT", 8, "8.6", 13);
    radeon.vendor = GpuVendor::Amd;
    radeon.compute_capability = None;
    radeon.cuda_driver_api = None;
    let mut facts = machine(vec![radeon.clone()], 32, 800);
    let out = run_llama(&facts, Preference::Balanced, 800 * GIB, &[]);
    let ornith = candidate(&out, ORNITH_9B);
    assert_eq!(ornith.speed_tier, Some(SpeedTier::AllInCards));
    let oss = candidate(&out, GPT_OSS);
    assert_eq!(oss.speed_tier, Some(SpeedTier::CardsAndRam));
    assert!(codes(&oss.cautions).contains(&"recommender.caution.partlyInRam"));

    // Lo que Strata tenía en la tarjeta de 12 GB, aquí con el mismo contexto.
    let inkling = candidate(&out, "llama-cpp:Inkling-2-Mini-GSQ-RCO-IQ3_S");
    assert_eq!(inkling.speed_tier, Some(SpeedTier::CardsAndRam));
    assert_eq!(inkling.context_tokens, Some(32_768));

    let cards = |facts: &SystemFacts| llama_cards(facts) as f64 / GIB as f64;
    assert_eq!(cards(&facts), 6.5);
    let nvidia = gpu(1, "NVIDIA GeForce RTX 3060", 12, "8.6", 13);
    facts.gpus.push(nvidia);
    assert_eq!(cards(&facts), 11.0);
    // La que va en el procesador usa la memoria del equipo.
    radeon.memory_kind = GpuMemoryKind::Unified;
    facts.gpus = vec![radeon];
    assert_eq!(cards(&facts), 0.0);
}

/// En los equipos en los que Basalt funciona, añadir llama.cpp no cambia lo que
/// se recomienda.
#[test]
fn llama_no_quita_el_sitio_a_basalt_en_sus_tarjetas() {
    let facts = two_blackwell_16();
    for preference in [Preference::Fast, Preference::Balanced, Preference::Quality] {
        let before = run(&facts, &answers(&[], preference), Some(1500 * GIB));
        let after = run_llama(&facts, preference, 1500 * GIB, &[]);
        assert_eq!(
            before.recommended.map(|c| c.variant_id),
            after.recommended.map(|c| c.variant_id),
            "{preference:?}"
        );
    }
}

#[test]
fn un_gguf_cuenta_como_descargado_solo_si_es_el_publicado() {
    let facts = one_ampere_8();
    let pack = super::super::model_knowledge::gguf_pack("Ornith-1.5-9B-Q4_K_M").unwrap();
    let path = "D:\\Modelos\\ornith-1.5-9b-q4_k_m.GGUF";
    let present = |file: GgufFile| {
        let out = run_llama(&facts, Preference::Balanced, GIB, &[file]);
        candidate(&out, ORNITH_9B).clone()
    };
    let good = present(gguf_file(
        path,
        pack.size_bytes,
        Ok(gguf_info(pack.size_bytes)),
    ));
    assert!(good.present);
    assert_eq!(good.present_path.as_deref(), Some(path));
    assert!(good.eligible, "descargado no necesita sitio en el disco");
    // Otro tamaño o una cabecera dañada: no es el publicado, y no hay sitio.
    for other in [
        gguf_file(path, 1_000, Ok(gguf_info(1_000))),
        gguf_file(path, pack.size_bytes, Err(GgufProblem::NotGguf)),
    ] {
        let candidate = present(other);
        assert!(!candidate.present);
        assert_eq!(
            candidate.exclusion.as_ref().map(|e| e.code),
            Some("recommender.exclusion.diskFull")
        );
    }
}

#[test]
fn un_perfil_de_llama_se_atribuye_a_su_variante() {
    let map = profile_variants(
        &[(
            "llama_uno".to_string(),
            std::path::PathBuf::from("D:\\m\\gpt-oss-20b-mxfp4.gguf"),
        )],
        &[],
    );
    assert_eq!(map.len(), 1);
    assert_eq!(map[0].variant_id, GPT_OSS);
    // Y una respuesta sin perfil, por el nombre que anuncia llama-server.
    let rows = [UsageRow {
        profile_id: None,
        model_id: Some("gpt-oss-20b-MXFP4".to_string()),
        answers: 4,
    }];
    assert_eq!(answer_usage(&rows, &[])[0].variant_id, GPT_OSS);
}

// ---------------------------------------------------------------------------
// T12, parte C: qué recomienda Empezar en equipos de cada tamaño
// ---------------------------------------------------------------------------

/// Una tarjeta: nombre, GB y si es de AMD.
type Card = (&'static str, u64, bool);

/// Un equipo con esa tarjeta (nombre, GiB, ¿AMD?) y esa RAM, con la que deja libre un Windows con
/// poco abierto.
fn sized(card: Option<Card>, ram_gib: u64) -> SystemFacts {
    let card = card.map(|(name, gib, amd)| {
        let mut card = gpu(0, name, gib, "8.9", 13);
        if amd {
            card.vendor = GpuVendor::Amd;
            (card.compute_capability, card.cuda_driver_api) = (None, None);
        }
        card
    });
    let mut facts = machine(card.into_iter().collect(), ram_gib, 500);
    facts.ram_available_bytes = Some(ram_gib * GIB - 5 * GIB);
    facts
}

const SIZES: &[(&str, Option<Card>, u64)] = &[
    (
        "NVIDIA de 6 GB, 16 de RAM",
        Some(("NVIDIA GeForce RTX 3050 6GB", 6, false)),
        16,
    ),
    (
        "NVIDIA de 8 GB, 16 de RAM",
        Some(("NVIDIA GeForce RTX 4060", 8, false)),
        16,
    ),
    (
        "AMD de 8 GB, 32 de RAM",
        Some(("AMD Radeon RX 6650 XT", 8, true)),
        32,
    ),
    (
        "NVIDIA de 12 GB, 16 de RAM",
        Some(("NVIDIA GeForce RTX 3060", 12, false)),
        16,
    ),
    (
        "AMD de 12 GB, 32 de RAM",
        Some(("AMD Radeon RX 6700 XT", 12, true)),
        32,
    ),
    (
        "NVIDIA de 16 GB, 32 de RAM",
        Some(("NVIDIA GeForce RTX 4060 Ti", 16, false)),
        32,
    ),
    (
        "AMD de 16 GB, 32 de RAM",
        Some(("AMD Radeon RX 7800 XT", 16, true)),
        32,
    ),
    ("sin tarjeta, 8 de RAM", None, 8),
    ("sin tarjeta, 16 de RAM", None, 16),
    ("sin tarjeta, 32 de RAM", None, 32),
];

/// Lo que se propone para todo, según lo que se prefiera: `[rápido, equilibrado, calidad]`.
fn proposed(card: Option<Card>, ram_gib: u64) -> [String; 3] {
    let facts = sized(card, ram_gib);
    [Preference::Fast, Preference::Balanced, Preference::Quality].map(|preference| {
        let out = run_sized(&facts, &answers(&[], preference));
        let id = out.recommended.map(|c| c.variant_id).unwrap_or_default();
        id.trim_start_matches("llama-cpp:").to_string()
    })
}

/// El de 27B denso: entra en casi cualquier equipo con RAM, y va a cuatro palabras por segundo.
#[test]
fn uno_que_ira_mas_despacio_de_lo_que_se_lee_no_se_propone_y_se_avisa() {
    for (card, ram) in [(Some(("AMD Radeon RX 6650 XT", 8, true)), 32), (None, 32)] {
        let facts = sized(card, ram);
        for preference in [Preference::Fast, Preference::Balanced, Preference::Quality] {
            let out = run_sized(&facts, &answers(&[], preference));
            let qwen = candidate(&out, QWEN_27B);
            assert!(qwen.eligible, "se puede elegir a mano");
            assert!(codes(&qwen.cautions).contains(&"recommender.caution.slowHere"));
            let faster = out
                .ranking
                .iter()
                .filter(|c| c.rank.is_some() && !c.is_slow());
            let faster = faster.filter(|c| c.uses_score >= qwen.uses_score);
            assert!(faster.clone().count() > 2);
            assert!(faster.clone().all(|c| c.rank < qwen.rank), "{preference:?}");
        }
        // Uno con expertos de tamaño parecido, repartido igual, no lo es.
        let out = run_sized(&facts, &answers(&[], Preference::Balanced));
        let oss = candidate(&out, GPT_OSS);
        assert!(!oss.is_slow() && !codes(&oss.cautions).contains(&"recommender.caution.slowHere"));
    }
    // Lo medido aquí también cuenta: entero en la tarjeta y a tres por segundo, va detrás de uno
    // repartido.
    let radeon = sized(Some(("AMD Radeon RX 6650 XT", 8, true)), 32);
    let out = run_sized(&radeon, &answers(&[], Preference::Fast));
    let shared = candidate(&out, GPT_OSS);
    let mut whole = candidate(&out, ORNITH_9B).clone();
    assert_eq!(whole.speed_tier, Some(SpeedTier::AllInCards));
    assert!(cross_order(&whole, shared, Preference::Fast).is_lt());
    whole.measured = Some(MeasuredSpeedDto {
        variant_id: ORNITH_9B.to_string(),
        tokens_per_second: 3.0,
        answers: 5,
        min_answers: MEASURED_MIN_ANSWERS,
        counts: true,
        first_at_ms: 1,
        last_at_ms: 2,
    });
    assert!(cross_order(&whole, shared, Preference::Fast).is_gt());
    // En una tarjeta donde cabe entero no hay nada que avisar.
    let roomy = sized(Some(("NVIDIA GeForce RTX 3090", 24, false)), 32);
    let out = run_sized(&roomy, &answers(&[], Preference::Balanced));
    let qwen = candidate(&out, QWEN_27B);
    assert_eq!(qwen.speed_tier, Some(SpeedTier::AllInCards));
    assert!(!codes(&qwen.cautions).contains(&"recommender.caution.slowHere"));
}

/// Lo que recomienda Empezar en cada equipo. Si cambia, que sea a propósito.
#[test]
fn en_cada_equipo_se_propone_lo_mejor_que_cabe() {
    const GEMMA: &str = "gemma-4-E4B-it-Q4_0";
    const ORNITH: &str = "Ornith-1.5-9B-Q4_K_M";
    const MINI: &str = "MiniCPM5-2B-Q4_K_M";
    const OSS: &str = "gpt-oss-20b-MXFP4";
    let expected = [
        [GEMMA, GEMMA, OSS],
        [GEMMA, ORNITH, OSS],
        [GEMMA, ORNITH, OSS],
        [GEMMA, ORNITH, OSS],
        [GEMMA, ORNITH, OSS],
        [GEMMA, OSS, OSS],
        [GEMMA, OSS, OSS],
        [MINI, MINI, MINI],
        [GEMMA, GEMMA, ORNITH],
        [GEMMA, GEMMA, OSS],
    ];
    for ((name, card, ram), expected) in SIZES.iter().zip(expected) {
        assert_eq!(proposed(*card, *ram), expected, "{name}");
    }
}

/// Si con los programas cerrados cabría, falta sitio y no equipo: se dice cuánto.
#[test]
fn lo_que_cabria_cerrando_programas_no_se_da_por_perdido() {
    let mut facts = sized(None, 32);
    let why = |facts: &SystemFacts| {
        let out = run_sized(facts, &answers(&[], Preference::Balanced));
        let oss = candidate(&out, GPT_OSS);
        assert!(!oss.eligible, "ahora no cabe: no se propone");
        serde_json::to_value(oss.exclusion.as_ref().expect("por qué")).unwrap()
    };
    // 13 GB libres, menos los 2 GiB de margen; el modelo y su conversación piden 13,7.
    facts.ram_available_bytes = Some(13_000_000_000);
    let room = why(&facts);
    assert_eq!(room["code"], "recommender.exclusion.needsRoom");
    let missing = room["params"]["missingGb"].as_f64().unwrap();
    assert!((0.5..4.0).contains(&missing), "{missing}");
    // Si Windows mismo usa tanto, cerrar programas no arregla nada.
    facts.system_ram_bytes = Some(22_000_000_000);
    assert_eq!(why(&facts)["code"], "recommender.exclusion.doesNotFit");
    // Ni en un equipo que no la tiene.
    let small = sized(None, 16);
    assert_eq!(why(&small)["code"], "recommender.exclusion.doesNotFit");
}

/// Cargado, tiene que quedar sitio para lo demás: si no, se dice y en «equilibrado» cede el puesto.
#[test]
fn uno_que_se_queda_con_la_ram_va_justo_y_se_dice() {
    let with = |free_gb: u64| {
        let mut facts = sized(None, 32);
        facts.ram_available_bytes = Some(free_gb * 1_000_000_000);
        run_sized(&facts, &answers(&[], Preference::Balanced))
    };
    let warned = |out: &RecommendationDto| {
        codes(&candidate(out, GPT_OSS).cautions).contains(&"recommender.caution.tightRam")
    };
    // El modelo y su conversación piden 13,7 GB: con 17 libres cabe, y quedan 3.
    let tight = with(17);
    assert!(candidate(&tight, GPT_OSS).eligible && warned(&tight));
    let roomy = with(20);
    assert!(!warned(&roomy));
    let place = |out: &RecommendationDto| candidate(out, GPT_OSS).rank.unwrap();
    assert!(place(&tight) > place(&roomy), "cede el puesto");
}

/// Lo que ForJalAI ha medido manda sobre la ficha, en los dos sentidos.
#[test]
fn lo_demostrado_manda_sobre_la_ficha() {
    let facts = sized(None, 32);
    let out = run_sized(&facts, &answers(&[Use::Coding], Preference::Balanced));
    // La ficha de gpt-oss no dice que sirva para programar, y sirve.
    let oss = candidate(&out, GPT_OSS);
    assert_eq!(oss.uses_score, 2);
    let reason = oss
        .reasons
        .iter()
        .find(|it| it.code == "recommender.reason.codingProven");
    assert_eq!(reason.expect("lo dice").param("done"), "10");
    assert!(!codes(&oss.cautions).contains(&"recommender.caution.codingNoData"));
    // La de MiniCPM5 2B dice que sí, y no acaba ninguno: se dice cuál usar en su lugar.
    let mini = candidate(&out, "llama-cpp:MiniCPM5-2B-Q4_K_M");
    assert_eq!(mini.uses_score, 0);
    let caution = mini
        .cautions
        .iter()
        .find(|it| it.code == "recommender.caution.codingProven");
    let better = caution.expect("lo dice").param("better");
    assert!(
        better.contains("gpt-oss") && better.contains(" / "),
        "{better}"
    );
    assert!(codes(&mini.cautions).contains(&"recommender.caution.spanishProven"));
    // Gemma 4 E4B, la mitad: es la más rápida en la tarjeta, y para programar se dice cuál es mejor.
    let facts = sized(Some(("AMD Radeon RX 6650 XT", 8, true)), 32);
    let out = run_sized(&facts, &answers(&[Use::Coding], Preference::Fast));
    let gemma = out.recommended.clone().expect("la más rápida");
    assert_eq!(gemma.variant_id, "llama-cpp:gemma-4-E4B-it-Q4_0");
    assert!(codes(&gemma.cautions).contains(&"recommender.caution.codingProven"));
    assert!(!codes(&gemma.reasons).contains(&"recommender.reason.codingProven"));
    assert!(!codes(&gemma.cautions).contains(&"recommender.caution.spanishProven"));
    // De uno sin probar se dice lo de su ficha.
    let inkling = candidate(&out, "llama-cpp:Inkling-2-Mini-GSQ-RCO-IQ3_S");
    assert!(codes(&inkling.reasons).contains(&"recommender.reason.coding"));
}

/// Ordenar con un orden que no cuadra consigo mismo hace fallar a Rust: se mira con todos.
#[test]
fn el_orden_entre_modelos_es_uno_solo() {
    for (name, card, ram) in SIZES {
        for preference in [Preference::Fast, Preference::Balanced, Preference::Quality] {
            let all = run_sized(&sized(*card, *ram), &answers(&[], preference)).ranking;
            let all: Vec<&CandidateDto> = all.iter().filter(|c| c.eligible).collect();
            let order = |a: &CandidateDto, b: &CandidateDto| cross_order(a, b, preference);
            for a in &all {
                for b in &all {
                    assert_eq!(order(a, b), order(b, a).reverse(), "{name}");
                    for c in &all {
                        if order(a, b).is_lt() && order(b, c).is_lt() {
                            assert!(order(a, c).is_lt(), "{name}: {preference:?}");
                        }
                    }
                }
            }
        }
    }
}

/// A mano (`--ignored --nocapture`): la tabla entera.
#[test]
#[ignore = "solo enseña una tabla"]
fn tabla_de_equipos() {
    for (name, card, ram) in SIZES {
        let facts = sized(*card, *ram);
        for (what, uses) in [
            ("todo", vec![]),
            ("programar", vec![Use::Coding]),
            ("conversar", vec![Use::Chat]),
        ] {
            for preference in [Preference::Fast, Preference::Balanced, Preference::Quality] {
                let out = run_sized(&facts, &answers(&uses, preference));
                let text = |c: &CandidateDto| {
                    format!(
                        "{} ({:?}, {:.1} GB, recuerda {} mil)",
                        c.variant_id,
                        c.speed_tier.unwrap(),
                        c.download_bytes.unwrap_or(0) as f64 / 1e9,
                        c.context_tokens.unwrap_or(0) / 1_000
                    )
                };
                let first = out.recommended.as_ref().map_or("NADA".to_string(), text);
                let rest: Vec<String> = out
                    .ranking
                    .iter()
                    .filter(|c| c.rank.is_some_and(|r| (2..=5).contains(&r)))
                    .map(text)
                    .collect();
                println!(
                    "{name} | {what} | {preference:?} | {first} | {}",
                    rest.join(" · ")
                );
            }
        }
    }
}

fn run_sized(facts: &SystemFacts, answers: &Answers) -> RecommendationDto {
    let env = env();
    let llama = super::super::manifest::load_builtin("llama-cpp").unwrap();
    recommend(&RecommendInput {
        facts,
        answers,
        basalt_manifest: env.basalt.as_ref(),
        strata_manifest: env.strata.as_ref(),
        llama_manifest: llama.as_ref(),
        gguf_files: &[],
        can_see: &[],
        basalt_disk_free_bytes: Some(500 * GIB),
        basalt_disk_kind: Some(VolumeKind::Ssd),
        strata_disk_free_bytes: Some(500 * GIB),
        present_basalt: &[],
        present_strata: &[],
        installed_engines: &[],
        measured: &[],
        usage: &[],
        strata_contexts: &[],
    })
}
