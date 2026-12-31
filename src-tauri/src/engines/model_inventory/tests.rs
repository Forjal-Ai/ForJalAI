//! Pruebas del inventario de modelos (T5, fases 1 y 2): núcleo puro con
//! equipos ficticios, archivos temporales para el borrado y golden del
//! contrato completo.

use super::*;
use crate::engines::gguf::{GgufInfo, GgufProblem};
use crate::engines::golden::assert_golden;
use crate::engines::manifest::{Arch, CpuExtension, Os, load_builtin};
use crate::engines::model_folders::ModelFoldersFile;
use crate::engines::recommender::{
    Answers, Preference, RecommendInput, RecommendationDto, recommend,
};
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, SystemFacts};
use std::sync::atomic::{AtomicUsize, Ordering};

const GIB: u64 = 1024 * 1024 * 1024;
const QWEN4: &str = "Qwen4-35B-A3B-NVFP4";
const GEMMA12: &str = "Gemma-4-12B-it-F8";

// ---------------------------------------------------------------------------
// Equipos y utilidades
// ---------------------------------------------------------------------------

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

/// Como el equipo de desarrollo: una RTX 3060 (capacidad 8.6), sin Blackwell.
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

fn ranking(
    facts: &SystemFacts,
    present: &[PresentBasalt],
    strata: &[(String, String)],
) -> RecommendationDto {
    let basalt = load_builtin("basalt").unwrap();
    let strata_manifest = load_builtin("strata").unwrap();
    let answers = Answers {
        uses: Vec::new(),
        preference: Preference::Balanced,
    };
    recommend(&RecommendInput {
        facts,
        answers: &answers,
        basalt_manifest: basalt.as_ref(),
        strata_manifest: strata_manifest.as_ref(),
        basalt_disk_free_bytes: Some(1500 * GIB),
        basalt_disk_kind: None,
        strata_disk_free_bytes: Some(1500 * GIB),
        present_basalt: present,
        present_strata: strata,
        installed_engines: &[],
        measured: &[],
        usage: &[],
        strata_contexts: &[],
        llama_manifest: load_builtin("llama-cpp").unwrap().as_ref(),
        gguf_files: &[],
        can_see: &[],
    })
}

fn pack(stem: &str) -> &'static BasaltPackDownload {
    basalt_pack(stem).expect("paquete de la tabla")
}

fn scanned(path: &str, size: Option<u64>) -> ScannedModel {
    let path = PathBuf::from(path);
    ScannedModel {
        name: path.file_name().unwrap().to_string_lossy().into_owned(),
        folder: path.parent().unwrap().to_path_buf(),
        path,
        size_bytes: size,
    }
}

fn present(path: &str, size: Option<u64>, header_verified: bool) -> PresentBasalt {
    PresentBasalt {
        stem: PathBuf::from(path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        size_bytes: size,
        path: path.to_string(),
        header_verified,
        sections: None,
    }
}

const APP: &str = "C:\\Datos\\ForJalAI\\models";
const USER: &str = "D:\\IA";

fn app_file(stem: &str) -> String {
    format!("{APP}\\basalt\\{stem}\\{stem}.basalt")
}

struct Fixture {
    files: Vec<ScannedModel>,
    present: Vec<PresentBasalt>,
    configs: Vec<StrataRunConfigDto>,
    basalt_profiles: Vec<FileProfileRef>,
    strata_profiles: Vec<StrataProfileRef>,
    gguf: Vec<GgufFile>,
    llama_profiles: Vec<FileProfileRef>,
    folders: Vec<String>,
    hidden: Vec<String>,
}

impl Fixture {
    fn empty() -> Self {
        Self {
            files: Vec::new(),
            present: Vec::new(),
            configs: Vec::new(),
            basalt_profiles: Vec::new(),
            strata_profiles: Vec::new(),
            gguf: Vec::new(),
            llama_profiles: Vec::new(),
            folders: vec![USER.to_string()],
            hidden: Vec::new(),
        }
    }

    /// Un `.basalt` encontrado con cabecera leída (si tiene nombre de
    /// paquete) y su tamaño.
    fn basalt(mut self, path: &str, size: u64, header: bool) -> Self {
        self.files.push(scanned(path, Some(size)));
        let stem = PathBuf::from(path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if basalt_pack(&stem).is_some() {
            self.present.push(present(path, Some(size), header));
        }
        self
    }

    /// Un `.gguf` encontrado; `problem` = lo que falla en su cabecera.
    fn gguf(mut self, path: &str, size: u64, problem: Option<GgufProblem>) -> Self {
        self.gguf.push(GgufFile {
            file: scanned(path, Some(size)),
            header: problem.map_or_else(
                || {
                    Ok(GgufInfo {
                        architecture: "llama".to_string(),
                        name: None,
                        context_length: None,
                        block_count: None,
                        expert_count: None,
                        size_bytes: size,
                        ..GgufInfo::default()
                    })
                },
                Err,
            ),
        });
        self
    }

    fn strata(mut self, tag: &str, model_name: Option<&str>) -> Self {
        self.configs.push(StrataRunConfigDto {
            tag: tag.to_string(),
            path: format!("C:\\Strata\\strata-{tag}.json"),
            place_source: "app".to_string(),
            model_name: model_name.map(str::to_string),
            arch: None,
            port: Some(8080),
            gpu: Some(vec![0]),
        });
        self
    }

    fn profile(mut self, id: &str, path: &str) -> Self {
        self.basalt_profiles.push(FileProfileRef {
            id: id.to_string(),
            name: format!("Perfil {id}"),
            model_path: PathBuf::from(path),
        });
        self
    }

    fn build(&self, facts: &SystemFacts) -> Vec<InventoryModelDto> {
        let present_strata: Vec<(String, String)> = CATALOG
            .iter()
            .filter(|row| {
                super::super::strata_models::find_run_config_for_row(&self.configs, row).is_some()
            })
            .map(|row| (row.family.to_string(), row.model.to_string()))
            .collect();
        let recommendation = ranking(facts, &self.present, &present_strata);
        build_models(&InventoryInput {
            strata_folder: "C:\\Strata\\Strata-data",
            basalt_files: &self.files,
            present_basalt: &self.present,
            strata_configs: &self.configs,
            basalt_profiles: &self.basalt_profiles,
            strata_profiles: &self.strata_profiles,
            app_models_dir: Some(Path::new(APP)),
            user_folders: &self.folders,
            hidden: &self.hidden,
            ranking: &recommendation.ranking,
            gguf_files: &self.gguf,
            llama_profiles: &self.llama_profiles,
        })
    }
}

fn row<'a>(rows: &'a [InventoryModelDto], path: &str) -> &'a InventoryModelDto {
    rows.iter()
        .find(|r| same_path(&r.path, path))
        .unwrap_or_else(|| panic!("sin fila para {path}: {rows:#?}"))
}

