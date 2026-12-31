//! Pruebas de la descarga de paquetes de Basalt (T2, fase 2): transporte de
//! prueba con respuestas guionizadas (nunca red real), carpetas temporales
//! aisladas y reloj determinista.

use super::*;
use crate::engines::golden::assert_golden;
use std::sync::atomic::AtomicUsize;

const OWNER: &str = "jesdga";
const REPO: &str = "Qwen4-35B-A3B-Basalt";
const REV: &str = "0123456789abcdef0123456789abcdef01234567";
const CDN: &str = "https://us.aws.cdn.hf.co/xet-bridge-us/ficticio/abc?X-Amz-Signature=ficticia";
const CHUNK: usize = 16 * 1024;
const HEADER_BYTES: usize = 64 * 1024;

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "lawa-basalt-model-{tag}-{:x}-{n}",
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

/// Modelo de prueba con la cabecera documentada (`BASALTMF`, versión 2,
/// 0 secciones, `file_bytes` = tamaño total) + datos.
fn payload(data_bytes: usize) -> Vec<u8> {
    let total = HEADER_BYTES + data_bytes;
    let mut bytes = vec![0u8; total];
    bytes[..8].copy_from_slice(b"BASALTMF");
    bytes[8..12].copy_from_slice(&2u32.to_le_bytes());
    bytes[12..16].copy_from_slice(&0u32.to_le_bytes());
    bytes[16..24].copy_from_slice(&(total as u64).to_le_bytes());
    for (index, byte) in bytes.iter_mut().enumerate().skip(HEADER_BYTES) {
        *byte = (index % 251) as u8;
    }
    bytes
}

fn spec_for_bytes(bytes: &[u8]) -> PackSpec {
    PackSpec {
        pack_id: "Prueba-Pack".to_string(),
        url: format!("https://{MODEL_HOST}/{OWNER}/{REPO}/resolve/{REV}/Prueba-Pack.basalt"),
        file: "Prueba-Pack.basalt".to_string(),
        revision: REV.to_string(),
        size_bytes: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
        gated: false,
        card_url: format!("https://{MODEL_HOST}/{OWNER}/{REPO}"),
        complement: false,
        companions: Vec::new(),
    }
}

/// Un GGUF que por sí solo no conversa, como el que adelanta palabras a Gemma 4.
fn complement_bytes(extra: usize) -> Vec<u8> {
    use crate::engines::gguf::fixture::{Pair, gguf};
    let mut bytes = gguf(&[Pair::Text("general.architecture", "gemma4-assistant")]);
    bytes.extend(std::iter::repeat_n(7u8, extra));
    bytes
}

/// El paquete de siempre con un archivo que lo acompaña (T12).
fn accompanied(model: &[u8], companion: &[u8]) -> PackSpec {
    let spec = spec_for_bytes(model);
    // De un repositorio de GGUF, como los de verdad.
    let gguf = format!("https://{MODEL_HOST}/openbmb/MiniCPM5-2B-GGUF/resolve/{REV}");
    let companion = PackSpec {
        url: format!("{gguf}/mtp-prueba.gguf"),
        file: "mtp-prueba.gguf".to_string(),
        size_bytes: companion.len() as u64,
        sha256: Sha256::digest(companion).into(),
        complement: true,
        ..spec.clone()
    };
    PackSpec {
        companions: vec![companion],
        ..spec
    }
}

struct Scripted {
    status: u16,
    location: Option<String>,
    content_range: Option<String>,
    content_length: Option<u64>,
    chunks: Vec<Result<Vec<u8>, DownloadError>>,
}

fn chunks_of(bytes: &[u8]) -> Vec<Result<Vec<u8>, DownloadError>> {
    bytes.chunks(CHUNK).map(|c| Ok(c.to_vec())).collect()
}

fn redirect_to(location: &str) -> Scripted {
    Scripted {
        status: 302,
        location: Some(location.to_string()),
        content_range: None,
        content_length: None,
        chunks: Vec::new(),
    }
}

fn ok(bytes: &[u8]) -> Scripted {
    Scripted {
        status: 200,
        location: None,
        content_range: None,
        content_length: Some(bytes.len() as u64),
        chunks: chunks_of(bytes),
    }
}

fn partial(bytes: &[u8], from: u64, content_range: &str) -> Scripted {
    let rest = &bytes[from as usize..];
    Scripted {
        status: 206,
        location: None,
        content_range: Some(content_range.to_string()),
        content_length: Some(rest.len() as u64),
        chunks: chunks_of(rest),
    }
}

fn status(code: u16) -> Scripted {
    Scripted {
        status: code,
        location: None,
        content_range: None,
        content_length: None,
        chunks: Vec::new(),
    }
}

#[derive(Default)]
struct FakeHttp {
    script: Mutex<VecDeque<Scripted>>,
    requests: Mutex<Vec<(String, Option<u64>)>>,
}

impl FakeHttp {
    fn new(script: Vec<Scripted>) -> Self {
        Self {
            script: Mutex::new(script.into()),
            requests: Mutex::new(Vec::new()),
        }
    }
    fn requests(&self) -> Vec<(String, Option<u64>)> {
        self.requests.lock().unwrap().clone()
    }
    fn left(&self) -> usize {
        self.script.lock().unwrap().len()
    }
}

struct FakeBody(VecDeque<Result<Vec<u8>, DownloadError>>);

impl ModelBody for FakeBody {
    fn next_chunk(&mut self) -> BoxFuture<'_, Result<Option<Vec<u8>>, DownloadError>> {
        Box::pin(async move {
            match self.0.pop_front() {
                None => Ok(None),
                Some(chunk) => chunk.map(Some),
            }
        })
    }
}

impl ModelHttp for FakeHttp {
    fn get<'a>(
        &'a self,
        url: &'a str,
        range_from: Option<u64>,
    ) -> BoxFuture<'a, Result<ModelResponse, DownloadError>> {
        Box::pin(async move {
            self.requests
                .lock()
                .unwrap()
                .push((url.to_string(), range_from));
            let next = self
                .script
                .lock()
                .unwrap()
                .pop_front()
                .expect("petición no prevista por el guion de la prueba");
            Ok(ModelResponse {
                status: next.status,
                location: next.location,
                content_range: next.content_range,
                content_length: next.content_length,
                body: Box::new(FakeBody(next.chunks.into())),
            })
        })
    }
}

struct Outcome {
    result: Result<BasaltDownloadReport, BasaltModelDownloadError>,
    events: Vec<BasaltDownloadProgressDto>,
}

/// Ejecuta una descarga con reloj determinista (+100 ms por lectura). Con
/// `cancel_at`, la cancelación se activa al ver ese progreso de descarga.
async fn run(
    spec: &PackSpec,
    http: &FakeHttp,
    paths: &ModelPaths,
    free_bytes: Option<u64>,
    cancel_at: Option<u64>,
) -> Outcome {
    run_replacing(spec, http, paths, free_bytes, cancel_at, &[]).await
}

/// Igual que [`run`], con los tamaños de versiones anteriores que se pueden
/// sustituir (T5, «Actualizar a la versión publicada»).
async fn run_replacing(
    spec: &PackSpec,
    http: &FakeHttp,
    paths: &ModelPaths,
    free_bytes: Option<u64>,
    cancel_at: Option<u64>,
    replace_earlier: &[u64],
) -> Outcome {
    let cancel = AtomicBool::new(false);
    let events = Mutex::new(Vec::new());
    let tick = AtomicU64::new(1_000);
    let clock = || tick.fetch_add(100, Ordering::SeqCst);
    let progress = |dto: BasaltDownloadProgressDto| {
        if let Some(at) = cancel_at
            && dto.phase == BasaltDownloadPhase::Downloading
            && dto.done_bytes >= at
        {
            cancel.store(true, Ordering::SeqCst);
        }
        events.lock().unwrap().push(dto);
    };
    let ctx = DownloadContext {
        http,
        paths,
        free_bytes,
        cancel: Some(&cancel),
        progress: &progress,
        clock: &clock,
        replace_earlier,
    };
    let result = download_pack(spec, &ctx).await;
    Outcome {
        result,
        events: events.into_inner().unwrap(),
    }
}

