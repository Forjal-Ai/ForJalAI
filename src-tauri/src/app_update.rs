//! Versiones nuevas de ForJalAI (T16).
//!
//! Pregunta a GitHub cuál es la última publicada y, si es más nueva que esta, lo dice. Ponerla lo
//! decide el usuario: entonces la baja, comprueba que es la que publicó su autor y se la da al
//! instalador, que espera a que ForJalAI se cierre, la pone encima y la vuelve a abrir. Las
//! conversaciones, los ajustes y los modelos ni se tocan.
//!
//! Lo contestado se guarda y vale seis horas, como lo de los motores (decisión 193). Sin repositorio
//! en `project-links.json` no se le pregunta nada a nadie.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engines::basalt::now_ms;
use crate::engines::catalog::{
    CatalogError, GithubReleasesTransport, ReleaseTransport, compare_versions, parse_rfc3339_ms,
    parse_version,
};
use crate::engines::download::{
    AssetDownloadRequest, AssetDownloadTransport, DownloadError, GithubAssetDownloadTransport,
    ProgressObserver, parse_digest,
};
use crate::engines::operation::{OperationGate, OperationKind};
use crate::engines::registry::EngineSource;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// La carpeta, dentro de los datos locales.
const FOLDER: &str = "update";
const ANSWER: &str = "last-answer.json";
/// Cómo acaba el nombre del instalador. Delante va el de la versión.
const SETUP: &str = "_x64-setup.exe";
/// El de hoy pesa 8 MB: uno de más de esto no es ForJalAI.
const MAX_SETUP_BYTES: u64 = 300 * 1024 * 1024;
/// Lo que vale lo que contestó GitHub.
const FRESH_FOR_MS: u64 = 6 * 60 * 60 * 1_000;
/// Si no contesta, lo que se tarda en volver a probar sin que nadie lo pida.
const RETRY_AFTER_MS: u64 = 10 * 60 * 1_000;

/// Una versión publicada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Published {
    version: String,
    tag: String,
    published_at_ms: Option<u64>,
    /// `None` = no lleva instalador, o no dice su huella: hay que bajarla a mano.
    setup: Option<Setup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Setup {
    name: String,
    size_bytes: u64,
    /// `sha256:<hex>`, como la publica GitHub.
    digest: String,
}

/// Lo último que contestó GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    asked_at_ms: u64,
    /// `None` = aún no hay ninguna publicada.
    latest: Option<Published>,
}

#[derive(Default)]
struct State {
    answer: Option<Answer>,
    /// Desde que se abrió: la última vez que se preguntó, saliera bien o mal.
    tried_at_ms: u64,
    problem: Option<UiText>,
    /// GitHub ha dicho que hasta entonces no contesta.
    closed_until_ms: u64,
    /// Para dejar la descarga a medias.
    cancel: Option<Arc<AtomicBool>>,
}