fn earlier_size(stem: &str) -> u64 {
    pack(stem).earlier_versions[0].size_bytes
}

// ---------------------------------------------------------------------------
// Identificación y versión
// ---------------------------------------------------------------------------

#[test]
fn un_paquete_con_cabecera_y_tamano_publicado_se_identifica_con_su_version() {
    let current = app_file(QWEN4);
    let earlier = format!("{USER}\\viejo\\{QWEN4}.basalt");
    let rows = Fixture::empty()
        .basalt(&current, pack(QWEN4).size_bytes, true)
        .basalt(&earlier, earlier_size(QWEN4), true)
        .build(&two_blackwell());

    let now = row(&rows, &current);
    assert_eq!(now.identification.status, IdentificationStatus::Identified);
    assert_eq!(
        now.identification.variant_id.as_deref(),
        Some("basalt:Qwen4-35B-A3B-NVFP4")
    );
    assert_eq!(now.version.status, VersionStatus::Current);
    assert_eq!(now.version.detail.code, "modelStudio.version.current");

    let old = row(&rows, &earlier);
    assert_eq!(old.identification.status, IdentificationStatus::Identified);
    assert_eq!(old.version.status, VersionStatus::Earlier);
    assert_eq!(
        old.version.detail.param("date"),
        pack(QWEN4).earlier_versions[0].date
    );
}

#[test]
fn lo_que_no_coincide_se_declara_no_identificado_con_su_motivo() {
    let foreign = format!("{USER}\\mi-modelo.basalt");
    let bad_header = format!("{USER}\\a\\{GEMMA12}.basalt");
    let odd_size = format!("{USER}\\b\\{GEMMA12}.basalt");
    let rows = Fixture::empty()
        .basalt(&foreign, 12 * GIB, true)
        .basalt(&bad_header, pack(GEMMA12).size_bytes, false)
        .basalt(&odd_size, pack(GEMMA12).size_bytes + 1, true)
        .build(&two_blackwell());

    let reason = |path: &str| {
        let r = row(&rows, path);
        assert_eq!(r.identification.status, IdentificationStatus::Unidentified);
        assert_eq!(r.version.status, VersionStatus::Unknown);
        assert!(r.fit.is_none(), "sin identificar no hay veredicto");
        assert!(r.candidate.is_none());
        assert_eq!(r.actions.start, Some(StartAction::Assistant), "D10");
        r.identification.reason.as_ref().unwrap().code
    };
    assert_eq!(reason(&foreign), "modelStudio.unidentified.notInTable");
    assert_eq!(reason(&bad_header), "modelStudio.unidentified.header");
    assert_eq!(
        reason(&odd_size),
        "modelStudio.unidentified.sizeNotPublished"
    );
}

#[test]
fn un_tamano_ilegible_no_se_supone() {
    let path = format!("{USER}\\{GEMMA12}.basalt");
    let mut fixture = Fixture::empty();
    fixture.files.push(scanned(&path, None));
    fixture.present.push(present(&path, None, true));
    let rows = fixture.build(&two_blackwell());
    let r = row(&rows, &path);
    assert_eq!(
        r.identification.reason.as_ref().unwrap().code,
        "modelStudio.unidentified.sizeUnknown"
    );
    assert_eq!(r.size_source, SizeSource::Unknown);
}