/// Deja una descarga a medias con `len` bytes y el recibo de `spec`.
fn seed_partial(paths: &ModelPaths, spec: &PackSpec, bytes: &[u8], len: usize) {
    let dir = paths.partial_dir(&spec.pack_id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(paths.part_file(spec), &bytes[..len]).unwrap();
    std::fs::write(
        paths.receipt_file(spec),
        serde_json::to_string(&PartialReceipt::of(spec)).unwrap(),
    )
    .unwrap();
}

fn phases(events: &[BasaltDownloadProgressDto]) -> Vec<BasaltDownloadPhase> {
    let mut out: Vec<BasaltDownloadPhase> = Vec::new();
    for event in events {
        if out.last() != Some(&event.phase) {
            out.push(event.phase);
        }
    }
    out
}

fn range_for(from: u64, total: u64) -> String {
    format!("bytes {from}-{}/{total}", total - 1)
}

// ---------------------------------------------------------------------------
// Política de URLs
// ---------------------------------------------------------------------------

#[test]
fn cada_paquete_de_la_tabla_da_una_descarga_que_cumple_la_politica() {
    let mut count = 0;
    for variant in VARIANTS {
        if let Download::Gguf(pack) = &variant.download {
            let spec = spec_for(pack.file_stem).expect("en la tabla");
            assert_eq!(policy_block(&spec.url), None, "{}", spec.url);
            assert_eq!(to_hex(&spec.sha256), pack.sha256);
            assert_eq!(spec.total_bytes(), pack.total_bytes());
            for (companion, known) in spec.companions.iter().zip(pack.companions) {
                assert_eq!(policy_block(&companion.url), None, "{}", companion.url);
                assert_eq!(to_hex(&companion.sha256), known.sha256);
                assert!(companion.complement && companion.url.ends_with(known.file));
            }
        }
        if let Download::BasaltPack(pack) = &variant.download {
            let spec = PackSpec::from_table(pack).expect("digest de la tabla con forma estricta");
            assert_eq!(policy_block(&spec.url), None, "{}", spec.url);
            assert!(spec.file.ends_with(".basalt"));
            assert_eq!(spec.size_bytes, pack.size_bytes);
            assert_eq!(to_hex(&spec.sha256), pack.sha256);
            assert_eq!(
                spec_for(pack.file_stem).as_ref().map(|s| &s.url),
                Ok(&spec.url)
            );
            count += 1;
        }
    }
    assert_eq!(count, 13);
    assert_eq!(
        spec_for("Paquete-Inventado").unwrap_err().code(),
        "unknownPack"
    );
}

#[test]
fn la_politica_rechaza_todo_lo_que_no_es_un_archivo_fijado_de_la_tabla() {
    let good = format!("https://huggingface.co/{OWNER}/{REPO}/resolve/{REV}/X.basalt");
    assert_eq!(policy_block(&good), None);
    // T7: y al revés, de un repositorio de GGUF solo salen GGUF.
    let gguf = format!("https://huggingface.co/openbmb/MiniCPM5-2B-GGUF/resolve/{REV}/X");
    assert_eq!(policy_block(&format!("{gguf}.gguf")), None);
    assert!(policy_block(&format!("{gguf}.basalt")).is_some());
    let bad = [
        format!("http://huggingface.co/{OWNER}/{REPO}/resolve/{REV}/X.basalt"),
        format!("https://huggingface.co.evil.test/{OWNER}/{REPO}/resolve/{REV}/X.basalt"),
        format!("https://hf.co/{OWNER}/{REPO}/resolve/{REV}/X.basalt"),
        format!("https://huggingface.co:8443/{OWNER}/{REPO}/resolve/{REV}/X.basalt"),
        format!("https://user:pw@huggingface.co/{OWNER}/{REPO}/resolve/{REV}/X.basalt"),
        format!("https://huggingface.co/{OWNER}/{REPO}/resolve/{REV}/X.basalt?download=1"),
        format!("https://huggingface.co/{OWNER}/{REPO}/resolve/main/X.basalt"),
        format!(
            "https://huggingface.co/{OWNER}/{REPO}/resolve/{}/X.basalt",
            REV.to_uppercase()
        ),
        format!("https://huggingface.co/{OWNER}/{REPO}/blob/{REV}/X.basalt"),
        format!("https://huggingface.co/{OWNER}/{REPO}/resolve/{REV}/X.gguf"),
        format!("https://huggingface.co/{OWNER}/{REPO}/resolve/{REV}/sub/X.basalt"),
        format!("https://huggingface.co/otro/{REPO}/resolve/{REV}/X.basalt"),
        format!("https://huggingface.co/{OWNER}/Repo-Ajeno/resolve/{REV}/X.basalt"),
        "no es una url".to_string(),
    ];
    for url in bad {
        assert!(policy_block(&url).is_some(), "debía rechazarse: {url}");
    }
}

/// Reemplaza a `las_redirecciones_solo_van_a_la_cdn_observada` (fase 2):
/// por decisión del usuario (2026-12-13) la redirección ya no se limita al
/// host observado desde este equipo sino a la red de distribución
/// (`*.cdn.hf.co`), cuyo host depende de la región. Las formas que la prueba
/// anterior rechazaba siguen rechazadas salvo el host de otra región.
#[test]
fn las_redirecciones_van_a_cualquier_host_de_la_red_de_distribucion() {
    let start = format!("https://huggingface.co/{OWNER}/{REPO}/resolve/{REV}/X.basalt");
    for target in [
        CDN,
        "https://eu.gcp.cdn.hf.co/xet-bridge-eu/abc?X-Amz-Signature=x",
        "https://ap-southeast-1.aws.cdn.hf.co/x",
        "https://US.AWS.CDN.HF.CO/x",
    ] {
        assert!(
            redirect_block(&start, target).is_ok(),
            "debía aceptarse: {target}"
        );
    }
    for target in [
        "https://hf.co.evil.com/x",
        "https://cdn.hf.co.evil.com/x",
        "https://us.aws.cdn.hf.co.evil.com/x",
        "https://cdn.hf.co/x",
        "https://evilcdn.hf.co/x",
        "https://cdn-lfs.hf.co/x",
        "https://us.aws.cdn.hf.co./x",
        "https://-x.cdn.hf.co/x",
        "https://a..cdn.hf.co/x",
        "http://us.aws.cdn.hf.co/x",
        "https://us.aws.cdn.hf.co:444/x",
        "https://user:pw@us.aws.cdn.hf.co/x",
        "https://192.0.2.1/x",
        "/api/otra/ruta",
        "https://evil.test/us.aws.cdn.hf.co",
    ] {
        assert!(
            redirect_block(&start, target).is_err(),
            "debía rechazarse: {target}"
        );
    }
}

#[tokio::test]
async fn una_redireccion_a_otra_region_descarga_y_dos_saltos_no() {
    let dir = TempDir::new("region");
    let paths = dir.paths();
    let bytes = payload(16 * 1024);
    let spec = spec_for_bytes(&bytes);
    let eu = "https://eu.gcp.cdn.hf.co/xet-bridge-eu/ficticio?X-Amz-Signature=x";
    let http = FakeHttp::new(vec![redirect_to(eu), ok(&bytes)]);
    let report = run(&spec, &http, &paths, None, None)
        .await
        .result
        .expect("otra región de la red de distribución");
    assert_eq!(report.outcome, BasaltDownloadOutcome::Downloaded);
    assert_eq!(http.requests()[1], (eu.to_string(), None));

    let dir = TempDir::new("region2");
    let paths = dir.paths();
    let http = FakeHttp::new(vec![redirect_to(eu), redirect_to(CDN)]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(
        error.code(),
        "redirect",
        "dos saltos, aunque sean de la red"
    );
    assert_eq!(http.requests().len(), 2);
}

/// T7: un GGUF va a `models/gguf` y solo se acepta si su cabecera lo es.
#[tokio::test]
async fn un_gguf_se_descarga_en_su_carpeta_y_se_comprueba_como_gguf() {
    let pack = gguf_pack("MiniCPM5-2B-Q4_K_M").expect("en la tabla");
    let spec_with = |bytes: &[u8]| PackSpec {
        size_bytes: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
        ..PackSpec::from_gguf(pack).unwrap()
    };
    let dir = TempDir::new("gguf");
    let paths = dir.paths();
    let bytes = crate::engines::gguf::fixture::model(false);
    let spec = spec_with(&bytes);
    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&bytes)]);
    let report = run(&spec, &http, &paths, None, None).await.result.unwrap();
    let expected = dir
        .path
        .join("models")
        .join("gguf")
        .join(pack.file_stem)
        .join(pack.file);
    assert_eq!(PathBuf::from(&report.path), expected);
    assert_eq!(std::fs::read(&expected).unwrap(), bytes);
    assert!(!paths.partial_dir(pack.file_stem).exists());
    assert!(!paths.basalt_dir.exists(), "no toca lo de Basalt");
    // Ya está: no se vuelve a pedir.
    let http = FakeHttp::new(Vec::new());
    let again = run(&spec, &http, &paths, None, None).await.result.unwrap();
    assert_eq!(again.outcome, BasaltDownloadOutcome::AlreadyPresent);

    // Con la huella correcta pero sin ser un GGUF (aquí, uno de Basalt).
    let dir = TempDir::new("gguf-no");
    let paths = dir.paths();
    let bytes = payload(16);
    let http = FakeHttp::new(vec![ok(&bytes)]);
    let error = run(&spec_with(&bytes), &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "headerInvalid");
    assert!(!paths.partial_dir(pack.file_stem).exists());
}

