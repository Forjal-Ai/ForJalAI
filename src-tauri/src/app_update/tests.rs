use std::sync::atomic::AtomicUsize;

use serde_json::json;

use super::*;
use crate::engines::download::{ChunkSink, DownloadOutcome};
use crate::processes::native_tests::TestDir;

const REPOSITORY: &str = "https://github.com/ejemplo/forjal";
const NAME: &str = "ForJalAI_0.2.0_x64-setup.exe";
const SETUP_BYTES: &[u8] = b"un instalador";
/// La hora a la que se pregunta por primera vez.
const NOW: u64 = 1_767_100_000_000;
const HOUR: u64 = 60 * 60 * 1_000;

type Fetched<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

fn digest_of(bytes: &[u8]) -> String {
    let hash: [u8; 32] =
        sha2::Digest::finalize(<sha2::Sha256 as sha2::Digest>::new_with_prefix(bytes)).into();
    format!("sha256:{}", crate::engines::download::to_hex(&hash))
}

/// Como la da GitHub, con lo que no nos importa.
fn release(tag: &str) -> Value {
    json!({
        "tag_name": tag,
        "name": "ForJalAI",
        "draft": false,
        "prerelease": false,
        "published_at": "2026-12-30T10:00:00Z",
        "assets": [
            { "name": "Source.zip", "size": 10, "digest": digest_of(b"x") },
            { "name": NAME, "size": SETUP_BYTES.len(), "digest": digest_of(SETUP_BYTES) },
        ],
    })
}

/// GitHub: contesta lo que se le diga, y cuenta cuántas veces se le pregunta.
struct GitHub {
    answer: Mutex<Result<Value, CatalogError>>,
    asked: AtomicUsize,
    urls: Mutex<Vec<String>>,
}

impl GitHub {
    fn new(answer: Result<Value, CatalogError>) -> Self {
        Self {
            answer: Mutex::new(answer),
            asked: AtomicUsize::new(0),
            urls: Mutex::default(),
        }
    }
    fn now_says(&self, answer: Result<Value, CatalogError>) {
        *self.answer.lock().unwrap() = answer;
    }
    fn asked(&self) -> usize {
        self.asked.load(Ordering::Relaxed)
    }
}

impl ReleaseTransport for GitHub {
    fn fetch_page<'a>(&'a self, url: &'a str) -> Fetched<'a, Result<Vec<u8>, CatalogError>> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.urls.lock().unwrap().push(url.to_string());
        let answer = self.answer.lock().unwrap().clone();
        Box::pin(async move { answer.map(|value| serde_json::to_vec(&value).unwrap()) })
    }
}

/// La descarga: estos bytes, por el mismo sumidero que la de verdad.
struct Files {
    bytes: Vec<u8>,
    asked: Mutex<Vec<String>>,
    /// Lo que se hace a mitad.
    halfway: Box<dyn Fn() + Send + Sync>,
}

impl Files {
    fn new(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
            asked: Mutex::default(),
            halfway: Box::new(|| ()),
        }
    }
}

impl AssetDownloadTransport for Files {
    fn fetch_asset<'a>(
        &'a self,
        request: AssetDownloadRequest<'a>,
    ) -> Fetched<'a, Result<DownloadOutcome, DownloadError>> {
        self.asked.lock().unwrap().push(request.url.to_string());
        Box::pin(async move {
            let mut sink = ChunkSink::with_progress(
                request.dest_path,
                request.max_bytes,
                request.progress,
                request.cancel,
            )?;
            let (first, last) = self.bytes.split_at(self.bytes.len() / 2);
            sink.write_chunk(first)?;
            (self.halfway)();
            sink.write_chunk(last)?;
            sink.finish(request.expected_sha256)
        })
    }
}

#[derive(Default)]
struct Bar(Mutex<Vec<(u64, u64)>>);

impl ProgressObserver for Bar {
    fn bytes_received(&self, received: u64, total: u64) {
        self.0.lock().unwrap().push((received, total));
    }
}

fn updates(dir: &TestDir, current: &str) -> Updates {
    let gate = Arc::new(OperationGate::new());
    Updates::with(dir.path(), current, Some(REPOSITORY), true, gate)
}

fn newer(about: &AppUpdateDto) -> Option<&str> {
    about.newer.as_ref().map(|it| it.version.as_str())
}

