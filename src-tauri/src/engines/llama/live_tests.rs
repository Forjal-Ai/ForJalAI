//! Recorrido REAL con llama.cpp, a mano: descarga el motor y un modelo con el
//! código de la app, arranca, conversa y para. `cargo test` lo salta.
//!
//! ```text
//! LAWA_LIVE_LLAMA_DIR=<carpeta vacía> cargo test --lib recorrido_real_de_llama_cpp -- --ignored --nocapture
//! ```
//!
//! Descarga unos 2,2 GB y los deja en esa carpeta: repetirlo no los vuelve a
//! bajar. Solo cambia la raíz de datos respecto de la app.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::*;
use crate::engines::basalt_model_download::{
    DownloadContext, HfModelHttp, ModelPaths, PackSpec, download_pack,
};
use crate::engines::chat::{ChatHttpClient, ChatMessage, ChatRequest, ChatRole};
use crate::engines::download::GithubAssetDownloadTransport;
use crate::engines::install::{InstallContext, install_package, resolve_install_package};
use crate::engines::model_knowledge::gguf_pack;
use crate::engines::registry::{EngineRegistry, llama_id};
use crate::engines::system_facts::GpuMemoryKind;
use crate::processes::LogQuery;
use crate::processes::supervisor::SupervisorConfig;

const PACK: &str = "MiniCPM5-2B-Q4_K_M";
const GIB: u64 = 1 << 30;

fn now() -> u64 {
    basalt::now_ms()
}

/// Memoria usada por las tarjetas NVIDIA (MiB, sumadas), según `nvidia-smi`.
fn cards_used_mib() -> Option<u64> {
    let output = std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=memory.used", "--format=csv,noheader,nounits"])
        .output()
        .ok()?;
    String::from_utf8(output.stdout)
        .ok()?
        .lines()
        .map(|line| line.trim().parse::<u64>().ok())
        .sum()
}

async fn install(root: &Path, facts: &SystemFacts) -> PathBuf {
    let id = llama_id();
    let definition = EngineRegistry::builtin().get(&id).cloned().expect("motor");
    let source = definition.source.clone().expect("fuente oficial");
    let manifest = crate::engines::manifest::load_builtin(id.as_str())
        .expect("manifiesto válido")
        .expect("manifiesto");
    let cache = crate::engines::catalog::CatalogCache::default();
    let report = crate::engines::catalog::refresh_engine(
        &cache,
        &crate::engines::catalog::GithubReleasesTransport::new(),
        &definition,
        &[],
        None,
        now(),
    )
    .await
    .expect("catálogo");
    assert!(report.error.is_none(), "{:?}", report.error);
    let releases = cache.cached_releases(id.as_str());
    let version = releases[0].version.clone().expect("versión");
    println!("versión publicada: {version} ({})", releases[0].tag);
    let (dependencies, _) =
        crate::engines::requirements::machine_dependency_context(&manifest, facts)
            .await
            .expect("dependencias");
    let found = resolve_install_package(&releases, &manifest, facts, &dependencies, &version)
        .unwrap_or_else(|error| panic!("sin paquete para este equipo: {error}"));
    println!(
        "paquete: {} + {:?}",
        found.asset.name,
        found
            .companions
            .iter()
            .map(|companion| companion.asset.name.as_str())
            .collect::<Vec<_>>()
    );
    let installed = root.join("instalado.txt");
    if let Ok(exe) = std::fs::read_to_string(&installed) {
        return PathBuf::from(exe);
    }
    let started = Instant::now();
    let report = install_package(
        &GithubAssetDownloadTransport::new(),
        &InstallContext {
            engines_root: &root.join("engines"),
            engine_id: &id,
            source: &source,
            version: &version,
            release: found.release,
            asset: found.asset,
            package: found.package,
            digest: found.digest,
            download_max_bytes: found.download_max_bytes,
            companions: found.companions,
            libraries: found.libraries,
            replace: false,
            progress: None,
            cancel: None,
            now_ms: now(),
        },
    )
    .await
    .unwrap_or_else(|error| panic!("instalación: {} {error}", error.code()));
    println!("instalado en {:?}: {}", started.elapsed(), report.exe_path);
    std::fs::write(&installed, &report.exe_path).expect("anotar");
    PathBuf::from(report.exe_path)
}