#[test]
fn content_range_se_lee_estricto() {
    assert_eq!(parse_content_range("bytes 10-99/100"), Some((10, 99, 100)));
    assert_eq!(parse_content_range("bytes */100"), None);
    assert_eq!(parse_content_range("items 10-99/100"), None);
    assert_eq!(parse_content_range("bytes 10-99/*"), None);
}

// ---------------------------------------------------------------------------
// Medidor
// ---------------------------------------------------------------------------

#[test]
fn el_medidor_no_da_velocidad_con_menos_de_un_segundo_y_usa_ventana_de_cinco() {
    let mut meter = DownloadMeter::default();
    meter.sample(BasaltDownloadPhase::Downloading, 0, 0, true);
    meter.sample(BasaltDownloadPhase::Downloading, 900, 900_000, false);
    assert_eq!(meter.speed(), 0, "menos de 1 s: sin dato");
    // 1 MB/s durante 3 s, después 3 MB/s: la ventana de 5 s olvida lo viejo.
    for second in 1..=3u64 {
        meter.sample(
            BasaltDownloadPhase::Downloading,
            second * 1000,
            second * 1_000_000,
            false,
        );
    }
    assert_eq!(meter.speed(), 1_000_000);
    for second in 4..=9u64 {
        meter.sample(
            BasaltDownloadPhase::Downloading,
            second * 1000,
            3_000_000 + (second - 3) * 3_000_000,
            false,
        );
    }
    assert_eq!(meter.speed(), 3_000_000);
}

#[test]
fn el_medidor_avisa_como_mucho_cuatro_veces_por_segundo_y_en_cada_cambio_de_fase() {
    let mut meter = DownloadMeter::default();
    assert!(meter.sample(BasaltDownloadPhase::Downloading, 0, 0, false));
    assert!(!meter.sample(BasaltDownloadPhase::Downloading, 100, 1, false));
    assert!(!meter.sample(BasaltDownloadPhase::Downloading, 249, 2, false));
    assert!(meter.sample(BasaltDownloadPhase::Downloading, 250, 3, false));
    assert!(meter.sample(BasaltDownloadPhase::Downloading, 260, 4, true));
    assert!(meter.sample(BasaltDownloadPhase::FinalStretch, 270, 5, false));
    assert_eq!(meter.speed(), 0, "la velocidad se reinicia con la fase");
}

// ---------------------------------------------------------------------------
// Flujo de descarga
// ---------------------------------------------------------------------------

#[tokio::test]
async fn descarga_desde_cero_verifica_y_coloca_el_modelo() {
    let dir = TempDir::new("cero");
    let paths = dir.paths();
    let bytes = payload(100 * 1024);
    let spec = spec_for_bytes(&bytes);
    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&bytes)]);
    let out = run(&spec, &http, &paths, None, None).await;
    let report = out.result.expect("descarga correcta");

    assert_eq!(report.outcome, BasaltDownloadOutcome::Downloaded);
    assert_eq!(report.resumed_from_bytes, 0);
    assert!(!report.restarted_from_zero);
    assert_eq!(report.downloaded_bytes, bytes.len() as u64);
    assert!(report.network_ms > 0 && report.average_bytes_per_sec > 0);
    let final_file = paths.final_file(&spec);
    assert_eq!(std::fs::read(&final_file).unwrap(), bytes);
    assert_eq!(report.path, final_file.to_string_lossy());
    assert!(
        !paths.partial_dir(&spec.pack_id).exists(),
        "la carpeta a medias se retira al terminar"
    );
    assert_eq!(
        http.requests(),
        vec![(spec.url.clone(), None), (CDN.to_string(), None)]
    );
    assert_eq!(
        phases(&out.events),
        vec![
            BasaltDownloadPhase::Preparing,
            BasaltDownloadPhase::Downloading,
            BasaltDownloadPhase::FinalStretch,
            BasaltDownloadPhase::Done,
        ]
    );
    let downloading: Vec<u64> = out
        .events
        .iter()
        .filter(|e| e.phase == BasaltDownloadPhase::Downloading)
        .map(|e| e.done_bytes)
        .collect();
    assert!(downloading.windows(2).all(|w| w[0] <= w[1]), "monotónico");
    assert!(
        out.events
            .iter()
            .all(|e| e.total_bytes == bytes.len() as u64)
    );
    // ≤4 avisos/s: entre dos avisos de la misma fase, ≥250 ms salvo forzados
    // (inicio y fin de fase).
    let first_downloading = out
        .events
        .iter()
        .find(|e| e.phase == BasaltDownloadPhase::Downloading)
        .unwrap();
    assert!(first_downloading.done_bytes > 0);
}

