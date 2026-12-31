//! Pruebas del estado global de descargas (T5, fase 4): los gestores REALES
//! de Basalt y Strata, sin descargar nada.

use std::sync::Arc;

use super::*;
use crate::engines::basalt_model_download::BasaltDownloadPhase;
use crate::engines::golden::assert_golden;
use crate::engines::operation::OperationGate;
use crate::engines::strata_download::{
    StrataDownloadPhase, StrataDownloadState, StrataProgressSource,
};

const PACK: &str = "Gemma-4-12B-it-F8";

struct Engines {
    basalt: BasaltModelDownloadManager,
    strata: StrataDownloadManager,
    state: ModelDownloadsState,
}

fn engines() -> Engines {
    let gate = Arc::new(OperationGate::default());
    Engines {
        basalt: BasaltModelDownloadManager::new(Arc::clone(&gate)),
        strata: StrataDownloadManager::new(gate),
        state: ModelDownloadsState::default(),
    }
}

impl Engines {
    fn status(&self) -> ModelDownloadsDto {
        self.state
            .status(self.basalt.status(), self.strata.status())
    }
}

/// Lo mínimo de un candidato: el estado solo mira su variante.
fn candidate(variant_id: &str) -> serde_json::Value {
    serde_json::json!({ "variantId": variant_id, "presentPath": "D:\\IA\\modelo" })
}

fn strata_progress() -> StrataDownloadProgressDto {
    StrataDownloadProgressDto {
        phase: StrataDownloadPhase::Downloading,
        state: StrataDownloadState::Active,
        label: "Inkling-2-Mini-SQ-10.strata".to_string(),
        done_bytes: 1_780_000_000,
        total_bytes: 10_471_526_400,
        done_source: StrataProgressSource::StrataEvent,
        observed_at_ms: 1_700_000_060_000,
        last_event_done_bytes: 300_000_000,
        last_event_at_ms: 1_700_000_010_000,
        measured_write_bytes: 1_780_000_000,
        measured_read_bytes: 0,
        measured_at_ms: 1_700_000_060_000,
        write_speed_bytes_per_sec: 74_000_000,
        read_speed_bytes_per_sec: 0,
        last_activity_ms: 1_700_000_060_000,
    }
}

fn basalt_progress() -> BasaltDownloadProgressDto {
    BasaltDownloadProgressDto {
        pack_id: PACK.to_string(),
        phase: BasaltDownloadPhase::Downloading,
        done_bytes: 3_600_000_000,
        total_bytes: 14_400_000_000,
        resumed_from_bytes: 0,
        speed_bytes_per_sec: 90_000_000,
        eta_seconds: Some(120),
        observed_at_ms: 1_700_000_060_000,
    }
}

#[test]
fn sin_nada_en_curso_no_hay_nada_que_ensenar() {
    let status = engines().status();
    assert_eq!(status.active, None);
    assert_eq!(status.last, None);
    assert_eq!(status.flow, None);
}

#[test]
fn la_descarga_en_curso_se_ve_sin_decir_que_motor_es() {
    let e = engines();
    {
        let guard = e
            .strata
            .begin("inst", "inkling-2-mini", "SQ-10", 1_000)
            .unwrap();
        *guard.progress.lock().unwrap() = Some(strata_progress());
        let active = e.status().active.expect("descarga de Strata");
        assert_eq!(
            active.target.variant_id.as_deref(),
            Some("strata:inkling-2-mini/SQ-10")
        );
        assert_eq!(active.target.engine_id, "strata");
        assert_eq!(active.target.model_name, "Inkling 2 Mini");
        assert_eq!(active.target.label, "Inkling 2 Mini SQ-10");
        assert_eq!(active.started_at_ms, 1_000);
        assert_eq!(active.strata, Some(strata_progress()));
        assert_eq!(active.basalt, None);
    }
    assert_eq!(
        e.status().active,
        None,
        "al terminar deja de estar en curso"
    );
    let guard = e.basalt.begin(PACK, 2_000).unwrap();
    *guard.progress.lock().unwrap() = Some(basalt_progress());
    let active = e.status().active.expect("descarga de Basalt");
    assert_eq!(active.target.variant_id, Some(format!("basalt:{PACK}")));
    assert_eq!(active.target.engine_id, "basalt");
    assert_eq!(active.basalt, Some(basalt_progress()));
    assert_eq!(active.strata, None);
}