/// Una versión más nueva que esta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewerDto {
    pub version: String,
    pub published_at_ms: Option<u64>,
    /// Lo que se baja. `None` = no se puede poner desde aquí: hay que bajarla desde su página.
    pub setup_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateDto {
    pub current: String,
    /// `false` = no hay a quién preguntar.
    pub enabled: bool,
    /// Cuándo contestó GitHub por última vez.
    pub asked_at_ms: Option<u64>,
    /// Toca volver a preguntar.
    pub outdated: bool,
    pub newer: Option<NewerDto>,
    /// Por qué no se ha podido saber.
    pub problem: Option<UiText>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateError {
    pub code: &'static str,
    pub message: UiText,
}

impl AppUpdateError {
    fn new(code: &'static str, message: UiText) -> Self {
        Self { code, message }
    }
}

/// De `https://github.com/<cuenta>/<repositorio>`, a quién preguntar.
fn source_of(repository: &str) -> Option<EngineSource> {
    let mut parts = repository
        .strip_prefix("https://github.com/")?
        .trim_end_matches('/')
        .split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    if owner.is_empty() || repo.is_empty() || parts.next().is_some() {
        return None;
    }
    Some(EngineSource::GitHubReleases {
        owner: owner.to_string(),
        repo: repo.to_string(),
        build_pointer: None,
    })
}

/// Lo que cuenta GitHub de una versión. `None` = no es una versión que ofrecer.
fn published(release: &Value) -> Option<Published> {
    let text = |value: &Value, name: &str| value.get(name)?.as_str().map(str::to_string);
    let is = |name: &str| release.get(name).and_then(Value::as_bool) == Some(true);
    if is("draft") || is("prerelease") {
        return None;
    }
    let tag = text(release, "tag_name")?;
    parse_version(&tag)?;
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    // Con su número: puesto el de otra versión, ForJalAI volvería a ofrecer esta, sin fin.
    let ending = format!("_{version}{SETUP}");
    let setup = release
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find_map(|asset| {
            let setup = Setup {
                name: text(asset, "name").filter(|name| name.ends_with(&ending))?,
                size_bytes: asset.get("size")?.as_u64()?,
                digest: text(asset, "digest").filter(|it| parse_digest(it).is_some())?,
            };
            (1..=MAX_SETUP_BYTES)
                .contains(&setup.size_bytes)
                .then_some(setup)
        });
    Some(Published {
        version,
        published_at_ms: text(release, "published_at").and_then(|it| parse_rfc3339_ms(&it)),
        tag,
        setup,
    })
}

fn is_newer(version: &str, current: &str) -> bool {
    match (parse_version(version), parse_version(current)) {
        (Some(version), Some(current)) => compare_versions(&version, &current).is_gt(),
        _ => false,
    }
}

/// Por qué no se ha podido saber, en llano.
fn why(error: &CatalogError) -> UiText {
    match error {
        CatalogError::Unreachable | CatalogError::Timeout => {
            UiText::new("update.problem.noConnection")
        }
        CatalogError::RateLimited(Some(until)) => {
            UiText::new("update.problem.limitedUntil").int("untilMs", *until)
        }
        other => UiText::new("update.problem.noAnswer").text("code", other.code()),
    }
}

/// La plaza de descargas y la marca de cancelar, que se sueltan solas.
struct Fetching<'a> {
    updates: &'a Updates,
    cancel: Arc<AtomicBool>,
}

impl Drop for Fetching<'_> {
    fn drop(&mut self) {
        self.updates.state().cancel = None;
        self.updates.gate.release();
    }
}

pub struct Updates {
    folder: PathBuf,
    current: String,
    /// La puso el instalador. Si no, ponerla encima dejaría dos.
    installed: bool,
    source: Option<EngineSource>,
    state: Mutex<State>,
    gate: Arc<OperationGate>,
}

impl Updates {
    /// `local`: los datos locales de ForJalAI.
    pub fn new(local: &Path, current: &str, gate: Arc<OperationGate>) -> Self {
        let repository = crate::project_links::repository();
        let installed = std::env::current_exe().is_ok_and(|program| is_installed(&program));
        Self::with(local, current, repository.as_deref(), installed, gate)
    }