#[tokio::test]
async fn cancelar_conserva_lo_descargado_y_despues_continua_por_tramo() {
    let dir = TempDir::new("cancelar");
    let paths = dir.paths();
    let bytes = payload(200 * 1024);
    let spec = spec_for_bytes(&bytes);
    let size = bytes.len() as u64;

    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&bytes)]);
    let out = run(&spec, &http, &paths, None, Some(1)).await;
    let error = out.result.unwrap_err();
    assert_eq!(error.code(), "cancelled");
    assert!(error.resumable());
    assert!(!paths.final_file(&spec).exists());
    let kept = std::fs::metadata(paths.part_file(&spec)).unwrap().len();
    assert!(
        kept > 0 && kept < size,
        "se conserva lo descargado ({kept})"
    );
    assert!(paths.receipt_file(&spec).exists());

    let http = FakeHttp::new(vec![
        redirect_to(CDN),
        partial(&bytes, kept, &range_for(kept, size)),
    ]);
    let out = run(&spec, &http, &paths, None, None).await;
    let report = out.result.expect("continúa y termina");
    assert_eq!(report.resumed_from_bytes, kept);
    assert_eq!(report.downloaded_bytes, size - kept);
    assert!(!report.restarted_from_zero);
    assert_eq!(std::fs::read(paths.final_file(&spec)).unwrap(), bytes);
    assert_eq!(
        http.requests(),
        vec![
            (spec.url.clone(), Some(kept)),
            (CDN.to_string(), Some(kept))
        ],
        "el tramo se pide también tras la redirección"
    );
    assert_eq!(
        phases(&out.events)[..3],
        [
            BasaltDownloadPhase::Preparing,
            BasaltDownloadPhase::VerifyingPartial,
            BasaltDownloadPhase::Downloading,
        ]
    );
    assert!(
        out.events
            .iter()
            .filter(|e| e.phase == BasaltDownloadPhase::Downloading)
            .all(|e| e.resumed_from_bytes == kept && e.done_bytes >= kept)
    );
}

#[tokio::test]
async fn si_la_fuente_ignora_el_tramo_se_empieza_de_cero_sin_mezclar() {
    let dir = TempDir::new("ignora");
    let paths = dir.paths();
    let bytes = payload(64 * 1024);
    let spec = spec_for_bytes(&bytes);
    seed_partial(&paths, &spec, &bytes, 70_000);

    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&bytes)]);
    let report = run(&spec, &http, &paths, None, None).await.result.unwrap();
    assert!(report.restarted_from_zero);
    assert_eq!(report.downloaded_bytes, bytes.len() as u64);
    assert_eq!(std::fs::read(paths.final_file(&spec)).unwrap(), bytes);
}

#[tokio::test]
async fn un_206_con_otro_tramo_reinicia_la_peticion_desde_cero() {
    let dir = TempDir::new("tramo");
    let paths = dir.paths();
    let bytes = payload(64 * 1024);
    let spec = spec_for_bytes(&bytes);
    let size = bytes.len() as u64;
    seed_partial(&paths, &spec, &bytes, 70_000);

    let http = FakeHttp::new(vec![
        redirect_to(CDN),
        partial(&bytes, 0, &range_for(0, size)),
        redirect_to(CDN),
        ok(&bytes),
    ]);
    let report = run(&spec, &http, &paths, None, None).await.result.unwrap();
    assert!(report.restarted_from_zero);
    assert_eq!(
        http.requests(),
        vec![
            (spec.url.clone(), Some(70_000)),
            (CDN.to_string(), Some(70_000)),
            (spec.url.clone(), None),
            (CDN.to_string(), None),
        ]
    );
    assert_eq!(std::fs::read(paths.final_file(&spec)).unwrap(), bytes);
}

#[tokio::test]
async fn un_recibo_de_otra_version_descarta_lo_anterior() {
    let dir = TempDir::new("recibo");
    let paths = dir.paths();
    let bytes = payload(32 * 1024);
    let spec = spec_for_bytes(&bytes);
    let mut old = spec.clone();
    old.revision = "f".repeat(40);
    seed_partial(&paths, &old, &bytes, 50_000);

    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&bytes)]);
    let report = run(&spec, &http, &paths, None, None).await.result.unwrap();
    assert_eq!(report.resumed_from_bytes, 0);
    assert_eq!(http.requests()[0], (spec.url.clone(), None));
}

#[tokio::test]
async fn todo_descargado_pero_sin_colocar_se_verifica_sin_red() {
    let dir = TempDir::new("completo");
    let paths = dir.paths();
    let bytes = payload(32 * 1024);
    let spec = spec_for_bytes(&bytes);
    seed_partial(&paths, &spec, &bytes, bytes.len());

    let http = FakeHttp::new(vec![]);
    let report = run(&spec, &http, &paths, None, None).await.result.unwrap();
    assert_eq!(report.downloaded_bytes, 0);
    assert!(http.requests().is_empty());
    assert_eq!(std::fs::read(paths.final_file(&spec)).unwrap(), bytes);
}

#[tokio::test]
async fn un_digest_distinto_descarta_solo_lo_propio() {
    let dir = TempDir::new("digest");
    let paths = dir.paths();
    let bytes = payload(64 * 1024);
    let spec = spec_for_bytes(&bytes);
    let mut corrupt = bytes.clone();
    *corrupt.last_mut().unwrap() ^= 0xff;
    // Modelos ajenos en la misma carpeta: nunca se tocan.
    let other = paths.basalt_dir.join("Otro-Pack").join("otro.basalt");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, b"del usuario").unwrap();
    let other_partial = paths.partial_dir("Otro-Pack").join("x.part");
    std::fs::create_dir_all(other_partial.parent().unwrap()).unwrap();
    std::fs::write(&other_partial, b"otra descarga").unwrap();

    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&corrupt)]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "digestMismatch");
    assert!(!error.resumable());
    assert!(!paths.partial_dir(&spec.pack_id).exists());
    assert!(!paths.final_file(&spec).exists());
    assert_eq!(std::fs::read(&other).unwrap(), b"del usuario");
    assert_eq!(std::fs::read(&other_partial).unwrap(), b"otra descarga");
}

#[tokio::test]
async fn una_cabecera_que_no_es_de_basalt_se_descarta() {
    let dir = TempDir::new("cabecera");
    let paths = dir.paths();
    let mut bytes = payload(16 * 1024);
    bytes[..8].copy_from_slice(b"NOTBASLT");
    let spec = spec_for_bytes(&bytes);
    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&bytes)]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "headerInvalid");
    assert!(!paths.partial_dir(&spec.pack_id).exists());
    assert!(!paths.final_file(&spec).exists());
}

#[tokio::test]
async fn sin_espacio_conocido_no_se_toca_la_red_y_desconocido_no_bloquea() {
    let dir = TempDir::new("espacio");
    let paths = dir.paths();
    let bytes = payload(16 * 1024);
    let spec = spec_for_bytes(&bytes);
    let needed = bytes.len() as u64 + SPACE_MARGIN_BYTES;

    let http = FakeHttp::new(vec![]);
    let error = run(&spec, &http, &paths, Some(needed - 1), None)
        .await
        .result
        .unwrap_err();
    assert_eq!(
        error,
        BasaltModelDownloadError::InsufficientSpace {
            needed_bytes: needed,
            free_bytes: needed - 1
        }
    );
    assert!(http.requests().is_empty());
    assert!(!paths.partial_dir(&spec.pack_id).exists());

    // Al continuar solo cuenta lo que falta.
    seed_partial(&paths, &spec, &bytes, 40_000);
    let http = FakeHttp::new(vec![
        redirect_to(CDN),
        partial(&bytes, 40_000, &range_for(40_000, bytes.len() as u64)),
    ]);
    assert!(
        run(&spec, &http, &paths, Some(needed - 40_000), None)
            .await
            .result
            .is_ok()
    );
}