#[test]
fn el_resultado_se_recuerda_hasta_descartarlo_o_empezar_otra() {
    let e = engines();
    let target = DownloadTargetDto::strata("inkling-2-mini", "SQ-10");
    e.state.finished(target.clone(), None, 5);
    let last = e.status().last.unwrap();
    assert_eq!(last.outcome, DownloadOutcome::Completed);
    assert_eq!((last.code, last.message), (None, None));
    assert_eq!(last.finished_at_ms, 5);

    // Cancelar no es un fallo; un fallo conserva su código y su texto.
    let reason = UiText::new("modelDownload.error.cancelled");
    e.state
        .finished(target.clone(), Some(("cancelled", reason)), 6);
    assert_eq!(e.status().last.unwrap().outcome, DownloadOutcome::Cancelled);
    let reason = UiText::new("modelDownload.error.unreachable");
    e.state
        .finished(target.clone(), Some(("unreachable", reason.clone())), 7);
    let last = e.status().last.unwrap();
    assert_eq!(last.outcome, DownloadOutcome::Failed);
    assert_eq!(last.code.as_deref(), Some("unreachable"));
    assert_eq!(last.message, Some(reason));

    e.state.dismiss();
    assert_eq!(e.status().last, None);
    e.state.finished(target, None, 8);
    e.state.started();
    assert_eq!(e.status().last, None, "una descarga nueva lo borra");
}