fn problem(about: &AppUpdateDto) -> Option<&str> {
    about.problem.as_ref().map(|it| it.code)
}

#[test]
fn solo_se_pregunta_a_un_repositorio_de_github() {
    let of = |address| {
        source_of(address).map(|EngineSource::GitHubReleases { owner, repo, .. }| (owner, repo))
    };
    let expected = Some(("ejemplo".to_string(), "forjal".to_string()));
    assert_eq!(of(REPOSITORY), expected);
    assert_eq!(of("https://github.com/ejemplo/forjal/"), expected);
    for wrong in [
        "https://github.com/ejemplo",
        "https://github.com/ejemplo/",
        "https://github.com/ejemplo/forjal/releases",
        "https://example.com/ejemplo/forjal",
        "http://github.com/ejemplo/forjal",
        "https://github.com.example.com/ejemplo/forjal",
        "",
    ] {
        assert_eq!(of(wrong), None, "{wrong}");
    }
}

#[test]
fn de_lo_publicado_se_queda_con_el_instalador_y_su_huella() {
    let it = published(&release("v0.2.0")).unwrap();
    assert_eq!((it.version.as_str(), it.tag.as_str()), ("0.2.0", "v0.2.0"));
    assert!(it.published_at_ms.is_some());
    assert_eq!(
        it.setup,
        Some(Setup {
            name: NAME.to_string(),
            size_bytes: SETUP_BYTES.len() as u64,
            digest: digest_of(SETUP_BYTES),
        })
    );
    // Lo que no es para todos no se ofrece.
    for field in ["draft", "prerelease"] {
        let mut hidden = release("v0.2.0");
        hidden[field] = true.into();
        assert_eq!(published(&hidden), None, "{field}");
    }
    assert_eq!(published(&release("prueba")), None);
    // Sin instalador, o sin saber si es el bueno, se dice que hay una pero no se baja sola.
    for (field, value) in [
        ("name", json!("ForJalAI_0.2.0_arm64-setup.exe")),
        // El de otra versión: puesto, ForJalAI volvería a ofrecer la misma, sin fin.
        ("name", json!("ForJalAI_0.1.0_x64-setup.exe")),
        ("name", json!("ForJalAI_10.2.0_x64-setup.exe")),
        ("digest", Value::Null),
        ("digest", json!("sha256:corta")),
        ("size", json!(0)),
        ("size", json!(MAX_SETUP_BYTES + 1)),
    ] {
        let mut release = release("v0.2.0");
        release["assets"][1][field] = value.clone();
        let it = published(&release).unwrap();
        assert_eq!(it.setup, None, "{field}: {value}");
    }
}

#[test]
fn mas_nueva_es_mas_nueva_y_no_otra_cosa() {
    for (version, current, expected) in [
        ("0.2.0", "0.1.0", true),
        ("0.10.0", "0.9.0", true),
        ("1.0.0", "0.9.9", true),
        ("0.1.0", "0.1.0", false),
        ("0.1.0", "0.2.0", false),
        ("0.2.0", "0.2.0-beta.1", true),
        ("prueba", "0.1.0", false),
    ] {
        assert_eq!(
            is_newer(version, current),
            expected,
            "{version} / {current}"
        );
    }
}

#[tokio::test]
async fn pregunta_una_vez_cada_seis_horas_y_lo_recuerda_al_cerrar() {
    let dir = TestDir::new("version-nueva");
    let github = GitHub::new(Ok(release("v0.2.0")));
    let first = updates(&dir, "0.1.0");
    assert!(first.about(NOW).outdated);
    let about = first.check(&github, false, NOW).await;
    assert_eq!(newer(&about), Some("0.2.0"));
    let bytes = about.newer.as_ref().unwrap().setup_bytes;
    assert_eq!(bytes, Some(SETUP_BYTES.len() as u64));
    assert_eq!(about.asked_at_ms, Some(NOW));
    assert!(!about.outdated && about.enabled);
    assert_eq!(
        github.urls.lock().unwrap().as_slice(),
        ["https://api.github.com/repos/ejemplo/forjal/releases/latest"]
    );
    // Al volver a abrirla sigue sabiéndolo, sin preguntar.
    let second = updates(&dir, "0.1.0");
    let about = second.check(&github, false, NOW + FRESH_FOR_MS - 1).await;
    assert_eq!((newer(&about), github.asked()), (Some("0.2.0"), 1));
    github.now_says(Ok(release("v0.3.0")));
    let about = second.check(&github, false, NOW + FRESH_FOR_MS).await;
    assert_eq!((newer(&about), github.asked()), (Some("0.3.0"), 2));
    // Si lo pide el usuario, siempre.
    second.check(&github, true, NOW + FRESH_FOR_MS + 1).await;
    assert_eq!(github.asked(), 3);
    // Ya puesta, no hay nada que decir.
    assert_eq!(newer(&updates(&dir, "0.3.0").about(NOW)), None);
    // Con el reloj atrasado no se queda sin preguntar para siempre.
    assert!(updates(&dir, "0.1.0").about(NOW - HOUR).outdated);
}