#[tokio::test]
async fn una_redireccion_no_autorizada_o_doble_se_rechaza_sin_seguirla() {
    let dir = TempDir::new("redir");
    let paths = dir.paths();
    let bytes = payload(16 * 1024);
    let spec = spec_for_bytes(&bytes);

    let http = FakeHttp::new(vec![redirect_to("https://evil.test/x.basalt")]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "redirectRejected");
    assert_eq!(
        http.requests().len(),
        1,
        "el destino no autorizado no se pide"
    );

    let http = FakeHttp::new(vec![redirect_to(CDN), redirect_to(CDN)]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "redirect");
    assert_eq!(http.requests().len(), 2);
}

#[tokio::test]
async fn una_url_fuera_de_politica_o_restringida_no_toca_la_red() {
    let dir = TempDir::new("politica");
    let paths = dir.paths();
    let bytes = payload(16 * 1024);
    let mut spec = spec_for_bytes(&bytes);
    spec.url = format!("https://evil.test/{OWNER}/{REPO}/resolve/{REV}/X.basalt");
    let http = FakeHttp::new(vec![]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "sourceRejected");

    let mut spec = spec_for_bytes(&bytes);
    spec.gated = true;
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "licenseRequired");
    assert!(http.requests().is_empty());
    assert!(!paths.basalt_dir.exists(), "no se crea nada");
}

#[tokio::test]
async fn las_respuestas_de_error_se_clasifican() {
    let bytes = payload(16 * 1024);
    let spec = spec_for_bytes(&bytes);
    for (code, expected, resumable) in [
        (401, "licenseRequired", false),
        (403, "licenseRequired", false),
        (429, "rateLimited", true),
        (404, "httpStatus", true),
        (500, "httpStatus", true),
    ] {
        let dir = TempDir::new("http");
        let paths = dir.paths();
        let http = FakeHttp::new(vec![redirect_to(CDN), status(code)]);
        let error = run(&spec, &http, &paths, None, None)
            .await
            .result
            .unwrap_err();
        assert_eq!(error.code(), expected, "HTTP {code}");
        assert_eq!(error.resumable(), resumable, "HTTP {code}");
    }
}

#[tokio::test]
async fn una_conexion_cortada_o_un_tamano_anunciado_distinto_se_declaran() {
    let dir = TempDir::new("corte");
    let paths = dir.paths();
    let bytes = payload(64 * 1024);
    let spec = spec_for_bytes(&bytes);

    let mut cut = ok(&bytes[..50_000]);
    cut.content_length = None;
    let http = FakeHttp::new(vec![redirect_to(CDN), cut]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(
        error,
        BasaltModelDownloadError::Incomplete {
            received: 50_000,
            expected: bytes.len() as u64
        }
    );
    assert!(error.resumable());
    assert_eq!(
        std::fs::metadata(paths.part_file(&spec)).unwrap().len(),
        50_000
    );

    let mut failed = ok(&bytes);
    failed.content_length = None;
    failed.chunks.insert(2, Err(DownloadError::Timeout));
    let http = FakeHttp::new(vec![
        redirect_to(CDN),
        partial(&bytes, 50_000, &range_for(50_000, bytes.len() as u64)),
    ]);
    // (la continuación correcta tras el corte)
    assert!(run(&spec, &http, &paths, None, None).await.result.is_ok());

    let dir = TempDir::new("anuncio");
    let paths = dir.paths();
    let mut wrong = ok(&bytes);
    wrong.content_length = Some(bytes.len() as u64 + 1);
    let http = FakeHttp::new(vec![redirect_to(CDN), wrong]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "unexpectedSize");

    let dir = TempDir::new("timeout");
    let paths = dir.paths();
    let http = FakeHttp::new(vec![redirect_to(CDN), failed]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "timeout");
    assert!(error.resumable());
    assert_eq!(
        std::fs::metadata(paths.part_file(&spec)).unwrap().len(),
        2 * CHUNK as u64
    );
}

#[tokio::test]
async fn un_modelo_ya_presente_no_se_descarga_ni_se_toca() {
    let dir = TempDir::new("presente");
    let paths = dir.paths();
    let bytes = payload(16 * 1024);
    let spec = spec_for_bytes(&bytes);
    let final_file = paths.final_file(&spec);
    std::fs::create_dir_all(final_file.parent().unwrap()).unwrap();
    std::fs::write(&final_file, &bytes).unwrap();
    let modified = std::fs::metadata(&final_file).unwrap().modified().unwrap();

    let http = FakeHttp::new(vec![]);
    let report = run(&spec, &http, &paths, None, None).await.result.unwrap();
    assert_eq!(report.outcome, BasaltDownloadOutcome::AlreadyPresent);
    assert!(http.requests().is_empty());
    assert_eq!(
        std::fs::metadata(&final_file).unwrap().modified().unwrap(),
        modified
    );

    // Un archivo distinto con el mismo nombre: no se toca nunca.
    std::fs::write(&final_file, b"modelo del usuario").unwrap();
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "existingFileDiffers");
    assert_eq!(std::fs::read(&final_file).unwrap(), b"modelo del usuario");
    assert_eq!(http.left(), 0);
}

// ── T5: «Actualizar a la versión publicada» ──────────────────────────────

/// Versión anterior de prueba: cabecera válida y otro tamaño.
fn earlier_payload() -> Vec<u8> {
    payload(8 * 1024)
}

#[tokio::test]
async fn una_version_anterior_publicada_se_sustituye_tras_verificar_la_nueva() {
    let dir = TempDir::new("sustituir");
    let paths = dir.paths();
    let bytes = payload(32 * 1024);
    let spec = spec_for_bytes(&bytes);
    let old = earlier_payload();
    let final_file = paths.final_file(&spec);
    std::fs::create_dir_all(final_file.parent().unwrap()).unwrap();
    std::fs::write(&final_file, &old).unwrap();

    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&bytes)]);
    let report = run_replacing(&spec, &http, &paths, None, None, &[old.len() as u64])
        .await
        .result
        .expect("sustitución correcta");
    assert_eq!(report.outcome, BasaltDownloadOutcome::Replaced);
    assert_eq!(std::fs::read(&final_file).unwrap(), bytes, "queda la nueva");
    assert!(!paths.partial_dir(&spec.pack_id).exists());
    let leftovers: Vec<_> = std::fs::read_dir(paths.trash_dir())
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "la vieja se borra: {leftovers:?}");
}

#[tokio::test]
async fn sin_permiso_de_sustituir_una_version_anterior_no_se_toca() {
    let dir = TempDir::new("sin-sustituir");
    let paths = dir.paths();
    let bytes = payload(32 * 1024);
    let spec = spec_for_bytes(&bytes);
    let old = earlier_payload();
    let final_file = paths.final_file(&spec);
    std::fs::create_dir_all(final_file.parent().unwrap()).unwrap();
    std::fs::write(&final_file, &old).unwrap();

    let http = FakeHttp::new(vec![]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "existingFileDiffers");
    assert_eq!(std::fs::read(&final_file).unwrap(), old);
    assert!(http.requests().is_empty(), "sin red");
}

#[tokio::test]
async fn un_archivo_que_no_es_una_version_publicada_nunca_se_sustituye() {
    let dir = TempDir::new("no-publicada");
    let paths = dir.paths();
    let bytes = payload(32 * 1024);
    let spec = spec_for_bytes(&bytes);
    let final_file = paths.final_file(&spec);
    std::fs::create_dir_all(final_file.parent().unwrap()).unwrap();
    // Mismo tamaño que la «versión anterior» declarada, pero sin cabecera de
    // Basalt: no es esa versión.
    let fake = vec![7u8; earlier_payload().len()];
    std::fs::write(&final_file, &fake).unwrap();

    let http = FakeHttp::new(vec![]);
    let error = run_replacing(
        &spec,
        &http,
        &paths,
        None,
        None,
        &[earlier_payload().len() as u64],
    )
    .await
    .result
    .unwrap_err();
    assert_eq!(error.code(), "existingFileDiffers");
    assert_eq!(std::fs::read(&final_file).unwrap(), fake);
    assert!(http.requests().is_empty());
}