    fn with(
        local: &Path,
        current: &str,
        repository: Option<&str>,
        installed: bool,
        gate: Arc<OperationGate>,
    ) -> Self {
        let folder = local.join(FOLDER);
        // El instalador que se usó. Si es él quien acaba de abrir ForJalAI, la próxima vez.
        remove_setups(&folder);
        let answer = std::fs::read(folder.join(ANSWER))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            folder,
            current: current.to_string(),
            installed,
            source: repository.and_then(source_of),
            state: Mutex::new(State {
                answer,
                ..State::default()
            }),
            gate,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// La publicada, si es más nueva que esta.
    fn newer(&self, state: &State) -> Option<Published> {
        let latest = state.answer.as_ref()?.latest.as_ref()?;
        is_newer(&latest.version, &self.current).then(|| Published {
            setup: latest.setup.clone().filter(|_| self.installed),
            ..latest.clone()
        })
    }

    fn is_outdated(state: &State, now: u64) -> bool {
        // Con el reloj atrasado también toca preguntar.
        state.answer.as_ref().is_none_or(|it| {
            now.checked_sub(it.asked_at_ms)
                .is_none_or(|ago| ago >= FRESH_FOR_MS)
        })
    }

    fn about(&self, now: u64) -> AppUpdateDto {
        let state = self.state();
        AppUpdateDto {
            current: self.current.clone(),
            enabled: self.source.is_some(),
            asked_at_ms: state.answer.as_ref().map(|it| it.asked_at_ms),
            outdated: self.source.is_some() && Self::is_outdated(&state, now),
            newer: self
                .source
                .as_ref()
                .and_then(|_| self.newer(&state))
                .map(|it| NewerDto {
                    version: it.version,
                    published_at_ms: it.published_at_ms,
                    setup_bytes: it.setup.map(|setup| setup.size_bytes),
                }),
            problem: state.problem.clone(),
        }
    }

    /// Pregunta si toca. `asked`: lo ha pedido el usuario, así que toca siempre.
    async fn check(&self, transport: &dyn ReleaseTransport, asked: bool, now: u64) -> AppUpdateDto {
        let Some(source) = &self.source else {
            return self.about(now);
        };
        {
            let mut state = self.state();
            let recently = now < state.tried_at_ms.saturating_add(RETRY_AFTER_MS);
            let due = asked || (Self::is_outdated(&state, now) && !recently);
            if !due || now < state.closed_until_ms {
                drop(state);
                return self.about(now);
            }
            state.tried_at_ms = now;
        }
        let answered = match GithubReleasesTransport::release_url(source, None) {
            Ok(url) => transport.fetch_page(&url).await,
            Err(error) => Err(error),
        };
        let latest = match answered {
            Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
                .ok()
                // Otra cosa que no es una versión no quiere decir que no haya ninguna.
                .filter(|release| release.get("tag_name").is_some())
                .map(|release| published(&release))
                .ok_or(CatalogError::InvalidResponse),
            // Aún no hay ninguna publicada.
            Err(CatalogError::HttpStatus(404)) => Ok(None),
            Err(error) => Err(error),
        };
        {
            let mut state = self.state();
            match latest {
                Ok(latest) => {
                    let answer = Answer {
                        asked_at_ms: now,
                        latest,
                    };
                    self.keep(&answer);
                    state.answer = Some(answer);
                    state.problem = None;
                }
                Err(error) => {
                    state.problem = Some(why(&error));
                    if let CatalogError::RateLimited(Some(until)) = error {
                        // Nunca más de lo que duran las consultas de una hora.
                        state.closed_until_ms = until.min(now + 60 * 60 * 1_000);
                    }
                }
            }
        }
        self.about(now)
    }

    /// Para la próxima vez que se abra. Si no se puede, se vuelve a preguntar.
    fn keep(&self, answer: &Answer) {
        let _ = std::fs::create_dir_all(&self.folder);
        if let Ok(bytes) = serde_json::to_vec(answer) {
            let _ = std::fs::write(self.folder.join(ANSWER), bytes);
        }
    }

    /// Baja el instalador de la versión nueva y comprueba que es el que publicó su autor.
    async fn fetch(
        &self,
        transport: &dyn AssetDownloadTransport,
        progress: &dyn ProgressObserver,
    ) -> Result<(PathBuf, [u8; 32]), AppUpdateError> {
        let gone = || AppUpdateError::new("gone", UiText::new("update.problem.gone"));
        let source = self.source.as_ref().ok_or_else(gone)?;
        let newer = self.newer(&self.state()).ok_or_else(gone)?;
        let setup = newer.setup.ok_or_else(gone)?;
        let expected = parse_digest(&setup.digest).ok_or_else(gone)?;
        // Si se está bajando otra cosa, cerrar ForJalAI la cortaría.
        self.gate
            .try_acquire(OperationKind::AppUpdate)
            .map_err(|other| {
                let what = other.label();
                AppUpdateError::new("busy", UiText::new("update.problem.busy").ui("what", what))
            })?;
        let fetching = Fetching {
            updates: self,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        self.state().cancel = Some(Arc::clone(&fetching.cancel));

        let not_kept = |error: std::io::Error| {
            let error = error.to_string();
            AppUpdateError::new(
                "disk",
                UiText::new("update.problem.disk").text("error", error),
            )
        };
        std::fs::create_dir_all(&self.folder).map_err(not_kept)?;
        remove_setups(&self.folder);
        let url = GithubAssetDownloadTransport::download_url(source, &newer.tag, &setup.name)
            .map_err(|error| not_downloaded(&error))?;
        let path = self.folder.join(&setup.name);
        let request = AssetDownloadRequest {
            url: &url,
            expected_sha256: expected,
            max_bytes: setup.size_bytes,
            dest_path: &path,
            cancel: Some(&fetching.cancel),
            progress: Some(progress),
        };
        match transport.fetch_asset(request).await {
            Ok(_) => Ok((path, expected)),
            Err(error) => {
                remove_setups(&self.folder);
                Err(not_downloaded(&error))
            }
        }
    }

    /// Deja la descarga a medias. `false` = no había ninguna.
    fn cancel(&self) -> bool {
        let state = self.state();
        if let Some(cancel) = &state.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        state.cancel.is_some()
    }
}

fn not_downloaded(error: &DownloadError) -> AppUpdateError {
    match error {
        DownloadError::Cancelled => {
            AppUpdateError::new("cancelled", UiText::new("update.problem.cancelled"))
        }
        // Alguien la ha cambiado por el camino, o en su página: no se pone.
        DownloadError::DigestMismatch { .. } | DownloadError::TooLarge => {
            AppUpdateError::new("changed", UiText::new("update.problem.changed"))
        }
        DownloadError::Unreachable | DownloadError::Timeout => {
            AppUpdateError::new("noConnection", UiText::new("update.problem.noConnection"))
        }
        other => AppUpdateError::new(
            "notDownloaded",
            UiText::new("update.problem.notDownloaded").ui("reason", other.text()),
        ),
    }
}

fn remove_setups(folder: &Path) {
    let inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in inside {
        if entry.file_name().to_string_lossy().ends_with(SETUP) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Se lo da a Windows, que lo abre. Nadie puede cambiarlo entre que se comprueba y que se abre.
#[cfg(windows)]
fn hand_over(
    path: &Path,
    expected: [u8; 32],
    launch: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), AppUpdateError> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    let blocked = |error: std::io::Error| {
        let error = error.to_string();
        AppUpdateError::new(
            "blocked",
            UiText::new("update.problem.blocked").text("error", error),
        )
    };
    let mut held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(blocked)?;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    std::io::copy(&mut held, &mut hasher).map_err(blocked)?;
    if <[u8; 32]>::from(sha2::Digest::finalize(hasher)) != expected {
        return Err(AppUpdateError::new(
            "changed",
            UiText::new("update.problem.changed"),
        ));
    }
    launch(path).map_err(blocked)
}

/// El instalador, sin preguntas: el usuario ya ha dicho que sí. `/UPDATE`: no toca accesos directos ni
/// WebView2. `/R`: al acabar vuelve a abrir ForJalAI.
fn launch(setup: &Path) -> std::io::Result<()> {
    std::process::Command::new(setup)
        .args(["/P", "/R", "/UPDATE"])
        .spawn()
        .map(drop)
}

/// El instalador deja al lado con qué quitarla.
fn is_installed(program: &Path) -> bool {
    program.with_file_name("uninstall.exe").is_file()
}

/// Lo bajado, para la barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateProgress {
    pub received_bytes: u64,
    pub total_bytes: u64,
}

struct ToWindow(tauri::ipc::Channel<AppUpdateProgress>);

impl ProgressObserver for ToWindow {
    fn bytes_received(&self, received_bytes: u64, total_bytes: u64) {
        let _ = self.0.send(AppUpdateProgress {
            received_bytes,
            total_bytes,
        });
    }
}

/// Comando IPC: lo que se sabe, sin preguntar.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn app_update_get(updates: tauri::State<'_, Updates>) -> AppUpdateDto {
    updates.about(now_ms())
}

/// Comando IPC: pregunta si hay una versión nueva, si toca. Nunca falla: lo que pase va dentro.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn app_update_check(
    updates: tauri::State<'_, Updates>,
    asked: bool,
) -> Result<AppUpdateDto, ()> {
    let transport = GithubReleasesTransport::new();
    Ok(updates.check(&transport, asked, now_ms()).await)
}