#[tokio::test]
async fn sin_repositorio_no_le_pregunta_a_nadie() {
    let dir = TestDir::new("version-sin");
    let github = GitHub::new(Ok(release("v0.2.0")));
    let gate = Arc::new(OperationGate::new());
    let updates = Updates::with(dir.path(), "0.1.0", None, true, gate);
    let about = updates.check(&github, true, NOW).await;
    assert_eq!(github.asked(), 0);
    assert!(!about.enabled && !about.outdated && about.newer.is_none());
}

#[tokio::test]
async fn que_no_haya_ninguna_publicada_no_es_un_problema() {
    let dir = TestDir::new("version-ninguna");
    let github = GitHub::new(Err(CatalogError::HttpStatus(404)));
    let about = updates(&dir, "0.1.0").check(&github, false, NOW).await;
    assert_eq!((newer(&about), problem(&about)), (None, None));
    assert!(!about.outdated, "ya se sabe");
}

#[tokio::test]
async fn si_github_no_contesta_se_dice_y_no_se_insiste() {
    let dir = TestDir::new("version-fallo");
    let github = GitHub::new(Ok(release("v0.2.0")));
    let updates = updates(&dir, "0.1.0");
    updates.check(&github, false, NOW).await;
    let later = NOW + FRESH_FOR_MS;
    github.now_says(Err(CatalogError::Unreachable));
    let about = updates.check(&github, false, later).await;
    assert_eq!(problem(&about), Some("update.problem.noConnection"));
    assert_eq!(
        newer(&about),
        Some("0.2.0"),
        "lo que se sabía sigue valiendo"
    );
    assert_eq!(github.asked(), 2);
    updates
        .check(&github, false, later + RETRY_AFTER_MS - 1)
        .await;
    assert_eq!(github.asked(), 2, "sola, espera");
    updates.check(&github, true, later + 1).await;
    assert_eq!(github.asked(), 3, "si lo pide el usuario, no");
    updates
        .check(&github, false, later + 1 + RETRY_AFTER_MS)
        .await;
    assert_eq!(github.asked(), 4);
    // Cuando contesta, el problema se va.
    github.now_says(Ok(release("v0.2.0")));
    let about = updates.check(&github, true, later + 2).await;
    assert_eq!(problem(&about), None);
}

/// Un portal de wifi, o un cambio de GitHub: no se da por hecho que no hay ninguna.
#[tokio::test]
async fn una_respuesta_que_no_es_una_version_se_dice() {
    let dir = TestDir::new("version-rara");
    let github = GitHub::new(Ok(json!({ "message": "otra cosa" })));
    let about = updates(&dir, "0.1.0").check(&github, false, NOW).await;
    assert_eq!(problem(&about), Some("update.problem.noAnswer"));
    assert_eq!(about.asked_at_ms, None);
    // Una que no es para todos sí contesta: de momento, ninguna.
    let mut beta = release("v0.2.0");
    beta["prerelease"] = true.into();
    github.now_says(Ok(beta));
    let about = updates(&dir, "0.1.0").check(&github, false, NOW).await;
    assert_eq!((newer(&about), problem(&about)), (None, None));
}

