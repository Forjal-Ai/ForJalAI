//! «Entender imágenes» en Empezar (T16): quien las pide las necesita, así que solo se le propone un
//! modelo que las vea en ForJalAI y que quepa con lo que le hace ver.

use super::*;

const GEMMA: &str = "llama-cpp:gemma-4-E4B-it-Q4_0";
const MINI: &str = "llama-cpp:MiniCPM5-2B-Q4_K_M";
const PREFERENCES: [Preference; 3] = [Preference::Fast, Preference::Balanced, Preference::Quality];

fn looking(preference: Preference) -> Answers {
    answers(&[Use::Images], preference)
}

fn pack(id: &str) -> &'static GgufDownload {
    let variant = VARIANTS.iter().find(|variant| variant.id == id).unwrap();
    match &variant.download {
        Download::Gguf(pack) => pack,
        _ => panic!("{id} no es de llama.cpp"),
    }
}

/// El modelo, ya bajado.
fn downloaded(id: &str) -> GgufFile {
    let pack = pack(id);
    let path = format!("D:\\modelos\\{}", pack.file);
    gguf_file(&path, pack.size_bytes, Ok(gguf_info(pack.size_bytes)))
}

/// Con esos modelos y esos lectores de imágenes ya bajados, y ese sitio en el disco.
fn with(
    facts: &SystemFacts,
    answers: &Answers,
    gguf_files: &[GgufFile],
    can_see: &[String],
    disk_free: u64,
) -> RecommendationDto {
    let env = env();
    let llama = super::super::super::manifest::load_builtin("llama-cpp").unwrap();
    recommend(&RecommendInput {
        facts,
        answers,
        basalt_manifest: env.basalt.as_ref(),
        strata_manifest: env.strata.as_ref(),
        llama_manifest: llama.as_ref(),
        gguf_files,
        can_see,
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

/// Lo que falta por bajar para que vea.
fn missing(candidate: &CandidateDto) -> Option<&str> {
    match &candidate.action {
        ModelAction::GgufModel { vision_pack_id, .. } => vision_pack_id.as_deref(),
        _ => None,
    }
}

fn roomy() -> SystemFacts {
    sized(Some(("NVIDIA GeForce RTX 3060", 12, false)), 32)
}

#[test]
fn solo_se_propone_uno_que_vea() {
    let sees = |c: &CandidateDto| [ORNITH_9B, GEMMA].contains(&c.variant_id.as_str());
    let mut proposed = 0;
    for (name, card, ram) in SIZES {
        let facts = sized(*card, *ram);
        for preference in PREFERENCES {
            let out = run_sized(&facts, &looking(preference));
            for shown in out.recommended.iter().chain(&out.alternatives) {
                proposed += 1;
                assert!(sees(shown), "{name}: {}", shown.variant_id);
                assert!(codes(&shown.reasons).contains(&"recommender.reason.images"));
            }
            // Los demás siguen cabiendo igual, y se dice por qué no se proponen.
            let plain = run_sized(&facts, &answers(&[], preference));
            for other in out.ranking.iter().filter(|c| !sees(c)) {
                let before = candidate(&plain, &other.variant_id);
                assert_eq!(
                    other.eligible, before.eligible,
                    "{name}: {}",
                    other.variant_id
                );
                assert_eq!(other.exclusion, before.exclusion, "{name}");
                assert_eq!(
                    codes(&other.cautions).contains(&"recommender.caution.noImages"),
                    other.eligible,
                    "{name}: {}",
                    other.variant_id
                );
            }
            // Y van detrás: el primero de la lista es el propuesto.
            let places: Vec<bool> = out
                .ranking
                .iter()
                .filter(|c| c.rank.is_some())
                .map(sees)
                .collect();
            assert!(places.is_sorted_by(|a, b| a >= b), "{name}: {places:?}");
            if let Some(first) = &out.recommended {
                assert_eq!(first.rank, Some(1), "{name}");
            }
        }
    }
    assert!(proposed > 20, "{proposed}");
}

/// Pocos modelos las ven: exigirlas a quien no las ha pedido dejaría fuera a casi todos.
#[test]
fn sin_pedirlas_todo_sigue_igual() {
    assert_eq!(answers(&[], Preference::Fast).effective_uses(), ALL_USES);
    assert!(!ALL_USES.contains(&Use::Images));
    let every: Vec<Use> = ALL_USES.into_iter().chain([Use::Images]).collect();
    assert_eq!(answers(&every, Preference::Fast).effective_uses(), every);
    for (name, card, ram) in SIZES {
        let out = run_sized(&sized(*card, *ram), &answers(&[], Preference::Balanced));
        for c in &out.ranking {
            assert_eq!(missing(c), None, "{name}");
            let said = [codes(&c.reasons), codes(&c.cautions)].concat();
            assert!(!said.iter().any(|code| code.contains("mage")), "{said:?}");
        }
    }
}

#[test]
fn lo_que_le_hace_ver_se_baja_con_el_modelo_y_cuenta() {
    let out = run_sized(&roomy(), &looking(Preference::Balanced));
    let ornith = candidate(&out, ORNITH_9B);
    let (pack, eyes) = (pack(ORNITH_9B), pack(ORNITH_9B).vision.unwrap());
    assert_eq!(missing(ornith), Some("Ornith-1.5-9B-Q4_K_M+vision"));
    assert_eq!(
        ornith.download_bytes,
        Some(pack.total_bytes() + eyes.size_bytes)
    );
    assert_eq!(ornith.extra_download_bytes, Some(eyes.size_bytes));
    // Con sitio para el modelo y no para lo demás, no se propone.
    let margin = crate::engines::basalt_model_download::SPACE_MARGIN_BYTES;
    let whole = pack.total_bytes() + eyes.size_bytes + margin;
    let on_disk = |free| {
        let out = with(&roomy(), &looking(Preference::Balanced), &[], &[], free);
        out.recommended.map(|c| c.variant_id)
    };
    assert_eq!(on_disk(whole).as_deref(), Some(ORNITH_9B));
    assert_eq!(on_disk(whole - 1).as_deref(), Some(GEMMA));
}

#[test]
fn si_ya_tiene_el_modelo_solo_falta_lo_que_le_hace_ver() {
    let has = [downloaded(ORNITH_9B)];
    let look = looking(Preference::Balanced);
    let out = with(&roomy(), &look, &has, &[], 500 * GIB);
    let ornith = candidate(&out, ORNITH_9B);
    assert!(ornith.present && ornith.present_path.is_some());
    assert_eq!(missing(ornith), Some("Ornith-1.5-9B-Q4_K_M+vision"));
    let note = ornith
        .cautions
        .iter()
        .find(|it| it.code == "recommender.caution.visionMissing")
        .expect("lo dice");
    let gb = &serde_json::to_value(note).unwrap()["params"]["gb"];
    assert_eq!(gb.as_f64(), Some(0.9));
    // Y si ya tiene las dos cosas, nada.
    let sees = [pack(ORNITH_9B).file_stem.to_string()];
    let out = with(&roomy(), &look, &has, &sees, 500 * GIB);
    let ornith = candidate(&out, ORNITH_9B);
    assert_eq!(missing(ornith), None);
    assert!(!codes(&ornith.cautions).contains(&"recommender.caution.visionMissing"));
    // Que lo tenga otro modelo no cuenta.
    let other = [pack(GEMMA).file_stem.to_string()];
    let out = with(&roomy(), &look, &has, &other, 500 * GIB);
    assert!(missing(candidate(&out, ORNITH_9B)).is_some());
    // Sin sitio en el disco para lo que falta, sigue valiendo para todo lo demás.
    let out = with(&roomy(), &look, &has, &[], GIB);
    let ornith = candidate(&out, ORNITH_9B);
    assert!(ornith.eligible);
    assert_ne!(
        out.recommended.map(|c| c.variant_id).as_deref(),
        Some(ORNITH_9B)
    );
}

#[test]
fn si_ninguno_que_vea_cabe_se_dice_eso_y_no_que_no_cabe_nada() {
    // Aquí solo entra el más pequeño, que no ve.
    let small = sized(None, 8);
    let out = run_sized(&small, &looking(Preference::Balanced));
    assert!(candidate(&out, MINI).eligible);
    assert_eq!(out.recommended, None);
    assert!(out.alternatives.is_empty());
    let why = |out: &RecommendationDto| out.none_reason.as_ref().map(|it| it.code);
    assert_eq!(why(&out), Some("recommender.none.noImages"));
    // En uno donde no cabe ni ese, lo de siempre.
    let tiny = sized(None, 6);
    let out = run_sized(&tiny, &looking(Preference::Balanced));
    assert!(out.ranking.iter().all(|c| !c.eligible));
    assert_eq!(why(&out), Some("recommender.none.nothingFits"));
}

/// Cabe, pero no con una imagen delante: proponerlo sería prometer lo que no puede.
#[test]
fn tiene_que_caber_tambien_con_lo_que_le_hace_ver() {
    let free = |ram: u64| {
        let mut facts = sized(None, 16);
        facts.ram_available_bytes = Some(ram);
        run_sized(&facts, &looking(Preference::Balanced))
    };
    let state = |out: &RecommendationDto| {
        let gemma = candidate(out, GEMMA);
        let blind = codes(&gemma.cautions).contains(&"recommender.caution.noRoomForImages");
        (gemma.eligible, blind)
    };
    // Subiendo de 10 en 10 MB: primero no cabe, después cabe sin ver y al final viendo.
    let states: Vec<(bool, bool)> = (400..1_000)
        .map(|ram| state(&free(ram * 10_000_000)))
        .collect();
    let mut seen = states.clone();
    seen.dedup();
    assert_eq!(seen, [(false, false), (true, true), (true, false)]);
    // Lo que las separa es lo que pide para ver, el archivo y un cuarto más: con tan poca, un cuarto
    // de la RAM se deja libre. Y no más: antes recuerda menos que quedarse sin ver.
    let between = states
        .iter()
        .filter(|state| **state == (true, true))
        .count() as u64;
    let eyes = pack(GEMMA).vision.unwrap().size_bytes;
    let measured = between * 7_500_000;
    assert!(
        measured.abs_diff(eyes + eyes / 4) <= 7_500_000,
        "{measured}"
    );
    let first = states
        .iter()
        .position(|state| *state == (true, true))
        .unwrap() as u64;
    let out = free((400 + first) * 10_000_000);
    assert_ne!(
        out.recommended.map(|c| c.variant_id).as_deref(),
        Some(GEMMA)
    );
}

#[test]
fn el_que_lee_la_letra_pequena_va_antes_y_del_otro_se_avisa() {
    let out = run_sized(&roomy(), &looking(Preference::Balanced));
    let (ornith, gemma) = (candidate(&out, ORNITH_9B), candidate(&out, GEMMA));
    assert_eq!((ornith.uses_score, gemma.uses_score), (3, 2));
    let warned = |c: &CandidateDto| codes(&c.cautions).contains(&"recommender.caution.smallPrint");
    assert!(warned(gemma) && !warned(ornith));
    assert_eq!(out.recommended.unwrap().variant_id, ORNITH_9B);
}

/// Con la imagen en el procesador no se ha medido: se dice.
#[test]
fn sin_tarjeta_se_avisa_de_que_no_se_sabe_cuanto_tarda() {
    let warned = |facts: &SystemFacts| {
        let out = run_sized(facts, &looking(Preference::Balanced));
        codes(&candidate(&out, GEMMA).cautions).contains(&"recommender.caution.imagesWithoutCard")
    };
    assert!(warned(&sized(None, 32)));
    assert!(!warned(&roomy()));
}

/// Uno ya descargado que no ve no se cuela entre las alternativas.
#[test]
fn lo_ya_descargado_que_no_ve_no_es_una_alternativa() {
    let has = [downloaded(GPT_OSS)];
    let ids = |answers: &Answers| {
        let out = with(&roomy(), answers, &has, &[], 500 * GIB);
        let shown = out.recommended.into_iter().chain(out.alternatives);
        shown.map(|c| c.variant_id).collect::<Vec<_>>()
    };
    assert!(ids(&answers(&[], Preference::Fast)).contains(&GPT_OSS.to_string()));
    let looking = ids(&looking(Preference::Fast));
    assert!(!looking.contains(&GPT_OSS.to_string()), "{looking:?}");
}

/// Junto al modelo, o donde lo baja ForJalAI; y entero.
#[test]
fn se_mira_en_el_disco_si_ya_tiene_lo_que_le_hace_ver() {
    let dir = crate::processes::native_tests::TestDir::new("ya-ve");
    let pack = pack(GEMMA);
    let eyes = pack.vision.unwrap();
    let sized = |path: &std::path::Path, bytes: u64| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(path).unwrap();
        file.set_len(bytes).unwrap();
    };
    let own = dir.path().join("gguf");
    let mine = dir.path().join("mios").join(pack.file);
    let has = [gguf_file(
        &mine.to_string_lossy(),
        pack.size_bytes,
        Ok(gguf_info(pack.size_bytes)),
    )];
    let sees = |files: &[GgufFile]| can_see(files, Some(&own));
    assert!(sees(&has).is_empty());
    // El que aún no tiene el modelo puede tener ya lo otro.
    let there = own.join(pack.file_stem).join(eyes.file);
    sized(&there, eyes.size_bytes - 1);
    assert!(sees(&[]).is_empty(), "a medias no vale");
    sized(&there, eyes.size_bytes);
    assert_eq!(sees(&[]), [pack.file_stem]);
    std::fs::remove_file(&there).unwrap();
    sized(&mine.with_file_name(eyes.file), eyes.size_bytes);
    assert!(sees(&[]).is_empty());
    assert_eq!(sees(&has), [pack.file_stem]);
    assert_eq!(can_see(&has, None), [pack.file_stem]);
}

#[test]
fn lo_que_dice_de_las_imagenes_esta_registrado() {
    for (name, card, ram) in SIZES {
        for files in [vec![], vec![downloaded(ORNITH_9B)]] {
            let facts = sized(*card, *ram);
            let out = with(
                &facts,
                &looking(Preference::Balanced),
                &files,
                &[],
                500 * GIB,
            );
            let problems = crate::ui_text::unregistered(&serde_json::to_value(&out).unwrap());
            assert!(problems.is_empty(), "{name}: {problems:?}");
        }
    }
}