// ---------------------------------------------------------------------------
// Orígenes, perfiles y acciones
// ---------------------------------------------------------------------------

#[test]
fn solo_lo_descargado_por_la_app_se_puede_borrar() {
    let app_ok = app_file(GEMMA12);
    // En la carpeta de la app pero fuera de su destino: no es una descarga.
    let app_loose = format!("{APP}\\suelto\\{QWEN4}.basalt");
    // En el destino de la app pero sin cabecera válida: tampoco.
    let app_bad = app_file(QWEN4);
    let user = format!("{USER}\\{GEMMA12}.basalt");
    let rows = Fixture::empty()
        .basalt(&app_ok, pack(GEMMA12).size_bytes, true)
        .basalt(&app_loose, pack(QWEN4).size_bytes, true)
        .basalt(&app_bad, pack(QWEN4).size_bytes, false)
        .basalt(&user, pack(GEMMA12).size_bytes, true)
        .build(&two_blackwell());

    let ok = row(&rows, &app_ok);
    assert_eq!(ok.origins, vec![ModelOrigin::AppDownload]);
    assert!(ok.actions.delete);
    assert_eq!(ok.actions.pack_id.as_deref(), Some(GEMMA12));
    for path in [&app_loose, &app_bad] {
        let r = row(&rows, path);
        assert_eq!(r.origins, vec![ModelOrigin::AppFolder], "{path}");
        assert!(!r.actions.delete, "{path}");
        assert!(!r.actions.hide, "{path}");
    }
    let mine = row(&rows, &user);
    assert_eq!(mine.origins, vec![ModelOrigin::UserFolder]);
    assert!(!mine.actions.delete, "lo del usuario nunca se borra");
    assert!(mine.actions.hide, "como mucho, se quita de la lista");
}

#[test]
fn los_perfiles_que_lo_usan_se_listan_y_un_modelo_con_perfil_no_se_quita() {
    let user = format!("{USER}\\{GEMMA12}.basalt");
    let rows = Fixture::empty()
        .basalt(&user, pack(GEMMA12).size_bytes, true)
        .profile("diario", &user.to_uppercase())
        .build(&two_blackwell());
    let r = row(&rows, &user);
    assert_eq!(
        r.origins,
        vec![ModelOrigin::Profile, ModelOrigin::UserFolder]
    );
    assert_eq!(r.used_by.len(), 1);
    assert_eq!(r.used_by[0].profile_id, "diario");
    assert!(!r.actions.hide, "lo usa un perfil: no se quita de la lista");
}

#[test]
fn quitado_de_la_lista_se_marca_y_va_al_final() {
    let a = format!("{USER}\\a\\{GEMMA12}.basalt");
    let b = format!("{USER}\\mi-modelo.basalt");
    let mut fixture = Fixture::empty()
        .basalt(&a, pack(GEMMA12).size_bytes, true)
        .basalt(&b, GIB, true);
    fixture.hidden.push(a.to_uppercase());
    let rows = fixture.build(&two_blackwell());
    assert!(row(&rows, &a).hidden);
    assert!(!row(&rows, &b).hidden);
    assert!(
        same_path(&rows.last().unwrap().path, &a),
        "los quitados, al final"
    );
}

#[test]
fn actualizar_solo_versiones_anteriores_y_segun_de_quien_es_el_archivo() {
    let app_old = app_file(QWEN4);
    let rows = Fixture::empty()
        .basalt(&app_old, earlier_size(QWEN4), true)
        .build(&two_blackwell());
    let r = row(&rows, &app_old);
    assert_eq!(r.actions.update, Some(UpdateAction::Replace));
    assert_eq!(r.actions.pack_id.as_deref(), Some(QWEN4));

    let user_old = format!("{USER}\\{QWEN4}.basalt");
    let rows = Fixture::empty()
        .basalt(&user_old, earlier_size(QWEN4), true)
        .build(&two_blackwell());
    assert_eq!(
        row(&rows, &user_old).actions.update,
        Some(UpdateAction::DownloadPublished),
        "el archivo del usuario no se toca: se descarga la publicada en la app"
    );

    // Con una copia actual en el equipo no se ofrece actualizar.
    let rows = Fixture::empty()
        .basalt(&user_old, earlier_size(QWEN4), true)
        .basalt(&app_file(QWEN4), pack(QWEN4).size_bytes, true)
        .build(&two_blackwell());
    assert_eq!(row(&rows, &user_old).actions.update, None);
    assert_eq!(row(&rows, &app_file(QWEN4)).actions.update, None);
}

// ---------------------------------------------------------------------------
// Encaje y «Empezar con este»
// ---------------------------------------------------------------------------

#[test]
fn en_una_rtx_3060_basalt_no_cabe_y_no_se_ofrece_empezar() {
    let path = app_file(GEMMA12);
    let rows = Fixture::empty()
        .basalt(&path, pack(GEMMA12).size_bytes, true)
        .build(&rtx3060());
    let r = row(&rows, &path);
    let fit = r.fit.as_ref().expect("identificado: hay veredicto");
    assert_eq!(fit.verdict, FitVerdict::DoesNotFit);
    assert_eq!(fit.reason.code, "recommender.exclusion.engineIncompatible");
    assert_eq!(r.actions.start, None);
    assert!(r.candidate.is_none());
    assert!(r.actions.delete, "borrar no depende de que quepa");
}