#[test]
fn el_recorrido_se_recuerda_y_cerrarlo_no_cancela_la_descarga() {
    let e = engines();
    e.state
        .set_flow(candidate("strata:inkling-2-mini/SQ-10"), false)
        .unwrap();
    let flow = e.status().flow.unwrap();
    assert!(!flow.paused);
    assert_eq!(flow.candidate, candidate("strata:inkling-2-mini/SQ-10"));
    assert_eq!(flow.target.label, "Inkling 2 Mini SQ-10");
    e.state
        .set_flow(candidate("strata:inkling-2-mini/SQ-10"), true)
        .unwrap();
    assert!(e.status().flow.unwrap().paused);

    let guard = e
        .strata
        .begin("inst", "inkling-2-mini", "SQ-10", 1_000)
        .unwrap();
    e.state.clear_flow();
    e.state.dismiss();
    let status = e.status();
    assert_eq!(status.flow, None);
    assert!(status.active.is_some(), "la descarga sigue");
    assert!(!guard.cancel.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn solo_se_abre_un_recorrido_de_una_variante_de_la_tabla() {
    let e = engines();
    let error = e
        .state
        .set_flow(candidate("strata:otro/modelo"), false)
        .unwrap_err();
    assert_eq!(error.code, "unknownPack");
    assert!(e.state.set_flow(serde_json::Value::Null, false).is_err());
    assert_eq!(e.status().flow, None);
}

#[test]
fn toda_variante_se_reconoce_desde_su_descarga() {
    for variant in VARIANTS {
        let target = match variant.download {
            Download::BasaltPack(pack) => DownloadTargetDto::pack(pack.file_stem),
            Download::Gguf(pack) => DownloadTargetDto::pack(pack.file_stem),
            Download::StrataInstaller { family, model, .. } => {
                DownloadTargetDto::strata(family, model)
            }
        };
        assert_eq!(target.variant_id.as_deref(), Some(variant.id));
        assert_eq!(target.label, variant.label);
    }
    // Fuera de la tabla: se enseña el nombre del motor, sin inventar.
    let unknown = DownloadTargetDto::strata("ling-3.2-air", "X");
    assert_eq!(unknown.variant_id, None);
    assert_eq!(unknown.label, "ling-3.2-air X");
    assert_eq!(DownloadTargetDto::pack("Otro").variant_id, None);
}

#[test]
fn golden_descargas() {
    let e = engines();
    let mut samples = vec![e.status()];
    e.state
        .set_flow(candidate("strata:inkling-2-mini/SQ-10"), false)
        .unwrap();
    {
        let guard = e
            .strata
            .begin("inst", "inkling-2-mini", "SQ-10", 1_700_000_000_000)
            .unwrap();
        // Recién empezada: todavía sin progreso.
        samples.push(e.status());
        *guard.progress.lock().unwrap() = Some(strata_progress());
        samples.push(e.status());
    }
    e.state.finished(
        DownloadTargetDto::strata("inkling-2-mini", "SQ-10"),
        None,
        1_700_000_200_000,
    );
    samples.push(e.status());
    e.state.clear_flow();
    e.state.started();
    {
        let guard = e.basalt.begin(PACK, 1_700_000_300_000).unwrap();
        *guard.progress.lock().unwrap() = Some(basalt_progress());
        samples.push(e.status());
    }
    for (code, text) in [
        ("unreachable", "modelDownload.error.unreachable"),
        ("cancelled", "modelDownload.error.cancelled"),
    ] {
        e.state.finished(
            DownloadTargetDto::pack(PACK),
            Some((code, UiText::new(text))),
            1_700_000_400_000,
        );
        e.state
            .set_flow(candidate(&format!("basalt:{PACK}")), true)
            .unwrap();
        samples.push(e.status());
    }
    // Pasos del instalador que no bajan el modelo: sin etiqueta ni cifras.
    e.state.clear_flow();
    e.state.started();
    for phase in [
        StrataDownloadPhase::Installing,
        StrataDownloadPhase::Configuring,
    ] {
        let guard = e
            .strata
            .begin("inst", "inkling-2-mini", "SQ-10", 1_700_000_500_000)
            .unwrap();
        *guard.progress.lock().unwrap() = Some(StrataDownloadProgressDto {
            phase,
            label: String::new(),
            done_bytes: 0,
            total_bytes: 0,
            ..strata_progress()
        });
        samples.push(e.status());
    }
    assert_golden("model_downloads", &samples);
}

// ---------------------------------------------------------------------------
// Lo que quedó a medias y el espacio libre (T6)
// ---------------------------------------------------------------------------

struct Disk {
    root: std::path::PathBuf,
    paths: ModelPaths,
    strata: std::path::PathBuf,
}

impl Drop for Disk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn disk(name: &str) -> Disk {
    let root = std::env::temp_dir().join(format!("law-pending-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let strata = root.join("strata");
    std::fs::create_dir_all(&strata).unwrap();
    Disk {
        paths: ModelPaths {
            basalt_dir: root.join("basalt"),
        },
        strata,
        root,
    }
}

impl Disk {
    /// Deja `bytes` a medias de un paquete, con el recibo de `revision`.
    fn leave(&self, pack_id: &str, bytes: usize, revision: Option<&str>) {
        let pack = crate::engines::model_knowledge::basalt_pack(pack_id).unwrap();
        let dir = self.paths.partial_dir(pack_id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{}.part", pack.file)), vec![0; bytes]).unwrap();
        let receipt = serde_json::json!({
            "schema": 1, "packId": pack_id, "file": pack.file,
            "revision": revision.unwrap_or(pack.revision),
            "sizeBytes": pack.size_bytes, "sha256": pack.sha256,
        });
        std::fs::write(dir.join("receipt.json"), receipt.to_string()).unwrap();
    }

    fn pending(&self, active: Option<&str>, strata_active: bool) -> PendingDownloadsDto {
        pending_downloads(&self.paths, &self.strata, active, strata_active, &|path| {
            path.ends_with("basalt").then_some(212_000_000_000)
        })
    }
}

#[test]
fn lo_que_quedo_a_medias_se_ve_y_mirarlo_no_lo_toca() {
    let d = disk("medias");
    assert!(d.pending(None, false).partials.is_empty());
    d.leave(PACK, 3_000, None);
    // Publicaron otra versión después: lo guardado ya no sirve.
    d.leave("Qwen4-35B-A3B-NVFP4", 500, Some("otro-commit"));
    let pending = d.pending(None, false);
    let seen: Vec<(&str, u64, bool)> = pending
        .partials
        .iter()
        .map(|p| (p.pack_id.as_str(), p.done_bytes, p.resumable))
        .collect();
    assert_eq!(seen.len(), 2);
    assert!(seen.contains(&(PACK, 3_000, true)));
    assert!(seen.contains(&("Qwen4-35B-A3B-NVFP4", 500, false)));
    let kept = d.paths.partial_dir("Qwen4-35B-A3B-NVFP4");
    assert!(kept.join("receipt.json").is_file(), "solo lee");
    // Lo que se está descargando ahora no está «a medias».
    let others = d.pending(Some(PACK), false);
    assert!(others.partials.iter().all(|p| p.pack_id != PACK));
    assert_eq!(others.partials.len(), 1);
}

/// T7: un GGUF a medias se ve igual, en su propia carpeta.
#[test]
fn un_gguf_a_medias_se_ve_con_su_motor() {
    let d = disk("gguf");
    let pack = crate::engines::model_knowledge::gguf_pack("MiniCPM5-2B-Q4_K_M").unwrap();
    let dir = d.paths.partial_dir(pack.file_stem);
    assert!(dir.starts_with(d.root.join("gguf")), "{}", dir.display());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{}.part", pack.file)), vec![0; 700]).unwrap();
    std::fs::write(
        dir.join("receipt.json"),
        serde_json::json!({
            "schema": 1, "packId": pack.file_stem, "file": pack.file,
            "revision": pack.revision, "sizeBytes": pack.size_bytes, "sha256": pack.sha256,
        })
        .to_string(),
    )
    .unwrap();
    let pending = d.pending(None, false);
    assert_eq!(pending.partials.len(), 1);
    let partial = &pending.partials[0];
    assert_eq!(partial.target.engine_id, "llama-cpp");
    assert_eq!((partial.done_bytes, partial.resumable), (700, true));
}

/// T13: lo que hace ver a un modelo se baja aparte, y se dice que no es el modelo.
#[test]
fn lo_que_hace_ver_a_medias_se_distingue_del_modelo() {
    let d = disk("vision");
    let pack = crate::engines::model_knowledge::gguf_pack("Ornith-1.5-9B-Q4_K_M").unwrap();
    let (id, vision) = (pack.vision_id(), pack.vision.unwrap());
    let dir = d.paths.partial_dir(&id);
    assert!(dir.starts_with(d.root.join("gguf")), "{}", dir.display());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{}.part", vision.file)), vec![0; 700]).unwrap();
    std::fs::write(
        dir.join("receipt.json"),
        serde_json::json!({
            "schema": 1, "packId": id, "file": vision.file,
            "revision": pack.revision, "sizeBytes": vision.size_bytes, "sha256": vision.sha256,
        })
        .to_string(),
    )
    .unwrap();
    let pending = d.pending(None, false);
    let [partial] = &pending.partials[..] else {
        panic!("{:?}", pending.partials);
    };
    assert_eq!((partial.done_bytes, partial.resumable), (700, true));
    assert_eq!(partial.total_bytes, vision.size_bytes);
    assert!(partial.target.vision);
    // Mientras se baja no está «a medias».
    assert!(d.pending(Some(&id), false).partials.is_empty());
    let model = DownloadTargetDto::pack(pack.file_stem);
    assert_eq!(partial.target.model_name, model.model_name);
    assert!(!model.vision);
}

#[test]
fn sin_nada_descargado_o_con_el_recibo_roto_no_se_puede_continuar() {
    let d = disk("roto");
    d.leave(PACK, 0, None);
    assert!(!d.pending(None, false).partials[0].resumable);
    d.leave(PACK, 10, None);
    std::fs::write(d.paths.partial_dir(PACK).join("receipt.json"), "{").unwrap();
    let pending = d.pending(None, false);
    assert!(!pending.partials[0].resumable);
    assert_eq!(pending.partials[0].done_bytes, 10);
}

#[test]
fn lo_de_strata_se_suma_sin_decir_de_que_modelo_es() {
    let d = disk("strata");
    assert_eq!(d.pending(None, false).strata_partial_bytes, None);
    std::fs::create_dir_all(d.strata.join("models")).unwrap();
    std::fs::write(d.strata.join("a.strata.part"), vec![0; 700]).unwrap();
    std::fs::write(d.strata.join("models").join("b.gguf.part"), vec![0; 300]).unwrap();
    std::fs::write(d.strata.join("a.strata.part.chunks"), vec![0; 9]).unwrap();
    std::fs::write(d.strata.join("entero.strata"), vec![0; 5_000]).unwrap();
    assert_eq!(d.pending(None, false).strata_partial_bytes, Some(1_000));
    // Con una descarga suya en marcha, es esa: ya se ve arriba.
    assert_eq!(d.pending(None, true).strata_partial_bytes, None);
}

#[test]
fn golden_pendientes() {
    let d = disk("golden");
    d.leave(PACK, 3_000, None);
    d.leave("Qwen4-35B-A3B-NVFP4", 500, Some("otro-commit"));
    std::fs::write(d.strata.join("a.strata.part"), vec![0; 700]).unwrap();
    let mut full = d.pending(None, false);
    // Ruta del equipo de pruebas: se sustituye por una fija.
    full.space[0].path = "C:\\Datos\\models\\basalt".to_string();
    full.space[1].path = "D:\\Strata".to_string();
    let empty = PendingDownloadsDto {
        partials: Vec::new(),
        strata_partial_bytes: None,
        space: full.space.clone(),
    };
    assert_golden("model_downloads_pending", &vec![full, empty]);
}