#[tokio::test]
async fn sin_consultas_se_espera_a_que_haya_aunque_lo_pida_el_usuario() {
    let dir = TestDir::new("version-limite");
    let until = NOW + 20 * 60 * 1_000;
    let github = GitHub::new(Err(CatalogError::RateLimited(Some(until))));
    let updates = updates(&dir, "0.1.0");
    let about = updates.check(&github, true, NOW).await;
    assert_eq!(problem(&about), Some("update.problem.limitedUntil"));
    updates.check(&github, true, until - 1).await;
    assert_eq!(github.asked(), 1);
    updates.check(&github, true, until).await;
    assert_eq!(github.asked(), 2);
    // Una hora disparatada no la deja sin preguntar para siempre.
    github.now_says(Err(CatalogError::RateLimited(Some(u64::MAX))));
    updates.check(&github, true, until).await;
    updates.check(&github, true, until + HOUR).await;
    assert_eq!(github.asked(), 4);
}

/// Con la versión 0.2.0 ya encontrada.
async fn with_newer(dir: &TestDir) -> Updates {
    let updates = updates(dir, "0.1.0");
    let github = GitHub::new(Ok(release("v0.2.0")));
    updates.check(&github, false, NOW).await;
    updates
}

fn setups(dir: &TestDir) -> Vec<String> {
    let inside = std::fs::read_dir(dir.path().join(FOLDER)).unwrap();
    let names = inside.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned());
    names.filter(|name| name.ends_with(".exe")).collect()
}

#[tokio::test]
async fn baja_el_que_publico_su_autor_y_lo_comprueba() {
    let dir = TestDir::new("version-baja");
    let updates = with_newer(&dir).await;
    let (files, bar) = (Files::new(SETUP_BYTES), Bar::default());
    let (path, expected) = updates.fetch(&files, &bar).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), SETUP_BYTES);
    assert_eq!(Some(expected), parse_digest(&digest_of(SETUP_BYTES)));
    assert_eq!(
        files.asked.lock().unwrap().as_slice(),
        [format!("{REPOSITORY}/releases/download/v0.2.0/{NAME}")]
    );
    let total = SETUP_BYTES.len() as u64;
    assert_eq!(bar.0.lock().unwrap().last(), Some(&(total, total)));
    assert_eq!(updates.gate.current(), None, "suelta la plaza");
    assert!(!updates.cancel(), "ya no hay nada que cancelar");
    // Al abrirse otra vez, el instalador usado sobra. Lo que contestó GitHub, no.
    assert_eq!(setups(&dir), [NAME]);
    assert_eq!(
        newer(&self::updates(&dir, "0.1.0").about(NOW)),
        Some("0.2.0")
    );
    assert!(setups(&dir).is_empty());
}

#[tokio::test]
async fn uno_cambiado_por_el_camino_no_se_pone() {
    let dir = TestDir::new("version-cambiada");
    let updates = with_newer(&dir).await;
    for bytes in [&b"otro programa"[..], b"un instalador y algo mas"] {
        let error = updates.fetch(&Files::new(bytes), &Bar::default()).await;
        assert_eq!(error.unwrap_err().code, "changed");
        assert!(setups(&dir).is_empty(), "no queda en el disco");
        assert_eq!(updates.gate.current(), None);
    }
}

#[tokio::test]
async fn mientras_se_baja_un_modelo_espera_su_turno() {
    let dir = TestDir::new("version-turno");
    let updates = with_newer(&dir).await;
    updates
        .gate
        .try_acquire(OperationKind::BasaltModel)
        .unwrap();
    let files = Files::new(SETUP_BYTES);
    let error = updates.fetch(&files, &Bar::default()).await.unwrap_err();
    assert_eq!(error.code, "busy");
    assert!(error.message.has("operation.label.basaltModel"));
    assert!(files.asked.lock().unwrap().is_empty());
    assert_eq!(updates.gate.current(), Some(OperationKind::BasaltModel));
}

#[tokio::test]
async fn se_puede_dejar_a_medias() {
    let dir = TestDir::new("version-cancela");
    let updates = Arc::new(with_newer(&dir).await);
    assert!(!updates.cancel());
    let (inside, taken) = (Arc::clone(&updates), Arc::new(AtomicBool::new(false)));
    let seen = Arc::clone(&taken);
    let files = Files {
        halfway: Box::new(move || {
            let busy = inside.gate.current() == Some(OperationKind::AppUpdate);
            seen.store(busy && inside.cancel(), Ordering::Relaxed);
        }),
        ..Files::new(SETUP_BYTES)
    };
    let error = updates.fetch(&files, &Bar::default()).await.unwrap_err();
    assert_eq!(error.code, "cancelled");
    assert!(
        taken.load(Ordering::Relaxed),
        "mientras baja ocupa la plaza"
    );
    assert!(setups(&dir).is_empty());
    assert_eq!(updates.gate.current(), None);
}