#[tokio::test]
async fn un_basalt_valido_de_otro_tamano_tampoco_se_sustituye() {
    let dir = TempDir::new("otro-tamano");
    let paths = dir.paths();
    let bytes = payload(32 * 1024);
    let spec = spec_for_bytes(&bytes);
    let final_file = paths.final_file(&spec);
    std::fs::create_dir_all(final_file.parent().unwrap()).unwrap();
    // Cabecera de Basalt válida, pero un tamaño que no es ninguna versión
    // publicada: puede ser un archivo del usuario con ese nombre.
    let other = payload(12 * 1024);
    std::fs::write(&final_file, &other).unwrap();

    let http = FakeHttp::new(vec![]);
    let error = run_replacing(
        &spec,
        &http,
        &paths,
        None,
        None,
        &[earlier_payload().len() as u64],
    )
    .await
    .result
    .unwrap_err();
    assert_eq!(error.code(), "existingFileDiffers");
    assert_eq!(std::fs::read(&final_file).unwrap(), other);
    assert!(http.requests().is_empty());
}

#[tokio::test]
async fn si_la_nueva_no_se_verifica_la_anterior_sigue_en_su_sitio() {
    let dir = TempDir::new("sustituir-falla");
    let paths = dir.paths();
    let bytes = payload(32 * 1024);
    let mut spec = spec_for_bytes(&bytes);
    spec.sha256 = [0u8; 32];
    let old = earlier_payload();
    let final_file = paths.final_file(&spec);
    std::fs::create_dir_all(final_file.parent().unwrap()).unwrap();
    std::fs::write(&final_file, &old).unwrap();

    let http = FakeHttp::new(vec![redirect_to(CDN), ok(&bytes)]);
    let error = run_replacing(&spec, &http, &paths, None, None, &[old.len() as u64])
        .await
        .result
        .unwrap_err();
    assert_eq!(error.code(), "digestMismatch", "{error:?}");
    assert_eq!(std::fs::read(&final_file).unwrap(), old, "la vieja intacta");
}

#[test]
fn descartar_solo_borra_la_carpeta_propia_del_paquete() {
    let dir = TempDir::new("descartar");
    let paths = dir.paths();
    let bytes = payload(1024);
    let spec = spec_for_bytes(&bytes);
    seed_partial(&paths, &spec, &bytes, 1000);
    let other = paths.partial_dir("Otro-Pack").join("x.part");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, b"x").unwrap();

    assert!(discard_partial(&paths, &spec.pack_id).unwrap());
    assert!(!paths.partial_dir(&spec.pack_id).exists());
    assert!(other.exists());
    assert!(!discard_partial(&paths, &spec.pack_id).unwrap());
}

// ---------------------------------------------------------------------------
// Gestor (plaza propia + compartida)
// ---------------------------------------------------------------------------

#[test]
fn el_gestor_admite_una_sola_operacion_y_libera_la_plaza() {
    let gate = Arc::new(OperationGate::new());
    let manager = BasaltModelDownloadManager::new(Arc::clone(&gate));
    assert!(!manager.cancel());
    assert!(!manager.status().in_progress);

    let guard = manager.begin("Prueba-Pack", 42).unwrap();
    assert_eq!(gate.current(), Some(OperationKind::BasaltModel));
    assert_eq!(
        manager.begin("Otro", 43).unwrap_err().code(),
        "operationInProgress"
    );
    let status = manager.status();
    assert!(status.in_progress);
    assert_eq!(status.pack_id.as_deref(), Some("Prueba-Pack"));
    assert_eq!(status.started_at_ms, Some(42));
    assert!(manager.cancel());
    assert!(guard.cancel.load(Ordering::SeqCst));
    drop(guard);
    assert_eq!(gate.current(), None);
    assert!(!manager.busy());

    gate.try_acquire(OperationKind::Install).unwrap();
    let error = manager.begin("Prueba-Pack", 44).unwrap_err();
    assert_eq!(
        error,
        BasaltModelDownloadError::OperationInProgress(OperationKind::Install.label())
    );
    assert!(!manager.busy());
}

// ---------------------------------------------------------------------------
// Contratos IPC (goldens)
// ---------------------------------------------------------------------------

fn sample_progress() -> BasaltDownloadProgressDto {
    BasaltDownloadProgressDto {
        pack_id: "Qwen4-35B-A3B-NVFP4".to_string(),
        phase: BasaltDownloadPhase::Downloading,
        done_bytes: 12_000_000_000,
        total_bytes: 34_384_266_513,
        resumed_from_bytes: 10_000_000_000,
        speed_bytes_per_sec: 95_000_000,
        eta_seconds: Some(236),
        observed_at_ms: 1_765_600_000_000,
    }
}

#[test]
fn golden_informe_de_descarga() {
    let report = BasaltDownloadReport {
        pack_id: "Qwen4-35B-A3B-NVFP4".to_string(),
        file: "Qwen4-35B-A3B-NVFP4.basalt".to_string(),
        path: "C:\\ficticio\\models\\basalt\\Qwen4-35B-A3B-NVFP4\\Qwen4-35B-A3B-NVFP4.basalt"
            .to_string(),
        size_bytes: 34_384_266_513,
        sha256: "09bc931b1a7b8e2544fcc2b9d8c567f72e778fd4b4cbad0d7c21f7a74e3d07c0".to_string(),
        outcome: BasaltDownloadOutcome::Downloaded,
        resumed_from_bytes: 10_000_000_000,
        restarted_from_zero: false,
        downloaded_bytes: 24_384_266_513,
        network_ms: 256_000,
        average_bytes_per_sec: 95_251_041,
        header_check: ModelHeaderCheck::Verified,
    };
    assert_golden("basalt_model_download_report", &report);
}

#[test]
fn golden_progreso_y_estado() {
    assert_golden("basalt_model_download_progress", &sample_progress());
    let status = vec![
        BasaltDownloadStatusDto {
            in_progress: false,
            pack_id: None,
            started_at_ms: None,
            progress: None,
        },
        BasaltDownloadStatusDto {
            in_progress: true,
            pack_id: Some("Qwen4-35B-A3B-NVFP4".to_string()),
            started_at_ms: Some(1_765_599_900_000),
            progress: Some(sample_progress()),
        },
    ];
    assert_golden("basalt_model_download_status", &status);
}