#[test]
fn si_cabe_empezar_usa_el_flujo_de_t2_con_este_archivo() {
    let app = app_file(GEMMA12);
    let user = format!("{USER}\\{GEMMA12}.basalt");
    let rows = Fixture::empty()
        .basalt(&app, pack(GEMMA12).size_bytes, true)
        .basalt(&user, pack(GEMMA12).size_bytes, true)
        .build(&two_blackwell());
    for path in [&app, &user] {
        let r = row(&rows, path);
        assert_eq!(r.fit.as_ref().unwrap().verdict, FitVerdict::Fits, "{path}");
        assert_eq!(r.actions.start, Some(StartAction::Flow));
        let candidate = r.candidate.as_ref().unwrap();
        assert!(candidate.present);
        assert_eq!(
            candidate.present_path.as_deref(),
            Some(path.as_str()),
            "el candidato apunta a ESTE archivo"
        );
    }
}

#[test]
fn el_veredicto_traduce_la_exclusion_del_recomendador() {
    let rows = ranking(&rtx3060(), &[], &[]);
    let basalt = rows
        .ranking
        .iter()
        .find(|c| c.engine_id == "basalt")
        .unwrap();
    assert_eq!(fit_of(basalt).verdict, FitVerdict::DoesNotFit);
    let mut unverified = basalt.clone();
    unverified.exclusion = Some(UiText::new("recommender.exclusion.cannotEstimate"));
    assert_eq!(fit_of(&unverified).verdict, FitVerdict::Unverified);
    unverified.exclusion =
        Some(UiText::new("recommender.exclusion.engineUnverified").text("engine", "Basalt"));
    assert_eq!(fit_of(&unverified).verdict, FitVerdict::Unverified);
    let mut fits = basalt.clone();
    fits.eligible = true;
    fits.exclusion = None;
    assert_eq!(fit_of(&fits).verdict, FitVerdict::Fits);
}

// ---------------------------------------------------------------------------
// Strata
// ---------------------------------------------------------------------------

#[test]
fn strata_se_identifica_por_su_run_config_y_su_version_es_desconocida() {
    let row0 = &CATALOG[0];
    let rows = Fixture::empty()
        .strata("mio", Some(row0.model))
        .strata("raro", Some("modelo-que-no-existe"))
        .build(&rtx3060());
    let ok = rows
        .iter()
        .find(|r| r.path.ends_with("strata-mio.json"))
        .unwrap();
    assert_eq!(ok.engine, ModelEngine::Strata);
    assert_eq!(ok.identification.status, IdentificationStatus::Identified);
    assert_eq!(ok.version.detail.code, "modelStudio.version.unknownStrata");
    assert_eq!(ok.origins, vec![ModelOrigin::StrataPlace]);
    assert!(!ok.actions.delete, "D4: Strata no se borra");
    assert!(!ok.actions.hide);
    assert_eq!(
        ok.size_source,
        if row0.download_total_gb().is_some() {
            SizeSource::Documented
        } else {
            SizeSource::Unknown
        }
    );
    let odd = rows
        .iter()
        .find(|r| r.path.ends_with("strata-raro.json"))
        .unwrap();
    assert_eq!(
        odd.identification.reason.as_ref().unwrap().code,
        "modelStudio.unidentified.strataNoMatch"
    );
}

#[test]
fn dos_run_configs_del_mismo_modelo_no_se_adivinan() {
    let model = CATALOG[0].model;
    let rows = Fixture::empty()
        .strata("uno", Some(model))
        .strata("dos", Some(model))
        .build(&rtx3060());
    assert_eq!(rows.len(), 2);
    for r in &rows {
        assert_eq!(r.identification.status, IdentificationStatus::Unidentified);
    }
}

// ---------------------------------------------------------------------------
// Uso, comprobación del archivo y borrado
// ---------------------------------------------------------------------------