/// Comando IPC: la baja, se la da al instalador y cierra ForJalAI como quien pulsa la X.
#[cfg(windows)]
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn app_update_install(
    window: tauri::WebviewWindow,
    updates: tauri::State<'_, Updates>,
    on_progress: tauri::ipc::Channel<AppUpdateProgress>,
) -> Result<(), AppUpdateError> {
    let transport = GithubAssetDownloadTransport::new();
    let (setup, expected) = updates.fetch(&transport, &ToWindow(on_progress)).await?;
    hand_over(&setup, expected, launch)?;
    let _ = window.close();
    Ok(())
}

/// Comando IPC: deja la descarga a medias.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn app_update_cancel(updates: tauri::State<'_, Updates>) -> bool {
    updates.cancel()
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("update.problem.noConnection", &[]),
    UiCode::new(
        "update.problem.limitedUntil",
        &[("untilMs", ParamKind::Int)],
    ),
    UiCode::new("update.problem.noAnswer", &[("code", ParamKind::Text)]),
    UiCode::new("update.problem.gone", &[]),
    UiCode::new("update.problem.busy", &[("what", ParamKind::UiText)]),
    UiCode::new("update.problem.disk", &[("error", ParamKind::Text)]),
    UiCode::new("update.problem.cancelled", &[]),
    UiCode::new("update.problem.changed", &[]),
    UiCode::new(
        "update.problem.notDownloaded",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("update.problem.blocked", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests;