#[tokio::test]
async fn sin_nada_mas_nuevo_no_hay_nada_que_bajar() {
    let dir = TestDir::new("version-al-dia");
    let updates = updates(&dir, "0.2.0");
    let github = GitHub::new(Ok(release("v0.2.0")));
    updates.check(&github, false, NOW).await;
    let files = Files::new(SETUP_BYTES);
    let error = updates.fetch(&files, &Bar::default()).await.unwrap_err();
    assert_eq!(error.code, "gone");
    assert!(files.asked.lock().unwrap().is_empty());
}

/// Lo que se abre es lo que se ha comprobado: nadie puede cambiarlo en medio.
#[cfg(windows)]
#[test]
fn se_abre_justo_lo_que_se_ha_comprobado() {
    let dir = TestDir::new("version-abre");
    let path = dir.path().join(NAME);
    std::fs::write(&path, SETUP_BYTES).unwrap();
    let expected = parse_digest(&digest_of(SETUP_BYTES)).unwrap();
    let mut opened = false;
    hand_over(&path, expected, |setup| {
        opened = true;
        assert_eq!(setup, path);
        assert!(std::fs::write(setup, b"otro programa").is_err());
        assert!(std::fs::remove_file(setup).is_err());
        Ok(())
    })
    .unwrap();
    assert!(opened);

    let denied = hand_over(&path, expected, |_| {
        Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
    });
    assert_eq!(denied.unwrap_err().code, "blocked");

    std::fs::write(&path, b"otro programa").unwrap();
    let changed = hand_over(&path, expected, |_| panic!("no se abre"));
    assert_eq!(changed.unwrap_err().code, "changed");
    let missing = hand_over(&dir.path().join("no-esta.exe"), expected, |_| Ok(()));
    assert_eq!(missing.unwrap_err().code, "blocked");
}

/// Otra copia, como la de quien la programa: se dice que hay una, y se baja desde su página.
#[tokio::test]
async fn solo_se_pone_encima_de_la_que_puso_el_instalador() {
    let dir = TestDir::new("version-instalada");
    let program = dir.path().join("ForJalAI.exe");
    assert!(!is_installed(&program));
    std::fs::write(dir.path().join("uninstall.exe"), b"x").unwrap();
    assert!(is_installed(&program));

    let gate = Arc::new(OperationGate::new());
    let copy = Updates::with(dir.path(), "0.1.0", Some(REPOSITORY), false, gate);
    let github = GitHub::new(Ok(release("v0.2.0")));
    let about = copy.check(&github, false, NOW).await;
    assert_eq!(newer(&about), Some("0.2.0"));
    assert_eq!(about.newer.unwrap().setup_bytes, None);
    let files = Files::new(SETUP_BYTES);
    let error = copy.fetch(&files, &Bar::default()).await.unwrap_err();
    assert_eq!(error.code, "gone");
    assert!(files.asked.lock().unwrap().is_empty());
}

#[test]
fn lo_que_recibe_la_interfaz() {
    let dir = TestDir::new("version-interfaz");
    let quiet = updates(&dir, "0.1.0").about(NOW);
    let newer = NewerDto {
        version: "0.2.0".to_string(),
        published_at_ms: Some(NOW),
        setup_bytes: Some(8_000_000),
    };
    let problems = [
        why(&CatalogError::Timeout),
        why(&CatalogError::RateLimited(Some(NOW))),
        why(&CatalogError::HttpStatus(500)),
    ];
    let errors = [
        not_downloaded(&DownloadError::Cancelled),
        not_downloaded(&DownloadError::TooLarge),
        not_downloaded(&DownloadError::Timeout),
        not_downloaded(&DownloadError::HttpStatus(500)),
    ];
    let value = json!({
        "quiet": quiet,
        "newer": AppUpdateDto {
            asked_at_ms: Some(NOW),
            outdated: false,
            newer: Some(newer),
            ..quiet.clone()
        },
        "problems": problems,
        "errors": errors,
        "progress": AppUpdateProgress { received_bytes: 1, total_bytes: 2 },
    });
    assert!(crate::ui_text::unregistered(&value).is_empty());
    crate::engines::golden::assert_golden("app_update", &value);
}