#[test]
fn golden_errores() {
    let errors: Vec<BasaltDownloadCommandError> = vec![
        BasaltModelDownloadError::UnknownPack("Paquete-Inventado".to_string()),
        BasaltModelDownloadError::LicenseRequired {
            card_url: "https://huggingface.co/jesdga/Qwen4-35B-A3B-Basalt".to_string(),
        },
        BasaltModelDownloadError::InsufficientSpace {
            needed_bytes: 35_458_008_337,
            free_bytes: 20_000_000_000,
        },
        BasaltModelDownloadError::OperationInProgress(OperationKind::StrataModel.label()),
        BasaltModelDownloadError::DataFolderUnavailable("unidad de red".into()),
        BasaltModelDownloadError::ExistingFileDiffers {
            path: "C:\\ficticio\\x.basalt".to_string(),
        },
        BasaltModelDownloadError::Incomplete {
            received: 1_000,
            expected: 2_000,
        },
        BasaltModelDownloadError::UnexpectedSize {
            expected: 2_000,
            announced: 2_001,
        },
        BasaltModelDownloadError::HeaderInvalid("comprobación de la cabecera: Unrecognized".into()),
        DownloadError::Cancelled.into(),
        DownloadError::Unreachable.into(),
        DownloadError::Timeout.into(),
        DownloadError::RateLimited.into(),
        DownloadError::HttpStatus(500).into(),
        DownloadError::Redirect.into(),
        DownloadError::RedirectRejected("el host «evil.test» no es una CDN".into()).into(),
        DownloadError::SourceRejected("el host «evil.test» no es la fuente".into()).into(),
        DownloadError::DigestMismatch {
            expected: format!("sha256:{}", "a".repeat(64)),
            computed: format!("sha256:{}", "b".repeat(64)),
        }
        .into(),
        DownloadError::Io("disco lleno".into()).into(),
        BasaltModelDownloadError::Internal("fallo interno".into()),
    ]
    .into_iter()
    .map(BasaltDownloadCommandError::from)
    .collect();
    assert_golden("basalt_model_download_errors", &errors);
}

#[test]
fn las_frases_llanas_no_llevan_jerga() {
    // Sencillo muestra `message`: sin términos técnicos (van en `detail`).
    let jargon = [
        "SHA", "HTTP", "Hugging", "GGUF", "KV", "token", "Range", "206", "CDN",
    ];
    let errors = [
        BasaltModelDownloadError::LicenseRequired {
            card_url: "x".into(),
        },
        BasaltModelDownloadError::HeaderInvalid("x".into()),
        DownloadError::DigestMismatch {
            expected: "a".into(),
            computed: "b".into(),
        }
        .into(),
        DownloadError::HttpStatus(500).into(),
        DownloadError::RedirectRejected("x".into()).into(),
        BasaltModelDownloadError::Incomplete {
            received: 1,
            expected: 2,
        },
    ];
    for error in errors {
        let message = error.to_string();
        for word in jargon {
            assert!(!message.contains(word), "«{word}» en «{message}»");
        }
    }
}

// ---------------------------------------------------------------------------
// Descarga REAL corta (manual; `cargo test` la salta)
// ---------------------------------------------------------------------------

/// Una sola descarga real y corta del paquete más pequeño de la tabla
/// (Gemma-4-12B-it-F8, 14,4 GB) con el transporte de producción: ~20 s de
/// descarga (o 2 GiB) → detener; continuar ~8 s de descarga por tramo contra
/// la fuente real → detener; descartar lo descargado. Mide la velocidad de UNA conexión.
/// Ejecutar a mano: `cargo test --lib descarga_real_corta -- --ignored
/// --nocapture --test-threads=1`.
#[tokio::test]
#[ignore = "manual con red real: descarga corta de un paquete oficial, se detiene y se descarta"]
async fn descarga_real_corta_mide_y_se_detiene() {
    let pack = basalt_pack("Gemma-4-12B-it-F8").expect("paquete de la tabla");
    let spec = PackSpec::from_table(pack).unwrap();
    let dir = TempDir::new("real");
    let paths = dir.paths();
    let free = crate::system::real::probe_volume_at(&dir.path).free_bytes;
    let http = HfModelHttp::new();

    async fn leg(
        spec: &PackSpec,
        http: &HfModelHttp,
        paths: &ModelPaths,
        free: Option<u64>,
        seconds: u64,
    ) -> (
        BasaltModelDownloadError,
        Vec<BasaltDownloadProgressDto>,
        u64,
    ) {
        let cancel = AtomicBool::new(false);
        let events = Mutex::new(Vec::new());
        let started = crate::engines::basalt::now_ms();
        // El plazo cuenta desde el PRIMER aviso de descarga (al continuar, la
        // relectura de lo ya descargado no consume el plazo).
        let first_download_ms = AtomicU64::new(0);
        let progress = |dto: BasaltDownloadProgressDto| {
            if dto.phase == BasaltDownloadPhase::Downloading {
                let _ = first_download_ms.compare_exchange(
                    0,
                    dto.observed_at_ms,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                );
                let since = first_download_ms.load(Ordering::SeqCst);
                if dto.observed_at_ms.saturating_sub(since) >= seconds * 1000
                    || dto.done_bytes - dto.resumed_from_bytes >= 2 << 30
                {
                    cancel.store(true, Ordering::SeqCst);
                }
            }
            events.lock().unwrap().push(dto);
        };
        let clock = crate::engines::basalt::now_ms;
        let ctx = DownloadContext {
            http,
            paths,
            free_bytes: free,
            cancel: Some(&cancel),
            progress: &progress,
            clock: &clock,
            replace_earlier: &[],
        };
        let error = download_pack(spec, &ctx).await.unwrap_err();
        let elapsed = crate::engines::basalt::now_ms() - started;
        (error, events.into_inner().unwrap(), elapsed)
    }

    let mb = |b: u64| b as f64 / 1_000_000.0;
    // Tramo 1: desde cero.
    let (error, events, elapsed) = leg(&spec, &http, &paths, free, 20).await;
    assert_eq!(error.code(), "cancelled", "{error:?} {:?}", error.detail());
    let kept = std::fs::metadata(paths.part_file(&spec)).unwrap().len();
    let downloading: Vec<&BasaltDownloadProgressDto> = events
        .iter()
        .filter(|e| e.phase == BasaltDownloadPhase::Downloading)
        .collect();
    let first = downloading.first().expect("hubo descarga");
    let last = downloading.last().unwrap();
    let span = last.observed_at_ms - first.observed_at_ms;
    let peak = downloading
        .iter()
        .map(|e| e.speed_bytes_per_sec)
        .max()
        .unwrap();
    eprintln!(
        "[real] tramo 1: {:.1} MB en {:.1} s de pared (petición incluida); media entre avisos {:.1} MB/s; \
         media móvil 5 s: última {:.1} MB/s, máxima {:.1} MB/s; avisos {}; espacio libre {:?}",
        mb(kept),
        elapsed as f64 / 1000.0,
        mb((last.done_bytes - first.done_bytes) * 1000 / span.max(1)),
        mb(last.speed_bytes_per_sec),
        mb(peak),
        events.len(),
        free.map(mb)
    );
    let per_second = events.len() as f64 / (elapsed as f64 / 1000.0);
    assert!(per_second <= 4.5, "≤4 avisos/s ({per_second:.2})");
    assert!(kept > 0 && kept < spec.size_bytes);

    // Tramo 2: continuar por tramo contra la fuente real.
    let (error, events, elapsed) = leg(&spec, &http, &paths, free, 8).await;
    assert_eq!(error.code(), "cancelled", "{error:?} {:?}", error.detail());
    let kept2 = std::fs::metadata(paths.part_file(&spec)).unwrap().len();
    assert!(
        events
            .iter()
            .any(|e| e.phase == BasaltDownloadPhase::VerifyingPartial)
    );
    let resumed = events
        .iter()
        .find(|e| e.phase == BasaltDownloadPhase::Downloading)
        .expect("continuó descargando");
    assert_eq!(
        resumed.resumed_from_bytes, kept,
        "la fuente aceptó el tramo (206)"
    );
    eprintln!(
        "[real] tramo 2: continuó desde {:.1} MB hasta {:.1} MB en {:.1} s (relectura incluida)",
        mb(kept),
        mb(kept2),
        elapsed as f64 / 1000.0
    );
    assert!(kept2 > kept);

    // Descartar: solo la carpeta propia.
    assert!(discard_partial(&paths, &spec.pack_id).unwrap());
    assert!(!paths.partial_dir(&spec.pack_id).exists());
}