#[test]
fn el_motor_en_marcha_bloquea_solo_su_modelo_y_sin_perfil_bloquea_todo() {
    let target = PathBuf::from(app_file(GEMMA12));
    assert!(in_use_block(&RunningModel::Idle, &target).is_none());
    let other = RunningModel::Profile {
        name: "Otro".to_string(),
        model_path: PathBuf::from(app_file(QWEN4)),
    };
    assert!(in_use_block(&other, &target).is_none());
    let same = RunningModel::Profile {
        name: "Diario".to_string(),
        model_path: PathBuf::from(app_file(GEMMA12).to_uppercase()),
    };
    let block = in_use_block(&same, &target).expect("en uso");
    assert_eq!(block.code, "modelStudio.error.inUse");
    assert_eq!(block.param("profile"), "Diario");
    assert_eq!(
        in_use_block(&RunningModel::Unattributed, &target)
            .unwrap()
            .code,
        "modelStudio.error.inUseUnattributed"
    );
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "lawa-model-inventory-{tag}-{:x}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("crear el directorio temporal");
        Self { path }
    }

    fn paths(&self) -> ModelPaths {
        ModelPaths {
            basalt_dir: self.path.join("models").join("basalt"),
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Decisión 141: el inventario, el recomendador y Rendimiento cuentan con los
/// perfiles que se pueden leer, haya uno dañado o no.
#[test]
fn un_perfil_danado_no_esconde_a_los_demas_de_su_motor() {
    use crate::engines::llama::{LlamaProfile, LlamaProfileStore};
    use crate::engines::store::ProfileStore;
    use crate::engines::strata_service::{StrataProfile, StrataProfileStore};
    let tmp = TempDir::new("danado");
    let folder = |name: &str| tmp.path.join(name);
    let basalt = ProfileStore::new(folder("basalt"));
    let strata = StrataProfileStore::new(folder("strata"));
    let llama = LlamaProfileStore::new(folder("llama"));
    let profile = serde_json::from_value(serde_json::json!({
        "id": "bueno", "name": "Bueno", "exePath": r"C:\Basalt\basalt.exe", "pythonPath": null,
        "modelPath": r"D:\modelos\qwen.basalt", "port": 8123, "maxContext": 65_536,
        "gpu": { "kind": "auto" }, "gpuMode": null, "gpuShare": [], "peerReserveMib": 600,
        "kv": "int8", "kvResident": 32_768, "expertCache": { "mode": "auto" },
        "vramReserveMib": 700, "ramReserveMib": 8192, "residentExperts": true, "parallel": 1,
        "slotFullContext": false, "pleIo": null
    }))
    .expect("perfil de Basalt");
    basalt.create(&profile).expect("guardar");
    strata
        .create(&StrataProfile {
            id: "bueno".to_string(),
            name: "Bueno".to_string(),
            install_root: r"C:\Strata".to_string(),
            run_config: r"D:\modelos\strata-qwen.json".to_string(),
            family: "qwen".to_string(),
            model: "IQ3_S".to_string(),
            context_tokens: 32_768,
            port: 8080,
            tuning: Default::default(),
        })
        .expect("guardar");
    llama
        .create(&LlamaProfile {
            id: "llama_bueno".to_string(),
            name: "Bueno".to_string(),
            exe_path: r"C:\llama\llama-server.exe".to_string(),
            model_path: r"D:\modelos\a.gguf".to_string(),
            port: 8300,
            tuning: Default::default(),
        })
        .expect("guardar");
    for (name, id) in [
        ("basalt", "roto"),
        ("strata", "roto"),
        ("llama", "llama_roto"),
    ] {
        std::fs::write(folder(name).join(format!("{id}.json")), b"{").expect("escribir");
    }

    let saved = saved_profiles(&basalt, &strata, &llama);
    assert_eq!(
        (saved.basalt.len(), saved.strata.len(), saved.llama.len()),
        (1, 1, 1)
    );
    assert_eq!(saved.warning, None);
    assert_eq!(saved.basalt[0].id, "bueno");
}

/// Archivo con la cabecera documentada de Basalt (`BASALTMF` v2).
fn basalt_bytes(total: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; total.max(64 * 1024)];
    bytes[..8].copy_from_slice(b"BASALTMF");
    bytes[8..12].copy_from_slice(&2u32.to_le_bytes());
    let len = bytes.len() as u64;
    bytes[16..24].copy_from_slice(&len.to_le_bytes());
    bytes
}

/// T7: los `.gguf` se listan con las mismas reglas que los `.basalt`.
#[test]
fn los_gguf_se_identifican_y_dicen_que_se_puede_hacer_con_ellos() {
    const STEM: &str = "MiniCPM5-2B-Q4_K_M";
    let size = gguf_pack(STEM).unwrap().size_bytes;
    let app = format!("{APP}\\gguf\\{STEM}\\{STEM}.gguf");
    let own = format!("{USER}\\mio.gguf");
    let broken = format!("{USER}\\roto.gguf");
    let resized = format!("{USER}\\{STEM}.gguf");
    let mut fixture = Fixture::empty()
        .gguf(&app, size, None)
        .gguf(&own, 5_000, None)
        .gguf(&broken, 5_000, Some(GgufProblem::NotGguf))
        .gguf(&resized, size - 1, None);
    fixture.llama_profiles.push(FileProfileRef {
        id: "llama_uno".to_string(),
        name: "Uno".to_string(),
        model_path: PathBuf::from(&app),
    });
    let rows = fixture.build(&rtx3060());

    let known = row(&rows, &app);
    assert_eq!(serde_json::json!(known.engine), "llama-cpp");
    assert_eq!(
        known.identification.variant_id.as_deref(),
        Some("llama-cpp:MiniCPM5-2B-Q4_K_M")
    );
    assert_eq!(known.version.status, VersionStatus::Current);
    assert_eq!(
        known.origins,
        [ModelOrigin::AppDownload, ModelOrigin::Profile]
    );
    assert_eq!(known.used_by[0].engine_id, "llama-cpp");
    assert_eq!(known.actions.start, Some(StartAction::Flow));
    assert!(known.actions.delete && !known.actions.hide);
    assert_eq!(known.actions.pack_id.as_deref(), Some(STEM));
    assert_eq!(
        known
            .candidate
            .as_ref()
            .and_then(|c| c.present_path.as_deref()),
        Some(app.as_str())
    );

    // Uno cualquiera: se puede crear su perfil, y nunca se borra.
    let other = row(&rows, &own);
    assert_eq!(other.actions.start, Some(StartAction::Assistant));
    assert!(!other.actions.delete && other.actions.hide);
    assert_eq!(other.fit, None);

    // Dañado: se ve, con su motivo, pero no se ofrece empezar.
    let bad = row(&rows, &broken);
    assert_eq!(bad.actions.start, None);
    assert_eq!(
        bad.identification.reason.as_ref().map(|r| r.code),
        Some("llamaProfile.issue.notGguf")
    );

    // Se llama como uno de la tabla, pero no lo es.
    let fake = row(&rows, &resized);
    assert_eq!(
        fake.identification.status,
        IdentificationStatus::Unidentified
    );
    assert_eq!(fake.actions.pack_id, None);
}

/// La búsqueda de verdad: los complementos y las otras partes de un modelo
/// dividido no son modelos, y el tamaño es el de todas las partes.
/// T11: el modelo que bajó Strata también se puede empezar con llama.cpp, desde
/// donde está. Ni se borra ni se quita de la lista: es de Strata.
#[test]
fn un_gguf_que_bajo_strata_se_puede_empezar_con_llama() {
    const STEM: &str = "Inkling-2-Mini-GSQ-RCO-IQ3_S";
    let size = gguf_pack(STEM).unwrap().size_bytes;
    let path = format!("C:\\Strata\\Strata-data\\models\\inkling-2-mini\\{STEM}.gguf");
    let rows = Fixture::empty()
        .strata("inkling-2-mini-gsq-rco-iq3_s", Some(&STEM.to_lowercase()))
        .gguf(&path, size, None)
        .build(&rtx3060());
    let engines: Vec<_> = rows.iter().map(|row| row.engine).collect();
    assert_eq!(engines.len(), 2, "uno por motor: {engines:?}");
    let model = row(&rows, &path);
    assert_eq!(model.engine, ModelEngine::LlamaCpp);
    assert_eq!(model.origins, [ModelOrigin::StrataPlace]);
    assert_eq!(model.actions.start, Some(StartAction::Flow));
    assert!(!model.actions.delete && !model.actions.hide);
}

#[test]
fn la_busqueda_de_gguf_no_lista_complementos_ni_partes_sueltas() {
    use crate::engines::gguf::fixture::{Pair, gguf, model};
    let tmp = TempDir::new("gguf");
    let vision = gguf(&[
        Pair::Text("general.architecture", "clip"),
        Pair::Text("general.type", "mmproj"),
    ]);
    std::fs::write(tmp.path.join("mmproj.gguf"), vision).unwrap();
    std::fs::write(tmp.path.join("a-00001-of-00002.gguf"), model(true)).unwrap();
    std::fs::write(tmp.path.join("a-00002-of-00002.gguf"), [0; 50]).unwrap();
    let found =
        crate::engines::recommender::gather_local(crate::engines::recommender::GatherRequest {
            basalt_profiles: Vec::new(),
            strata_profiles: Vec::new(),
            llama_profiles: Vec::new(),
            app_local_data: None,
            engines_root: None,
            speed_rows: Vec::new(),
            usage_rows: Vec::new(),
            user_folders: vec![tmp.path.clone()],
        });
    let names: Vec<&str> = found
        .gguf_files
        .iter()
        .map(|f| f.file.name.as_str())
        .collect();
    assert_eq!(names, ["a-00001-of-00002.gguf"]);
    assert_eq!(
        found.gguf_files[0].file.size_bytes,
        Some(model(true).len() as u64 + 50)
    );
    assert!(found.basalt_scan.models.is_empty());
}

#[test]
fn borrar_un_gguf_exige_su_cabecera_y_su_tamano() {
    let tmp = TempDir::new("borrar-gguf");
    let file = tmp.path.join("m.gguf");
    let bytes = crate::engines::gguf::fixture::model(false);
    std::fs::write(&file, &bytes).unwrap();
    let size = bytes.len() as u64;
    assert_eq!(check_published_file(&file, &[size]).unwrap(), size);
    assert!(check_published_file(&file, &[size + 1]).is_err());
    std::fs::write(&file, vec![1; bytes.len()]).unwrap();
    assert!(check_published_file(&file, &[size]).is_err());
}

#[test]
fn solo_se_acepta_para_borrar_un_archivo_publicado_con_cabecera() {
    let tmp = TempDir::new("comprobar");
    let file = tmp.path.join("m.basalt");
    let good = basalt_bytes(70 * 1024);
    std::fs::write(&file, &good).unwrap();
    assert_eq!(
        check_published_file(&file, &[good.len() as u64]).unwrap(),
        good.len() as u64
    );
    assert_eq!(
        check_published_file(&file, &[1]).unwrap_err().code,
        "notAppDownload",
        "tamaño no publicado"
    );
    std::fs::write(&file, vec![1u8; good.len()]).unwrap();
    assert_eq!(
        check_published_file(&file, &[good.len() as u64])
            .unwrap_err()
            .code,
        "notAppDownload",
        "sin cabecera de Basalt"
    );
    assert_eq!(
        check_published_file(&tmp.path.join("no.basalt"), &[1])
            .unwrap_err()
            .code,
        "notFound"
    );
    let dir = tmp.path.join("carpeta.basalt");
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(
        check_published_file(&dir, &[0]).unwrap_err().code,
        "notAppDownload",
        "una carpeta no es un archivo"
    );
}

#[test]
fn borrar_pasa_por_la_papelera_y_no_toca_nada_mas() {
    let tmp = TempDir::new("borrar");
    let paths = tmp.paths();
    let pack_dir = paths.basalt_dir.join("Paquete");
    std::fs::create_dir_all(&pack_dir).unwrap();
    let file = pack_dir.join("Paquete.basalt");
    std::fs::write(&file, basalt_bytes(70 * 1024)).unwrap();
    let neighbour = paths.basalt_dir.join("Otro").join("Otro.basalt");
    std::fs::create_dir_all(neighbour.parent().unwrap()).unwrap();
    std::fs::write(&neighbour, b"x").unwrap();

    let pending = delete_via_trash(&paths, &file, 42).unwrap();
    assert!(!pending);
    assert!(!file.exists());
    assert!(!pack_dir.exists(), "la carpeta vacía del paquete se retira");
    assert!(neighbour.exists(), "nada más se toca");
    let trash: Vec<_> = std::fs::read_dir(paths.trash_dir())
        .unwrap()
        .flatten()
        .collect();
    assert!(trash.is_empty(), "la papelera queda vacía");
}

#[test]
fn si_la_carpeta_del_paquete_tiene_mas_cosas_se_conserva() {
    let tmp = TempDir::new("borrar-vecinos");
    let paths = tmp.paths();
    let pack_dir = paths.basalt_dir.join("Paquete");
    std::fs::create_dir_all(&pack_dir).unwrap();
    let file = pack_dir.join("Paquete.basalt");
    std::fs::write(&file, basalt_bytes(70 * 1024)).unwrap();
    std::fs::write(pack_dir.join("notas.txt"), b"mias").unwrap();
    delete_via_trash(&paths, &file, 7).unwrap();
    assert!(!file.exists());
    assert_eq!(std::fs::read(pack_dir.join("notas.txt")).unwrap(), b"mias");
}

#[test]
fn la_papelera_se_vacia_al_arrancar_sin_salir_de_ella() {
    let tmp = TempDir::new("papelera");
    let paths = tmp.paths();
    std::fs::create_dir_all(paths.trash_dir()).unwrap();
    std::fs::write(paths.trash_dir().join("x.basalt.1.deleting"), b"x").unwrap();
    let keep = tmp.path.join("models").join("fuera.txt");
    std::fs::write(&keep, b"x").unwrap();
    assert!(cleanup_trash(&paths).is_empty());
    assert_eq!(std::fs::read_dir(paths.trash_dir()).unwrap().count(), 0);
    assert!(keep.exists());
}

/// T5 (fase 5), hecho en T6: un modelo de la tabla en una carpeta añadida por
/// el usuario cuenta como «ya descargado» en la recomendación.
#[test]
fn un_modelo_en_una_carpeta_del_usuario_cuenta_como_descargado_en_empezar() {
    const STEM: &str = "Gemma-4-26B-A4B-it-NVFP4-F8";
    let tmp = TempDir::new("carpeta-usuario");
    let file = tmp.path.join(format!("{STEM}.basalt"));
    std::fs::write(&file, basalt_bytes(64 * 1024)).unwrap();
    let found = |user_folders: Vec<PathBuf>| {
        crate::engines::recommender::gather_local(crate::engines::recommender::GatherRequest {
            basalt_profiles: Vec::new(),
            strata_profiles: Vec::new(),
            llama_profiles: Vec::new(),
            app_local_data: None,
            engines_root: None,
            speed_rows: Vec::new(),
            usage_rows: Vec::new(),
            user_folders,
        })
        .present_basalt
    };
    assert!(found(Vec::new()).is_empty());
    let mut present = found(vec![tmp.path.clone()]);
    assert_eq!(present.len(), 1);
    assert_eq!(PathBuf::from(&present[0].path), file);
    assert!(present[0].header_verified);
    // El archivo de prueba es pequeño: se le da el tamaño publicado.
    present[0].size_bytes = Some(pack(STEM).size_bytes);
    let out = ranking(&two_blackwell(), &present, &[]);
    let row = out
        .ranking
        .iter()
        .find(|c| c.variant_id == format!("basalt:{STEM}"))
        .unwrap();
    assert!(row.present);
    assert_eq!(row.present_path.as_deref(), Some(present[0].path.as_str()));
}

#[test]
fn el_estado_de_las_carpetas_recordadas_se_declara() {
    let tmp = TempDir::new("carpetas");
    let ok = tmp.path.join("ok");
    std::fs::create_dir_all(&ok).unwrap();
    let missing = tmp.path.join("ya-no-existe");
    let file = ModelFoldersFile {
        folders: vec![
            ok.to_string_lossy().into_owned(),
            missing.to_string_lossy().into_owned(),
            "relativa".to_string(),
        ],
        ..ModelFoldersFile::default()
    };
    let dto = folders_dto(&file);
    let states: Vec<FolderStatus> = dto.folders.iter().map(|f| f.status).collect();
    assert_eq!(
        states,
        vec![
            FolderStatus::Ok,
            FolderStatus::Missing,
            FolderStatus::Unavailable
        ]
    );
    assert!(dto.folders[0].reason.is_none());
    assert!(dto.folders[1].reason.is_some());
}

// ---------------------------------------------------------------------------
// Contrato
// ---------------------------------------------------------------------------

/// Inventario de muestra: un equipo con dos Blackwell y un poco de todo.
fn sample_inventory() -> ModelInventoryDto {
    let model = CATALOG[0].model;
    let fixture = Fixture::empty()
        .basalt(&app_file(GEMMA12), pack(GEMMA12).size_bytes, true)
        .basalt(
            &format!("{USER}\\{QWEN4}.basalt"),
            earlier_size(QWEN4),
            true,
        )
        .basalt(&format!("{USER}\\mi-modelo.basalt"), 3 * GIB, true)
        .gguf(
            &format!("{APP}\\gguf\\MiniCPM5-2B-Q4_K_M\\MiniCPM5-2B-Q4_K_M.gguf"),
            gguf_pack("MiniCPM5-2B-Q4_K_M").unwrap().size_bytes,
            None,
        )
        .gguf(&format!("{USER}\\otro.gguf"), GIB, None)
        .profile("diario", &app_file(GEMMA12))
        .strata("mio", Some(model))
        .strata("raro", None);
    let models = fixture.build(&two_blackwell());
    ModelInventoryDto {
        schema_version: SCHEMA_VERSION,
        scanned_at_ms: 1_766_000_000_000,
        hidden_count: models.iter().filter(|m| m.hidden).count(),
        models,
        folders: ModelFoldersDto {
            folders: vec![ModelFolderDto {
                path: USER.to_string(),
                status: FolderStatus::Ok,
                reason: None,
            }],
            hidden: Vec::new(),
            max_folders: crate::engines::model_folders::MAX_FOLDERS,
        },
        folders_error: None,
        app_models_dir: Some(APP.to_string()),
        warnings: vec![
            UiText::new("guided.scan.timeLimit")
                .text("path", USER)
                .int("seconds", 5),
        ],
        truncated: true,
        limits: crate::engines::guided::MODEL_SCAN_LIMITS,
    }
}

#[test]
fn golden_inventario() {
    assert_golden("model_inventory", &sample_inventory());
}

#[test]
fn golden_informe_de_borrado_y_carpetas() {
    let report = ModelDeleteReportDto {
        pack_id: GEMMA12.to_string(),
        path: app_file(GEMMA12),
        freed_bytes: pack(GEMMA12).size_bytes,
        pending_cleanup: false,
        removed_profiles: vec![ProfileUseDto {
            engine_id: "basalt".to_string(),
            profile_id: "diario".to_string(),
            profile_name: "Diario".to_string(),
        }],
        kept_profiles: Vec::new(),
        profile_errors: vec![
            UiText::new("modelStudio.delete.profileNotRemoved")
                .text("profile", "Otro")
                .ui(
                    "error",
                    UiText::new("modelStudio.error.storage").text("error", "acceso denegado"),
                ),
        ],
    };
    let errors = vec![
        ModelInventoryError::new(
            "inUse",
            UiText::new("modelStudio.error.inUse").text("profile", "Diario"),
        ),
        ModelInventoryError::from(crate::engines::model_folders::ModelFoldersError {
            code: "driveRoot".to_string(),
            message: UiText::new("modelFolders.error.driveRoot").text("path", "C:\\"),
        }),
    ];
    let folders = sample_inventory().folders;
    assert_golden(
        "model_studio_actions",
        &serde_json::json!({ "delete": report, "errors": errors, "folders": folders }),
    );
}

#[test]
fn todo_texto_emitido_esta_registrado() {
    let mut value = serde_json::to_value(sample_inventory()).unwrap();
    // Además, una fila de cada motivo y versión.
    let extra = Fixture::empty()
        .basalt(
            &format!("{USER}\\a\\{GEMMA12}.basalt"),
            pack(GEMMA12).size_bytes,
            false,
        )
        .basalt(&format!("{USER}\\b\\{GEMMA12}.basalt"), 1, true)
        .basalt(&app_file(QWEN4), pack(QWEN4).size_bytes, true)
        .strata("x", Some(CATALOG[0].model))
        .strata("y", Some(CATALOG[0].model))
        .build(&rtx3060());
    value["extra"] = serde_json::to_value(extra).unwrap();
    let problems = crate::ui_text::unregistered(&value);
    assert!(problems.is_empty(), "{problems:#?}");
}