async fn model(root: &Path) -> PathBuf {
    let spec = PackSpec::from_gguf(gguf_pack(PACK).expect("tabla")).expect("especificación");
    let paths = ModelPaths {
        basalt_dir: root.join("models").join("basalt"),
    };
    let file = paths.final_file(&spec);
    if !file.is_file() {
        let started = Instant::now();
        let clock = basalt::now_ms;
        let cancel = AtomicBool::new(false);
        download_pack(
            &spec,
            &DownloadContext {
                http: &HfModelHttp::new(),
                paths: &paths,
                free_bytes: crate::system::real::probe_volume_at(root).free_bytes,
                cancel: Some(&cancel),
                progress: &|_| {},
                clock: &clock,
                replace_earlier: &[],
            },
        )
        .await
        .unwrap_or_else(|error| panic!("descarga: {} {:?}", error.code(), error.detail()));
        println!("modelo en {:?}: {}", started.elapsed(), file.display());
    }
    file
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "manual con red y equipo reales: descarga llama.cpp y un modelo (2,2 GB), arranca y conversa"]
async fn recorrido_real_de_llama_cpp() {
    let root = PathBuf::from(
        std::env::var("LAWA_LIVE_LLAMA_DIR").expect("LAWA_LIVE_LLAMA_DIR con una carpeta propia"),
    );
    std::fs::create_dir_all(&root).expect("carpeta");
    let facts = {
        use crate::system::probe::SystemProbe as _;
        let root = root.clone();
        tokio::task::spawn_blocking(move || crate::system::real::RealSystemProbe.probe(Some(&root)))
            .await
            .expect("sondeo")
    };
    let (exe, file) = tokio::join!(install(&root, &facts), model(&root));

    // Lo que ve la interfaz de esa instalación: nada que preparar ni que falte.
    let exe_text = exe.to_string_lossy().into_owned();
    let report = crate::engines::dependencies::check_batch(&facts, vec![exe_text]);
    assert_eq!(report.reports[0].engine_id.as_deref(), Some(ENGINE_ID));
    assert!(report.reports[0].ready, "{:?}", report.reports[0].checks);

    // El mayor contexto que el recomendador daría por bueno en la tarjeta.
    let pack = gguf_pack(PACK).expect("tabla");
    let card = facts
        .gpus
        .iter()
        .filter(|gpu| gpu.memory_kind == GpuMemoryKind::Vram)
        .filter_map(|gpu| gpu.memory_total_bytes)
        .sum::<u64>()
        .saturating_sub(GIB);
    let estimate = |tokens: u64| pack.size_bytes + tokens * pack.max_conversation_bytes_per_token();
    let context = [131_072, 65_536, 32_768, 16_384, 8_192]
        .into_iter()
        .find(|tokens| estimate(*tokens) <= card)
        .unwrap_or(8_192);

    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("puerto")
        .port();
    let store = LlamaProfileStore::new(root.join("profiles"));
    let profile = LlamaProfile {
        id: String::new(),
        name: "Prueba real".to_string(),
        exe_path: exe.to_string_lossy().into_owned(),
        model_path: file.to_string_lossy().into_owned(),
        port,
        tuning: serde_json::from_value(json!({ "maxContext": context })).expect("ajustes"),
    };
    let check = check_files(&profile.exe_path, &profile.model_path, &profile.tuning);
    assert!(check.issues.is_empty(), "{:?}", check.issues);
    let saved = create_unique(&store, &profile, ID_PREFIX).expect("perfil");
    let mut plan = build_launch_plan(&store, &saved.profile.id, &|_| true).expect("plan");
    println!("argumentos: {:?}", plan.options.args);
    plan.fit(&facts).expect("cabe");

    let supervisor = Arc::new(Supervisor::new(SupervisorConfig::default()));
    let before = cards_used_mib();
    let started = Instant::now();
    {
        let supervisor = Arc::clone(&supervisor);
        tokio::task::spawn_blocking(move || launch(&supervisor, &plan, Turn::Only))
            .await
            .expect("hilo")
            .expect("arranque");
    }
    loop {
        let status = supervisor.status();
        match status.state {
            SupervisorState::Ready => break,
            SupervisorState::Starting if started.elapsed() < Duration::from_secs(120) => {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            state => {
                let logs = supervisor.log_buffer();
                let logs = logs.lock().expect("registro");
                for record in logs.query(&LogQuery::default()) {
                    println!("{}", record.message);
                }
                panic!("no llegó a listo: {state:?} {:?}", status.last_error);
            }
        }
    }
    println!("listo en {:?}", started.elapsed());

    let service = super::check(port).await;
    println!("servicio: {:?} {:?}", service.identity, service.models);
    let talk = async {
        let model = service.models.first().ok_or("sin modelos")?.id.clone();
        let started = Instant::now();
        let answer = ChatHttpClient::new()
            .send(
                port,
                &ChatRequest {
                    model,
                    messages: vec![ChatMessage::new(
                        ChatRole::User,
                        "¿Cuál es la capital de Francia? Contesta en una frase.",
                    )],
                    temperature: Some(0.0),
                    max_tokens: Some(400),
                    thinking: None,
                },
            )
            .await
            .map_err(|error| format!("chat: {error}"))?;
        println!("respuesta en {:?}: {answer:?}", started.elapsed());
        Ok::<_, String>(format!("{answer:?}"))
    }
    .await;
    let after = cards_used_mib();
    println!(
        "tarjeta: {before:?} -> {after:?} MiB; estimación con {context} tokens: {} MiB",
        estimate(context) >> 20
    );

    // Se para pase lo que pase con la respuesta, y no queda nada escuchando.
    let stopped = Arc::clone(&supervisor);
    tokio::task::spawn_blocking(move || stopped.stop())
        .await
        .expect("parada");
    assert_eq!(supervisor.status().state, SupervisorState::Stopped);
    assert!(tcp_listen_pids(port).expect("puerto").is_empty());
    tokio::time::sleep(Duration::from_secs(1)).await;
    println!("tarjeta tras parar: {:?} MiB", cards_used_mib());

    assert_eq!(service.identity, ServerIdentity::Verified);
    assert_eq!(service.models[0].context_tokens, Some(context as i64));
    assert!(talk.expect("conversación").contains("París"));
}