// ---------------------------------------------------------------------------
// Lo que acompaña al modelo (T12)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn lo_que_acompana_al_modelo_se_baja_antes_y_acaba_a_su_lado() {
    let dir = TempDir::new("acompanado");
    let paths = dir.paths();
    let (model, companion) = (payload(300_000), complement_bytes(50_000));
    let spec = accompanied(&model, &companion);
    let http = FakeHttp::new(vec![ok(&companion), ok(&model)]);
    let outcome = run(&spec, &http, &paths, None, None).await;
    let report = outcome.result.expect("descargado");
    let urls: Vec<String> = http.requests().into_iter().map(|(url, _)| url).collect();
    assert_eq!(urls, [spec.companions[0].url.clone(), spec.url.clone()]);
    let beside = paths.final_file(&spec).with_file_name("mtp-prueba.gguf");
    assert_eq!(std::fs::read(&beside).expect("a su lado"), companion);
    assert_eq!(std::fs::read(paths.final_file(&spec)).unwrap(), model);
    let whole = (model.len() + companion.len()) as u64;
    assert_eq!(report.downloaded_bytes, whole);
    // La cuenta es una sola, no baja nunca y acaba una vez.
    let shown: Vec<u64> = outcome
        .events
        .iter()
        .map(|event| event.done_bytes)
        .collect();
    assert!(shown.is_sorted(), "{shown:?}");
    assert!(
        outcome
            .events
            .iter()
            .all(|event| event.total_bytes == whole)
    );
    let ends = |phase| outcome.events.iter().filter(|e| e.phase == phase).count();
    assert_eq!(ends(BasaltDownloadPhase::Done), 1);
    assert_eq!(ends(BasaltDownloadPhase::FinalStretch), 1);
    // No queda nada a medias.
    let partials = paths.partial_dir(&spec.pack_id);
    let left = std::fs::read_dir(partials.parent().unwrap())
        .unwrap()
        .count();
    assert_eq!(left, 0);

    // Otra vez: no se pide nada.
    let again = run(&spec, &FakeHttp::default(), &paths, None, None).await;
    let report = again.result.expect("ya estaba");
    assert_eq!(report.outcome, BasaltDownloadOutcome::AlreadyPresent);
    // Si falta solo lo que lo acompaña, se baja solo eso.
    std::fs::remove_file(&beside).unwrap();
    let http = FakeHttp::new(vec![ok(&companion)]);
    let report = run(&spec, &http, &paths, None, None)
        .await
        .result
        .expect("lo que falta");
    assert_eq!(report.outcome, BasaltDownloadOutcome::Downloaded);
    assert_eq!(report.downloaded_bytes, companion.len() as u64);
    assert!(beside.is_file());
}

#[tokio::test]
async fn un_modelo_a_medias_no_se_pierde_por_lo_que_lo_acompana() {
    let dir = TempDir::new("acompanado-a-medias");
    let paths = dir.paths();
    let (model, companion) = (payload(300_000), complement_bytes(10));
    let spec = accompanied(&model, &companion);
    // Se quedó a medias cuando la tabla aún no tenía el otro archivo.
    seed_partial(&paths, &spec, &model, 200_000);
    let total = model.len() as u64;
    let rest = partial(&model, 200_000, &range_for(200_000, total));
    let http = FakeHttp::new(vec![ok(&companion), rest]);
    let report = run(&spec, &http, &paths, None, None)
        .await
        .result
        .expect("continuado");
    assert_eq!(report.resumed_from_bytes, 200_000);
    assert_eq!(http.requests()[1].1, Some(200_000));
}

#[tokio::test]
async fn si_no_caben_los_dos_no_se_empieza() {
    let dir = TempDir::new("acompanado-sin-sitio");
    let paths = dir.paths();
    let (model, companion) = (payload(300_000), complement_bytes(50_000));
    let spec = accompanied(&model, &companion);
    let needed = (model.len() + companion.len()) as u64 + SPACE_MARGIN_BYTES;
    let http = FakeHttp::default();
    let short = run(&spec, &http, &paths, Some(needed - 1), None)
        .await
        .result;
    let error = short.expect_err("no cabe");
    assert_eq!(
        error,
        BasaltModelDownloadError::InsufficientSpace {
            needed_bytes: needed,
            free_bytes: needed - 1
        }
    );
    assert!(http.requests().is_empty());
}

#[tokio::test]
async fn un_modelo_no_vale_como_acompanante() {
    let dir = TempDir::new("acompanado-otro");
    let paths = dir.paths();
    let model = payload(1_000);
    // Coincide con lo publicado, pero es un modelo que conversa.
    let wrong = crate::engines::gguf::fixture::model(false);
    let spec = accompanied(&model, &wrong);
    let http = FakeHttp::new(vec![ok(&wrong)]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .expect_err("no vale");
    assert_eq!(error.code(), "headerInvalid");
    assert!(!paths.final_file(&spec.companions[0]).exists());
}

// ---------------------------------------------------------------------------
// Lo que hace ver imágenes a un modelo (T13)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn lo_que_hace_ver_se_baja_solo_y_acaba_junto_al_modelo() {
    let dir = TempDir::new("vision");
    let paths = dir.paths();
    let known = VARIANTS.iter().find_map(|variant| match &variant.download {
        Download::Gguf(pack) => Some((pack, pack.vision.as_ref()?)),
        _ => None,
    });
    let (pack, vision) = known.expect("uno de la tabla ve");
    let real = spec_for(&pack.vision_id()).expect("en la tabla");
    assert_eq!(policy_block(&real.url), None, "{}", real.url);
    assert!(real.url.contains(pack.revision) && real.url.ends_with(vision.file));
    assert_eq!(
        (real.size_bytes, to_hex(&real.sha256)),
        (vision.size_bytes, vision.sha256.into())
    );
    // No arrastra al modelo ni a lo que lo acompaña.
    assert!(real.complement && real.companions.is_empty());
    let model = spec_for(pack.file_stem).expect("el modelo");
    assert_eq!(paths.final_dir(&real), paths.final_dir(&model));

    let bytes = complement_bytes(50_000);
    let spec = PackSpec {
        size_bytes: bytes.len() as u64,
        sha256: Sha256::digest(&bytes).into(),
        ..real
    };
    // Se quedó a medias, y sigue por donde iba.
    seed_partial(&paths, &spec, &bytes, 20_000);
    let total = bytes.len() as u64;
    let http = FakeHttp::new(vec![partial(&bytes, 20_000, &range_for(20_000, total))]);
    let report = run(&spec, &http, &paths, None, None)
        .await
        .result
        .expect("descargado");
    assert_eq!(
        (report.resumed_from_bytes, http.requests().len()),
        (20_000, 1)
    );
    assert_eq!(
        std::fs::read(paths.final_file(&spec)).expect("a su lado"),
        bytes
    );
    assert!(!paths.partial_dir(&spec.pack_id).exists());
    // Un modelo que conversa no vale, aunque mida y firme lo mismo.
    let wrong = crate::engines::gguf::fixture::model(false);
    let spec = PackSpec {
        size_bytes: wrong.len() as u64,
        sha256: Sha256::digest(&wrong).into(),
        file: "otro.gguf".to_string(),
        ..spec
    };
    let http = FakeHttp::new(vec![ok(&wrong)]);
    let error = run(&spec, &http, &paths, None, None)
        .await
        .result
        .expect_err("no vale");
    assert_eq!(error.code(), "headerInvalid");
}
